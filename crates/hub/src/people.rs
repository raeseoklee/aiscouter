//! People, groups, what is shared with whom, sign-in sessions, one-time links
//! and monitor links. A shared item is named by kind and id; accounts are the
//! only kind so far.

use crate::share;
use crate::{new_token, random_hex, token_hash, token_shape, Did, Fail};
use rusqlite::{params, Connection, OptionalExtension, Row};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub const ACCOUNT: &str = "account";
pub const MAX_NAME: usize = 40;
const MAX_EMAIL: usize = 254;
const MAX_GROUPS: i64 = 200;

const DAY: i64 = 86_400;
pub const INVITE_LIFE: i64 = 7 * DAY;
pub const RESET_LIFE: i64 = DAY;
/// A session ends after this long without use ...
pub const SESSION_IDLE: i64 = 7 * DAY;
/// ... and this long after the sign-in in any case.
pub const SESSION_LIFE: i64 = 30 * DAY;
/// A session started from a monitor link's sign-in, on a screen that others
/// stand in front of, ends after this long without a change made with it ...
pub const BOARD_IDLE: i64 = 30 * 60;
/// ... and this long after the sign-in in any case.
pub const BOARD_LIFE: i64 = 8 * 3600;
/// The condition that a session `s` is still alive at ?2 (idle) / ?3 (life)
/// and, for wall-screen sessions, ?4 / ?5.
const ALIVE: &str = "(CASE WHEN s.board THEN s.used_at > ?4 AND s.created_at > ?5 ELSE s.used_at > ?2 AND s.created_at > ?3 END)";
pub const DEVICE_LIFE: i64 = 180 * DAY;
/// Uses are written down at most this often.
const TOUCH: i64 = 60;

/// Everybody's access to shared items, the one definition of it: directly
/// granted, or through a group. (Admins see everything; that is not in here.)
/// A group's own team accounts are seen by its members, tombstones included
/// (their kept history stays with the group).
pub(crate) const ACCESS: &str = "(SELECT person_id, kind, item_id FROM grants
    UNION SELECT gp.person_id, gi.kind, gi.item_id FROM group_people gp JOIN group_items gi ON gi.group_id = gp.group_id
    UNION SELECT gp.person_id, 'account', m.account_id FROM group_people gp JOIN managed m ON m.group_id = gp.group_id AND m.owner IS NULL)";

pub fn init(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS people (
            id TEXT PRIMARY KEY, email TEXT NOT NULL UNIQUE, name TEXT NOT NULL, role TEXT NOT NULL,
            state TEXT NOT NULL DEFAULT 'active', password TEXT, created_at INTEGER NOT NULL, last_seen_at INTEGER,
            mail_notices INTEGER NOT NULL DEFAULT 1, http_hint_seen INTEGER NOT NULL DEFAULT 0);
         CREATE TABLE IF NOT EXISTS people_groups (
            id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE, created_at INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS group_people (
            group_id TEXT NOT NULL, person_id TEXT NOT NULL, PRIMARY KEY (group_id, person_id));
         CREATE TABLE IF NOT EXISTS group_items (
            group_id TEXT NOT NULL, kind TEXT NOT NULL, item_id TEXT NOT NULL, PRIMARY KEY (group_id, kind, item_id));
         CREATE TABLE IF NOT EXISTS grants (
            person_id TEXT NOT NULL, kind TEXT NOT NULL, item_id TEXT NOT NULL, PRIMARY KEY (person_id, kind, item_id));
         CREATE TABLE IF NOT EXISTS sessions (
            token TEXT PRIMARY KEY, id TEXT NOT NULL, person_id TEXT NOT NULL, created_at INTEGER NOT NULL,
            used_at INTEGER NOT NULL, ip TEXT NOT NULL DEFAULT '', agent TEXT NOT NULL DEFAULT '');
         CREATE TABLE IF NOT EXISTS devices (
            token TEXT PRIMARY KEY, person_id TEXT NOT NULL, created_at INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS links (
            token TEXT PRIMARY KEY, id TEXT NOT NULL UNIQUE, kind TEXT NOT NULL, email TEXT NOT NULL, person_id TEXT,
            role TEXT, groups TEXT NOT NULL DEFAULT '[]', made_by TEXT NOT NULL, made_by_name TEXT NOT NULL,
            created_at INTEGER NOT NULL, expires_at INTEGER NOT NULL, used_at INTEGER);
         CREATE TABLE IF NOT EXISTS monitors (
            id TEXT PRIMARY KEY, name TEXT NOT NULL, token TEXT NOT NULL UNIQUE, everything INTEGER NOT NULL,
            created_at INTEGER NOT NULL, used_at INTEGER);
         CREATE TABLE IF NOT EXISTS monitor_groups (
            monitor_id TEXT NOT NULL, group_id TEXT NOT NULL, PRIMARY KEY (monitor_id, group_id));
         CREATE TABLE IF NOT EXISTS group_managers (
            group_id TEXT NOT NULL, person_id TEXT NOT NULL, PRIMARY KEY (group_id, person_id));",
    )?;
    // Personal tokens: a person's own machine reports what it uses, and asks.
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS tokens (
            id TEXT PRIMARY KEY, token TEXT NOT NULL UNIQUE, person_id TEXT NOT NULL, name TEXT NOT NULL,
            created_at INTEGER NOT NULL, used_at INTEGER, ping_at INTEGER, ping_client TEXT);",
    )?;
    // The version of the hook script that last reported with a token (none: an
    // older script), and what came of that report: a word, the account's label
    // when the person may see it, the reported address (masked) and provider.
    for col in ["hook_version INTEGER", "ping_result TEXT", "ping_label TEXT", "ping_email TEXT", "ping_provider TEXT"] {
        let name = col.split(' ').next().unwrap_or_default();
        let have: i64 = conn.query_row("SELECT COUNT(*) FROM pragma_table_info('tokens') WHERE name = ?1", [name], |r| r.get(0))?;
        if have == 0 {
            conn.execute_batch(&format!("ALTER TABLE tokens ADD COLUMN {col};"))?;
        }
    }
    // Sessions started on a wall screen (a monitor link's sign-in) end sooner.
    let have: i64 = conn.query_row("SELECT COUNT(*) FROM pragma_table_info('sessions') WHERE name = 'board'", [], |r| r.get(0))?;
    if have == 0 {
        conn.execute_batch("ALTER TABLE sessions ADD COLUMN board INTEGER NOT NULL DEFAULT 0;")?;
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub id: String,
    pub email: String,
    pub name: String,
    pub admin: bool,
    pub active: bool,
    pub has_password: bool,
    pub created_at: i64,
    pub last_seen_at: Option<i64>,
    pub mail_notices: bool,
    pub http_hint_seen: bool,
}

impl Person {
    pub fn role(&self) -> &'static str {
        if self.admin { "admin" } else { "user" }
    }
    pub fn state(&self) -> &'static str {
        if self.active { "active" } else { "suspended" }
    }
}

const COLS: &str = "p.id, p.email, p.name, p.role = 'admin', p.state = 'active', p.password IS NOT NULL, p.created_at, p.last_seen_at, p.mail_notices, p.http_hint_seen";

fn person(r: &Row) -> rusqlite::Result<Person> {
    Ok(Person {
        id: r.get(0)?,
        email: r.get(1)?,
        name: r.get(2)?,
        admin: r.get(3)?,
        active: r.get(4)?,
        has_password: r.get(5)?,
        created_at: r.get(6)?,
        last_seen_at: r.get(7)?,
        mail_notices: r.get(8)?,
        http_hint_seen: r.get(9)?,
    })
}

// ---- input -----------------------------------------------------------------

/// The sign-in name: trimmed, lower case, and nothing that could mean
/// something else in a mail header.
pub fn clean_email(raw: &str) -> Did<String> {
    let e = raw.trim().to_lowercase();
    let odd = |c: char| c.is_whitespace() || c.is_control() || "<>()[],;:\\\"".contains(c);
    let ok = e.len() <= MAX_EMAIL
        && !e.chars().any(odd)
        && e.split_once('@').is_some_and(|(a, b)| !a.is_empty() && !b.contains('@') && b.contains('.') && !b.starts_with('.') && !b.ends_with('.'));
    if ok { Ok(e) } else { Err("invalid_email".into()) }
}

/// Names of people, groups, monitor links and channels.
pub fn clean_name(raw: &str) -> Did<String> {
    let n = crate::registry::clean_label(raw).map_err(|(c, _)| match c {
        "empty_label" => "empty_name",
        "label_too_long" => "name_too_long",
        _ => "invalid_name",
    })?;
    if n.chars().count() > MAX_NAME { Err("name_too_long".into()) } else { Ok(n) }
}

pub fn parse_role(r: &str) -> Did<bool> {
    match r {
        "admin" => Ok(true),
        "user" => Ok(false),
        _ => Err("invalid_role".into()),
    }
}

fn role(admin: bool) -> &'static str {
    if admin { "admin" } else { "user" }
}

// ---- people ----------------------------------------------------------------

pub fn all(conn: &Connection) -> rusqlite::Result<Vec<Person>> {
    conn.prepare(&format!("SELECT {COLS} FROM people p ORDER BY p.created_at, p.id"))?.query_map([], person)?.collect()
}

pub fn find(conn: &Connection, id: &str) -> rusqlite::Result<Option<Person>> {
    conn.query_row(&format!("SELECT {COLS} FROM people p WHERE p.id = ?1"), [id], person).optional()
}

pub fn get(conn: &Connection, id: &str) -> Did<Person> {
    find(conn, id)?.ok_or(Fail::Code("unknown_person"))
}

pub fn by_email(conn: &Connection, email: &str) -> rusqlite::Result<Option<Person>> {
    conn.query_row(&format!("SELECT {COLS} FROM people p WHERE p.email = ?1"), [email], person).optional()
}

pub fn password_of(conn: &Connection, id: &str) -> rusqlite::Result<Option<String>> {
    Ok(conn.query_row("SELECT password FROM people WHERE id = ?1", [id], |r| r.get(0)).optional()?.flatten())
}

/// Admins who can sign in.
fn working_admins(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("SELECT COUNT(*) FROM people WHERE role = 'admin' AND state = 'active' AND password IS NOT NULL", [], |r| r.get(0))
}

/// No admin can sign in: a fresh or just upgraded installation, or one restored
/// from a backup without passwords. Whoever has the login password may then
/// create (or take back) the first admin.
pub fn setup_needed(conn: &Connection) -> rusqlite::Result<bool> {
    Ok(working_admins(conn)? == 0)
}

/// There are no people at all.
pub fn nobody(conn: &Connection) -> rusqlite::Result<bool> {
    conn.query_row("SELECT NOT EXISTS(SELECT 1 FROM people)", [], |r| r.get(0))
}

fn keep_an_admin(conn: &Connection) -> Did<()> {
    if setup_needed(conn)? { Err("last_admin".into()) } else { Ok(()) }
}

fn insert(conn: &Connection, email: &str, name: &str, admin: bool, hash: &str, now: i64) -> Did<Person> {
    if by_email(conn, email)?.is_some() {
        return Err("email_taken".into());
    }
    let id = format!("p-{}", random_hex(8)?);
    conn.execute(
        "INSERT INTO people (id, email, name, role, password, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![id, email, name, role(admin), hash, now],
    )?;
    crate::alerts::welcome(conn, &id)?;
    get(conn, &id)
}

/// The first admin. An existing person with this address becomes it.
pub fn setup(conn: &Connection, email: &str, name: &str, hash: &str, now: i64) -> Did<Person> {
    if !setup_needed(conn)? {
        return Err("setup_done".into());
    }
    let Some(p) = by_email(conn, email)? else { return insert(conn, email, name, true, hash, now) };
    conn.execute("UPDATE people SET name = ?2, role = 'admin', state = 'active', password = ?3 WHERE id = ?1", params![p.id, name, hash])?;
    end_sessions(conn, &p.id, None)?;
    get(conn, &p.id)
}

pub fn set_name(conn: &Connection, id: &str, name: &str) -> rusqlite::Result<()> {
    conn.execute("UPDATE people SET name = ?2 WHERE id = ?1", params![id, name]).map(|_| ())
}

pub fn set_mail_notices(conn: &Connection, id: &str, on: bool) -> rusqlite::Result<()> {
    conn.execute("UPDATE people SET mail_notices = ?2 WHERE id = ?1", params![id, on]).map(|_| ())
}

pub fn dismiss_http_hint(conn: &Connection, id: &str) -> rusqlite::Result<()> {
    conn.execute("UPDATE people SET http_hint_seen = 1 WHERE id = ?1", [id]).map(|_| ())
}

/// Links somebody made while being an admin do not outlive that.
fn drop_links_by(conn: &Connection, id: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM links WHERE made_by = ?1 AND used_at IS NULL", [id]).map(|_| ())
}

pub fn set_role(conn: &Connection, id: &str, admin: bool) -> Did<()> {
    conn.execute("UPDATE people SET role = ?2 WHERE id = ?1", params![id, role(admin)])?;
    if admin {
        // An admin manages everything anyway.
        conn.execute("DELETE FROM group_managers WHERE person_id = ?1", [id])?;
    }
    if !admin {
        share::left(conn, id, None)?;
        drop_links_by(conn, id)?;
    }
    keep_an_admin(conn)
}

/// Suspending ends sessions and "in use" marks and (through
/// [`crate::registry::desired`]) stops the collection of the person's accounts.
pub fn set_active(conn: &Connection, id: &str, active: bool) -> Did<()> {
    conn.execute("UPDATE people SET state = ?2 WHERE id = ?1", params![id, if active { "active" } else { "suspended" }])?;
    if !active {
        end_sessions(conn, id, None)?;
        conn.execute("DELETE FROM tokens WHERE person_id = ?1", [id])?;
        conn.execute("DELETE FROM uses WHERE person_id = ?1", [id])?;
        crate::watches::forget_person(conn, id)?;
        drop_links_by(conn, id)?;
    }
    crate::registry::bump(conn)?;
    keep_an_admin(conn)
}

/// The person and everything that hangs on them. Their accounts are deleted the
/// usual way: the saved logins go when the collector confirms, however late.
/// Returns the ids of these accounts.
pub fn remove(conn: &Connection, id: &str, keep_history: bool, now: i64) -> Did<Vec<String>> {
    let own: Vec<String> =
        conn.prepare("SELECT account_id FROM managed WHERE owner = ?1 AND deleted_at IS NULL")?.query_map([id], |r| r.get(0))?.collect::<Result<_, _>>()?;
    for a in &own {
        crate::registry::delete_in(conn, a, keep_history, now)?;
    }
    for t in ["sessions", "devices", "uses", "auto_rest", "grants", "group_people", "group_managers", "notices", "outbox", "links", "tokens", "watches"] {
        conn.execute(&format!("DELETE FROM {t} WHERE person_id = ?1"), [id])?;
    }
    crate::alerts::forget_owner(conn, id)?;
    drop_links_by(conn, id)?;
    conn.execute("DELETE FROM people WHERE id = ?1", [id])?;
    keep_an_admin(conn)?;
    Ok(own)
}

/// New password; every session of the person ends except `keep` (a token
/// hash), and every personal token of theirs is revoked.
pub fn set_password(conn: &Connection, id: &str, hash: &str, keep: Option<&str>) -> rusqlite::Result<()> {
    conn.execute("UPDATE people SET password = ?2 WHERE id = ?1", params![id, hash])?;
    conn.execute("DELETE FROM tokens WHERE person_id = ?1", [id])?;
    conn.execute("DELETE FROM links WHERE person_id = ?1 AND kind = 'reset' AND used_at IS NULL", [id])?;
    end_sessions(conn, id, keep)
}

// ---- sessions --------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Session {
    pub id: String,
    /// Hash of the token, the key of the row.
    pub key: String,
    pub created_at: i64,
    pub used_at: i64,
    pub ip: String,
    pub agent: String,
    /// Started from a monitor link's sign-in: short-lived.
    pub board: bool,
}

/// A new session, always with a new token: one that the browser brought along
/// is never taken over.
pub fn start_session(conn: &Connection, person: &str, ip: &str, agent: &str, board: bool, now: i64) -> Did<String> {
    let token = new_token()?;
    let agent: String = agent.chars().filter(|c| !c.is_control()).take(160).collect();
    conn.execute(
        "INSERT INTO sessions (token, id, person_id, created_at, used_at, ip, agent, board) VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6, ?7)",
        params![token_hash(&token), format!("s-{}", random_hex(8)?), person, now, ip, agent, board],
    )?;
    conn.execute("UPDATE people SET last_seen_at = ?2 WHERE id = ?1", params![person, now])?;
    Ok(token)
}

fn session_row(r: &Row, at: usize) -> rusqlite::Result<Session> {
    Ok(Session { key: r.get(at)?, id: r.get(at + 1)?, created_at: r.get(at + 2)?, used_at: r.get(at + 3)?, ip: r.get(at + 4)?, agent: r.get(at + 5)?, board: r.get(at + 6)? })
}

const SESSION: &str = "s.token, s.id, s.created_at, s.used_at, s.ip, s.agent, s.board";

/// The active person behind a session token. `change`: the request changes
/// something. Only such requests keep a wall-screen session alive; the
/// screen's own refreshes do not.
pub fn session(conn: &Connection, token: &str, now: i64, change: bool) -> rusqlite::Result<Option<(Person, Session)>> {
    if !token_shape(token) {
        return Ok(None);
    }
    let found = conn
        .query_row(
            &format!(
                "SELECT {COLS}, {SESSION} FROM sessions s JOIN people p ON p.id = s.person_id
                 WHERE s.token = ?1 AND p.state = 'active' AND {ALIVE}"
            ),
            params![token_hash(token), now - SESSION_IDLE, now - SESSION_LIFE, now - BOARD_IDLE, now - BOARD_LIFE],
            |r| Ok((person(r)?, session_row(r, 10)?)),
        )
        .optional()?;
    if let Some((p, s)) = &found {
        if now - s.used_at >= TOUCH && (change || !s.board) {
            conn.execute("UPDATE sessions SET used_at = ?2 WHERE token = ?1", params![s.key, now])?;
            conn.execute("UPDATE people SET last_seen_at = ?2 WHERE id = ?1", params![p.id, now])?;
        }
    }
    Ok(found)
}

pub fn sessions_of(conn: &Connection, person: &str, now: i64) -> rusqlite::Result<Vec<Session>> {
    conn.prepare(&format!("SELECT {SESSION} FROM sessions s WHERE s.person_id = ?1 AND {ALIVE} ORDER BY s.used_at DESC"))?
        .query_map(params![person, now - SESSION_IDLE, now - SESSION_LIFE, now - BOARD_IDLE, now - BOARD_LIFE], |r| session_row(r, 0))?
        .collect()
}

pub fn end_session(conn: &Connection, token: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM sessions WHERE token = ?1", [token_hash(token)]).map(|_| ())
}

/// One of `person`'s own sessions by its public id. False = not there.
pub fn end_session_id(conn: &Connection, person: &str, id: &str) -> rusqlite::Result<bool> {
    Ok(conn.execute("DELETE FROM sessions WHERE person_id = ?1 AND id = ?2", params![person, id])? > 0)
}

pub fn end_sessions(conn: &Connection, person: &str, keep: Option<&str>) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM sessions WHERE person_id = ?1 AND token <> ?2", params![person, keep.unwrap_or("")]).map(|_| ())
}

/// A browser that signed in as `person` before. It gets its own count of failed
/// attempts, so strangers who guess cannot keep the real person out.
pub fn remember_device(conn: &Connection, person: &str, now: i64) -> Did<String> {
    let token = new_token()?;
    conn.execute("INSERT INTO devices (token, person_id, created_at) VALUES (?1, ?2, ?3)", params![token_hash(&token), person, now])?;
    // The newest 20 are enough for one person.
    conn.execute(
        "DELETE FROM devices WHERE person_id = ?1 AND token NOT IN (SELECT token FROM devices WHERE person_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 20)",
        [person],
    )?;
    Ok(token)
}

pub fn knows_device(conn: &Connection, token: &str, email: &str, now: i64) -> rusqlite::Result<bool> {
    if !token_shape(token) {
        return Ok(false);
    }
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM devices d JOIN people p ON p.id = d.person_id WHERE d.token = ?1 AND p.email = ?2 AND d.created_at > ?3)",
        params![token_hash(token), email, now - DEVICE_LIFE],
        |r| r.get(0),
    )
}

/// Expired sessions, devices and links.
pub fn prune(conn: &Connection, now: i64) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM sessions AS s WHERE NOT (CASE WHEN s.board THEN s.used_at > ?3 AND s.created_at > ?4 ELSE s.used_at > ?1 AND s.created_at > ?2 END)", params![now - SESSION_IDLE, now - SESSION_LIFE, now - BOARD_IDLE, now - BOARD_LIFE])?;
    conn.execute("DELETE FROM devices WHERE created_at <= ?1", [now - DEVICE_LIFE])?;
    conn.execute("DELETE FROM links WHERE expires_at <= ?1", [now - 30 * DAY]).map(|_| ())
}

// ---- personal tokens -------------------------------------------------------

/// Tokens one person may have.
pub const TOKENS_MAX: usize = 5;
/// The start of every personal token, so that it can be recognised (and found
/// by secret scanners) wherever it ends up.
pub const TOKEN_PREFIX: &str = "asc_";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub id: String,
    pub person_id: String,
    pub name: String,
    pub created_at: i64,
    pub used_at: Option<i64>,
    /// The last report of in-use from a machine, and which program sent it.
    pub ping_at: Option<i64>,
    pub ping_client: Option<String>,
    /// The version of the script that sent the last report; `None` for a
    /// script from before versions were sent.
    pub hook_version: Option<i64>,
    pub ping: Option<Outcome>,
}

/// What came of the last report from a machine.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Outcome {
    pub result: String,
    pub label: Option<String>,
    pub email: Option<String>,
    pub provider: Option<String>,
}

const TOKEN_COLS: &str = "t.id, t.person_id, t.name, t.created_at, t.used_at, t.ping_at, t.ping_client, t.hook_version, t.ping_result, t.ping_label, t.ping_email, t.ping_provider";

fn token_row(r: &Row, at: usize) -> rusqlite::Result<Token> {
    let result: Option<String> = r.get(at + 8)?;
    let ping = match result {
        Some(result) => Some(Outcome { result, label: r.get(at + 9)?, email: r.get(at + 10)?, provider: r.get(at + 11)? }),
        None => None,
    };
    Ok(Token {
        id: r.get(at)?,
        person_id: r.get(at + 1)?,
        name: r.get(at + 2)?,
        created_at: r.get(at + 3)?,
        used_at: r.get(at + 4)?,
        ping_at: r.get(at + 5)?,
        ping_client: r.get(at + 6)?,
        hook_version: r.get(at + 7)?,
        ping,
    })
}

/// A new token; the secret is returned here once and only its hash is kept.
pub fn create_token(conn: &Connection, person: &str, name: &str, now: i64) -> Did<(Token, String)> {
    let name = clean_name(name)?;
    let n: i64 = conn.query_row("SELECT COUNT(*) FROM tokens WHERE person_id = ?1", [person], |r| r.get(0))?;
    if n as usize >= TOKENS_MAX {
        return Err("too_many_tokens".into());
    }
    let (secret, id) = (new_token()?, format!("t-{}", random_hex(8)?));
    conn.execute("INSERT INTO tokens (id, token, person_id, name, created_at) VALUES (?1, ?2, ?3, ?4, ?5)", params![id, token_hash(&secret), person, name, now])?;
    let t = tokens_of(conn, person)?.into_iter().find(|t| t.id == id).ok_or("internal")?;
    Ok((t, format!("{TOKEN_PREFIX}{secret}")))
}

pub fn tokens_of(conn: &Connection, person: &str) -> rusqlite::Result<Vec<Token>> {
    conn.prepare(&format!("SELECT {TOKEN_COLS} FROM tokens t WHERE t.person_id = ?1 ORDER BY t.created_at, t.id"))?.query_map([person], |r| token_row(r, 0))?.collect()
}

/// One of `person`'s tokens ends.
pub fn drop_token(conn: &Connection, person: &str, id: &str) -> Did<Token> {
    let t = tokens_of(conn, person)?.into_iter().find(|t| t.id == id).ok_or("unknown_token")?;
    conn.execute("DELETE FROM tokens WHERE id = ?1", [id])?;
    Ok(t)
}

/// The active person behind a personal token, as presented in a header.
pub fn by_token(conn: &Connection, raw: &str, now: i64) -> rusqlite::Result<Option<(Person, Token)>> {
    let Some(secret) = raw.strip_prefix(TOKEN_PREFIX).filter(|s| token_shape(s)) else { return Ok(None) };
    let found = conn
        .query_row(
            &format!("SELECT {COLS}, {TOKEN_COLS} FROM tokens t JOIN people p ON p.id = t.person_id WHERE t.token = ?1 AND p.state = 'active'"),
            [token_hash(secret)],
            |r| Ok((person(r)?, token_row(r, 10)?)),
        )
        .optional()?;
    if let Some((_, t)) = &found {
        if t.used_at.is_none_or(|u| now - u >= TOUCH) {
            conn.execute("UPDATE tokens SET used_at = ?2 WHERE id = ?1", params![t.id, now])?;
        }
    }
    Ok(found)
}

/// A machine reported with this token.
pub fn token_pinged(conn: &Connection, id: &str, client: &str, version: Option<i64>, now: i64) -> rusqlite::Result<()> {
    conn.execute("UPDATE tokens SET ping_at = ?2, ping_client = ?3, hook_version = ?4 WHERE id = ?1", params![id, now, client, version]).map(|_| ())
}

/// What came of that report.
pub fn token_outcome(conn: &Connection, id: &str, o: &Outcome) -> rusqlite::Result<()> {
    conn.execute("UPDATE tokens SET ping_result = ?2, ping_label = ?3, ping_email = ?4, ping_provider = ?5 WHERE id = ?1", params![id, o.result, o.label, o.email, o.provider]).map(|_| ())
}

// ---- one-time links --------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Link {
    pub id: String,
    pub invite: bool,
    pub email: String,
    pub person_id: Option<String>,
    pub admin: bool,
    pub groups: Vec<String>,
    pub made_by: String,
    pub made_by_name: String,
    pub created_at: i64,
    pub expires_at: i64,
    used: bool,
}

const LINK: &str = "id, kind = 'invite', email, person_id, role = 'admin', groups, made_by, made_by_name, created_at, expires_at, used_at IS NOT NULL";

fn link(r: &Row) -> rusqlite::Result<Link> {
    Ok(Link {
        id: r.get(0)?,
        invite: r.get(1)?,
        email: r.get(2)?,
        person_id: r.get(3)?,
        admin: r.get::<_, Option<bool>>(4)?.unwrap_or(false),
        groups: serde_json::from_str(&r.get::<_, String>(5)?).unwrap_or_default(),
        made_by: r.get(6)?,
        made_by_name: r.get(7)?,
        created_at: r.get(8)?,
        expires_at: r.get(9)?,
        used: r.get(10)?,
    })
}

/// Invites nobody used yet, expired ones included.
pub fn invites(conn: &Connection) -> rusqlite::Result<Vec<Link>> {
    conn.prepare(&format!("SELECT {LINK} FROM links WHERE kind = 'invite' AND used_at IS NULL ORDER BY created_at DESC, id"))?.query_map([], link)?.collect()
}

pub fn invite_by_id(conn: &Connection, id: &str) -> Did<Link> {
    conn.query_row(&format!("SELECT {LINK} FROM links WHERE id = ?1 AND kind = 'invite' AND used_at IS NULL"), [id], link).optional()?.ok_or(Fail::Code("unknown_invite"))
}

/// Returns the secret token, which is not stored.
pub fn invite(conn: &Connection, by: &Person, email: &str, admin: bool, groups: &[String], now: i64) -> Did<(Link, String)> {
    if by_email(conn, email)?.is_some() {
        return Err("email_taken".into());
    }
    let pending: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM links WHERE kind = 'invite' AND email = ?1 AND used_at IS NULL AND expires_at > ?2)", params![email, now], |r| r.get(0))?;
    if pending {
        return Err("already_invited".into());
    }
    conn.execute("DELETE FROM links WHERE kind = 'invite' AND email = ?1", [email])?;
    let groups: BTreeSet<&String> = if admin { BTreeSet::new() } else { groups.iter().collect() };
    for g in &groups {
        group_name(conn, g)?;
    }
    let (token, id) = (new_token()?, format!("i-{}", random_hex(8)?));
    conn.execute(
        "INSERT INTO links (token, id, kind, email, role, groups, made_by, made_by_name, created_at, expires_at) VALUES (?1, ?2, 'invite', ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![token_hash(&token), id, email, role(admin), serde_json::to_string(&groups).unwrap_or_else(|_| "[]".into()), by.id, by.name, now, now + INVITE_LIFE],
    )?;
    Ok((invite_by_id(conn, &id)?, token))
}

/// A new token and a new term for an unused invite; the old link stops working.
pub fn renew_invite(conn: &Connection, by: &Person, id: &str, now: i64) -> Did<(Link, String)> {
    invite_by_id(conn, id)?;
    let token = new_token()?;
    conn.execute(
        "UPDATE links SET token = ?2, created_at = ?3, expires_at = ?4, made_by = ?5, made_by_name = ?6 WHERE id = ?1",
        params![id, token_hash(&token), now, now + INVITE_LIFE, by.id, by.name],
    )?;
    Ok((invite_by_id(conn, id)?, token))
}

pub fn drop_invite(conn: &Connection, id: &str) -> Did<Link> {
    let l = invite_by_id(conn, id)?;
    conn.execute("DELETE FROM links WHERE id = ?1", [id])?;
    Ok(l)
}

/// A password-reset link; an earlier one of the same person stops working.
/// `by` is empty for the command line tool.
pub fn reset_link(conn: &Connection, by: (&str, &str), person: &Person, now: i64) -> Did<(String, i64)> {
    conn.execute("DELETE FROM links WHERE kind = 'reset' AND person_id = ?1", [&person.id])?;
    let token = new_token()?;
    conn.execute(
        "INSERT INTO links (token, id, kind, email, person_id, made_by, made_by_name, created_at, expires_at) VALUES (?1, ?2, 'reset', ?3, ?4, ?5, ?6, ?7, ?8)",
        params![token_hash(&token), format!("r-{}", random_hex(8)?), person.email, person.id, by.0, by.1, now, now + RESET_LIFE],
    )?;
    Ok((token, now + RESET_LIFE))
}

/// What a link's token stands for. `Err(Some(name))`: it expired or was used,
/// and `name` made it.
pub fn open_link(conn: &Connection, token: &str, invite: bool, now: i64) -> rusqlite::Result<Result<Link, Option<String>>> {
    if !token_shape(token) {
        return Ok(Err(None));
    }
    let l = conn.query_row(&format!("SELECT {LINK} FROM links WHERE token = ?1"), [token_hash(token)], link).optional()?.filter(|l| l.invite == invite);
    Ok(match l {
        Some(l) if !l.used && l.expires_at > now => Ok(l),
        l => Err(l.map(|l| l.made_by_name)),
    })
}

/// Use a link up. Of several at the same moment exactly one succeeds.
fn take_link(conn: &Connection, token: &str, invite: bool, now: i64) -> Did<Link> {
    let l = open_link(conn, token, invite, now)?.map_err(|_| "link_gone")?;
    let n = conn.execute("UPDATE links SET used_at = ?2 WHERE id = ?1 AND used_at IS NULL", params![l.id, now])?;
    if n == 1 { Ok(l) } else { Err("link_gone".into()) }
}

/// The groups an invite still puts the new person into. An admin's invite: all
/// of its groups that still exist. A group manager's: only those the one who
/// made (or last renewed) it still manages; none left = the invite is gone.
pub fn invite_groups(conn: &Connection, l: &Link) -> Did<Vec<String>> {
    let by = get(conn, &l.made_by).ok().filter(|p| p.active);
    let names = group_names(conn)?;
    let groups: Vec<String> = match &by {
        Some(p) if p.admin => l.groups.clone(),
        Some(p) => {
            let mine: Vec<String> = managed_by(conn, &p.id)?.into_iter().map(|g| g.0).collect();
            l.groups.iter().filter(|g| mine.contains(g)).cloned().collect()
        }
        None => vec![],
    };
    let groups: Vec<String> = groups.into_iter().filter(|g| names.contains_key(g)).collect();
    if !by.as_ref().is_some_and(|p| p.admin) && groups.is_empty() {
        return Err("invite_groups_gone".into());
    }
    Ok(groups)
}

pub fn join(conn: &Connection, token: &str, name: &str, hash: &str, now: i64) -> Did<Person> {
    let l = take_link(conn, token, true, now)?;
    let groups = invite_groups(conn, &l)?;
    let p = insert(conn, &l.email, name, l.admin, hash, now)?;
    for g in &groups {
        // A group deleted in the meantime is left out.
        conn.execute("INSERT OR IGNORE INTO group_people (group_id, person_id) SELECT id, ?2 FROM people_groups WHERE id = ?1", params![g, p.id])?;
    }
    Ok(p)
}

pub fn reset_password(conn: &Connection, token: &str, hash: &str, now: i64) -> Did<Person> {
    let l = take_link(conn, token, false, now)?;
    let p = get(conn, l.person_id.as_deref().unwrap_or("")).map_err(|_| "link_gone")?;
    set_password(conn, &p.id, hash, None)?;
    Ok(p)
}

// ---- groups and grants -----------------------------------------------------

#[derive(Debug, Clone)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub people: Vec<String>,
    /// Shared items granted to the group (not its own accounts).
    pub items: Vec<(String, String)>,
    pub managers: Vec<String>,
    /// Live team accounts that belong to the group.
    pub owned: Vec<String>,
}

/// Only live team accounts are listed (a deleted one keeps its rows as long
/// as its history does, for the weekly statistics).
const LIVE_SHARED: &str = "EXISTS(SELECT 1 FROM managed m WHERE m.account_id = item_id AND kind = 'account' AND m.deleted_at IS NULL AND m.owner IS NULL)";

pub fn groups(conn: &Connection) -> rusqlite::Result<Vec<Group>> {
    let mut out: Vec<Group> = conn
        .prepare("SELECT id, name FROM people_groups ORDER BY created_at, id")?
        .query_map([], |r| Ok(Group { id: r.get(0)?, name: r.get(1)?, people: vec![], items: vec![], managers: vec![], owned: vec![] }))?
        .collect::<Result<_, _>>()?;
    for g in &mut out {
        g.people = conn.prepare("SELECT person_id FROM group_people WHERE group_id = ?1 ORDER BY person_id")?.query_map([&g.id], |r| r.get(0))?.collect::<Result<_, _>>()?;
        g.items = conn
            .prepare(&format!("SELECT kind, item_id FROM group_items WHERE group_id = ?1 AND {LIVE_SHARED} ORDER BY kind, item_id"))?
            .query_map([&g.id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        g.managers = managers_of(conn, &g.id)?;
        g.owned = owned_by_group(conn, &g.id)?;
    }
    Ok(out)
}

/// Live team accounts that belong to the group, in display order.
pub fn owned_by_group(conn: &Connection, group: &str) -> rusqlite::Result<Vec<String>> {
    conn.prepare("SELECT account_id FROM managed WHERE group_id = ?1 AND owner IS NULL AND deleted_at IS NULL ORDER BY sort, account_id")?.query_map([group], |r| r.get(0))?.collect()
}

pub fn managers_of(conn: &Connection, group: &str) -> rusqlite::Result<Vec<String>> {
    conn.prepare("SELECT person_id FROM group_managers WHERE group_id = ?1 ORDER BY person_id")?.query_map([group], |r| r.get(0))?.collect()
}

/// Groups `person` manages, `(id, name)`, as long as they are a member. (An
/// admin manages everything; that is not in here.)
pub fn managed_by(conn: &Connection, person: &str) -> rusqlite::Result<Vec<(String, String)>> {
    conn.prepare(
        "SELECT g.id, g.name FROM group_managers m JOIN people_groups g ON g.id = m.group_id
         WHERE m.person_id = ?1 AND EXISTS(SELECT 1 FROM group_people gp WHERE gp.group_id = m.group_id AND gp.person_id = m.person_id)
         ORDER BY g.created_at, g.id",
    )?
    .query_map([person], |r| Ok((r.get(0)?, r.get(1)?)))?
    .collect()
}

/// Make a member a manager of the group, or not any more. True if that changed
/// something. Their unused invites into the group end with the role.
pub fn set_manager(conn: &Connection, group: &str, person: &str, on: bool) -> Did<bool> {
    group_name(conn, group)?;
    let p = get(conn, person)?;
    if on {
        let member: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM group_people WHERE group_id = ?1 AND person_id = ?2)", params![group, person], |r| r.get(0))?;
        if !member {
            return Err("not_member".into());
        }
        if p.admin {
            return Err("is_admin".into());
        }
        return Ok(conn.execute("INSERT OR IGNORE INTO group_managers (group_id, person_id) VALUES (?1, ?2)", params![group, person])? > 0);
    }
    let changed = conn.execute("DELETE FROM group_managers WHERE group_id = ?1 AND person_id = ?2", params![group, person])? > 0;
    if changed {
        for l in invites(conn)?.into_iter().filter(|l| l.made_by == person && !l.admin && l.groups.iter().any(|g| g == group)) {
            drop_invite_groups(conn, &l.id, &[group.to_string()])?;
        }
    }
    Ok(changed)
}

/// Takes `groups` out of an unused invite; one with no group left ends. True
/// if it ended.
pub fn drop_invite_groups(conn: &Connection, id: &str, groups: &[String]) -> Did<bool> {
    let l = invite_by_id(conn, id)?;
    let left: Vec<&String> = l.groups.iter().filter(|g| !groups.contains(g)).collect();
    if left.is_empty() {
        conn.execute("DELETE FROM links WHERE id = ?1", [id])?;
        return Ok(true);
    }
    conn.execute("UPDATE links SET groups = ?2 WHERE id = ?1", params![id, serde_json::to_string(&left).unwrap_or_else(|_| "[]".into())])?;
    Ok(false)
}

/// Unused invites that put somebody into this group (among others), as a user.
pub fn group_invites(conn: &Connection, group: &str) -> rusqlite::Result<Vec<Link>> {
    Ok(invites(conn)?.into_iter().filter(|l| !l.admin && l.groups.iter().any(|g| g == group)).collect())
}

pub fn is_member(conn: &Connection, group: &str, person: &str) -> rusqlite::Result<bool> {
    conn.query_row("SELECT EXISTS(SELECT 1 FROM group_people WHERE group_id = ?1 AND person_id = ?2)", params![group, person], |r| r.get(0))
}

pub fn group_names(conn: &Connection) -> rusqlite::Result<HashMap<String, String>> {
    conn.prepare("SELECT id, name FROM people_groups")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
}

pub fn group_name(conn: &Connection, id: &str) -> Did<String> {
    conn.query_row("SELECT name FROM people_groups WHERE id = ?1", [id], |r| r.get(0)).optional()?.ok_or(Fail::Code("unknown_group"))
}

fn name_is_free(conn: &Connection, name: &str, except: &str) -> Did<()> {
    let names: Vec<String> = conn.prepare("SELECT name FROM people_groups WHERE id <> ?1")?.query_map([except], |r| r.get(0))?.collect::<Result<_, _>>()?;
    if names.iter().any(|n| n.to_lowercase() == name.to_lowercase()) { Err("name_taken".into()) } else { Ok(()) }
}

pub fn add_group(conn: &Connection, name: &str, now: i64) -> Did<String> {
    name_is_free(conn, name, "")?;
    let n: i64 = conn.query_row("SELECT COUNT(*) FROM people_groups", [], |r| r.get(0))?;
    if n >= MAX_GROUPS {
        return Err("too_many".into());
    }
    let id = format!("g-{}", random_hex(8)?);
    conn.execute("INSERT INTO people_groups (id, name, created_at) VALUES (?1, ?2, ?3)", params![id, name, now])?;
    Ok(id)
}

/// Returns the old name.
pub fn rename_group(conn: &Connection, id: &str, name: &str) -> Did<String> {
    let old = group_name(conn, id)?;
    name_is_free(conn, name, id)?;
    conn.execute("UPDATE people_groups SET name = ?2 WHERE id = ?1", params![id, name])?;
    Ok(old)
}

/// A monitor link that showed only this group shows nothing afterwards; it
/// never falls back to everything.
/// Refused while the group has accounts of its own: they have to be moved or
/// deleted first.
pub fn drop_group(conn: &Connection, id: &str) -> Did<String> {
    let name = group_name(conn, id)?;
    if !owned_by_group(conn, id)?.is_empty() {
        return Err("group_has_accounts".into());
    }
    for t in ["group_people", "group_items", "monitor_groups", "group_managers"] {
        conn.execute(&format!("DELETE FROM {t} WHERE group_id = ?1"), [id])?;
    }
    conn.execute("DELETE FROM people_groups WHERE id = ?1", [id])?;
    share::group_gone(conn, id)?;
    crate::alerts::forget_group(conn, id)?;
    Ok(name)
}

/// The name of a live shared item.
pub fn shared_item(conn: &Connection, kind: &str, id: &str) -> Did<String> {
    if kind != ACCOUNT {
        return Err("unknown_item".into());
    }
    let m = crate::registry::live(conn, id)?.filter(|m| m.owner.is_none()).ok_or("unknown_item")?;
    Ok(m.label.unwrap_or(m.account_id))
}

/// A shared item that access is to be taken from. It may be deleted already:
/// with its history kept, whoever had access still sees its past weeks.
pub fn shared_item_before(conn: &Connection, kind: &str, id: &str) -> Did<String> {
    let m = crate::registry::find(conn, id)?.filter(|m| kind == ACCOUNT && m.owner.is_none()).ok_or("unknown_item")?;
    Ok(m.label.unwrap_or(m.account_id))
}

/// Put in or take out; true if that changed something.
pub fn group_person(conn: &Connection, group: &str, person: &str, member: bool) -> Did<bool> {
    let sql = if member { "INSERT OR IGNORE INTO group_people (group_id, person_id) VALUES (?1, ?2)" } else { "DELETE FROM group_people WHERE group_id = ?1 AND person_id = ?2" };
    let changed = conn.execute(sql, params![group, person])? > 0;
    if !member {
        share::left(conn, person, Some(group))?;
        // Who leaves a group does not manage it any more.
        set_manager(conn, group, person, false)?;
    }
    Ok(changed)
}

pub fn group_item(conn: &Connection, group: &str, kind: &str, item: &str, member: bool) -> Did<bool> {
    let sql = if member { "INSERT OR IGNORE INTO group_items (group_id, kind, item_id) VALUES (?1, ?2, ?3)" } else { "DELETE FROM group_items WHERE group_id = ?1 AND kind = ?2 AND item_id = ?3" };
    Ok(conn.execute(sql, params![group, kind, item])? > 0)
}

pub fn grant(conn: &Connection, person: &str, kind: &str, item: &str, allowed: bool) -> Did<bool> {
    let sql = if allowed { "INSERT OR IGNORE INTO grants (person_id, kind, item_id) VALUES (?1, ?2, ?3)" } else { "DELETE FROM grants WHERE person_id = ?1 AND kind = ?2 AND item_id = ?3" };
    Ok(conn.execute(sql, params![person, kind, item])? > 0)
}

/// Who can still see the past weeks of a deleted account: groups and people.
pub fn access_left(conn: &Connection, kind: &str, id: &str) -> rusqlite::Result<(Vec<String>, Vec<String>)> {
    let ids = |sql: &str| conn.prepare(sql)?.query_map(params![kind, id], |r| r.get(0))?.collect::<Result<Vec<String>, _>>();
    Ok((ids("SELECT group_id FROM group_items WHERE kind = ?1 AND item_id = ?2 ORDER BY 1")?, ids("SELECT person_id FROM grants WHERE kind = ?1 AND item_id = ?2 ORDER BY 1")?))
}

/// Direct grants on live shared items: `(person, kind, item)`.
pub fn grants(conn: &Connection) -> rusqlite::Result<Vec<(String, String, String)>> {
    conn.prepare(&format!("SELECT person_id, kind, item_id FROM grants WHERE {LIVE_SHARED} ORDER BY 1, 2, 3"))?.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect()
}

/// An item is gone for good: forget who could see it.
pub fn forget_item(conn: &Connection, kind: &str, id: &str) -> rusqlite::Result<()> {
    for t in ["grants", "group_items", "uses", "use_items"] {
        conn.execute(&format!("DELETE FROM {t} WHERE kind = ?1 AND item_id = ?2"), params![kind, id])?;
    }
    share::forget(conn, id)
}

/// Ids of the shared items of `kind` that a user may see.
pub fn items_for(conn: &Connection, person: &str, kind: &str) -> rusqlite::Result<HashSet<String>> {
    conn.prepare(&format!("SELECT item_id FROM {ACCESS} WHERE person_id = ?1 AND kind = ?2"))?.query_map(params![person, kind], |r| r.get(0))?.collect()
}

/// Active people who may see the item (admins included).
pub fn people_for(conn: &Connection, kind: &str, id: &str) -> rusqlite::Result<Vec<Person>> {
    conn.prepare(&format!(
        "SELECT {COLS} FROM people p WHERE p.state = 'active' AND (p.role = 'admin'
            OR p.id IN (SELECT person_id FROM {ACCESS} WHERE kind = ?1 AND item_id = ?2)) ORDER BY p.created_at, p.id"
    ))?
    .query_map(params![kind, id], person)?
    .collect()
}

/// Why somebody sees an item: id and name of a group, `None` for a direct grant.
pub type Reasons = Vec<Option<(String, String)>>;

/// Why a user sees each item they see.
pub fn reasons(conn: &Connection, person: &str, kind: &str) -> rusqlite::Result<BTreeMap<String, Reasons>> {
    let mut out: BTreeMap<String, Reasons> = BTreeMap::new();
    let mut st = conn.prepare(
        "SELECT gi.item_id, g.id, g.name FROM group_people gp JOIN group_items gi ON gi.group_id = gp.group_id
         JOIN people_groups g ON g.id = gp.group_id WHERE gp.person_id = ?1 AND gi.kind = ?2
           AND NOT EXISTS(SELECT 1 FROM managed m WHERE m.account_id = gi.item_id AND m.group_id = gi.group_id)
         UNION ALL SELECT m.account_id, g.id, g.name FROM group_people gp JOIN managed m ON m.group_id = gp.group_id AND m.owner IS NULL
         JOIN people_groups g ON g.id = gp.group_id WHERE gp.person_id = ?1 AND ?2 = 'account'
         UNION ALL SELECT item_id, NULL, NULL FROM grants WHERE person_id = ?1 AND kind = ?2",
    )?;
    let rows = st.query_map(params![person, kind], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?)))?;
    for row in rows {
        let (item, g, n) = row?;
        out.entry(item).or_default().push(g.zip(n));
    }
    Ok(out)
}

// ---- monitor links ---------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Monitor {
    pub id: String,
    pub name: String,
    pub everything: bool,
    pub groups: Vec<String>,
    pub created_at: i64,
    pub used_at: Option<i64>,
}

fn monitor_where(conn: &Connection, cond: &str, arg: &str) -> rusqlite::Result<Vec<Monitor>> {
    let mut v: Vec<Monitor> = conn
        .prepare(&format!("SELECT id, name, everything, created_at, used_at FROM monitors WHERE {cond} ORDER BY created_at DESC, id"))?
        .query_map([arg], |r| Ok(Monitor { id: r.get(0)?, name: r.get(1)?, everything: r.get(2)?, groups: vec![], created_at: r.get(3)?, used_at: r.get(4)? }))?
        .collect::<Result<_, _>>()?;
    for m in &mut v {
        m.groups = conn.prepare("SELECT group_id FROM monitor_groups WHERE monitor_id = ?1 ORDER BY group_id")?.query_map([&m.id], |r| r.get(0))?.collect::<Result<_, _>>()?;
    }
    Ok(v)
}

pub fn monitors(conn: &Connection) -> rusqlite::Result<Vec<Monitor>> {
    monitor_where(conn, "?1 = ''", "")
}

pub fn monitor_by_id(conn: &Connection, id: &str) -> Did<Monitor> {
    monitor_where(conn, "id = ?1", id)?.pop().ok_or(Fail::Code("unknown_monitor"))
}

pub fn monitor(conn: &Connection, token: &str, now: i64) -> rusqlite::Result<Option<Monitor>> {
    if !token_shape(token) {
        return Ok(None);
    }
    let m = monitor_where(conn, "token = ?1", &token_hash(token))?.pop();
    if let Some(m) = m.as_ref().filter(|m| m.used_at.is_none_or(|t| now - t >= TOUCH)) {
        conn.execute("UPDATE monitors SET used_at = ?2 WHERE id = ?1", params![m.id, now])?;
    }
    Ok(m)
}

/// `groups`: `None` = all shared items.
pub fn add_monitor(conn: &Connection, name: &str, groups: Option<&[String]>, now: i64) -> Did<(Monitor, String)> {
    if groups.is_some_and(|g| g.is_empty()) {
        return Err("no_groups".into());
    }
    let (id, token) = (format!("m-{}", random_hex(8)?), new_token()?);
    conn.execute("INSERT INTO monitors (id, name, token, everything, created_at) VALUES (?1, ?2, ?3, ?4, ?5)", params![id, name, token_hash(&token), groups.is_none(), now])?;
    for g in groups.unwrap_or_default() {
        group_name(conn, g)?;
        conn.execute("INSERT OR IGNORE INTO monitor_groups (monitor_id, group_id) VALUES (?1, ?2)", params![id, g])?;
    }
    Ok((monitor_by_id(conn, &id)?, token))
}

pub fn renew_monitor(conn: &Connection, id: &str) -> Did<(Monitor, String)> {
    let token = new_token()?;
    conn.execute("UPDATE monitors SET token = ?2, used_at = NULL WHERE id = ?1", params![id, token_hash(&token)])?;
    Ok((monitor_by_id(conn, id)?, token))
}

pub fn drop_monitor(conn: &Connection, id: &str) -> Did<Monitor> {
    let m = monitor_by_id(conn, id)?;
    conn.execute("DELETE FROM monitors WHERE id = ?1", [id])?;
    conn.execute("DELETE FROM monitor_groups WHERE monitor_id = ?1", [id])?;
    Ok(m)
}

/// Shared items in a monitor link's scope; `None` = all of them.
pub fn monitor_items(conn: &Connection, m: &Monitor, kind: &str) -> rusqlite::Result<Option<HashSet<String>>> {
    if m.everything {
        return Ok(None);
    }
    conn.prepare(
        "SELECT gi.item_id FROM monitor_groups mg JOIN group_items gi ON gi.group_id = mg.group_id WHERE mg.monitor_id = ?1 AND gi.kind = ?2
         UNION SELECT m.account_id FROM monitor_groups mg JOIN managed m ON m.group_id = mg.group_id AND m.owner IS NULL WHERE mg.monitor_id = ?1 AND ?2 = 'account'",
    )?
        .query_map(params![m.id, kind], |r| r.get(0))?
        .collect::<Result<_, _>>()
        .map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::change;

    fn conn() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        crate::db::init(&c).unwrap();
        c
    }

    fn code<T: std::fmt::Debug>(r: Did<T>) -> &'static str {
        r.unwrap_err().code()
    }

    fn admin(c: &Connection) -> Person {
        setup(c, "a@x.test", "Admin", "h", 1).unwrap()
    }

    #[test]
    fn emails_and_names() {
        assert_eq!(clean_email("  Ha.Neul+1@Example.COM ").unwrap(), "ha.neul+1@example.com");
        for bad in ["", "a", "a@b", "@b.c", "a@@b.c", "a b@c.d", "a@b.c\r\nBcc: x@y.z", "<a@b.c>", "a@b.c,d@e.f", "a@.c", "a@b."] {
            assert_eq!(code(clean_email(bad)), "invalid_email", "{bad:?}");
        }
        assert_eq!(code(clean_name(" ")), "empty_name");
        assert_eq!(code(clean_name(&"가".repeat(41))), "name_too_long");
        assert_eq!(code(clean_name("a\u{202e}")), "invalid_name");
    }

    #[test]
    fn setup_runs_once_and_takes_back_a_restored_admin() {
        let c = conn();
        assert!(setup_needed(&c).unwrap());
        let a = admin(&c);
        assert!(a.admin && !setup_needed(&c).unwrap());
        assert_eq!(code(setup(&c, "b@x.test", "B", "h", 2)), "setup_done");
        // Restored without passwords: the same address becomes the same person again.
        c.execute("UPDATE people SET password = NULL, role = 'user', state = 'suspended'", []).unwrap();
        assert!(setup_needed(&c).unwrap());
        let again = setup(&c, "a@x.test", "Admin", "h2", 3).unwrap();
        assert_eq!((again.id, again.admin, again.active), (a.id, true, true));
    }

    #[test]
    fn an_invite_works_once_until_it_expires_or_is_withdrawn() {
        let mut c = conn();
        let a = admin(&c);
        let g = add_group(&c, "Dev", 1).unwrap();
        let gone = add_group(&c, "Gone", 1).unwrap();
        let (l, t) = invite(&c, &a, "u@x.test", false, &[g.clone(), gone.clone()], 100).unwrap();
        assert_eq!(l.expires_at, 100 + INVITE_LIFE);
        let stored: String = c.query_row("SELECT token FROM links", [], |r| r.get(0)).unwrap();
        assert!(stored != t && stored == token_hash(&t), "only the hash is stored");
        assert_eq!(code(invite(&c, &a, "u@x.test", true, &[], 101)), "already_invited");
        assert_eq!(code(invite(&c, &a, "a@x.test", true, &[], 101)), "email_taken");
        assert_eq!(code(invite(&c, &a, "n@x.test", false, &["nope".into()], 101)), "unknown_group");
        // Not a reset link, and not after its time.
        assert!(open_link(&c, &t, false, 101).unwrap().is_err());
        assert_eq!(open_link(&c, &t, true, l.expires_at).unwrap().unwrap_err().as_deref(), Some("Admin"));
        assert_eq!(code(change(&mut c, |c| join(c, &t, "U", "h", l.expires_at))), "link_gone");
        drop_group(&c, &gone).unwrap();
        let p = change(&mut c, |c| join(c, &t, "U", "h", l.expires_at - 1)).unwrap();
        assert!(!p.admin);
        assert_eq!(groups(&c).unwrap()[0].people, vec![p.id.clone()]);
        assert_eq!(code(change(&mut c, |c| join(c, &t, "U2", "h", 200))), "link_gone");
        assert!(invites(&c).unwrap().is_empty());
        // Withdrawn, and renewed (the old link stops working).
        let (l, t) = invite(&c, &a, "v@x.test", true, &[g], 100).unwrap();
        assert!(l.groups.is_empty(), "an admin needs no groups");
        let (_, t2) = renew_invite(&c, &a, &l.id, 500).unwrap();
        assert!(open_link(&c, &t, true, 501).unwrap().is_err() && open_link(&c, &t2, true, 501).unwrap().is_ok());
        drop_invite(&c, &l.id).unwrap();
        assert!(open_link(&c, &t2, true, 501).unwrap().is_err());
        assert_eq!(code(drop_invite(&c, &l.id)), "unknown_invite");
    }

    #[test]
    fn two_who_use_one_invite_at_the_same_moment() {
        let dir = std::env::temp_dir().join(format!("sw-hub-race-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let c = crate::db::open(&dir).unwrap();
        let a = admin(&c);
        for round in 0..5 {
            let (_, t) = invite(&c, &a, &format!("u{round}@x.test"), false, &[], 1).unwrap();
            let go: Vec<_> = (0..6)
                .map(|i| {
                    let (dir, t) = (dir.clone(), t.clone());
                    std::thread::spawn(move || change(&mut crate::db::open(&dir).unwrap(), |c| join(c, &t, &format!("n{i}"), "h", 2)).is_ok())
                })
                .collect();
            assert_eq!(go.into_iter().filter(|_| true).map(|h| h.join().unwrap()).filter(|ok| *ok).count(), 1);
        }
        assert_eq!(all(&c).unwrap().len(), 6);
        drop(c);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn one_admin_always_remains() {
        let mut c = conn();
        let a = admin(&c);
        let b = insert(&c, "b@x.test", "B", true, "h", 2).unwrap();
        change(&mut c, |c| set_role(c, &b.id, false)).unwrap();
        for r in [change(&mut c, |c| set_role(c, &a.id, false)), change(&mut c, |c| set_active(c, &a.id, false)), change(&mut c, |c| remove(c, &a.id, false, 3).map(|_| ()))] {
            assert_eq!(code(r), "last_admin");
        }
        assert!(get(&c, &a.id).unwrap().admin && get(&c, &a.id).unwrap().active, "rolled back");
        // An admin without a password (restored) does not count.
        change(&mut c, |c| set_role(c, &b.id, true)).unwrap();
        c.execute("UPDATE people SET password = NULL WHERE id = ?1", [&b.id]).unwrap();
        assert_eq!(code(change(&mut c, |c| set_active(c, &a.id, false))), "last_admin");
    }

    #[test]
    fn links_of_a_former_admin_stop_working() {
        let mut c = conn();
        let a = admin(&c);
        let b = insert(&c, "b@x.test", "B", true, "h", 2).unwrap();
        let (_, t) = invite(&c, &b, "evil@x.test", true, &[], 1).unwrap();
        let (r, _) = reset_link(&c, (&b.id, &b.name), &a, 1).unwrap();
        change(&mut c, |c| set_role(c, &b.id, false)).unwrap();
        assert!(open_link(&c, &t, true, 2).unwrap().is_err() && open_link(&c, &r, false, 2).unwrap().is_err());
    }

    #[test]
    fn sessions_expire_and_end() {
        let c = conn();
        let a = admin(&c);
        let t = start_session(&c, &a.id, "192.0.2.1", "Browser\r\n", false, 1000).unwrap();
        let n: i64 = c.query_row("SELECT COUNT(*) FROM sessions WHERE token = ?1", [&t], |r| r.get(0)).unwrap();
        assert_eq!(n, 0, "the token itself is not stored");
        let who = |t: &str, now| session(&c, t, now, false).unwrap().map(|x| x.0.id);
        assert_eq!(who(&t, 1000 + SESSION_IDLE - 1), Some(a.id.clone()));
        assert_eq!(who(&t, 1000 + SESSION_IDLE + 5), Some(a.id.clone()), "use keeps it alive");
        assert_eq!(who(&t, 1000 + 3 * SESSION_IDLE), None, "idle");
        let mut now = 1000;
        while now < 1000 + SESSION_LIFE {
            c.execute("UPDATE sessions SET used_at = ?1", [now]).unwrap();
            now += SESSION_IDLE - 1;
        }
        assert_eq!(who(&t, 1000 + SESSION_LIFE), None, "absolute limit");
        for bad in ["", "x", &"0".repeat(64), &token_hash(&t)] {
            assert_eq!(who(bad, 1001), None);
        }
        let (x, y) = (start_session(&c, &a.id, "", "", false, 5).unwrap(), start_session(&c, &a.id, "", "", false, 5).unwrap());
        set_password(&c, &a.id, "h2", Some(&token_hash(&x))).unwrap();
        assert!(who(&x, 6).is_some() && who(&y, 6).is_none(), "a new password signs the other devices out");
        c.execute("UPDATE people SET state = 'suspended'", []).unwrap();
        assert_eq!(who(&x, 6), None);
    }

    #[test]
    fn a_wall_screen_session_is_short_and_only_changes_keep_it() {
        let c = conn();
        let a = admin(&c);
        let (b, n) = (start_session(&c, &a.id, "", "", true, 1000).unwrap(), start_session(&c, &a.id, "", "", false, 1000).unwrap());
        let who = |t: &str, now, change| session(&c, t, now, change).unwrap().map(|x| x.1.board);
        assert_eq!(who(&b, 1000 + BOARD_IDLE - 1, false), Some(true));
        assert_eq!(who(&b, 1000 + BOARD_IDLE + 1, false), None, "the screen's own refreshes did not keep it");
        assert_eq!(who(&n, 1000 + BOARD_IDLE + 1, false), Some(false), "a normal sign-in is unchanged");
        let b = start_session(&c, &a.id, "", "", true, 2000).unwrap();
        let mut now = 2000;
        while now < 2000 + BOARD_LIFE - BOARD_IDLE {
            now += BOARD_IDLE - 60;
            assert_eq!(who(&b, now, true), Some(true), "a mark made with it keeps it");
        }
        assert_eq!(who(&b, 2000 + BOARD_LIFE, true), None, "eight hours in any case");
        assert_eq!(sessions_of(&c, &a.id, 2000 + BOARD_LIFE).unwrap().iter().filter(|s| s.board).count(), 0);
        prune(&c, 2000 + BOARD_LIFE).unwrap();
        let left: i64 = c.query_row("SELECT COUNT(*) FROM sessions WHERE board = 1", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);
        assert!(who(&n, 2000 + BOARD_LIFE, false).is_some());
    }

    #[test]
    fn reset_links() {
        let mut c = conn();
        let a = admin(&c);
        let (t1, _) = reset_link(&c, (&a.id, &a.name), &a, 10).unwrap();
        let (t2, exp) = reset_link(&c, (&a.id, &a.name), &a, 10).unwrap();
        assert_eq!(exp, 10 + RESET_LIFE);
        let s = start_session(&c, &a.id, "", "", false, 10).unwrap();
        assert_eq!(code(change(&mut c, |c| reset_password(c, &t1, "n", 11))), "link_gone", "replaced by the newer one");
        assert_eq!(code(change(&mut c, |c| reset_password(c, &t2, "n", exp))), "link_gone", "expired");
        assert_eq!(code(change(&mut c, |c| join(c, &t2, "x", "n", 11))), "link_gone", "not an invite");
        change(&mut c, |c| reset_password(c, &t2, "new", 11)).unwrap();
        assert_eq!(password_of(&c, &a.id).unwrap().as_deref(), Some("new"));
        assert!(session(&c, &s, 12, false).unwrap().is_none());
        assert_eq!(code(change(&mut c, |c| reset_password(c, &t2, "n", 12))), "link_gone", "only once");
    }

    #[test]
    fn access_comes_from_groups_and_direct_grants() {
        let mut c = conn();
        let a = admin(&c);
        let u = insert(&c, "u@x.test", "U", false, "h", 2).unwrap();
        crate::registry::create(&mut c, &[("claude".into(), "one".into()), ("claude".into(), "two".into()), ("codex".into(), "three".into())], None, 1, 10, 10).unwrap();
        let g = add_group(&c, "Dev", 1).unwrap();
        assert_eq!(code(add_group(&c, "dEV", 1)), "name_taken");
        group_person(&c, &g, &u.id, true).unwrap();
        assert!(group_item(&c, &g, ACCOUNT, "claude-one", true).unwrap() && !group_item(&c, &g, ACCOUNT, "claude-one", true).unwrap());
        grant(&c, &u.id, ACCOUNT, "claude-one", true).unwrap();
        grant(&c, &u.id, ACCOUNT, "codex-three", true).unwrap();
        let see = |c: &Connection| items_for(c, &u.id, ACCOUNT).unwrap().into_iter().collect::<BTreeSet<_>>();
        assert_eq!(see(&c), BTreeSet::from(["claude-one".to_string(), "codex-three".into()]));
        assert_eq!(reasons(&c, &u.id, ACCOUNT).unwrap()["claude-one"].len(), 2);
        let ids = |v: Vec<Person>| v.into_iter().map(|p| p.id).collect::<Vec<_>>();
        assert_eq!(ids(people_for(&c, ACCOUNT, "claude-one").unwrap()), vec![a.id.clone(), u.id.clone()]);
        assert_eq!(ids(people_for(&c, ACCOUNT, "claude-two").unwrap()), vec![a.id]);
        grant(&c, &u.id, ACCOUNT, "claude-one", false).unwrap();
        assert!(see(&c).contains("claude-one"), "still through the group");
        let (m, t) = add_monitor(&c, "Wall", Some(std::slice::from_ref(&g)), 1).unwrap();
        assert_eq!(monitor_items(&c, &m, ACCOUNT).unwrap().unwrap().len(), 1);
        drop_group(&c, &g).unwrap();
        assert!(!see(&c).contains("claude-one"));
        let m = monitor(&c, &t, 5).unwrap().unwrap();
        assert_eq!(monitor_items(&c, &m, ACCOUNT).unwrap(), Some(HashSet::new()), "nothing, not everything");
        let (_, t2) = renew_monitor(&c, &m.id).unwrap();
        assert!(monitor(&c, &t, 5).unwrap().is_none() && monitor(&c, &t2, 5).unwrap().is_some());
        drop_monitor(&c, &m.id).unwrap();
        assert!(monitor(&c, &t2, 5).unwrap().is_none());
        assert_eq!(code(add_monitor(&c, "x", Some(&[]), 1)), "no_groups");
    }
}
