//! The "in use" mark on shared items: who says they are using it, since when,
//! and when the mark goes out by itself. It informs; it locks nothing.

use crate::people::ACCESS;
use crate::share::{markable, SHOWN};
use crate::settings::{self, Times};
use crate::Did;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashMap;

const MIN: i64 = 60;

pub fn init(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS uses (
            kind TEXT NOT NULL, item_id TEXT NOT NULL, person_id TEXT NOT NULL,
            started_at INTEGER NOT NULL, ends_at INTEGER NOT NULL, PRIMARY KEY (kind, item_id, person_id));
         CREATE TABLE IF NOT EXISTS use_items (
            kind TEXT NOT NULL, item_id TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 1, times TEXT,
            PRIMARY KEY (kind, item_id));",
    )?;
    // Marks set by somebody's own machine ("automatic"): they give way to
    // marks set by hand and end soon after the last report.
    let have: i64 = conn.query_row("SELECT COUNT(*) FROM pragma_table_info('uses') WHERE name = 'auto'", [], |r| r.get(0))?;
    if have == 0 {
        conn.execute_batch("ALTER TABLE uses ADD COLUMN auto INTEGER NOT NULL DEFAULT 0;")?;
    }
    // For an automatic mark from a script that reports the work: 1 while the
    // work runs, 0 once it is done (the mark then ends soon); NULL otherwise.
    let have: i64 = conn.query_row("SELECT COUNT(*) FROM pragma_table_info('uses') WHERE name = 'work'", [], |r| r.get(0))?;
    if have == 0 {
        conn.execute_batch("ALTER TABLE uses ADD COLUMN work INTEGER;")?;
    }
    // An automatic mark that ran for the longest time: reports are ignored
    // until they stop for a while (`until` moves with every report) or the
    // person sets the mark by hand.
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS auto_rest (
            kind TEXT NOT NULL, item_id TEXT NOT NULL, person_id TEXT NOT NULL,
            until INTEGER NOT NULL, PRIMARY KEY (kind, item_id, person_id));",
    )?;
    // Which account each Claude Code or Codex session on a person's machine
    // reported last, so that switching accounts inside one session moves the
    // automatic mark. Only a hash of the session id is kept.
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS auto_sessions (
            token_id TEXT NOT NULL, session TEXT NOT NULL, person_id TEXT NOT NULL, provider TEXT NOT NULL,
            item_id TEXT NOT NULL, working INTEGER NOT NULL DEFAULT 0, last_at INTEGER NOT NULL, PRIMARY KEY (token_id, session));",
    )?;
    Ok(())
}

/// The times of automatic marks: `minutes` after the work is done (or after
/// a report that does not tell the work), and `cap` minutes for one run.
#[derive(Debug, Clone, Copy)]
pub struct Window {
    pub minutes: i64,
    pub cap: i64,
}

/// One Claude Code session or Codex thread of a person, by token and the
/// hash of its id.
#[derive(Debug, Clone, Copy)]
pub struct Session<'a> {
    pub token: &'a str,
    pub id: &'a str,
    pub person: &'a str,
}

/// The account a session reported last: (provider, account id).
pub fn session_seen(conn: &Connection, token: &str, session: &str) -> rusqlite::Result<Option<(String, String)>> {
    conn.query_row("SELECT provider, item_id FROM auto_sessions WHERE token_id = ?1 AND session = ?2", params![token, session], |r| Ok((r.get(0)?, r.get(1)?))).optional()
}

pub fn session_put(conn: &Connection, s: &Session, provider: &str, item: &str, working: bool, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO auto_sessions (token_id, session, person_id, provider, item_id, working, last_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![s.token, s.id, s.person, provider, item, working, now],
    )
    .map(|_| ())
}

pub fn session_drop(conn: &Connection, token: &str, session: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM auto_sessions WHERE token_id = ?1 AND session = ?2", params![token, session]).map(|_| ())
}

/// A session is over when it has not reported for `minutes` after its work
/// was done, or for `cap` minutes while its work runs.
const LIVE: &str = "(last_at > ?1 - CASE WHEN working = 1 THEN ?3 ELSE ?2 END * 60)";

pub fn session_prune(conn: &Connection, now: i64, w: Window) -> rusqlite::Result<()> {
    conn.execute(&format!("DELETE FROM auto_sessions WHERE NOT {LIVE}"), params![now, w.minutes, w.cap]).map(|_| ())
}

/// Whether another live session of the person reports the account (with
/// `working`, one whose work runs).
pub fn other_session(conn: &Connection, s: &Session, item: &str, working: bool, now: i64, w: Window) -> rusqlite::Result<bool> {
    let n: i64 = conn.query_row(
        &format!("SELECT COUNT(*) FROM auto_sessions WHERE {LIVE} AND person_id = ?4 AND item_id = ?5 AND NOT (token_id = ?6 AND session = ?7) AND (working = 1 OR ?8 = 0)"),
        params![now, w.minutes, w.cap, s.person, item, s.token, s.id, working],
        |r| r.get(0),
    )?;
    Ok(n > 0)
}

/// The work of an automatic mark is done: it ends `minutes` from now at the latest.
pub fn work_done(conn: &Connection, kind: &str, id: &str, person: &str, minutes: i64, now: i64) -> rusqlite::Result<()> {
    let n = conn.execute(
        "UPDATE uses SET work = 0, ends_at = MIN(ends_at, ?4) WHERE kind = ?1 AND item_id = ?2 AND person_id = ?3 AND auto = 1 AND work = 1 AND ends_at > ?5",
        params![kind, id, person, now + minutes * MIN, now],
    )?;
    if n > 0 {
        conn.execute("DELETE FROM auto_rest WHERE kind = ?1 AND item_id = ?2 AND person_id = ?3", params![kind, id, person])?;
    }
    Ok(())
}

/// How the mark works on one item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rules {
    pub enabled: bool,
    pub times: Times,
    /// The item has its own times.
    pub own: bool,
}

pub fn all_rules(conn: &Connection, kind: &str) -> rusqlite::Result<HashMap<String, Rules>> {
    let default = settings::load(conn)?.use_times;
    conn.prepare("SELECT item_id, enabled, times FROM use_items WHERE kind = ?1")?
        .query_map([kind], |r| {
            let own: Option<Times> = r.get::<_, Option<String>>(2)?.and_then(|t| serde_json::from_str(&t).ok());
            Ok((r.get(0)?, Rules { enabled: r.get(1)?, times: own.unwrap_or(default), own: own.is_some() }))
        })?
        .collect()
}

pub fn rules(conn: &Connection, kind: &str, id: &str) -> rusqlite::Result<Rules> {
    let default = Rules { enabled: true, times: settings::load(conn)?.use_times, own: false };
    Ok(all_rules(conn, kind)?.remove(id).unwrap_or(default))
}

/// Switch the mark on or off for an item. Off removes the marks that are set.
pub fn set_enabled(conn: &Connection, kind: &str, id: &str, on: bool) -> rusqlite::Result<()> {
    conn.execute("INSERT INTO use_items (kind, item_id, enabled) VALUES (?1, ?2, ?3) ON CONFLICT DO UPDATE SET enabled = excluded.enabled", params![kind, id, on])?;
    if !on {
        conn.execute("DELETE FROM uses WHERE kind = ?1 AND item_id = ?2", params![kind, id])?;
    }
    Ok(())
}

/// Own times for an item, or `None` for the default.
pub fn set_times(conn: &Connection, kind: &str, id: &str, t: Option<&Times>) -> rusqlite::Result<()> {
    let t = t.and_then(|t| serde_json::to_string(t).ok());
    conn.execute("INSERT INTO use_items (kind, item_id, times) VALUES (?1, ?2, ?3) ON CONFLICT DO UPDATE SET times = excluded.times", params![kind, id, t]).map(|_| ())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Use {
    pub person_id: String,
    pub name: String,
    pub started_at: i64,
    pub ends_at: i64,
    /// Set by the person's own machine, not by hand.
    pub auto: bool,
    /// For an automatic mark: the work runs (true) or is done (false);
    /// `None` when the script does not tell.
    pub work: Option<bool>,
}

impl Use {
    /// Seconds that an extension adds now; 0 once the longest time is reached.
    pub fn room(&self, t: &Times) -> i64 {
        match self.longest(t) {
            None => t.extend_min * MIN,
            Some(end) => (t.extend_min * MIN).min(end - self.ends_at).max(0),
        }
    }
    pub fn longest(&self, t: &Times) -> Option<i64> {
        t.max_min.map(|m| self.started_at + m * MIN)
    }
}

/// Marks that count now, per item, longest first. The mark of somebody who may
/// not see the item any more, or who is suspended, does not count.
pub fn current(conn: &Connection, kind: &str, now: i64) -> rusqlite::Result<HashMap<String, Vec<Use>>> {
    let mut st = conn.prepare(&format!(
        "SELECT u.item_id, u.person_id, p.name, u.started_at, u.ends_at, u.auto, u.work FROM uses u JOIN people p ON p.id = u.person_id
         WHERE u.kind = ?1 AND u.ends_at > ?2 AND p.state = 'active'
           AND (p.role = 'admin' OR EXISTS(SELECT 1 FROM {ACCESS} a WHERE a.person_id = u.person_id AND a.kind = u.kind AND a.item_id = u.item_id)
             OR EXISTS(SELECT 1 FROM managed m WHERE m.account_id = u.item_id AND m.owner = u.person_id)
             OR EXISTS(SELECT 1 FROM {SHOWN} x WHERE x.person_id = u.person_id AND x.item_id = u.item_id))
         ORDER BY u.started_at, u.person_id"
    ))?;
    let mut out: HashMap<String, Vec<Use>> = HashMap::new();
    let rows = st.query_map(params![kind, now], |r| Ok((r.get::<_, String>(0)?, Use { person_id: r.get(1)?, name: r.get(2)?, started_at: r.get(3)?, ends_at: r.get(4)?, auto: r.get(5)?, work: r.get(6)? })))?;
    for row in rows {
        let (id, u) = row?;
        out.entry(id).or_default().push(u);
    }
    Ok(out)
}

fn mine(conn: &Connection, kind: &str, id: &str, person: &str, now: i64) -> rusqlite::Result<Option<Use>> {
    conn.query_row(
        "SELECT person_id, '', started_at, ends_at, auto, work FROM uses WHERE kind = ?1 AND item_id = ?2 AND person_id = ?3 AND ends_at > ?4",
        params![kind, id, person, now],
        |r| Ok(Use { person_id: r.get(0)?, name: r.get(1)?, started_at: r.get(2)?, ends_at: r.get(3)?, auto: r.get(4)?, work: r.get(5)? }),
    )
    .optional()
}

/// Start, or keep a mark that is already there. The caller has checked that
/// the person may see the item.
pub fn start(conn: &Connection, kind: &str, id: &str, person: &str, now: i64) -> Did<()> {
    markable(conn, kind, id)?;
    let r = rules(conn, kind, id)?;
    if !r.enabled {
        return Err("use_off".into());
    }
    // Something done by hand: automatic marks may run again.
    conn.execute("DELETE FROM auto_rest WHERE kind = ?1 AND item_id = ?2 AND person_id = ?3", params![kind, id, person])?;
    match mine(conn, kind, id, person, now)? {
        None => {
            conn.execute("INSERT OR REPLACE INTO uses (kind, item_id, person_id, started_at, ends_at, auto) VALUES (?1, ?2, ?3, ?4, ?5, 0)", params![kind, id, person, now, now + r.times.auto_off_min * MIN])?;
        }
        // An automatic mark becomes one set by hand, never shorter.
        Some(u) if u.auto => {
            conn.execute(
                "UPDATE uses SET auto = 0, work = NULL, ends_at = MAX(ends_at, ?4) WHERE kind = ?1 AND item_id = ?2 AND person_id = ?3",
                params![kind, id, person, now + r.times.auto_off_min * MIN],
            )?;
        }
        Some(_) => {}
    }
    Ok(())
}

/// Start by hand for `minutes` (1 to 1440), up to the longest time of the
/// item. A mark that is already longer stays as it is.
pub fn start_for(conn: &Connection, kind: &str, id: &str, person: &str, minutes: i64, now: i64) -> Did<()> {
    if !(1..=1440).contains(&minutes) {
        return Err("invalid_minutes".into());
    }
    start(conn, kind, id, person, now)?;
    let r = rules(conn, kind, id)?;
    let u = mine(conn, kind, id, person, now)?.ok_or("not_in_use")?;
    let end = match u.longest(&r.times) {
        Some(max) => (now + minutes * MIN).min(max),
        None => now + minutes * MIN,
    };
    conn.execute("UPDATE uses SET ends_at = MAX(ends_at, ?4) WHERE kind = ?1 AND item_id = ?2 AND person_id = ?3", params![kind, id, person, end])?;
    Ok(())
}

/// A report from the person's own machine: an automatic mark until `minutes`
/// from now, but never longer than `cap` minutes in one run. A mark set by
/// hand wins and is left alone. A run that reached `cap` stays off while
/// reports keep coming; it can start again after `minutes` without a report,
/// or after the person sets the mark by hand. True if a mark changed.
pub fn ping(conn: &Connection, kind: &str, id: &str, person: &str, minutes: i64, cap: i64, now: i64) -> Did<bool> {
    ping_work(conn, kind, id, person, Window { minutes, cap }, None, now)
}

/// [`ping`] from a script that tells the work: `Some(true)` when work starts
/// (the mark holds until `cap`, with no report needed meanwhile),
/// `Some(false)` when it is done (the mark ends `minutes` later).
pub fn ping_work(conn: &Connection, kind: &str, id: &str, person: &str, w: Window, work: Option<bool>, now: i64) -> Did<bool> {
    let Window { minutes, cap } = w;
    markable(conn, kind, id)?;
    if !rules(conn, kind, id)?.enabled {
        return Ok(false);
    }
    let key = params![kind, id, person];
    let before = mine(conn, kind, id, person, now)?;
    let started = match &before {
        Some(u) if !u.auto => return Ok(false),
        Some(u) => u.started_at,
        None => now,
    };
    // The rest after the longest run counts once its mark is gone.
    let rest: Option<i64> = conn.query_row("SELECT until FROM auto_rest WHERE kind = ?1 AND item_id = ?2 AND person_id = ?3", key, |r| r.get(0)).optional()?;
    if before.is_none() && rest.is_some_and(|u| u > now) {
        conn.execute("UPDATE auto_rest SET until = ?4 WHERE kind = ?1 AND item_id = ?2 AND person_id = ?3", params![kind, id, person, now + minutes * MIN])?;
        return Ok(false);
    }
    let last = started + cap * MIN;
    if last <= now {
        conn.execute("DELETE FROM uses WHERE kind = ?1 AND item_id = ?2 AND person_id = ?3", key)?;
        conn.execute("INSERT OR REPLACE INTO auto_rest (kind, item_id, person_id, until) VALUES (?1, ?2, ?3, ?4)", params![kind, id, person, now + minutes * MIN])?;
        return Ok(true);
    }
    let end = if work == Some(true) { last } else { (now + minutes * MIN).min(last) };
    conn.execute("INSERT OR REPLACE INTO uses (kind, item_id, person_id, started_at, ends_at, auto, work) VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6)", params![kind, id, person, started, end, work])?;
    if end == last {
        // Reports right after the end are still the same run.
        conn.execute("INSERT OR REPLACE INTO auto_rest (kind, item_id, person_id, until) VALUES (?1, ?2, ?3, ?4)", params![kind, id, person, last + minutes * MIN])?;
    } else {
        conn.execute("DELETE FROM auto_rest WHERE kind = ?1 AND item_id = ?2 AND person_id = ?3", key)?;
    }
    Ok(true)
}

/// The end of a session on that machine: only an automatic mark goes. A run
/// that ends this way before the longest time leaves no rest behind.
pub fn ping_end(conn: &Connection, kind: &str, id: &str, person: &str, now: i64) -> rusqlite::Result<bool> {
    let key = params![kind, id, person];
    if mine(conn, kind, id, person, now)?.is_some_and(|u| u.auto) {
        conn.execute("DELETE FROM auto_rest WHERE kind = ?1 AND item_id = ?2 AND person_id = ?3", key)?;
    }
    Ok(conn.execute("DELETE FROM uses WHERE kind = ?1 AND item_id = ?2 AND person_id = ?3 AND auto = 1", key)? > 0)
}

/// The live account a machine reports: the same provider and address, told
/// apart by `org` (organization uuid or ChatGPT account id) when several
/// share an address. Codex may report its account id alone. `None` when
/// nothing or more than one fits.
pub fn find_login(conn: &Connection, provider: &str, email: Option<&str>, org: Option<&str>) -> rusqlite::Result<Option<String>> {
    Ok(match_login(conn, provider, email, org)?.ok())
}

/// The account a machine's report names, or why there is none:
/// `no_matching_account` or `several_match` (one address, several logins, and
/// no organization that tells them apart).
pub fn match_login(conn: &Connection, provider: &str, email: Option<&str>, org: Option<&str>) -> rusqlite::Result<Result<String, &'static str>> {
    let rows: Vec<(String, Option<String>, Option<String>)> = conn
        .prepare("SELECT a.account_id, LOWER(a.email), a.org FROM accounts a JOIN managed m ON m.account_id = a.account_id WHERE m.deleted_at IS NULL AND a.provider = ?1")?
        .query_map([provider], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    let email = email.map(str::trim).filter(|e| !e.is_empty()).map(str::to_lowercase);
    let org = org.map(str::trim).filter(|o| !o.is_empty());
    let by_mail: Vec<_> = rows.iter().filter(|r| email.is_some() && r.1 == email).collect();
    let pick = |l: Vec<&(String, Option<String>, Option<String>)>| match l.len() {
        1 => Ok(l[0].0.clone()),
        0 => Err("no_matching_account"),
        _ => Err("several_match"),
    };
    Ok(match (by_mail.len(), org) {
        (1, _) => Ok(by_mail[0].0.clone()),
        (0, Some(o)) if email.is_none() => pick(rows.iter().filter(|r| r.2.as_deref() == Some(o)).collect()),
        (n, Some(o)) if n > 1 => match pick(by_mail.into_iter().filter(|r| r.2.as_deref() == Some(o)).collect()) {
            Err(_) => Err("several_match"),
            ok => ok,
        },
        (n, None) if n > 1 => Err("several_match"),
        _ => Err("no_matching_account"),
    })
}

/// [`ping`], told in a word for the person's token list: `on`, `extended`,
/// `manual_mark_kept`, `marks_off_for_account` or `auto_paused` (the longest
/// automatic run is reached and reports have not paused yet).
pub fn ping_result(conn: &Connection, kind: &str, id: &str, person: &str, minutes: i64, cap: i64, now: i64) -> Did<&'static str> {
    ping_work_result(conn, kind, id, person, Window { minutes, cap }, None, now)
}

/// [`ping_work`], told in a word: as [`ping_result`], with `working` and
/// `work_done` in place of `on` and `extended` when the work is told.
pub fn ping_work_result(conn: &Connection, kind: &str, id: &str, person: &str, w: Window, work: Option<bool>, now: i64) -> Did<&'static str> {
    markable(conn, kind, id)?;
    if !rules(conn, kind, id)?.enabled {
        return Ok("marks_off_for_account");
    }
    let before = mine(conn, kind, id, person, now)?;
    if before.as_ref().is_some_and(|u| !u.auto) {
        return Ok("manual_mark_kept");
    }
    ping_work(conn, kind, id, person, w, work, now)?;
    Ok(match (before.is_some(), mine(conn, kind, id, person, now)?, work) {
        (_, None, _) => "auto_paused",
        (_, Some(_), Some(true)) => "working",
        (_, Some(_), Some(false)) => "work_done",
        (true, Some(_), None) => "extended",
        (false, Some(_), None) => "on",
    })
}

/// [`ping_end`], told in a word: `ended`, or `manual_mark_kept`.
pub fn ping_end_result(conn: &Connection, kind: &str, id: &str, person: &str, now: i64) -> rusqlite::Result<&'static str> {
    if mine(conn, kind, id, person, now)?.is_some_and(|u| !u.auto) {
        return Ok("manual_mark_kept");
    }
    ping_end(conn, kind, id, person, now)?;
    Ok("ended")
}

pub fn extend(conn: &Connection, kind: &str, id: &str, person: &str, now: i64) -> Did<()> {
    markable(conn, kind, id)?;
    let r = rules(conn, kind, id)?;
    if !r.enabled {
        return Err("use_off".into());
    }
    let u = mine(conn, kind, id, person, now)?.ok_or("not_in_use")?;
    match u.room(&r.times) {
        0 => Err("use_at_max".into()),
        more => {
            conn.execute("UPDATE uses SET auto = 0, work = NULL, ends_at = ?4 WHERE kind = ?1 AND item_id = ?2 AND person_id = ?3", params![kind, id, person, u.ends_at + more])?;
            Ok(())
        }
    }
}

/// True if there was a mark.
pub fn stop(conn: &Connection, kind: &str, id: &str, person: &str, now: i64) -> rusqlite::Result<bool> {
    let had = mine(conn, kind, id, person, now)?.is_some();
    conn.execute("DELETE FROM uses WHERE kind = ?1 AND item_id = ?2 AND person_id = ?3", params![kind, id, person])?;
    Ok(had)
}

pub fn prune(conn: &Connection, now: i64) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM auto_rest WHERE until <= ?1", [now])?;
    conn.execute("DELETE FROM uses WHERE ends_at <= ?1", [now]).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::people::{self, ACCOUNT};

    const A: &str = "claude-one";

    fn conn() -> (Connection, String) {
        let mut c = Connection::open_in_memory().unwrap();
        crate::db::init(&c).unwrap();
        let p = people::setup(&c, "a@x.test", "Ann", "h", 1).unwrap();
        crate::registry::create(&mut c, &[("claude".into(), "one".into())], None, 1, 10, 10).unwrap();
        (c, p.id)
    }

    fn ends(c: &Connection, now: i64) -> Option<(i64, i64)> {
        current(c, ACCOUNT, now).unwrap().get(A).map(|v| (v[0].started_at, v[0].ends_at))
    }

    #[test]
    fn start_extend_and_the_longest_time() {
        let (c, p) = conn();
        settings::set(&c, "use", &Times { auto_off_min: 60, extend_min: 50, max_min: Some(120) }).unwrap();
        start(&c, ACCOUNT, A, &p, 1000).unwrap();
        assert_eq!(ends(&c, 1000), Some((1000, 4600)));
        start(&c, ACCOUNT, A, &p, 2000).unwrap();
        assert_eq!(ends(&c, 2000), Some((1000, 4600)), "a second start changes nothing");
        extend(&c, ACCOUNT, A, &p, 2000).unwrap();
        assert_eq!(ends(&c, 2000), Some((1000, 7600)));
        extend(&c, ACCOUNT, A, &p, 2000).unwrap();
        assert_eq!(ends(&c, 2000), Some((1000, 8200)), "only up to the longest time");
        assert_eq!(extend(&c, ACCOUNT, A, &p, 2000).unwrap_err().code(), "use_at_max");
        // The exact end: the mark is out, and a new start begins from there.
        assert_eq!(ends(&c, 8199), Some((1000, 8200)));
        assert_eq!(ends(&c, 8200), None);
        assert_eq!(extend(&c, ACCOUNT, A, &p, 8200).unwrap_err().code(), "not_in_use");
        start(&c, ACCOUNT, A, &p, 8200).unwrap();
        assert_eq!(ends(&c, 8200), Some((8200, 11800)));
        // A clock that was set back does not end it or make it longer.
        assert_eq!(ends(&c, 500), Some((8200, 11800)));
        assert!(stop(&c, ACCOUNT, A, &p, 8300).unwrap() && !stop(&c, ACCOUNT, A, &p, 8300).unwrap());
    }

    #[test]
    fn changed_times_apply_from_the_next_start_or_extension() {
        let (c, p) = conn();
        start(&c, ACCOUNT, A, &p, 0).unwrap(); // 180 minutes
        set_times(&c, ACCOUNT, A, Some(&Times { auto_off_min: 10, extend_min: 10, max_min: Some(60) })).unwrap();
        assert_eq!(ends(&c, 1), Some((0, 10800)), "the end stays");
        assert_eq!(extend(&c, ACCOUNT, A, &p, 1).unwrap_err().code(), "use_at_max", "already beyond the new limit, not shortened");
        set_times(&c, ACCOUNT, A, Some(&Times { auto_off_min: 10, extend_min: 1440, max_min: None })).unwrap();
        extend(&c, ACCOUNT, A, &p, 1).unwrap();
        extend(&c, ACCOUNT, A, &p, 1).unwrap();
        assert_eq!(ends(&c, 1), Some((0, 10800 + 2 * 86400)), "no limit");
        assert!(rules(&c, ACCOUNT, A).unwrap().own);
        set_times(&c, ACCOUNT, A, None).unwrap();
        assert_eq!(rules(&c, ACCOUNT, A).unwrap(), Rules { enabled: true, times: Times::default(), own: false });
        set_enabled(&c, ACCOUNT, A, false).unwrap();
        assert_eq!(ends(&c, 1), None);
        assert_eq!(start(&c, ACCOUNT, A, &p, 1).unwrap_err().code(), "use_off");
        assert_eq!(start(&c, ACCOUNT, "nope", &p, 1).unwrap_err().code(), "unknown_item");
        assert_eq!(start(&c, "gpu", A, &p, 1).unwrap_err().code(), "unknown_item");
    }
}
