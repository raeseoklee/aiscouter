//! Whose an account is: shared, or one person's. An admin can change it. The
//! account, its saved login and its history stay as they are; what belonged to
//! the old kind ends, and the people concerned are told.

use crate::alerts::{self, Moved, World};
use crate::audit::{self, Actor};
use crate::people::{self, Person, ACCOUNT};
use crate::registry::{self, Managed};
use crate::{settings, Did};
use rusqlite::{params, Connection};

/// Make `id` the account of `to`, or a shared one (`None`) of the installation
/// or of `group`. One transaction of the caller. The caller has checked that an
/// admin asks and that no login of the account is running.
pub fn change(conn: &Connection, id: &str, to: Option<&str>, group: Option<&str>, by: &Actor, w: &World) -> Did<Managed> {
    let m = registry::live(conn, id)?.ok_or("unknown_account")?;
    let group = group.filter(|_| to.is_none());
    if m.owner.as_deref() == to {
        if to.is_some() || m.group_id.as_deref() == group {
            return Ok(m);
        }
        return to_group(conn, &m, group, by, w);
    }
    if let Some(g) = group {
        people::group_name(conn, g)?;
        if registry::counted_group(conn, g)? >= settings::load(conn)?.group_limit {
            return Err("receiver_limit".into());
        }
    }
    let new: Option<Person> = to.map(|p| people::get(conn, p)).transpose()?;
    if let Some(p) = &new {
        if !p.active {
            return Err("receiver_suspended".into());
        }
        if registry::counted(conn, &p.id)? >= settings::load(conn)?.own_limit {
            return Err("receiver_limit".into());
        }
    }
    let old = m.owner.as_deref().map_or(Ok(None), |o| people::find(conn, o))?;
    conn.execute("UPDATE managed SET owner = ?2, group_id = ?3 WHERE account_id = ?1", params![id, to, group])?;
    // Groups, direct grants, marks and their times are for team accounts.
    people::forget_item(conn, ACCOUNT, id)?;
    alerts::moved(conn, w, id)?;
    // Whether it is collected can depend on the owner.
    registry::bump(conn)?;

    let label = m.label.clone().unwrap_or_else(|| m.account_id.clone());
    for (p, what) in [(&old, if new.is_some() { Moved::ToOther } else { Moved::ToShared }), (&new, Moved::ToYou)] {
        if let Some(p) = p {
            alerts::tell_moved(conn, &p.id, id, &label, what, &by.name, p.id == by.id, w.now)?;
        }
    }
    let name = |p: &Option<Person>| p.as_ref().map(|p| p.name.clone()).unwrap_or_default();
    let gname = group.map(|g| people::group_name(conn, g)).transpose()?.unwrap_or_default();
    let was = m.group_id.as_deref().map(|g| people::group_name(conn, g)).transpose().ok().flatten().unwrap_or_default();
    let (o, n) = (name(&old), name(&new));
    let mut args = vec![label.as_str(), o.as_str(), n.as_str()];
    // Group names only where a group is concerned: a team account of a group, or one that becomes it.
    if !(was.is_empty() && gname.is_empty()) {
        args.extend([was.as_str(), gname.as_str()]);
    }
    audit::add_for(conn, w.now, by, "acct", "account_owner", &args, group.or(m.group_id.as_deref()))?;
    Ok(registry::live(conn, id)?.ok_or("unknown_account")?)
}

/// A team account moves between the installation (`None`) and a group. Who
/// sees it through other groups or directly keeps seeing it; marks stay.
fn to_group(conn: &Connection, m: &Managed, group: Option<&str>, by: &Actor, w: &World) -> Did<Managed> {
    let name = |g: Option<&str>| g.map(|g| people::group_name(conn, g)).transpose();
    let (was, now) = (name(m.group_id.as_deref())?.unwrap_or_default(), name(group)?.unwrap_or_default());
    if let Some(g) = group {
        if registry::counted_group(conn, g)? >= settings::load(conn)?.group_limit {
            return Err("receiver_limit".into());
        }
    }
    conn.execute("UPDATE managed SET group_id = ?2 WHERE account_id = ?1", params![m.account_id, group])?;
    // Another plan of notices covers it from now on.
    alerts::moved(conn, w, &m.account_id)?;
    let label = m.label.clone().unwrap_or_else(|| m.account_id.clone());
    // Entries about either group are seen by its managers.
    for g in [m.group_id.as_deref(), group].into_iter().flatten() {
        audit::add_for(conn, w.now, by, "acct", "account_group", &[&label, &was, &now], Some(g))?;
    }
    Ok(registry::live(conn, &m.account_id)?.ok_or("unknown_account")?)
}
