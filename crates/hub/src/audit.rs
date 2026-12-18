//! What was changed by whom. Never holds a password, token or webhook address.

use rusqlite::{params, Connection};
use serde::Serialize;

/// Who did it. `id` is empty for the common login password and the tools.
#[derive(Debug, Clone, Default)]
pub struct Actor {
    pub id: String,
    pub name: String,
}

pub const KINDS: [&str; 4] = ["signin", "perm", "acct", "system"];
pub const MAX_PAGE: i64 = 200;

pub fn init(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS audit (
            id INTEGER PRIMARY KEY, t INTEGER NOT NULL, actor TEXT NOT NULL, who TEXT NOT NULL,
            kind TEXT NOT NULL, action TEXT NOT NULL, args TEXT NOT NULL DEFAULT '[]');
         CREATE INDEX IF NOT EXISTS audit_t ON audit(t);",
    )?;
    // The group an entry is about, for the managers of that group.
    let have: i64 = conn.query_row("SELECT COUNT(*) FROM pragma_table_info('audit') WHERE name = 'grp'", [], |r| r.get(0))?;
    if have == 0 {
        conn.execute_batch("ALTER TABLE audit ADD COLUMN grp TEXT;")?;
    }
    conn.execute_batch("CREATE INDEX IF NOT EXISTS audit_grp ON audit(grp, id) WHERE grp IS NOT NULL;")
}

pub fn add(conn: &Connection, now: i64, by: &Actor, kind: &str, action: &str, args: &[&str]) -> rusqlite::Result<()> {
    add_for(conn, now, by, kind, action, args, None)
}

/// The same, about something of `group`: its managers see the entry too.
pub fn add_for(conn: &Connection, now: i64, by: &Actor, kind: &str, action: &str, args: &[&str], group: Option<&str>) -> rusqlite::Result<()> {
    debug_assert!(KINDS.contains(&kind));
    let args = serde_json::to_string(args).unwrap_or_else(|_| "[]".into());
    conn.execute("INSERT INTO audit (t, actor, who, kind, action, args, grp) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)", params![now, by.id, by.name, kind, action, args, group])?;
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct Entry {
    pub id: i64,
    pub at: String,
    pub actor_id: Option<String>,
    /// Name at the time.
    pub who: String,
    pub kind: String,
    pub action: String,
    pub args: Vec<String>,
}

/// Newest first; `before` is the id to continue from.
pub fn list(conn: &Connection, kind: Option<&str>, before: Option<i64>, limit: i64) -> rusqlite::Result<Vec<Entry>> {
    list_for(conn, kind, before, limit, None)
}

/// `group`: only the entries about that group.
pub fn list_for(conn: &Connection, kind: Option<&str>, before: Option<i64>, limit: i64, group: Option<&str>) -> rusqlite::Result<Vec<Entry>> {
    let mut st = conn.prepare(
        "SELECT id, t, actor, who, kind, action, args FROM audit
         WHERE (?1 IS NULL OR kind = ?1) AND id < ?2 AND (?4 IS NULL OR grp = ?4) ORDER BY id DESC LIMIT ?3",
    )?;
    let rows = st.query_map(params![kind, before.unwrap_or(i64::MAX), limit.clamp(1, MAX_PAGE), group], |r| {
        Ok(Entry {
            id: r.get(0)?,
            at: crate::fmt_ts(r.get(1)?),
            actor_id: Some(r.get::<_, String>(2)?).filter(|s| !s.is_empty()),
            who: r.get(3)?,
            kind: r.get(4)?,
            action: r.get(5)?,
            args: serde_json::from_str(&r.get::<_, String>(6)?).unwrap_or_default(),
        })
    })?;
    rows.collect()
}

pub fn prune(conn: &Connection, before: i64) -> rusqlite::Result<usize> {
    conn.execute("DELETE FROM audit WHERE t < ?1", [before])
}
