//! SQLite storage.

use crate::{alerts, audit, inuse, people, registry, settings};
use rusqlite::{params, Connection};
use aiscouter_core::{Account, ResetCredits, Snapshot, Window, STATUS_OK};

/// Which database file in `dir` to use: `aiscouter.db`, unless only the
/// pre-rename `subwatch.db` exists, which is then kept in place (a live WAL
/// database is never copied or moved).
pub fn db_path(dir: &std::path::Path) -> std::path::PathBuf {
    let new = dir.join("aiscouter.db");
    let old = dir.join("subwatch.db");
    if !new.exists() && old.exists() {
        old
    } else {
        new
    }
}

pub fn open(dir: &std::path::Path) -> rusqlite::Result<Connection> {
    std::fs::create_dir_all(dir).map_err(|e| {
        rusqlite::Error::InvalidParameterName(format!("cannot create data dir: {e}"))
    })?;
    let conn = Connection::open(db_path(dir))?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    init(&conn)?;
    Ok(conn)
}

/// Tables that go into a backup, with their columns, for copying one database
/// into another. The first [`BEFORE_PEOPLE`] are all that a backup from before
/// people existed has.
pub const TABLES: [(&str, &str); 22] = [
    ("accounts", "account_id, provider, label, email, plan, status, error, collected_at, agent_version, windows, last_ok_at, updated_at, reset_credits, org, spend"),
    ("samples", "account_id, kind, t, used_percent, resets_at"),
    ("managed", "account_id, provider, label, enabled, created_at, sort, deleted_at, keep_history, delete_ready, purged_at, owner, group_id"),
    ("meta", "key, value"),
    ("people", "id, email, name, role, state, password, created_at, last_seen_at, mail_notices, http_hint_seen"),
    ("people_groups", "id, name, created_at"),
    ("group_people", "group_id, person_id"),
    ("group_items", "group_id, kind, item_id"),
    ("grants", "person_id, kind, item_id"),
    ("monitors", "id, name, token, everything, created_at, used_at"),
    ("monitor_groups", "monitor_id, group_id"),
    ("settings", "key, value"),
    ("use_items", "kind, item_id, enabled, times"),
    ("channels", "id, owner, kind, name, url, allow_private, enabled, created_at, last_at, last_error, plain"),
    ("notice_plans", "owner, value"),
    ("notice_items", "account_id, value"),
    ("usage_state", "account_id, kind, rule, t, used, resets_at, level"),
    ("audit", "id, t, actor, who, kind, action, args, grp"),
    ("shares", "account_id, target"),
    ("group_managers", "group_id, person_id"),
    ("channel_groups", "channel_id, group_id"),
    ("plan_prices", "account_id, amount, currency"),
];
pub const BEFORE_PEOPLE: usize = 4;

/// Tables that belong to this installation and this moment; emptied in a backup
/// and when one is imported.
pub const LOCAL_TABLES: [&str; 12] = ["sessions", "devices", "links", "uses", "usage_events", "incidents", "notices", "outbox", "tokens", "auto_rest", "auto_sessions", "watches"];

/// Create what is missing, all in one transaction. Only adds: a database from
/// before is taken as it is, and the version before still runs on the result.
pub fn init(conn: &Connection) -> rusqlite::Result<()> {
    let tx = rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)?;
    init_in(&tx)?;
    tx.commit()
}

fn init_in(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS accounts (
            account_id TEXT PRIMARY KEY,
            provider TEXT NOT NULL,
            label TEXT,
            email TEXT,
            plan TEXT,
            status TEXT NOT NULL,
            error TEXT,
            collected_at INTEGER NOT NULL,
            agent_version TEXT,
            windows TEXT NOT NULL DEFAULT '[]',
            last_ok_at INTEGER,
            updated_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS samples (
            account_id TEXT NOT NULL,
            kind TEXT NOT NULL,
            t INTEGER NOT NULL,
            used_percent REAL NOT NULL,
            resets_at INTEGER
        );
        CREATE INDEX IF NOT EXISTS samples_t ON samples(t);",
    )?;
    // Columns added after the first release (idempotent; old databases keep working).
    let has_col = |name: &str| -> rusqlite::Result<bool> {
        let n: i64 = conn.query_row(
            "SELECT COUNT(*) FROM pragma_table_info('accounts') WHERE name = ?1",
            [name],
            |r| r.get(0),
        )?;
        Ok(n > 0)
    };
    if !has_col("reset_credits")? {
        conn.execute_batch("ALTER TABLE accounts ADD COLUMN reset_credits TEXT;")?;
    }
    if !has_col("spend")? {
        conn.execute_batch("ALTER TABLE accounts ADD COLUMN spend TEXT;")?;
    }
    // Organization uuid (Claude) or ChatGPT account id (Codex), for matching
    // what somebody's own machine reports ([`crate::inuse::find_login`]).
    if !has_col("org")? {
        conn.execute_batch("ALTER TABLE accounts ADD COLUMN org TEXT;")?;
    }
    // Older databases may hold duplicates; drop them before the unique index.
    let have: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = 'samples_uniq'",
        [],
        |r| r.get(0),
    )?;
    if have == 0 {
        conn.execute_batch(
            "DELETE FROM samples WHERE rowid NOT IN
                 (SELECT MAX(rowid) FROM samples GROUP BY account_id, kind, t);
             DROP INDEX IF EXISTS samples_acc_kind_t;
             CREATE UNIQUE INDEX samples_uniq ON samples(account_id, kind, t);",
        )?;
    }
    crate::share::init(conn)?;
    people::init(conn)?;
    settings::init(conn)?;
    inuse::init(conn)?;
    audit::init(conn)?;
    alerts::init(conn)?;
    crate::watches::init(conn)?;
    crate::report::init(conn)?;
    registry::init(conn)
}

/// Result of [`ingest`].
#[derive(Debug, PartialEq, Eq)]
pub enum Ingested {
    Stored,
    /// The account id exists with a different provider.
    ProviderMismatch,
    /// A new account id would exceed the account cap (open ingest only).
    TooManyAccounts,
    /// The id is not in the registry.
    NotManaged,
    /// The account was deleted; it never comes back through a snapshot.
    Deleted,
}

/// Store a snapshot. `now` is hub time in unix seconds and stamps the samples
/// and `collected_at` (the agent clock is never stored); `resets` holds the
/// parsed `resets_at` of each window (same order as `snap.windows`).
///
/// Only managed accounts are accepted, and their name comes from the registry.
/// With `open` (`AISCOUTER_OPEN_INGEST=1`, the old one-agent-per-account setup)
/// an unknown id is added to the registry and the agent's label is used.
pub fn ingest(
    conn: &mut Connection,
    snap: &Snapshot,
    now: i64,
    resets: &[Option<i64>],
    max_accounts: i64,
    open: bool,
) -> rusqlite::Result<Ingested> {
    let collected = now;
    // A snapshot without windows (failure, or ok-but-empty) keeps the last good
    // ones. An API key without a budget has none, but it has spent something.
    let spend_json = snap.spend.as_ref().filter(|_| snap.status == STATUS_OK).and_then(|s| serde_json::to_string(s).ok());
    let has_data = snap.status == STATUS_OK && (!snap.windows.is_empty() || spend_json.is_some());
    let windows_json = if has_data {
        Some(serde_json::to_string(&snap.windows).unwrap_or_else(|_| "[]".into()))
    } else {
        None
    };
    // Credits follow the windows' rule, except that an ok snapshot without
    // them clears the stored value; failures keep the last good one.
    let is_ok = snap.status == STATUS_OK;
    let credits_json = if is_ok { snap.reset_credits.as_ref().and_then(|c| serde_json::to_string(c).ok()) } else { None };
    let tx = conn.transaction()?;
    let mut label = snap.label.clone();
    match registry::find(&tx, &snap.account_id)? {
        Some(m) if m.deleted_at.is_some() => return Ok(Ingested::Deleted),
        Some(m) if m.provider != snap.provider => return Ok(Ingested::ProviderMismatch),
        Some(m) if !open || label.is_none() => label = m.label,
        Some(_) => {
            tx.execute("UPDATE managed SET label = ?2 WHERE account_id = ?1", params![snap.account_id, label])?;
        }
        None if !open => return Ok(Ingested::NotManaged),
        None => {
            if registry::live_count(&tx)? >= max_accounts {
                return Ok(Ingested::TooManyAccounts);
            }
            registry::insert(&tx, &snap.account_id, &snap.provider, label.as_deref(), now)?;
        }
    }
    tx.execute(
        "INSERT INTO accounts (account_id, provider, label, email, plan, status, error,
             collected_at, agent_version, windows, last_ok_at, updated_at, reset_credits, org, spend)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, COALESCE(?10, '[]'), ?11, ?12, ?14, ?15, ?16)
         ON CONFLICT(account_id) DO UPDATE SET
             provider = excluded.provider,
             label = COALESCE(excluded.label, label),
             email = COALESCE(excluded.email, email),
             plan = COALESCE(excluded.plan, plan),
             status = excluded.status,
             error = excluded.error,
             collected_at = excluded.collected_at,
             agent_version = excluded.agent_version,
             windows = COALESCE(?10, windows),
             last_ok_at = COALESCE(excluded.last_ok_at, last_ok_at),
             updated_at = excluded.updated_at,
             reset_credits = CASE WHEN ?13 THEN ?14 ELSE reset_credits END,
             org = COALESCE(excluded.org, org),
             spend = COALESCE(excluded.spend, spend)",
        params![
            snap.account_id,
            snap.provider,
            label,
            snap.email,
            snap.plan,
            snap.status,
            snap.error,
            collected,
            snap.agent_version,
            windows_json,
            if has_data { Some(collected) } else { None },
            now,
            is_ok,
            credits_json,
            snap.org,
            spend_json
        ],
    )?;
    if has_data {
        let mut st = tx.prepare(
            "INSERT OR REPLACE INTO samples (account_id, kind, t, used_percent, resets_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for (w, r) in snap.windows.iter().zip(resets) {
            st.execute(params![snap.account_id, w.kind, collected, w.used_percent, r])?;
        }
    }
    tx.commit()?;
    Ok(Ingested::Stored)
}

/// Managed accounts with their last snapshot. One that has not reported yet is
/// listed as not logged in (a mock account needs no login).
pub fn list_accounts(
    conn: &Connection,
    now: i64,
    stale_after: i64,
    fmt: impl Fn(i64) -> String,
) -> rusqlite::Result<Vec<Account>> {
    let mut st = conn.prepare(&format!(
        "SELECT m.account_id, m.provider, m.label, a.email, a.plan,
                COALESCE(a.status, CASE m.provider WHEN 'mock' THEN 'ok' ELSE 'auth_error' END),
                CASE WHEN a.account_id IS NULL AND m.provider <> 'mock' THEN 'not logged in yet' ELSE a.error END,
                COALESCE(a.collected_at, m.created_at), a.agent_version, COALESCE(a.windows, '[]'),
                a.last_ok_at, COALESCE(a.updated_at, m.created_at), a.reset_credits, {}, a.spend
         FROM managed m LEFT JOIN accounts a ON a.account_id = m.account_id
         WHERE m.deleted_at IS NULL ORDER BY m.sort, m.account_id",
        registry::COLLECTS
    ))?;
    let rows = st.query_map([], |r| {
        let windows: String = r.get(9)?;
        let collected: i64 = r.get(7)?;
        let last_ok: Option<i64> = r.get(10)?;
        let updated: i64 = r.get(11)?;
        let credits: Option<String> = r.get(12)?;
        let enabled: bool = r.get(13)?;
        let reset_credits = credits.and_then(|j| serde_json::from_str::<ResetCredits>(&j).ok()).map(|mut c| {
            // Expiries already past are not served.
            c.expires_at.retain(|e| {
                time::OffsetDateTime::parse(e, &time::format_description::well_known::Rfc3339)
                    .map(|d| d.unix_timestamp() > now)
                    .unwrap_or(false)
            });
            c
        });
        Ok(Account {
            snapshot: Snapshot {
                account_id: r.get(0)?,
                provider: r.get(1)?,
                label: r.get(2)?,
                email: r.get(3)?,
                plan: r.get(4)?,
                status: r.get(5)?,
                error: r.get(6)?,
                collected_at: fmt(collected),
                agent_version: r.get(8)?,
                instance: None,
                windows: serde_json::from_str::<Vec<Window>>(&windows).unwrap_or_default(),
                reset_credits,
                spend: r.get::<_, Option<String>>(14)?.and_then(|j| serde_json::from_str(&j).ok()),
                org: None,
            },
            last_ok_at: last_ok.map(&fmt),
            // A paused account is expected to be silent.
            stale: enabled && now - updated > stale_after,
            login_state: None,
            enabled,
        })
    })?;
    rows.collect()
}

/// Remove an account completely, without a trace that would stop it from
/// being added again (open ingest only).
pub fn erase_account(conn: &mut Connection, id: &str) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    for t in ["samples", "accounts", "managed"] {
        tx.execute(&format!("DELETE FROM {t} WHERE account_id = ?1"), [id])?;
    }
    people::forget_item(&tx, people::ACCOUNT, id)?;
    crate::watches::forget_account(&tx, id)?;
    crate::report::set_price(&tx, id, None)?;
    tx.commit()
}

pub fn prune(conn: &Connection, before: i64) -> rusqlite::Result<usize> {
    conn.execute("DELETE FROM samples WHERE t < ?1", [before])
}

/// `(bucket_start, max used_percent, resets_at of that max row)`.
pub fn history(
    conn: &Connection,
    id: &str,
    kind: &str,
    from: i64,
    to: i64,
    bucket: i64,
) -> rusqlite::Result<Vec<(i64, f64, Option<i64>)>> {
    let mut st = conn.prepare(
        "SELECT (t / ?1) * ?1 AS b, MAX(used_percent), resets_at
         FROM samples WHERE account_id = ?2 AND kind = ?3 AND t >= ?4 AND t <= ?5
         GROUP BY b ORDER BY b",
    )?;
    let rows = st.query_map(params![bucket, id, kind, from, to], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?))
    })?;
    rows.collect()
}

/// `(t, used_percent, resets_at)` ordered by time.
pub type SampleSeries = Vec<(i64, f64, Option<i64>)>;

/// Samples for stats: per `(account_id, kind)`, ordered by time, including the
/// last sample before `start` as baseline. Also returns in-week row counts.
pub fn week_samples(
    conn: &Connection,
    start: i64,
    end: i64,
    kinds: [&str; 2],
) -> rusqlite::Result<Vec<(String, String, SampleSeries)>> {
    use std::collections::BTreeMap;
    let mut map: BTreeMap<(String, String), SampleSeries> = BTreeMap::new();
    let mut base = conn.prepare(
        "SELECT s.account_id, s.kind, s.t, s.used_percent, s.resets_at FROM samples s
         WHERE s.kind IN (?1, ?2) AND s.t = (
             SELECT MAX(t) FROM samples WHERE account_id = s.account_id AND kind = s.kind AND t < ?3)",
    )?;
    let rows = base.query_map(params![kinds[0], kinds[1], start], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, f64>(3)?, r.get::<_, Option<i64>>(4)?))
    })?;
    for row in rows {
        let (a, k, t, v, rs) = row?;
        let e = map.entry((a, k)).or_default();
        if e.last().map(|x| x.0 != t).unwrap_or(true) {
            e.push((t, v, rs));
        }
    }
    let mut st = conn.prepare(
        "SELECT account_id, kind, t, used_percent, resets_at FROM samples
         WHERE kind IN (?1, ?2) AND t >= ?3 AND t < ?4 ORDER BY account_id, kind, t",
    )?;
    let rows = st.query_map(params![kinds[0], kinds[1], start, end], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, f64>(3)?, r.get::<_, Option<i64>>(4)?))
    })?;
    for row in rows {
        let (a, k, t, v, rs) = row?;
        map.entry((a, k)).or_default().push((t, v, rs));
    }
    Ok(map.into_iter().map(|((a, k), v)| (a, k, v)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copied_columns_are_complete() {
        let c = Connection::open_in_memory().unwrap();
        init(&c).unwrap();
        for (t, cols) in TABLES {
            let mut st = c.prepare(&format!("SELECT name FROM pragma_table_info('{t}')")).unwrap();
            let mut have: Vec<String> = st.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
            let mut want: Vec<String> = cols.split(", ").map(str::to_string).collect();
            have.sort();
            want.sort();
            assert_eq!(have, want, "{t}");
        }
        let n: i64 = c.query_row("SELECT COUNT(*) FROM sqlite_master WHERE type = 'table'", [], |r| r.get(0)).unwrap();
        assert_eq!(n as usize, TABLES.len() + LOCAL_TABLES.len());
        for t in LOCAL_TABLES {
            c.execute(&format!("DELETE FROM {t}"), []).unwrap();
        }
    }

    fn tmpdir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("aiscouter-db-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn db_file_selection() {
        let d = tmpdir("none");
        assert_eq!(db_path(&d), d.join("aiscouter.db"), "fresh dir uses the new name");
        std::fs::write(d.join("subwatch.db"), b"").unwrap();
        assert_eq!(db_path(&d), d.join("subwatch.db"), "old file only: keep using it");
        std::fs::write(d.join("aiscouter.db"), b"").unwrap();
        assert_eq!(db_path(&d), d.join("aiscouter.db"), "both present: prefer the new one");
        std::fs::remove_file(d.join("subwatch.db")).unwrap();
        assert_eq!(db_path(&d), d.join("aiscouter.db"), "new only");
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn ok_snapshot_without_five_hour_drops_the_old_window() {
        let d = tmpdir("drop5");
        let mut conn = open(&d).unwrap();
        let win = |k: &str, u: f64| Window { kind: k.into(), label: String::new(), used_percent: u, resets_at: None };
        let snap = |ws: Vec<Window>| Snapshot {
            account_id: "c1".into(),
            provider: "claude".into(),
            label: None,
            email: None,
            plan: None,
            status: STATUS_OK.into(),
            error: None,
            collected_at: "2026-12-16T00:00:00Z".into(),
            agent_version: None,
            instance: None,
            windows: ws,
            reset_credits: None,
            spend: None,
            org: None,
        };
        let kinds = |c: &Connection| list_accounts(c, 200, 600, |t| t.to_string()).unwrap()[0].snapshot.windows.iter().map(|w| w.kind.clone()).collect::<Vec<_>>();
        let s1 = snap(vec![win("five_hour", 0.0), win("weekly", 10.0)]);
        ingest(&mut conn, &s1, 100, &[None, None], 10, true).unwrap();
        assert_eq!(kinds(&conn), vec!["five_hour", "weekly"]);
        let s2 = snap(vec![win("weekly", 11.0)]);
        ingest(&mut conn, &s2, 200, &[None], 10, true).unwrap();
        assert_eq!(kinds(&conn), vec!["weekly"]);
        drop(conn);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn old_database_gets_the_credits_column_once() {
        let d = tmpdir("migrate");
        {
            // The schema before reset_credits existed, with a row in it.
            let c = Connection::open(d.join("aiscouter.db")).unwrap();
            c.execute_batch(
                "CREATE TABLE accounts (account_id TEXT PRIMARY KEY, provider TEXT NOT NULL, label TEXT,
                    email TEXT, plan TEXT, status TEXT NOT NULL, error TEXT, collected_at INTEGER NOT NULL,
                    agent_version TEXT, windows TEXT NOT NULL DEFAULT '[]', last_ok_at INTEGER, updated_at INTEGER NOT NULL);
                 INSERT INTO accounts (account_id, provider, status, collected_at, windows, updated_at)
                    VALUES ('old', 'codex', 'ok', 5, '[]', 5);",
            )
            .unwrap();
        }
        for _ in 0..2 {
            let conn = open(&d).unwrap();
            let a = list_accounts(&conn, 10, 600, |t| t.to_string()).unwrap();
            assert_eq!(a.len(), 1);
            assert_eq!(a[0].snapshot.reset_credits, None);
        }
        let mut conn = open(&d).unwrap();
        let mut snap = Snapshot {
            account_id: "old".into(),
            provider: "codex".into(),
            label: None,
            email: None,
            plan: None,
            status: STATUS_OK.into(),
            error: None,
            collected_at: String::new(),
            agent_version: None,
            instance: None,
            windows: vec![],
            reset_credits: Some(ResetCredits { available: 1, expires_at: vec!["1970-01-01T01:00:00Z".into()] }),
            spend: None,
            org: None,
        };
        ingest(&mut conn, &snap, 100, &[], 10, true).unwrap();
        let got = list_accounts(&conn, 100, 600, |t| t.to_string()).unwrap();
        assert_eq!(got[0].snapshot.reset_credits.as_ref().unwrap().expires_at.len(), 1);
        let later = list_accounts(&conn, 4000, 600, |t| t.to_string()).unwrap();
        assert!(later[0].snapshot.reset_credits.as_ref().unwrap().expires_at.is_empty(), "past expiry not served");
        snap.status = "error".into();
        snap.reset_credits = None;
        ingest(&mut conn, &snap, 200, &[], 10, true).unwrap();
        assert_eq!(list_accounts(&conn, 100, 600, |t| t.to_string()).unwrap()[0].snapshot.reset_credits.as_ref().unwrap().available, 1);
        snap.status = STATUS_OK.into();
        ingest(&mut conn, &snap, 300, &[], 10, true).unwrap();
        assert_eq!(list_accounts(&conn, 100, 600, |t| t.to_string()).unwrap()[0].snapshot.reset_credits, None);
        drop(conn);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn open_keeps_old_database_in_place() {
        let d = tmpdir("open");
        drop(Connection::open(d.join("subwatch.db")).unwrap());
        let conn = open(&d).unwrap();
        drop(conn);
        assert!(!d.join("aiscouter.db").exists(), "no new file next to the old one");
        assert!(d.join("subwatch.db").exists());
        std::fs::remove_dir_all(&d).ok();
    }
}
