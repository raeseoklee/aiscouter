//! The account registry: which accounts this installation manages. The hub
//! database is the source of truth; the collector follows it ([`desired`]).
//! A deleted account stays as a tombstone row, so its id is never reused and
//! nothing (a late snapshot, an old agent) can bring it back.

use crate::{change, Did};
use aiscouter_core::{valid_account_id, Desired, DesiredAccount, PAUSED_EXPORTED, PAUSED_OPEN_INGEST};
use rusqlite::{params, Connection, OptionalExtension, Row};

pub const PROVIDERS: [&str; 3] = ["claude", "codex", "mock"];
pub const MAX_LABEL: usize = 64;
/// Accounts one bulk request may create.
pub const MAX_BULK: usize = 200;
/// Longest label part of a generated id.
const MAX_SLUG: usize = 40;

const EXPORTED_AT: &str = "exported_at";
/// Id of the last import that was committed.
const IMPORT_ID: &str = "import_id";
/// Id of the import that caused the current pause, if one did.
const IMPORT_PAUSE: &str = "import_pause";

pub fn init(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS managed (
            account_id TEXT PRIMARY KEY,
            provider TEXT NOT NULL,
            label TEXT,
            enabled INTEGER NOT NULL DEFAULT 1,
            created_at INTEGER NOT NULL,
            sort INTEGER NOT NULL DEFAULT 0,
            deleted_at INTEGER,
            keep_history INTEGER NOT NULL DEFAULT 0,
            delete_ready INTEGER NOT NULL DEFAULT 0,
            purged_at INTEGER
        );
        CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
    )?;
    // Who an account belongs to; absent = shared, as every account was before.
    let have: i64 = conn.query_row("SELECT COUNT(*) FROM pragma_table_info('managed') WHERE name = 'owner'", [], |r| r.get(0))?;
    if have == 0 {
        conn.execute_batch("ALTER TABLE managed ADD COLUMN owner TEXT;")?;
    }
    // The group a team account belongs to; absent = the whole installation's.
    let have: i64 = conn.query_row("SELECT COUNT(*) FROM pragma_table_info('managed') WHERE name = 'group_id'", [], |r| r.get(0))?;
    if have == 0 {
        conn.execute_batch("ALTER TABLE managed ADD COLUMN group_id TEXT;")?;
    }
    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS managed_live ON managed(owner) WHERE deleted_at IS NULL;
         CREATE INDEX IF NOT EXISTS managed_kept ON managed(sort) WHERE deleted_at IS NOT NULL AND keep_history = 1;
         CREATE INDEX IF NOT EXISTS managed_group ON managed(group_id) WHERE deleted_at IS NULL;
         CREATE INDEX IF NOT EXISTS managed_pending ON managed(delete_ready) WHERE deleted_at IS NOT NULL AND purged_at IS NULL;",
    )?;
    import_unmanaged(conn, crate::now_ts())
}

/// Accounts known only from ingest become managed. Since ingest itself accepts
/// managed accounts only, such rows exist just once: at the first start after
/// the upgrade (or after a period on the old version). Tombstoned ids have a
/// `managed` row and stay deleted. A mock account that stopped reporting (old
/// demo data) is imported paused instead of coming back to life.
fn import_unmanaged(conn: &Connection, now: i64) -> rusqlite::Result<()> {
    let n = conn.execute(
        "INSERT INTO managed (account_id, provider, label, enabled, created_at, sort)
         SELECT account_id, provider, label, provider <> 'mock' OR updated_at > ?1 - 86400, ?1,
                (SELECT COALESCE(MAX(sort), 0) FROM managed) + ROW_NUMBER() OVER (ORDER BY account_id)
         FROM accounts WHERE account_id NOT IN (SELECT account_id FROM managed)",
        [now],
    )?;
    if n > 0 {
        bump(conn)?;
        eprintln!("aiscouter-hub: imported {n} existing account(s) into the registry");
    }
    Ok(())
}

// ---- meta ------------------------------------------------------------------

fn text(conn: &Connection, key: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)).optional()
}

fn meta(conn: &Connection, key: &str) -> rusqlite::Result<Option<i64>> {
    Ok(text(conn, key)?.and_then(|v| v.parse().ok()))
}

fn set_meta(conn: &Connection, key: &str, v: impl ToString) -> rusqlite::Result<()> {
    conn.execute("INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value", params![key, v.to_string()])?;
    Ok(())
}

fn unset_meta(conn: &Connection, key: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM meta WHERE key = ?1", [key])?;
    Ok(())
}

/// Grows with every change the collector has to know about.
pub fn revision(conn: &Connection) -> rusqlite::Result<i64> {
    Ok(meta(conn, "revision")?.unwrap_or(0))
}

pub fn set_revision(conn: &Connection, v: i64) -> rusqlite::Result<()> {
    set_meta(conn, "revision", v)
}

pub(crate) fn bump(conn: &Connection) -> rusqlite::Result<()> {
    set_revision(conn, revision(conn)? + 1)
}

/// When the logins were exported (collection is paused until resumed).
pub fn exported_at(conn: &Connection) -> rusqlite::Result<Option<i64>> {
    meta(conn, EXPORTED_AT)
}

pub fn set_exported(conn: &Connection, at: Option<i64>) -> rusqlite::Result<()> {
    match at {
        Some(t) => set_meta(conn, EXPORTED_AT, t)?,
        None => unset_meta(conn, EXPORTED_AT)?,
    }
    unset_meta(conn, IMPORT_PAUSE)?;
    bump(conn)
}

/// Pause for the import `id`; [`import_undone`] ends that pause.
pub fn pause_for_import(conn: &Connection, id: &str, now: i64) -> rusqlite::Result<()> {
    set_exported(conn, Some(now))?;
    set_meta(conn, IMPORT_PAUSE, id)
}

pub fn import_id(conn: &Connection) -> rusqlite::Result<Option<String>> {
    text(conn, IMPORT_ID)
}

pub fn import_pause(conn: &Connection) -> rusqlite::Result<Option<String>> {
    text(conn, IMPORT_PAUSE)
}

/// Part of the import's own transaction: the import `id` happened.
pub fn import_done(conn: &Connection, id: &str) -> rusqlite::Result<()> {
    set_meta(conn, IMPORT_ID, id)?;
    set_exported(conn, None)
}

/// An interrupted import was undone: end the pause, if it was that import's.
pub fn import_undone(conn: &Connection, id: &str) -> rusqlite::Result<()> {
    if text(conn, IMPORT_PAUSE)?.as_deref() == Some(id) {
        set_exported(conn, None)?;
    }
    Ok(())
}

/// Marks that belong to this installation and not into a copy for another one.
pub fn forget_local_state(conn: &Connection) -> rusqlite::Result<()> {
    unset_meta(conn, IMPORT_ID)?;
    set_exported(conn, None)
}

/// Called when the hub starts. The worker follows revisions, so a changed
/// `AISCOUTER_OPEN_INGEST` has to be a new one.
pub fn note_open_ingest(conn: &Connection, open: bool) -> rusqlite::Result<()> {
    if meta(conn, "open_ingest")?.unwrap_or(0) != i64::from(open) {
        set_meta(conn, "open_ingest", i64::from(open))?;
        bump(conn)?;
    }
    Ok(())
}

// ---- accounts --------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Managed {
    pub account_id: String,
    pub provider: String,
    pub label: Option<String>,
    pub enabled: bool,
    pub created_at: i64,
    pub sort: i64,
    pub deleted_at: Option<i64>,
    pub keep_history: bool,
    pub purged_at: Option<i64>,
    /// The person it belongs to; `None` = shared.
    pub owner: Option<String>,
    /// The group a team account belongs to; `None` = the installation's.
    pub group_id: Option<String>,
}

impl Managed {
    /// Whose notice plan covers it: the owner, the group, or the shared plan ("").
    pub fn plan_owner(&self) -> String {
        self.owner.clone().or_else(|| self.group_id.clone()).unwrap_or_default()
    }
}

const COLS: &str = "account_id, provider, label, enabled, created_at, sort, deleted_at, keep_history, purged_at, owner, group_id";

/// Collection is on: enabled, and the owner (if any) is not suspended.
pub const COLLECTS: &str = "(m.enabled AND (m.owner IS NULL OR EXISTS(SELECT 1 FROM people p WHERE p.id = m.owner AND p.state = 'active')))";

fn from_row(r: &Row) -> rusqlite::Result<Managed> {
    Ok(Managed {
        account_id: r.get(0)?,
        provider: r.get(1)?,
        label: r.get(2)?,
        enabled: r.get(3)?,
        created_at: r.get(4)?,
        sort: r.get(5)?,
        deleted_at: r.get(6)?,
        keep_history: r.get(7)?,
        purged_at: r.get(8)?,
        owner: r.get(9)?,
        group_id: r.get(10)?,
    })
}

/// Every row, tombstones included, in display order.
pub fn all(conn: &Connection) -> rusqlite::Result<Vec<Managed>> {
    let mut st = conn.prepare(&format!("SELECT {COLS} FROM managed ORDER BY sort, account_id"))?;
    let rows = st.query_map([], from_row)?;
    rows.collect()
}

fn rows(conn: &Connection, cond: &str, arg: &str) -> rusqlite::Result<Vec<Managed>> {
    conn.prepare(&format!("SELECT {COLS} FROM managed WHERE {cond} AND ?1 IS NOT NULL ORDER BY sort, account_id"))?.query_map([arg], from_row)?.collect()
}

/// Accounts that are not deleted. Tombstones pile up over the years, so what
/// runs with every request does not look at them (there is an index for each of
/// these).
pub fn living(conn: &Connection) -> rusqlite::Result<Vec<Managed>> {
    rows(conn, "deleted_at IS NULL", "")
}

/// Deleted accounts whose history was kept.
pub fn remembered(conn: &Connection) -> rusqlite::Result<Vec<Managed>> {
    rows(conn, "deleted_at IS NOT NULL AND keep_history = 1", "")
}

/// Deletions the collector has not confirmed.
pub fn pending(conn: &Connection) -> rusqlite::Result<Vec<Managed>> {
    rows(conn, "deleted_at IS NOT NULL AND purged_at IS NULL", "")
}

/// Live accounts of one person.
pub fn owned(conn: &Connection, person: &str) -> rusqlite::Result<Vec<Managed>> {
    rows(conn, "deleted_at IS NULL AND owner = ?1", person)
}

/// Random ids cannot come back, so nothing has to be remembered of an account
/// that is gone completely. A readable id stays taken for good, also when the
/// account was somebody's own at the end: the next one with the same name would
/// get it, and with it whatever still refers to the old one.
pub fn forget_tombstones(conn: &Connection, before: i64) -> rusqlite::Result<usize> {
    conn.execute(
        "DELETE FROM managed WHERE (owner IS NOT NULL OR group_id IS NOT NULL) AND keep_history = 0 AND deleted_at IS NOT NULL AND purged_at < ?1
            AND length(account_id) = length(provider) + 13 AND substr(account_id, 1, length(provider) + 1) = provider || '-'
            AND substr(account_id, length(provider) + 2) NOT GLOB '*[^0-9a-f]*'",
        [before],
    )
}

/// The part after the provider of an id that [`create_in`] made up.
fn random_part(s: &str) -> bool {
    s.len() == 12 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Any row with this id, tombstones included.
pub fn find(conn: &Connection, id: &str) -> rusqlite::Result<Option<Managed>> {
    conn.query_row(&format!("SELECT {COLS} FROM managed WHERE account_id = ?1"), [id], from_row).optional()
}

/// An account that is managed and not deleted.
pub fn live(conn: &Connection, id: &str) -> rusqlite::Result<Option<Managed>> {
    Ok(find(conn, id)?.filter(|m| m.deleted_at.is_none()))
}

pub fn live_count(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("SELECT COUNT(*) FROM managed WHERE deleted_at IS NULL", [], |r| r.get(0))
}

pub fn insert(conn: &Connection, id: &str, provider: &str, label: Option<&str>, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO managed (account_id, provider, label, enabled, created_at, sort)
         VALUES (?1, ?2, ?3, 1, ?4, (SELECT COALESCE(MAX(sort), 0) + 1 FROM managed))",
        params![id, provider, label, now],
    )?;
    bump(conn)
}

/// Why a label was refused: `(code, message)`.
pub type LabelError = (&'static str, &'static str);

/// Trim a label and check it: 1 to [`MAX_LABEL`] characters, no control or
/// invisible direction-changing characters.
pub fn clean_label(raw: &str) -> Result<String, LabelError> {
    let l = raw.trim();
    if l.is_empty() {
        return Err(("empty_label", "the name must not be empty"));
    }
    let hidden = |c: char| c.is_control() || matches!(c, '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}');
    if l.chars().any(hidden) {
        return Err(("invalid_label", "the name contains characters that are not allowed"));
    }
    if l.chars().count() > MAX_LABEL {
        return Err(("label_too_long", "the name is longer than 64 characters"));
    }
    Ok(l.to_string())
}

/// The label as an id part, or `None` when it has letters outside ASCII (then
/// a numbered id is used: a partial transliteration would only mislead).
fn slug(label: &str) -> Option<String> {
    if label.chars().any(|c| c.is_alphabetic() && !c.is_ascii()) {
        return None;
    }
    let mut s = String::new();
    for c in label.chars() {
        if c.is_ascii_alphanumeric() {
            s.push(c.to_ascii_lowercase());
        } else if !s.is_empty() && !s.ends_with('-') {
            s.push('-');
        }
    }
    s.truncate(MAX_SLUG);
    let s = s.trim_end_matches('-').to_string();
    (!s.is_empty()).then_some(s)
}

/// Nothing in the database, deleted accounts included, uses this id.
fn id_is_free(conn: &Connection, id: &str) -> rusqlite::Result<bool> {
    let used: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM managed WHERE account_id = ?1)
             OR EXISTS(SELECT 1 FROM accounts WHERE account_id = ?1)
             OR EXISTS(SELECT 1 FROM samples WHERE account_id = ?1)",
        [id],
        |r| r.get(0),
    )?;
    Ok(!used)
}

/// `claude` + `Lab 10` -> `claude-lab-10`, then `claude-lab-10-2`, ...; a label
/// without a usable ASCII form -> `claude-01`, `claude-02`, ...
fn generate_id(conn: &Connection, provider: &str, label: &str) -> rusqlite::Result<String> {
    // "Claude 3" must not become claude-claude-3.
    let part = slug(label).and_then(|s| match s.strip_prefix(provider) {
        Some("") => None,
        Some(rest) if rest.starts_with('-') => Some(rest[1..].to_string()),
        _ => Some(s),
    });
    for n in 1.. {
        let id = match &part {
            // Never one that could be taken for a random id.
            Some(p) if n == 1 && random_part(p) => continue,
            Some(p) if n == 1 => format!("{provider}-{p}"),
            Some(p) => format!("{provider}-{p}-{n}"),
            None => format!("{provider}-{n:02}"),
        };
        debug_assert!(valid_account_id(&id));
        if id_is_free(conn, &id)? {
            return Ok(id);
        }
    }
    unreachable!("the loop is endless")
}

/// Create accounts, all or none. `items` are `(provider, clean label)`.
/// `owner`: the person they belong to (at most `own_cap` each), or shared.
pub fn create(conn: &mut Connection, items: &[(String, String)], owner: Option<&str>, now: i64, cap: i64, own_cap: i64) -> Did<Vec<Managed>> {
    change(conn, |tx| create_in(tx, items, owner, now, cap, own_cap))
}

/// Accounts that count for a person's limit. A deletion counts until the saved
/// login is gone: otherwise adding and deleting in turns would pile up work for
/// the collector without end.
pub fn counted(conn: &Connection, person: &str) -> rusqlite::Result<i64> {
    conn.query_row(
        "SELECT (SELECT COUNT(*) FROM managed WHERE owner = ?1 AND deleted_at IS NULL)
              + (SELECT COUNT(*) FROM managed WHERE owner = ?1 AND deleted_at IS NOT NULL AND purged_at IS NULL)",
        [person],
        |r| r.get(0),
    )
}

/// Accounts that count for a group's limit, counted like a person's.
pub fn counted_group(conn: &Connection, group: &str) -> rusqlite::Result<i64> {
    conn.query_row(
        "SELECT COUNT(*) FROM managed WHERE group_id = ?1 AND owner IS NULL AND (deleted_at IS NULL OR purged_at IS NULL)",
        [group],
        |r| r.get(0),
    )
}

/// Team accounts of a group, at most `group_cap` for it. Their ids are random
/// like a person's: a readable one would tell other groups which names exist.
pub fn create_for_group(tx: &Connection, items: &[(String, String)], group: &str, now: i64, cap: i64, group_cap: i64) -> Did<Vec<Managed>> {
    if live_count(tx)? + items.len() as i64 > cap {
        return Err("too_many_accounts".into());
    }
    crate::people::group_name(tx, group)?;
    if counted_group(tx, group)? + items.len() as i64 > group_cap {
        return Err("group_limit".into());
    }
    let mut out = Vec::with_capacity(items.len());
    for (provider, label) in items {
        let id = format!("{provider}-{}", crate::random_hex(6)?);
        insert(tx, &id, provider, Some(label), now)?;
        tx.execute("UPDATE managed SET group_id = ?2 WHERE account_id = ?1", params![id, group])?;
        out.extend(find(tx, &id)?);
    }
    Ok(out)
}

pub fn create_in(tx: &Connection, items: &[(String, String)], owner: Option<&str>, now: i64, cap: i64, own_cap: i64) -> Did<Vec<Managed>> {
    if live_count(tx)? + items.len() as i64 > cap {
        return Err("too_many_accounts".into());
    }
    if let Some(o) = owner {
        // Removed or suspended since the request was let in.
        if !crate::people::find(tx, o)?.is_some_and(|p| p.active) {
            return Err("signed_out".into());
        }
        if counted(tx, o)? + items.len() as i64 > own_cap {
            return Err("own_limit".into());
        }
    }
    let mut out = Vec::with_capacity(items.len());
    for (provider, label) in items {
        let id = match owner {
            // A readable id would tell (by its number) that an account the
            // person may not see has the same name.
            Some(_) => format!("{provider}-{}", crate::random_hex(6)?),
            None => generate_id(tx, provider, label)?,
        };
        insert(tx, &id, provider, Some(label), now)?;
        tx.execute("UPDATE managed SET owner = ?2 WHERE account_id = ?1", params![id, owner])?;
        out.extend(find(tx, &id)?);
    }
    Ok(out)
}

/// Rename and/or pause or resume one account. `None` = no such account.
pub fn update(conn: &mut Connection, id: &str, label: Option<&str>, enabled: Option<bool>) -> rusqlite::Result<Option<Managed>> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let m = update_in(&tx, id, label, enabled)?;
    tx.commit()?;
    Ok(m)
}

pub fn update_in(tx: &Connection, id: &str, label: Option<&str>, enabled: Option<bool>) -> rusqlite::Result<Option<Managed>> {
    let Some(old) = live(tx, id)? else { return Ok(None) };
    if let Some(l) = label {
        tx.execute("UPDATE managed SET label = ?2 WHERE account_id = ?1", params![id, l])?;
        // Kept in step for an older hub that reads only this table.
        tx.execute("UPDATE accounts SET label = ?2 WHERE account_id = ?1", params![id, l])?;
    }
    if let Some(e) = enabled.filter(|e| *e != old.enabled) {
        tx.execute("UPDATE managed SET enabled = ?2 WHERE account_id = ?1", params![id, e])?;
        bump(tx)?;
    }
    find(tx, id)
}

/// Turn an account into a tombstone. Its snapshot row goes at once, its samples
/// too unless `keep_history`. The deletion stays pending, and visible in the
/// account dialog, until the collector reports that the login is gone.
/// False = no such account.
pub fn delete(conn: &mut Connection, id: &str, keep_history: bool, now: i64) -> rusqlite::Result<bool> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let found = delete_in(&tx, id, keep_history, now)?;
    tx.commit()?;
    Ok(found)
}

pub fn delete_in(tx: &Connection, id: &str, keep_history: bool, now: i64) -> rusqlite::Result<bool> {
    if live(tx, id)?.is_none() {
        return Ok(false);
    }
    tx.execute(
        "UPDATE managed SET deleted_at = ?2, keep_history = ?3, enabled = 0,
             label = CASE WHEN ?3 THEN label ELSE NULL END WHERE account_id = ?1",
        params![id, now, keep_history],
    )?;
    tx.execute("DELETE FROM accounts WHERE account_id = ?1", [id])?;
    crate::alerts::forget_account(tx, id)?;
    // A person's own account is shown to others only while it is there.
    crate::share::forget(tx, id)?;
    if keep_history {
        // Who could see it keeps seeing its past weeks.
        tx.execute("DELETE FROM uses WHERE kind = 'account' AND item_id = ?1", [id])?;
    } else {
        tx.execute("DELETE FROM samples WHERE account_id = ?1", [id])?;
        crate::people::forget_item(tx, crate::people::ACCOUNT, id)?;
    }
    bump(tx)?;
    Ok(true)
}

/// Remove what a deleted account left behind (its kept history and name).
pub fn forget_history(conn: &mut Connection, id: &str) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM samples WHERE account_id = ?1", [id])?;
    tx.execute("UPDATE managed SET keep_history = 0, label = NULL WHERE account_id = ?1 AND deleted_at IS NOT NULL", [id])?;
    if live(&tx, id)?.is_none() {
        crate::people::forget_item(&tx, crate::people::ACCOUNT, id)?;
    }
    tx.commit()
}

/// The collector removed these accounts' directories.
pub fn finish_deletes(conn: &mut Connection, ids: &[String], now: i64) -> rusqlite::Result<usize> {
    let tx = conn.transaction()?;
    let mut n = 0;
    for id in ids {
        n += tx.execute("UPDATE managed SET purged_at = ?2 WHERE account_id = ?1 AND deleted_at IS NOT NULL AND purged_at IS NULL", params![id, now])?;
    }
    if n > 0 {
        bump(&tx)?;
    }
    tx.commit()?;
    Ok(n)
}

/// Hand a deletion to the collector only once no login is active for the
/// account (`busy`): a login that ends later would write its credential into a
/// directory that was just removed. A deleted account cannot start a new one.
fn promote_deletes(conn: &Connection, busy: &dyn Fn(&str) -> bool) -> rusqlite::Result<()> {
    let mut st = conn.prepare("SELECT account_id FROM managed WHERE deleted_at IS NOT NULL AND purged_at IS NULL AND delete_ready = 0")?;
    let waiting: Vec<String> = st.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    for id in waiting.iter().filter(|id| !busy(id)) {
        conn.execute("UPDATE managed SET delete_ready = 1 WHERE account_id = ?1", [id])?;
        bump(conn)?;
    }
    Ok(())
}

/// Deletions handed out at a time. When these are confirmed the revision moves
/// and the next ones follow, so a backlog of any size works itself off.
pub const DELETE_BATCH: i64 = 200;

/// What the collector should be doing now, or `None` if that is still `known`.
pub fn desired(conn: &Connection, known: Option<i64>, open_ingest: bool, busy: &dyn Fn(&str) -> bool) -> rusqlite::Result<Option<Desired>> {
    promote_deletes(conn, busy)?;
    let revision = revision(conn)?;
    if known == Some(revision) {
        return Ok(None);
    }
    let paused = if open_ingest {
        Some(PAUSED_OPEN_INGEST.to_string())
    } else {
        exported_at(conn)?.map(|_| PAUSED_EXPORTED.to_string())
    };
    let accounts = conn
        .prepare(&format!("SELECT m.account_id, m.provider, {COLLECTS} FROM managed m WHERE m.deleted_at IS NULL ORDER BY m.sort, m.account_id"))?
        .query_map([], |r| Ok(DesiredAccount { account_id: r.get(0)?, provider: r.get(1)?, enabled: r.get(2)? }))?
        .collect::<Result<_, _>>()?;
    let mut st = conn.prepare("SELECT account_id FROM managed WHERE deleted_at IS NOT NULL AND purged_at IS NULL AND delete_ready = 1 ORDER BY deleted_at, account_id LIMIT ?1")?;
    let delete = st.query_map([DELETE_BATCH], |r| r.get(0))?.collect::<Result<_, _>>()?;
    Ok(Some(Desired { revision, paused, accounts, delete, import_id: import_id(conn)?, import_pause: import_pause(conn)? }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        crate::db::init(&c).unwrap();
        c
    }

    fn add(c: &mut Connection, provider: &str, label: &str) -> String {
        create(c, &[(provider.into(), label.into())], None, 1, 100, 0).unwrap()[0].account_id.clone()
    }

    fn want(c: &Connection) -> Desired {
        desired(c, None, false, &|_| false).unwrap().unwrap()
    }

    #[test]
    fn ids_come_from_provider_and_label() {
        let mut c = conn();
        for (p, l, id) in [
            ("claude", "Lab10", "claude-lab10"),
            ("claude", "Lab10", "claude-lab10-2"),
            ("claude", "LAB10", "claude-lab10-3"),
            ("codex", "Lab10", "codex-lab10"),
            ("claude", "  Work / Max #1 ", "claude-work-max-1"),
            ("claude", "연구실 10", "claude-01"),
            ("claude", "개인", "claude-02"),
            ("claude", "Café", "claude-03"),
            ("claude", "!!!", "claude-04"),
            ("claude", "🚀 ship", "claude-ship"),
            ("claude", "claude-07", "claude-07"),
            ("claude", "Claude", "claude-05"),
            ("codex", "claude", "codex-claude"),
            ("claude", "../../etc", "claude-etc"),
        ] {
            assert_eq!(add(&mut c, p, l), id, "{l:?}");
        }
        // claude-07 is taken by a label: numbering skips it.
        assert_eq!(add(&mut c, "claude", "ㄱ"), "claude-06");
        assert_eq!(add(&mut c, "claude", "ㄴ"), "claude-08");
        let long = add(&mut c, "claude", &"a b".repeat(21));
        assert!(valid_account_id(&long) && long.len() <= 50, "{long}");
        // Never reused, also not after a deletion without history.
        assert!(delete(&mut c, "claude-lab10", false, 2).unwrap());
        finish_deletes(&mut c, &["claude-lab10".into()], 3).unwrap();
        assert_eq!(add(&mut c, "claude", "Lab10"), "claude-lab10-4");
    }

    #[test]
    fn labels() {
        assert_eq!(clean_label("  연구실 10 \n").unwrap(), "연구실 10");
        assert_eq!(clean_label(" \t").unwrap_err().0, "empty_label");
        assert_eq!(clean_label("a\u{7}b").unwrap_err().0, "invalid_label");
        assert_eq!(clean_label("a\u{202e}b").unwrap_err().0, "invalid_label");
        assert_eq!(clean_label(&"가".repeat(65)).unwrap_err().0, "label_too_long");
        assert!(clean_label(&"가".repeat(64)).is_ok());
    }

    #[test]
    fn bulk_is_all_or_nothing_and_capped() {
        let mut c = conn();
        let items: Vec<_> = (1..=3).map(|i| ("claude".to_string(), format!("n{i}"))).collect();
        assert_eq!(create(&mut c, &items, None, 1, 2, 0).unwrap_err().code(), "too_many_accounts");
        assert_eq!(live_count(&c).unwrap(), 0);
        let made = create(&mut c, &items, None, 1, 3, 0).unwrap();
        assert_eq!(made.iter().map(|m| m.sort).collect::<Vec<_>>(), vec![1, 2, 3]);
        assert!(create(&mut c, &items[..1], None, 1, 3, 0).is_err(), "full");
        delete(&mut c, "claude-n1", true, 2).unwrap();
        assert!(create(&mut c, &items[..1], None, 1, 3, 0).is_ok(), "a deleted account frees its place");
    }

    #[test]
    fn revision_follows_changes_that_matter() {
        let mut c = conn();
        let id = add(&mut c, "claude", "a");
        let r = want(&c).revision;
        assert_eq!(desired(&c, Some(r), false, &|_| false).unwrap(), None, "nothing new");
        update(&mut c, &id, Some("b"), None).unwrap().unwrap();
        assert_eq!(revision(&c).unwrap(), r, "a name is the hub's own business");
        update(&mut c, &id, None, Some(true)).unwrap();
        assert_eq!(revision(&c).unwrap(), r, "already enabled");
        let m = update(&mut c, &id, None, Some(false)).unwrap().unwrap();
        assert_eq!((m.label.as_deref(), m.enabled), (Some("b"), false));
        let d = want(&c);
        assert!(d.revision > r && !d.accounts[0].enabled);
        assert!(update(&mut c, "nobody", None, Some(true)).unwrap().is_none());
    }

    #[test]
    fn deletion_waits_for_a_running_login_and_survives_until_confirmed() {
        let mut c = conn();
        let id = add(&mut c, "claude", "a");
        add(&mut c, "codex", "b");
        assert!(delete(&mut c, &id, true, 5).unwrap());
        assert!(!delete(&mut c, &id, true, 5).unwrap(), "only once");
        let busy = desired(&c, None, false, &|x| x == "claude-a").unwrap().unwrap();
        assert!(busy.delete.is_empty(), "a login is still active");
        assert_eq!(busy.accounts.len(), 1, "but its worker stops at once");
        // The login ended: the revision moves, so a long poll wakes up.
        let d = desired(&c, Some(busy.revision), false, &|_| false).unwrap().unwrap();
        assert_eq!(d.delete, vec!["claude-a"]);
        assert_eq!(want(&c).delete, vec!["claude-a"], "asked again until confirmed");
        assert_eq!(finish_deletes(&mut c, &[id.clone(), "codex-b".into(), "x".into()], 6).unwrap(), 1, "live accounts cannot be finished");
        assert!(want(&c).delete.is_empty());
        assert!(live(&c, "codex-b").unwrap().is_some());
        let t = find(&c, &id).unwrap().unwrap();
        assert_eq!((t.label.as_deref(), t.purged_at), (Some("a"), Some(6)));
        forget_history(&mut c, &id).unwrap();
        assert_eq!(find(&c, &id).unwrap().unwrap().label, None);
        forget_history(&mut c, "codex-b").unwrap();
        assert_eq!(find(&c, "codex-b").unwrap().unwrap().label.as_deref(), Some("b"), "live accounts are not touched");
    }

    #[test]
    fn own_accounts_are_limited_and_stop_with_their_owner() {
        let mut c = conn();
        add(&mut c, "claude", "a");
        let p = crate::people::setup(&c, "a@x.test", "A", "h", 1).unwrap().id;
        let one = [("claude".to_string(), "a".to_string())];
        let m = create(&mut c, &one, Some(&p), 1, 100, 1).unwrap().remove(0);
        assert_eq!(m.owner.as_deref(), Some(p.as_str()));
        assert!(m.account_id.starts_with("claude-") && m.account_id.len() == 19, "says nothing about other accounts: {}", m.account_id);
        assert_eq!(create(&mut c, &one, Some(&p), 1, 100, 1).unwrap_err().code(), "own_limit");
        // Deleting makes room only when the collector has removed the login.
        delete(&mut c, &m.account_id, false, 2).unwrap();
        assert_eq!(create(&mut c, &one, Some(&p), 1, 100, 1).unwrap_err().code(), "own_limit");
        finish_deletes(&mut c, std::slice::from_ref(&m.account_id), 3).unwrap();
        create(&mut c, &one, Some(&p), 1, 100, 1).unwrap();
        assert_eq!(create(&mut c, &one, Some("p-gone"), 1, 100, 1).unwrap_err().code(), "signed_out");
        c.execute("UPDATE people SET state = 'suspended'", []).unwrap();
        let on = |c: &Connection| want(c).accounts.iter().map(|a| a.enabled).collect::<Vec<_>>();
        assert_eq!(on(&c), vec![true, false]);
        c.execute("UPDATE people SET state = 'active'", []).unwrap();
        assert_eq!(on(&c), vec![true, true]);
    }

    #[test]
    fn a_huge_backlog_of_deletions_is_worked_off_in_batches() {
        let mut c = conn();
        c.execute_batch("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 5000)
            INSERT INTO managed (account_id, provider, created_at, deleted_at, owner) SELECT printf('claude-%012x', i), 'claude', 1, i, 'p-1' FROM n;").unwrap();
        let (mut rev, mut rounds, mut left) = (None, 0, 5000);
        while let Some(d) = desired(&c, rev, false, &|_| false).unwrap() {
            if d.delete.is_empty() {
                break;
            }
            assert!(d.delete.len() <= DELETE_BATCH as usize && serde_json::to_string(&d).unwrap().len() < 1 << 20);
            left -= finish_deletes(&mut c, &d.delete, 10).unwrap();
            (rev, rounds) = (Some(d.revision), rounds + 1);
        }
        assert_eq!((left, rounds), (0, 25));
        assert_eq!(forget_tombstones(&c, 11).unwrap(), 5000);
    }

    #[test]
    fn readable_ids_are_never_reused() {
        let mut c = conn();
        let p = crate::people::setup(&c, "a@x.test", "A", "h", 1).unwrap().id;
        // Shared ones that were handed to a person, and one of their own.
        let mut ids: Vec<String> = ["a", "deadbeefcafe"].iter().map(|l| create(&mut c, &[("claude".into(), l.to_string())], None, 1, 100, 9).unwrap().remove(0).account_id).collect();
        assert_eq!(ids, ["claude-a", "claude-deadbeefcafe-2"], "no readable id looks like a random one");
        c.execute("UPDATE managed SET owner = ?1", [&p]).unwrap();
        ids.push(create(&mut c, &[("claude".into(), "a".into())], Some(&p), 1, 100, 9).unwrap().remove(0).account_id);
        for id in &ids {
            delete(&mut c, id, false, 2).unwrap();
        }
        finish_deletes(&mut c, &ids, 3).unwrap();
        assert_eq!(forget_tombstones(&c, 9).unwrap(), 1, "only the random one");
        assert!(find(&c, "claude-a").unwrap().is_some() && find(&c, &ids[2]).unwrap().is_none());
        assert_eq!(create(&mut c, &[("claude".into(), "a".into())], None, 10, 100, 9).unwrap()[0].account_id, "claude-a-2");
    }

    #[test]
    fn requests_do_not_read_tombstones() {
        let c = conn();
        for cond in ["deleted_at IS NULL", "deleted_at IS NULL AND owner = 'p'", "deleted_at IS NOT NULL AND keep_history = 1", "deleted_at IS NOT NULL AND purged_at IS NULL", "deleted_at IS NOT NULL AND purged_at IS NULL AND delete_ready = 0"] {
            let how: Vec<String> = c.prepare(&format!("EXPLAIN QUERY PLAN SELECT * FROM managed WHERE {cond}")).unwrap().query_map([], |r| r.get(3)).unwrap().map(Result::unwrap).collect();
            assert!(how[0].contains("USING INDEX managed_"), "{cond}: {how:?}");
        }
    }

    #[test]
    fn pausing_everything() {
        let mut c = conn();
        add(&mut c, "claude", "a");
        let r = want(&c).revision;
        set_exported(&c, Some(77)).unwrap();
        let d = want(&c);
        assert_eq!((d.paused.as_deref(), exported_at(&c).unwrap()), (Some(PAUSED_EXPORTED), Some(77)));
        assert!(d.revision > r);
        set_exported(&c, None).unwrap();
        assert_eq!(want(&c).paused, None);
        assert_eq!(desired(&c, None, true, &|_| false).unwrap().unwrap().paused.as_deref(), Some(PAUSED_OPEN_INGEST));
        // Switching open ingest on or off is a new revision; a plain restart is not.
        let r = want(&c).revision;
        note_open_ingest(&c, false).unwrap();
        assert_eq!(want(&c).revision, r);
        note_open_ingest(&c, true).unwrap();
        let d = desired(&c, Some(r), true, &|_| false).unwrap().expect("a waiting worker is told");
        note_open_ingest(&c, true).unwrap();
        assert_eq!(desired(&c, Some(d.revision), true, &|_| false).unwrap(), None);
        note_open_ingest(&c, false).unwrap();
        assert!(desired(&c, Some(d.revision), false, &|_| false).unwrap().unwrap().paused.is_none());
        // A pause made by an import ends with that import only.
        pause_for_import(&c, "i1", 5).unwrap();
        import_undone(&c, "i2").unwrap();
        assert_eq!(exported_at(&c).unwrap(), Some(5));
        import_undone(&c, "i1").unwrap();
        assert_eq!(exported_at(&c).unwrap(), None);
        set_exported(&c, Some(6)).unwrap();
        import_undone(&c, "i1").unwrap();
        assert_eq!(exported_at(&c).unwrap(), Some(6), "the owner's own export stays");
    }

    #[test]
    fn ingest_only_accounts_are_imported_once_and_tombstones_stay_dead() {
        let mut c = Connection::open_in_memory().unwrap();
        crate::db::init(&c).unwrap();
        let now = crate::now_ts();
        for (id, p, t) in [("codex-01", "codex", now - 999_999), ("claude-01", "claude", now), ("mock-01", "mock", now - 999_999), ("mock-02", "mock", now)] {
            c.execute(
                "INSERT INTO accounts (account_id, provider, label, status, collected_at, updated_at) VALUES (?1, ?2, 'L ' || ?1, 'ok', ?3, ?3)",
                params![id, p, t],
            )
            .unwrap();
        }
        init(&c).unwrap();
        let got: Vec<_> = all(&c).unwrap().into_iter().map(|m| (m.account_id, m.label.unwrap(), m.enabled)).collect();
        assert_eq!(
            got,
            vec![
                ("claude-01".into(), "L claude-01".to_string(), true),
                ("codex-01".into(), "L codex-01".into(), true),
                ("mock-01".into(), "L mock-01".into(), false),
                ("mock-02".into(), "L mock-02".into(), true),
            ]
        );
        let r = revision(&c).unwrap();
        init(&c).unwrap();
        assert_eq!(revision(&c).unwrap(), r, "idempotent");
        // An old hub ran for a while and re-created a deleted account's row.
        delete(&mut c, "claude-01", false, 5).unwrap();
        c.execute("INSERT INTO accounts (account_id, provider, status, collected_at, updated_at) VALUES ('claude-01', 'claude', 'ok', 9, 9)", []).unwrap();
        init(&c).unwrap();
        assert!(live(&c, "claude-01").unwrap().is_none());
    }
}
