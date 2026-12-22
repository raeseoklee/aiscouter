//! A person lets others look at the state of an account of their own: groups
//! they belong to, or everybody. That gives the view and nothing else. The
//! account stays theirs, and the login is never part of it.

use crate::people::{Person, ACCOUNT};
use crate::registry::{self, Managed};
use crate::{settings, Did};
use rusqlite::{params, Connection};
use std::collections::{BTreeMap, HashMap};

/// Target that means all active people. (Ids of groups begin with `g-`.)
const ALL: &str = "*";

/// Who sees whose account this way, the one definition of it: `(person_id,
/// item_id, target)`. A suspended owner's accounts are not shown to others, and
/// a group only counts as long as its owner may share with it: as a member or
/// as an admin. (Leaving ends the share too; this does not depend on it.)
pub(crate) const SHOWN: &str = "(SELECT v.id AS person_id, m.account_id AS item_id, s.target AS target
    FROM shares s JOIN managed m ON m.account_id = s.account_id AND m.deleted_at IS NULL
    JOIN people o ON o.id = m.owner AND o.state = 'active'
    JOIN people v ON v.id <> o.id AND v.state = 'active'
    WHERE s.target = '*' OR EXISTS(SELECT 1 FROM group_people g WHERE g.group_id = s.target AND g.person_id = v.id)
        AND (o.role = 'admin' OR EXISTS(SELECT 1 FROM group_people h WHERE h.group_id = s.target AND h.person_id = o.id)))";

pub fn init(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("CREATE TABLE IF NOT EXISTS shares (account_id TEXT NOT NULL, target TEXT NOT NULL, PRIMARY KEY (account_id, target));")
}

/// With whom an account is shared. Nobody: the default.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sharing {
    pub all: bool,
    pub groups: Vec<String>,
}

impl Sharing {
    pub fn is_private(&self) -> bool {
        !self.all && self.groups.is_empty()
    }
    /// Nobody in `self` who is not in `other`.
    fn within(&self, other: &Sharing) -> bool {
        (!self.all || other.all) && self.groups.iter().all(|g| other.groups.contains(g))
    }
}

pub fn every(conn: &Connection) -> rusqlite::Result<HashMap<String, Sharing>> {
    let mut out: HashMap<String, Sharing> = HashMap::new();
    let mut st = conn.prepare("SELECT account_id, target FROM shares ORDER BY target")?;
    for row in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (id, t) = row?;
        let s = out.entry(id).or_default();
        if t == ALL { s.all = true } else { s.groups.push(t) }
    }
    Ok(out)
}

pub fn of(conn: &Connection, id: &str) -> rusqlite::Result<Sharing> {
    Ok(every(conn)?.remove(id).unwrap_or_default())
}

/// What `person` sees this way, and why: names of groups, `None` = everybody.
pub fn given(conn: &Connection, person: &str) -> rusqlite::Result<BTreeMap<String, Vec<Option<String>>>> {
    let mut out: BTreeMap<String, Vec<Option<String>>> = BTreeMap::new();
    let mut st = conn.prepare(&format!("SELECT x.item_id, g.name FROM {SHOWN} x LEFT JOIN people_groups g ON g.id = x.target WHERE x.person_id = ?1 ORDER BY 1, 2"))?;
    for row in st.query_map([person], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)))? {
        let (id, g) = row?;
        out.entry(id).or_default().push(g);
    }
    Ok(out)
}

/// Groups a person may share with: their own, for an admin any. `(id, name)`.
pub fn choices(conn: &Connection, p: &Person) -> rusqlite::Result<Vec<(String, String)>> {
    conn.prepare("SELECT id, name FROM people_groups g WHERE ?2 OR EXISTS(SELECT 1 FROM group_people m WHERE m.group_id = g.id AND m.person_id = ?1) ORDER BY created_at, id")?
        .query_map(params![p.id, p.admin], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect()
}

/// `by` decides about the live account `m`. Its owner chooses freely among
/// what they may; an admin can only take away. True if that changed something.
pub fn set(conn: &Connection, by: &Person, m: &Managed, want: &Sharing) -> Did<bool> {
    let Some(owner) = &m.owner else { return Err("not_allowed".into()) };
    let old = of(conn, &m.account_id)?;
    if *owner == by.id {
        if want.all && !settings::load(conn)?.share_with_all {
            return Err("share_all_off".into());
        }
        let may = choices(conn, by)?;
        if want.groups.iter().any(|g| !may.iter().any(|c| c.0 == *g)) {
            return Err("unknown_group".into());
        }
    } else if !by.admin {
        return Err("forbidden".into());
    } else if !want.within(&old) {
        return Err("not_allowed".into());
    }
    conn.execute("DELETE FROM shares WHERE account_id = ?1", [&m.account_id])?;
    for t in want.all.then_some(ALL).into_iter().chain(want.groups.iter().map(String::as_str)) {
        conn.execute("INSERT OR IGNORE INTO shares (account_id, target) VALUES (?1, ?2)", [m.account_id.as_str(), t])?;
    }
    settle(conn)?;
    Ok(of(conn, &m.account_id)? != old)
}

pub fn forget(conn: &Connection, id: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM shares WHERE account_id = ?1", [id]).map(|_| ())
}

/// Sharing with a group ends when the owner leaves it. An admin who becomes a
/// user keeps only the groups they belong to. Call it after such a change.
pub fn left(conn: &Connection, person: &str, group: Option<&str>) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM shares WHERE target <> '*' AND (?2 IS NULL OR target = ?2)
            AND account_id IN (SELECT account_id FROM managed WHERE owner = ?1)
            AND NOT EXISTS(SELECT 1 FROM group_people g WHERE g.group_id = target AND g.person_id = ?1)",
        params![person, group],
    )?;
    settle(conn)
}

pub fn group_gone(conn: &Connection, group: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM shares WHERE target = ?1", [group])?;
    settle(conn)
}

pub fn end_all(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM shares WHERE target = ?1", [ALL])?;
    settle(conn)
}

/// "In use" marks on people's own accounts end for everybody who does not see
/// the account any more, and altogether once nobody else does: they would come
/// back if it was shared again.
fn settle(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute(
        &format!(
            "DELETE FROM uses WHERE kind = 'account' AND EXISTS(SELECT 1 FROM managed m WHERE m.account_id = item_id AND m.owner IS NOT NULL
                AND (NOT EXISTS(SELECT 1 FROM shares s WHERE s.account_id = m.account_id)
                  OR (m.owner <> uses.person_id AND NOT EXISTS(SELECT 1 FROM people p WHERE p.id = uses.person_id AND p.role = 'admin')
                      AND NOT EXISTS(SELECT 1 FROM {SHOWN} x WHERE x.person_id = uses.person_id AND x.item_id = m.account_id))))"
        ),
        [],
    )
    .map(|_| ())
}

/// Name of a live item that can carry the "in use" mark: a team account, or
/// a person's own that others see.
pub fn markable(conn: &Connection, kind: &str, id: &str) -> Did<String> {
    if kind != ACCOUNT {
        return Err("unknown_item".into());
    }
    let m = registry::live(conn, id)?.ok_or("unknown_item")?;
    // An API key serves programs, all at the same time: nobody is "on" it.
    if (m.owner.is_some() && of(conn, id)?.is_private()) || aiscouter_core::provider::metered(&m.provider) {
        return Err("unknown_item".into());
    }
    Ok(m.label.unwrap_or(m.account_id))
}
