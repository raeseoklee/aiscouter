//! "Tell me when it opens": a person asks to be told once when a spent account
//! that they can see becomes usable again. The engines' round fires what is
//! due ([`fire`]), in the same transaction: one notice, then the watch is gone.

use crate::access::{strip_emails, Sight};
use crate::alerts::{self, Body, Event, Line};
use crate::people::{self, Person};
use crate::registry::{self, Managed};
use crate::{fmt_ts, settings, Did};
use aiscouter_core::{Window, STATUS_AUTH_ERROR, STATUS_ERROR, STATUS_OK, STATUS_RATE_LIMITED};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{HashMap, HashSet};

/// Watches one person may have at a time.
pub const MAX_PER_PERSON: i64 = 20;

pub fn init(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS watches (
            person_id TEXT NOT NULL, account_id TEXT NOT NULL, created_at INTEGER NOT NULL,
            waits_for INTEGER NOT NULL, PRIMARY KEY (person_id, account_id));
         CREATE INDEX IF NOT EXISTS watches_account ON watches (account_id);",
    )
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Watch {
    pub account_id: String,
    pub created_at: i64,
    /// The reset the account waits for (unix seconds).
    pub waits_for: i64,
}

/// What the hub last heard about an account.
struct State {
    status: String,
    /// Collection is on (not paused, owner not suspended).
    on: bool,
    updated_at: i64,
    last_ok_at: Option<i64>,
    windows: Vec<Window>,
}

const STATE_SQL: &str = "SELECT a.status, {}, a.updated_at, a.last_ok_at, a.windows, m.account_id FROM managed m JOIN accounts a ON a.account_id = m.account_id
     WHERE m.deleted_at IS NULL AND {}";

fn state_row(r: &rusqlite::Row) -> rusqlite::Result<State> {
    Ok(State {
        status: r.get(0)?,
        on: r.get(1)?,
        updated_at: r.get(2)?,
        last_ok_at: r.get(3)?,
        windows: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default(),
    })
}

fn state_sql(filter: &str) -> String {
    STATE_SQL.replacen("{}", registry::COLLECTS, 1).replacen("{}", filter, 1)
}

fn state(conn: &Connection, id: &str) -> rusqlite::Result<Option<State>> {
    conn.query_row(&state_sql("m.account_id = ?1"), [id], state_row).optional()
}

/// The states of every watched account, in one query.
fn watched_states(conn: &Connection) -> rusqlite::Result<HashMap<String, State>> {
    conn.prepare(&state_sql("m.account_id IN (SELECT account_id FROM watches)"))?
        .query_map([], |r| Ok((r.get(5)?, state_row(r)?)))?
        .collect()
}

fn reset_of(w: &Window) -> Option<i64> {
    use time::{format_description::well_known::Rfc3339, OffsetDateTime};
    w.resets_at.as_deref().and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok()).map(|d| d.unix_timestamp())
}

/// The windows that decide whether an account can be used, as on the page:
/// the 5-hour and the weekly one, or all of them if it has neither.
fn relevant(ws: &[Window]) -> Vec<&Window> {
    let main: Vec<&Window> = ws.iter().filter(|w| w.kind == "five_hour" || w.kind == "weekly").collect();
    if main.is_empty() { ws.iter().collect() } else { main }
}

/// When the account opens again, if it waits now (the page's "wait" group):
/// the latest reset among its windows at 100% or more. Unknown: `now`.
fn waits_for(s: &State, now: i64, stale_secs: i64) -> Option<i64> {
    if !s.on || s.status == STATUS_AUTH_ERROR || s.status == STATUS_ERROR || now - s.updated_at > stale_secs {
        return None;
    }
    let ws = relevant(&s.windows);
    // A window whose reset has passed is at 0 already.
    let full: Vec<Option<i64>> = ws.iter().filter(|w| w.used_percent >= 100.0 && reset_of(w).is_none_or(|r| r > now)).map(|w| reset_of(w)).collect();
    if full.is_empty() {
        return (s.status == STATUS_RATE_LIMITED).then_some(now);
    }
    Some(if full.iter().any(Option::is_none) { now } else { full.into_iter().flatten().max().unwrap_or(now) })
}

/// Usable again: a good sample from after the reset says so.
fn open_again(s: &State, w: &Watch) -> bool {
    let ws = relevant(&s.windows);
    s.status == STATUS_OK && s.last_ok_at.is_some_and(|t| t >= w.waits_for) && !ws.is_empty() && ws.iter().all(|w| w.used_percent < 100.0)
}

fn row(r: &rusqlite::Row) -> rusqlite::Result<Watch> {
    Ok(Watch { account_id: r.get(0)?, created_at: r.get(1)?, waits_for: r.get(2)? })
}

/// The watches of a person that they may still see.
pub fn of(conn: &Connection, p: &Person) -> rusqlite::Result<Vec<Watch>> {
    let sight = Sight::person(conn, p)?;
    let all: Vec<Watch> = conn.prepare("SELECT account_id, created_at, waits_for FROM watches WHERE person_id = ?1 ORDER BY created_at, account_id")?.query_map([&p.id], row)?.collect::<Result<_, _>>()?;
    let mut out = Vec::with_capacity(all.len());
    for w in all {
        if sight.account(conn, &w.account_id)?.is_some() {
            out.push(w);
        }
    }
    Ok(out)
}

/// Ids of the accounts a person watches.
pub fn ids(conn: &Connection, person: &str) -> rusqlite::Result<HashSet<String>> {
    conn.prepare("SELECT account_id FROM watches WHERE person_id = ?1")?.query_map([person], |r| r.get(0))?.collect()
}

/// Watch `id` for `p`; the same again changes nothing. An account the person
/// cannot see is `forbidden`, whether it exists or not.
pub fn add(conn: &Connection, p: &Person, id: &str, now: i64, stale_secs: i64) -> Did<Watch> {
    if Sight::person(conn, p)?.account(conn, id)?.is_none() {
        return Err("forbidden".into());
    }
    if let Some(w) = conn.query_row("SELECT account_id, created_at, waits_for FROM watches WHERE person_id = ?1 AND account_id = ?2", params![p.id, id], row).optional()? {
        return Ok(w);
    }
    let at = state(conn, id)?.and_then(|s| waits_for(&s, now, stale_secs)).ok_or("not_waiting")?;
    let n: i64 = conn.query_row("SELECT COUNT(*) FROM watches WHERE person_id = ?1", [&p.id], |r| r.get(0))?;
    if n >= MAX_PER_PERSON {
        return Err("watch_limit".into());
    }
    conn.execute("INSERT INTO watches (person_id, account_id, created_at, waits_for) VALUES (?1, ?2, ?3, ?4)", params![p.id, id, now, at])?;
    Ok(Watch { account_id: id.to_string(), created_at: now, waits_for: at })
}

pub fn remove(conn: &Connection, person: &str, id: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM watches WHERE person_id = ?1 AND account_id = ?2", params![person, id]).map(|_| ())
}

pub fn forget_person(conn: &Connection, person: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM watches WHERE person_id = ?1", [person]).map(|_| ())
}

pub fn forget_account(conn: &Connection, id: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM watches WHERE account_id = ?1", [id]).map(|_| ())
}

/// Tell whoever waited for an account that opened again, once, and drop the
/// watch. Watches of people who are gone or can no longer see the account go
/// without a word. Run it in the transaction of the round. Returns how many
/// were told.
pub fn fire(conn: &Connection, now: i64) -> Did<usize> {
    let all: Vec<(String, Watch)> = conn
        .prepare("SELECT person_id, account_id, created_at, waits_for FROM watches ORDER BY person_id, created_at")?
        .query_map([], |r| Ok((r.get(0)?, Watch { account_id: r.get(1)?, created_at: r.get(2)?, waits_for: r.get(3)? })))?
        .collect::<Result<_, _>>()?;
    let smtp = settings::load(conn)?.smtp.is_some();
    let states = watched_states(conn)?;
    let mut people: HashMap<String, Option<(Person, Sight)>> = HashMap::new();
    let mut told = 0;
    for (pid, w) in all {
        // The cheap test first: most watches still wait.
        let open = states.get(&w.account_id).map(|s| open_again(s, &w));
        if open == Some(false) {
            continue;
        }
        if !people.contains_key(&pid) {
            let p = people::find(conn, &pid)?.filter(|p| p.active);
            let v = match p {
                Some(p) => Some((p.clone(), Sight::person(conn, &p)?)),
                None => None,
            };
            people.insert(pid.clone(), v);
        }
        let seen: Option<(&Person, Managed)> = match &people[&pid] {
            Some((p, sight)) => sight.account(conn, &w.account_id)?.map(|m| (p, m)),
            None => None,
        };
        let Some((p, m)) = seen else {
            remove(conn, &pid, &w.account_id)?;
            continue;
        };
        if open != Some(true) {
            continue;
        }
        let only_looks = people[&pid].as_ref().is_some_and(|(_, s)| s.only_looks(&m));
        let label = m.label.clone().unwrap_or_else(|| m.account_id.clone());
        let line = Line { account_id: Some(m.account_id.clone()), name: if only_looks { strip_emails(&label) } else { label }, provider: Some(m.provider.clone()), ..Line::default() };
        let body = serde_json::to_string(&Body { event: Event::WatchOpen, at: fmt_ts(now), lines: vec![line], thread: None }).unwrap_or_default();
        alerts::add_notice(conn, &p.id, &body, false, now)?;
        if smtp && p.mail_notices {
            conn.execute("INSERT INTO outbox (owner, person_id, body, next_at, created_at) VALUES (?1, ?1, ?2, ?3, ?3)", params![p.id, body, now])?;
        }
        remove(conn, &pid, &w.account_id)?;
        told += 1;
    }
    Ok(told)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(kind: &str, used: f64, reset: Option<i64>) -> Window {
        Window { kind: kind.into(), label: String::new(), used_percent: used, resets_at: reset.map(fmt_ts) }
    }

    fn st(status: &str, ws: Vec<Window>, last_ok: Option<i64>) -> State {
        State { status: status.into(), on: true, updated_at: 1000, last_ok_at: last_ok, windows: ws }
    }

    #[test]
    fn waiting_is_what_the_page_calls_waiting() {
        let now = 1000;
        // Usable: nothing to wait for.
        assert_eq!(waits_for(&st("ok", vec![win("five_hour", 40.0, Some(2000)), win("weekly", 99.9, Some(9000))], Some(now)), now, 900), None);
        // The latest reset among the full windows.
        assert_eq!(waits_for(&st("ok", vec![win("five_hour", 100.0, Some(2000)), win("weekly", 100.0, Some(9000))], Some(now)), now, 900), Some(9000));
        assert_eq!(waits_for(&st("ok", vec![win("five_hour", 100.0, Some(2000)), win("weekly", 50.0, Some(9000))], Some(now)), now, 900), Some(2000));
        // A model's own window does not decide while the main ones are there.
        assert_eq!(waits_for(&st("ok", vec![win("weekly", 10.0, None), win("weekly_opus", 100.0, Some(5000))], Some(now)), now, 900), None);
        // A reset that has passed counts as 0.
        assert_eq!(waits_for(&st("ok", vec![win("five_hour", 100.0, Some(900))], Some(now)), now, 900), None);
        // Unknown reset, or refused by the vendor: from now on.
        assert_eq!(waits_for(&st("ok", vec![win("weekly", 100.0, None)], Some(now)), now, 900), Some(now));
        assert_eq!(waits_for(&st("rate_limited", vec![win("weekly", 10.0, None)], Some(now)), now, 900), Some(now));
        // A problem or a pause is not waiting.
        assert_eq!(waits_for(&st("auth_error", vec![win("weekly", 100.0, Some(5000))], Some(now)), now, 900), None);
        assert_eq!(waits_for(&st("ok", vec![win("weekly", 100.0, Some(5000))], Some(now)), now + 901, 900), None);
        assert_eq!(waits_for(&State { on: false, ..st("ok", vec![win("weekly", 100.0, Some(5000))], Some(now)) }, now, 900), None);
    }

    #[test]
    fn open_again_needs_a_good_sample_from_after_the_reset() {
        let w = Watch { account_id: "a".into(), created_at: 100, waits_for: 2000 };
        let low = || vec![win("five_hour", 3.0, Some(20000)), win("weekly", 60.0, Some(90000))];
        assert!(!open_again(&st("ok", low(), Some(1999)), &w), "before the reset");
        assert!(open_again(&st("ok", low(), Some(2000)), &w));
        assert!(!open_again(&st("ok", vec![win("five_hour", 100.0, None)], Some(2500)), &w), "still full");
        assert!(!open_again(&st("rate_limited", low(), Some(2500)), &w));
        assert!(!open_again(&st("ok", vec![], Some(2500)), &w));
    }
}
