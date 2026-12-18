//! What the managers of a group do with it (`/api/v1/team/*`). Its accounts
//! are managed through `/manage` and `/login` like any other ones, decided by
//! [`Sight`](aiscouter_hub::access::Sight); here are its members, invites,
//! notices and the part of the log about it. Admins may use these routes too.

use crate::gate::{act, failed, read, refuse, Caller};
use crate::people_api::{body, done, invite_json, invited, load_settings, myself, ok, Reply};
use crate::*;
use aiscouter_hub::alerts::{self, Plan};
use aiscouter_hub::people::{self, Person};
use aiscouter_hub::{audit, registry, settings, Did};
use axum::Extension;
use serde_json::{json, Value};

/// Refused unless the requester manages the group (or is an admin).
fn manages(c: &Caller, group: &str) -> Result<(), Response> {
    if c.sight.manages_group(group) { Ok(()) } else { Err(refuse("forbidden")) }
}

/// The same question inside the change: whoever lost the role in the meantime
/// changes nothing.
fn still_manages(conn: &Connection, c: &Caller, group: &str) -> Did<String> {
    let name = people::group_name(conn, group)?;
    let Some(p) = c.person() else { return Err("forbidden".into()) };
    if p.admin || people::managed_by(conn, &p.id)?.iter().any(|g| g.0 == group) { Ok(name) } else { Err("forbidden".into()) }
}

/// The groups the requester manages: all of them for an admin.
pub async fn list(State(st): State<AppState>, Extension(c): Extension<Caller>) -> Reply {
    let me = myself(&c)?;
    ok(read(&st, move |c| {
        let limit = settings::load(c)?.group_limit;
        let mine: Vec<String> = people::managed_by(c, &me.id)?.into_iter().map(|g| g.0).collect();
        let list: Vec<Value> = people::groups(c)?
            .iter()
            .filter(|g| me.admin || mine.contains(&g.id))
            .map(|g| json!({ "id": g.id, "name": g.name, "members": g.people.len(), "accounts": g.owned.len(), "limit": limit }))
            .collect();
        Ok(json!({ "groups": list }))
    })
    .await?)
}

/// Group changes (adding and taking out people) one manager may make in an hour.
pub const MEMBER_CHANGES_PER_HOUR: usize = 30;
/// Invites one manager may create in an hour.
pub const INVITES_PER_HOUR: usize = 10;

/// A member as the requester may see them. A manager gets the name, the state
/// and the role in the group; addresses and last visits are for admins only,
/// so that adding somebody to a group never discloses them.
fn member_json(p: &Person, manager: bool, admin: bool) -> Value {
    if admin {
        json!({ "id": p.id, "name": p.name, "email": p.email, "state": p.state(), "manager": manager, "last_seen_at": p.last_seen_at.map(fmt_ts) })
    } else {
        json!({ "id": p.id, "name": p.name, "state": p.state(), "manager": manager })
    }
}

/// Refused when a manager (not an admin) did this too often in the last hour.
fn paced(st: &AppState, c: &Caller, what: &str, max: usize) -> Result<(), Response> {
    if c.is_admin() || st.sends.allow(&format!("team-{what}:{}", c.person().map(|p| p.id.as_str()).unwrap_or("")), max, Instant::now()) { Ok(()) } else { Err(refuse("too_many_changes")) }
}

/// One group: its members, who could join (by name only), open invites into
/// it, the channels its notices may use, and its limit.
pub async fn one(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>) -> Reply {
    manages(&c, &id)?;
    let (admin, who) = (c.is_admin(), c.clone());
    ok(read(&st, move |c| {
        let name = people::group_name(c, &id)?;
        let groups = people::groups(c)?;
        // The requester's groups: invites and candidates name only these.
        let mine: Vec<&people::Group> = match managed_now(c, &who)? {
            Some(m) => groups.iter().filter(|g| m.contains(&g.id)).collect(),
            None => groups.iter().collect(),
        };
        let g = groups.iter().find(|g| g.id == id).ok_or("unknown_group")?;
        let all = people::all(c)?;
        let members: Vec<Value> = all.iter().filter(|p| g.people.contains(&p.id)).map(|p| member_json(p, g.managers.contains(&p.id), admin)).collect();
        // People outside the group: their names, for adding them, and nothing else.
        // `in`: which of the requester's other groups they are in already.
        let candidates: Vec<Value> = all
            .iter()
            .filter(|p| p.active && !p.admin && !g.people.contains(&p.id))
            .map(|p| json!({ "id": p.id, "name": p.name, "in": mine.iter().filter(|x| x.people.contains(&p.id)).map(|x| &x.id).collect::<Vec<_>>() }))
            .collect();
        let invites: Vec<Value> = people::group_invites(c, &id)?
            .iter()
            .map(|l| {
                let shown: Vec<&&people::Group> = mine.iter().filter(|x| l.groups.contains(&x.id)).collect();
                let mut v = invite_json(l);
                v["groups"] = json!(shown.iter().map(|x| &x.id).collect::<Vec<_>>());
                v["group_names"] = json!(shown.iter().map(|x| &x.name).collect::<Vec<_>>());
                // Whether the requester may renew it: it puts into their groups only.
                v["all_mine"] = json!(shown.len() == l.groups.len());
                v
            })
            .collect();
        let channels: Vec<Value> = alerts::channels(c, &id)?.iter().map(|ch| json!({ "id": ch.id, "name": ch.name, "kind": ch.kind, "enabled": ch.enabled })).collect();
        let set = settings::load(c)?;
        Ok(json!({
            "id": id, "name": name, "members": members, "candidates": candidates,
            "invites": invites,
            "channels": channels, "accounts": &g.owned, "counted": registry::counted_group(c, &id)?, "limit": set.group_limit, "mail": set.smtp.is_some(),
        }))
    })
    .await?)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Member {
    person_id: String,
    member: bool,
}

/// The groups of a request: at least one, each once, and every one managed by
/// the requester; otherwise the whole request is refused.
fn chosen(c: &Caller, groups: &[String]) -> Result<Vec<String>, Response> {
    let mut out: Vec<String> = vec![];
    for g in groups {
        if !out.contains(g) {
            out.push(g.clone());
        }
    }
    if out.is_empty() {
        return Err(refuse("no_groups"));
    }
    if out.len() > 100 {
        return Err(refuse("too_many"));
    }
    for g in &out {
        manages(c, g)?;
    }
    Ok(out)
}

/// The groups the requester manages right now, inside the change; `None` for
/// an admin, who manages all of them.
fn managed_now(conn: &Connection, c: &Caller) -> Did<Option<Vec<String>>> {
    let Some(p) = c.person() else { return Err("forbidden".into()) };
    if p.admin {
        return Ok(None);
    }
    Ok(Some(people::managed_by(conn, &p.id)?.into_iter().map(|g| g.0).collect()))
}

/// Put a person who already exists into each of `groups` (all managed by the
/// requester), or take a member out of one. A manager takes out neither
/// admins nor other managers; only admins do that.
async fn members(st: &AppState, c: &Caller, groups: Vec<String>, person: String, member: bool) -> Reply {
    if !c.is_admin() && !st.sends.allow_many(&format!("team-member:{}", c.person().map(|p| p.id.as_str()).unwrap_or("")), groups.len(), MEMBER_CHANGES_PER_HOUR, Instant::now()) {
        return Err(refuse("too_many_changes"));
    }
    let (who, by) = (c.clone(), c.actor());
    act(st, c, move |c, now| {
        let p = people::get(c, &person)?;
        for id in &groups {
            let g = still_manages(c, &who, id)?;
            if !who.is_admin() {
                let manager = people::managers_of(c, id)?.contains(&p.id);
                if p.admin || (!member && manager) || (member && !p.active) {
                    return Err("not_allowed".into());
                }
            }
            if people::group_person(c, id, &p.id, member)? {
                audit::add_for(c, now, &by, "perm", if member { "group_add" } else { "group_remove" }, &[&g, &p.name], Some(id))?;
            }
        }
        Ok(())
    })
    .await?;
    done()
}

pub async fn person(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>, b: Bytes) -> Reply {
    let b: Member = body(&b)?;
    manages(&c, &id)?;
    members(&st, &c, vec![id], b.person_id, b.member).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Members {
    person_id: String,
    groups: Vec<String>,
}

/// Put a person who already exists into several of one's groups at once.
pub async fn people_add(State(st): State<AppState>, Extension(c): Extension<Caller>, b: Bytes) -> Reply {
    let b: Members = body(&b)?;
    myself(&c)?;
    let groups = chosen(&c, &b.groups)?;
    members(&st, &c, groups, b.person_id, true).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Invite {
    email: String,
    /// Only `user` is possible here.
    #[serde(default)]
    role: Option<String>,
    #[serde(default)]
    send_mail: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Invites {
    email: String,
    groups: Vec<String>,
    /// Only `user` is possible here.
    #[serde(default)]
    role: Option<String>,
    #[serde(default)]
    send_mail: bool,
}

/// An invite that puts the new person into each of `groups`, as a user. Every
/// group is checked now, and again when the invite is accepted.
async fn invite_into(st: &AppState, c: &Caller, groups: Vec<String>, email: &str, role: Option<&str>, send_mail: bool) -> Reply {
    let me = myself(c)?;
    if people::parse_role(role.unwrap_or("user")).map_err(failed)? {
        return Err(refuse("not_allowed"));
    }
    let email = people::clean_email(email).map_err(failed)?;
    let set = load_settings(st).await?;
    if send_mail && set.smtp.is_none() {
        return Err(refuse("no_smtp"));
    }
    paced(st, c, "invite", INVITES_PER_HOUR)?;
    let (who, by) = (c.clone(), c.actor());
    let (l, t, names) = act(st, c, move |c, now| {
        let names = groups.iter().map(|g| still_manages(c, &who, g)).collect::<Did<Vec<String>>>()?;
        // A manager does not learn whether an address is registered or
        // invited already: both answer the same.
        let (l, t) = people::invite(c, &me, &email, false, &groups, now).map_err(|e| match e.code() {
            "email_taken" | "already_invited" if !who.is_admin() => "invite_refused".into(),
            _ => e,
        })?;
        for (g, n) in groups.iter().zip(&names) {
            audit::add_for(c, now, &by, "perm", "invite_group", &[&email, n], Some(g))?;
        }
        Ok((l, t, names))
    })
    .await?;
    invited(st, c, l, t, send_mail, &set, names).await
}

/// Into this group only.
pub async fn invite(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>, b: Bytes) -> Reply {
    let b: Invite = body(&b)?;
    manages(&c, &id)?;
    invite_into(&st, &c, vec![id], &b.email, b.role.as_deref(), b.send_mail).await
}

/// Into several of one's groups.
pub async fn invites(State(st): State<AppState>, Extension(c): Extension<Caller>, b: Bytes) -> Reply {
    let b: Invites = body(&b)?;
    myself(&c)?;
    let groups = chosen(&c, &b.groups)?;
    invite_into(&st, &c, groups, &b.email, b.role.as_deref(), b.send_mail).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SendMail {
    #[serde(default)]
    send_mail: bool,
}

/// An open invite into this group (among others).
fn group_invite(conn: &Connection, group: &str, id: &str) -> Did<people::Link> {
    people::group_invites(conn, group)?.into_iter().find(|l| l.id == id).ok_or("unknown_invite".into())
}

/// A new link for an invite: only for who manages every group it puts into,
/// since the invite then counts as theirs.
pub async fn invite_renew(State(st): State<AppState>, Extension(c): Extension<Caller>, Path((id, inv)): Path<(String, String)>, b: Bytes) -> Reply {
    let (b, me): (SendMail, _) = (body(&b)?, myself(&c)?);
    manages(&c, &id)?;
    let set = load_settings(&st).await?;
    if b.send_mail && set.smtp.is_none() {
        return Err(refuse("no_smtp"));
    }
    let (who, by) = (c.clone(), c.actor());
    let (l, t, names) = act(&st, &c, move |c, now| {
        still_manages(c, &who, &id)?;
        let l = group_invite(c, &id, &inv)?;
        if let Some(mine) = managed_now(c, &who)? {
            if !l.groups.iter().all(|g| mine.contains(g)) {
                return Err("not_allowed".into());
            }
        }
        let names = l.groups.iter().map(|g| people::group_name(c, g)).collect::<Did<Vec<String>>>()?;
        let (l, t) = people::renew_invite(c, &me, &inv, now)?;
        audit::add_for(c, now, &by, "perm", "invite_renew", &[&l.email], Some(&id))?;
        Ok((l, t, names))
    })
    .await?;
    invited(&st, &c, l, t, b.send_mail, &set, names).await
}

/// Cancel an invite. One that also puts into groups the requester does not
/// manage only loses the requester's groups.
pub async fn invite_drop(State(st): State<AppState>, Extension(c): Extension<Caller>, Path((id, inv)): Path<(String, String)>) -> Reply {
    manages(&c, &id)?;
    let (who, by) = (c.clone(), c.actor());
    act(&st, &c, move |c, now| {
        still_manages(c, &who, &id)?;
        let l = group_invite(c, &id, &inv)?;
        let mine: Vec<String> = match managed_now(c, &who)? {
            Some(m) => l.groups.iter().filter(|g| m.contains(g)).cloned().collect(),
            None => l.groups.clone(),
        };
        people::drop_invite_groups(c, &inv, &mine)?;
        for g in &mine {
            audit::add_for(c, now, &by, "perm", "invite_cancel", &[&l.email], Some(g))?;
        }
        Ok(())
    })
    .await?;
    done()
}

/// The plan of the group's notices: the same form as the shared one. Its
/// recipients are members, and channels admins allowed for the group.
pub async fn notices_get(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>) -> Reply {
    manages(&c, &id)?;
    ok(read(&st, move |c| {
        people::group_name(c, &id)?;
        notify::plan_json(c, &id)
    })
    .await?)
}

pub async fn notices_put(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>, b: Bytes) -> Reply {
    let p: Plan = body(&b)?;
    manages(&c, &id)?;
    let (who, by) = (c.clone(), c.actor());
    ok(act(&st, &c, move |c, now| {
        let g = still_manages(c, &who, &id)?;
        let p = p.clean(c, &id)?;
        if p != alerts::plan(c, &id)? {
            alerts::set_plan(c, &id, &p)?;
            audit::add_for(c, now, &by, "system", "notices_group", &[&g], Some(&id))?;
        }
        notify::plan_json(c, &id)
    })
    .await?)
}

pub async fn notices_item(State(st): State<AppState>, Extension(c): Extension<Caller>, Path((id, acct)): Path<(String, String)>, b: Bytes) -> Reply {
    let i: alerts::Item = body(&b)?;
    i.check().map_err(failed)?;
    manages(&c, &id)?;
    let (who, by) = (c.clone(), c.actor());
    act(&st, &c, move |c, now| {
        still_manages(c, &who, &id)?;
        let m = registry::live(c, &acct)?.filter(|m| m.plan_owner() == id).ok_or("unknown_account")?;
        alerts::set_item(c, &acct, &i)?;
        Ok(audit::add_for(c, now, &by, "system", "notices_item", &[m.label.as_deref().unwrap_or(&acct)], Some(&id))?)
    })
    .await?;
    done()
}

#[derive(Deserialize)]
pub struct LogQuery {
    before: Option<i64>,
    limit: Option<i64>,
}

/// The entries about this group.
pub async fn audit_list(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>, Query(q): Query<LogQuery>) -> Reply {
    manages(&c, &id)?;
    let limit = q.limit.unwrap_or(100).clamp(1, audit::MAX_PAGE);
    let l = read(&st, move |c| {
        people::group_name(c, &id)?;
        Ok(audit::list_for(c, None, q.before, limit, Some(&id))?)
    })
    .await?;
    let next = l.last().filter(|_| l.len() as i64 == limit).map(|e| e.id);
    ok(json!({ "entries": l, "next_before": next }))
}
