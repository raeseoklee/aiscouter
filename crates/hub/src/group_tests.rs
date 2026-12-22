//! Team accounts of a group and the managers of a group: every route that
//! concerns them against every kind of requester around a group.

use crate::access_tests::{fixture, group_plan, with_db_now, Fix};
use crate::*;
use aiscouter_hub::people::Person;
use serde_json::{json, Value};

/// Requesters: the manager of the group "Dev", the manager of another group
/// "Ops", a plain member of Dev, a member of Dev who managed it before, a
/// manager of Dev who is suspended, somebody in no group, and an admin.
const WHO: [&str; 7] = ["manager", "other manager", "member", "former manager", "suspended manager", "outsider", "admin"];
type Row = [u16; 7];

/// The installation of [`fixture`] with: Dev's own account `ga`, Ops' own
/// account `gb`, `claude-01` granted to Dev, marks of the manager and the member
/// on `ga`, and an invite into Dev made by its manager.
pub struct GFix {
    pub f: Fix,
    pub ops: String,
    pub ga: String,
    pub gb: String,
    pub invite: String,
}

pub fn gfixture() -> GFix {
    let mut f = fixture();
    let now = now_ts();
    let g = f.group.clone();
    let (extra, ops, ga, gb, invite) = with_db_now(&f.st, |c| {
        let ann = people::get(c, &f.id("admin"))?;
        let ops = people::add_group(c, "Ops", now)?;
        let mut made: Vec<(&'static str, Person)> = vec![];
        for (k, n) in [("manager", "mia"), ("other manager", "otto"), ("former manager", "fred"), ("suspended manager", "sue")] {
            let (_, t) = people::invite(c, &ann, &format!("{n}@x.test"), false, &[], now)?;
            made.push((k, people::join(c, &t, n, "argon2id$x", now)?));
        }
        let id = |k: &str| made.iter().find(|p| p.0 == k).unwrap().1.id.clone();
        for k in ["manager", "former manager", "suspended manager"] {
            people::group_person(c, &g, &id(k), true)?;
            people::set_manager(c, &g, &id(k), true)?;
        }
        people::group_person(c, &ops, &id("other manager"), true)?;
        people::set_manager(c, &ops, &id("other manager"), true)?;
        people::set_manager(c, &g, &id("former manager"), false)?;
        let ga = registry::create_for_group(c, &[("claude".into(), "Team A".into())], &g, now, 100, 50)?.remove(0).account_id;
        let gb = registry::create_for_group(c, &[("claude".into(), "Team B".into())], &ops, now, 100, 50)?.remove(0).account_id;
        for a in [&ga, &gb] {
            c.execute("INSERT OR REPLACE INTO accounts (account_id, provider, label, email, status, collected_at, updated_at, last_ok_at) VALUES (?1, 'claude', ?1, ?1 || '@mail.test', 'ok', ?2, ?2, ?2)", rusqlite::params![a, now])?;
        }
        let mia = people::get(c, &id("manager"))?;
        let (inv, _) = people::invite(c, &mia, "joiner@x.test", false, std::slice::from_ref(&g), now)?;
        inuse::start(c, ACCOUNT, &ga, &mia.id, now)?;
        inuse::start(c, ACCOUNT, &ga, &f.id("group grant"), now)?;
        let mut with = vec![];
        for (k, p) in made {
            with.push((k, p.clone(), people::start_session(c, &p.id, "", "", false, now)?));
        }
        c.execute("UPDATE people SET state = 'suspended' WHERE name = 'sue'", [])?;
        Ok((with, ops, ga, gb, inv.id))
    });
    f.people.extend(extra);
    GFix { f, ops, ga, gb, invite }
}

impl GFix {
    fn who(&self, w: &str) -> &'static str {
        match w {
            "member" => "group grant",
            "outsider" => "no grant",
            "admin" => "admin",
            "manager" => "manager",
            "other manager" => "other manager",
            "former manager" => "former manager",
            "suspended manager" => "suspended manager",
            _ => unreachable!(),
        }
    }
}

#[rustfmt::skip]
fn rows(x: &GFix) -> Vec<(&'static str, &'static str, String, Value, Row)> {
    let (f, g, ops, ga, gb) = (&x.f, &x.f.group, &x.ops, &x.ga, &x.gb);
    let acc = |a: &str| json!({ "kind": "account", "id": a });
    // who:           mgr  other mem  former susp out  admin
    let only_mgr = |c| -> Row { [c, 403, 403, 403, 401, 403, c] };
    let admins = |c| -> Row { [403, 403, 403, 403, 401, 403, c] };
    vec![
        ("GET", "/api/v1/team", "/api/v1/team".into(), Value::Null, [200, 200, 200, 200, 401, 200, 200]),
        ("GET", "/api/v1/team/{id}", format!("/api/v1/team/{g}"), Value::Null, only_mgr(200)),
        ("POST", "/api/v1/team/{id}/people", format!("/api/v1/team/{g}/people"), json!({ "person_id": f.id("no grant"), "member": true }), only_mgr(204)),
        ("POST", "/api/v1/team/{id}/people", format!("/api/v1/team/{g}/people"), json!({ "person_id": f.id("group grant"), "member": false }), only_mgr(204)),
        // Not other managers, and not admins: only admins do that.
        ("POST", "/api/v1/team/{id}/people", format!("/api/v1/team/{g}/people"), json!({ "person_id": f.id("manager"), "member": false }), admins(204)),
        ("POST", "/api/v1/team/{id}/people", format!("/api/v1/team/{g}/people"), json!({ "person_id": f.id("other admin"), "member": true }), admins(204)),
        // A manager adds nobody to another group.
        ("POST", "/api/v1/team/{id}/people", format!("/api/v1/team/{ops}/people"), json!({ "person_id": f.id("no grant"), "member": true }), [403, 204, 403, 403, 401, 403, 204]),
        ("POST", "/api/v1/team/{id}/invites", format!("/api/v1/team/{g}/invites"), json!({ "email": "z@x.test" }), only_mgr(201)),
        // An invite through a group is always for a user.
        ("POST", "/api/v1/team/{id}/invites", format!("/api/v1/team/{g}/invites"), json!({ "email": "z@x.test", "role": "admin" }), [403, 403, 403, 403, 401, 403, 403]),
        ("POST", "/api/v1/team/{id}/invites", format!("/api/v1/team/{ops}/invites"), json!({ "email": "z@x.test" }), [403, 201, 403, 403, 401, 403, 201]),
        // Several groups at once: every one has to be the requester's, or nothing happens.
        ("POST", "/api/v1/team/invites", "/api/v1/team/invites".into(), json!({ "email": "z@x.test", "groups": [g] }), only_mgr(201)),
        ("POST", "/api/v1/team/invites", "/api/v1/team/invites".into(), json!({ "email": "z@x.test", "groups": [g, ops] }), admins(201)),
        ("POST", "/api/v1/team/invites", "/api/v1/team/invites".into(), json!({ "email": "z@x.test", "groups": [ops] }), [403, 201, 403, 403, 401, 403, 201]),
        ("POST", "/api/v1/team/invites", "/api/v1/team/invites".into(), json!({ "email": "z@x.test", "groups": [] }), [422, 422, 422, 422, 401, 422, 422]),
        ("POST", "/api/v1/team/invites", "/api/v1/team/invites".into(), json!({ "email": "z@x.test", "groups": [g], "role": "admin" }), [403, 403, 403, 403, 401, 403, 403]),
        // Fields of the admins' form are not taken.
        ("POST", "/api/v1/team/invites", "/api/v1/team/invites".into(), json!({ "email": "z@x.test", "groups": [g], "admin": true }), [422, 422, 422, 422, 401, 422, 422]),
        ("POST", "/api/v1/team/people", "/api/v1/team/people".into(), json!({ "person_id": f.id("no grant"), "groups": [g] }), only_mgr(204)),
        ("POST", "/api/v1/team/people", "/api/v1/team/people".into(), json!({ "person_id": f.id("no grant"), "groups": [g, ops] }), admins(204)),
        ("POST", "/api/v1/team/people", "/api/v1/team/people".into(), json!({ "person_id": f.id("other admin"), "groups": [g] }), admins(204)),
        ("POST", "/api/v1/team/{id}/invites/{inv}/renew", format!("/api/v1/team/{g}/invites/{}/renew", x.invite), json!({}), only_mgr(201)),
        ("POST", "/api/v1/team/{id}/invites/{inv}/renew", format!("/api/v1/team/{g}/invites/{}/renew", f.invite), json!({}), only_mgr(404)),
        ("POST", "/api/v1/team/{id}/invites/{inv}/delete", format!("/api/v1/team/{g}/invites/{}/delete", x.invite), json!({}), only_mgr(204)),
        ("GET", "/api/v1/team/{id}/notices", format!("/api/v1/team/{g}/notices"), Value::Null, only_mgr(200)),
        ("PUT", "/api/v1/team/{id}/notices", format!("/api/v1/team/{g}/notices"), group_plan(g), only_mgr(200)),
        // Recipients are members and the group's channels: not all admins, not another group.
        ("PUT", "/api/v1/team/{id}/notices", format!("/api/v1/team/{g}/notices"), json!({}), [403, 403, 403, 403, 401, 403, 403]),
        ("PUT", "/api/v1/team/{id}/notices", format!("/api/v1/team/{g}/notices"), group_plan(ops), [403, 403, 403, 403, 401, 403, 403]),
        ("PUT", "/api/v1/team/{id}/notices", format!("/api/v1/team/{g}/notices"), json!({ "action": { "to": { "admins": false, "people": [f.id("no grant")] } } }), [404, 403, 403, 403, 401, 403, 404]),
        ("PUT", "/api/v1/team/{id}/notices", format!("/api/v1/team/{g}/notices"), json!({ "action": { "to": { "admins": false, "channels": [f.channel] } } }), [404, 403, 403, 403, 401, 403, 404]),
        ("PUT", "/api/v1/team/{id}/notices/accounts/{acct}", format!("/api/v1/team/{g}/notices/accounts/{ga}"), json!({ "off": true }), only_mgr(204)),
        ("PUT", "/api/v1/team/{id}/notices/accounts/{acct}", format!("/api/v1/team/{g}/notices/accounts/claude-01"), json!({ "off": true }), only_mgr(404)),
        ("PUT", "/api/v1/team/{id}/notices/accounts/{acct}", format!("/api/v1/team/{g}/notices/accounts/{gb}"), json!({ "off": true }), only_mgr(404)),
        ("GET", "/api/v1/team/{id}/audit", format!("/api/v1/team/{g}/audit"), Value::Null, only_mgr(200)),
        ("GET", "/api/v1/team/{id}/report", format!("/api/v1/team/{g}/report"), Value::Null, only_mgr(200)),
        ("GET", "/api/v1/team/{id}/report", format!("/api/v1/team/{ops}/report?format=csv"), Value::Null, [403, 200, 403, 403, 401, 403, 200]),
        ("GET", "/api/v1/report", "/api/v1/report".into(), Value::Null, admins(200)),
        ("PUT", "/api/v1/report/prices/{id}", format!("/api/v1/report/prices/{ga}"), json!({ "price": { "amount": 20, "currency": "USD" } }), admins(200)),
        ("POST", "/api/v1/groups/{id}/managers", format!("/api/v1/groups/{g}/managers"), json!({ "person_id": f.id("group grant"), "manager": true }), admins(204)),
        ("POST", "/api/v1/groups/{id}/managers", format!("/api/v1/groups/{g}/managers"), json!({ "person_id": f.id("no grant"), "manager": true }), admins(409)),
        ("POST", "/api/v1/groups/{id}/delete", format!("/api/v1/groups/{g}/delete"), json!({}), admins(409)),
        ("GET", "/api/v1/groups", "/api/v1/groups".into(), Value::Null, admins(200)),
        ("POST", "/api/v1/grants", "/api/v1/grants".into(), json!({ "person_id": f.id("no grant"), "kind": "account", "id": ga, "allowed": true }), admins(204)),
        ("POST", "/api/v1/groups/{id}/items", format!("/api/v1/groups/{ops}/items"), json!({ "kind": "account", "id": ga, "member": true }), admins(204)),

        // Its accounts, through the routes everybody uses.
        ("GET", "/api/v1/accounts", "/api/v1/accounts".into(), Value::Null, [200, 200, 200, 200, 401, 200, 200]),
        ("GET", "/api/v1/history", format!("/api/v1/history?kind=weekly&account_id={ga}"), Value::Null, [200, 404, 200, 200, 401, 404, 200]),
        ("GET", "/api/v1/history", format!("/api/v1/history?kind=weekly&account_id={gb}"), Value::Null, [404, 200, 404, 404, 401, 404, 200]),
        ("GET", "/api/v1/manage/accounts", "/api/v1/manage/accounts?scope=group&group=".to_string() + g, Value::Null, only_mgr(200)),
        ("POST", "/api/v1/manage/accounts", "/api/v1/manage/accounts".into(), json!({ "provider": "claude", "label": "x", "scope": "group", "group": g }), only_mgr(201)),
        ("POST", "/api/v1/manage/accounts", "/api/v1/manage/accounts".into(), json!({ "provider": "claude", "label": "x", "scope": "group", "group": ops }), [403, 201, 403, 403, 401, 403, 201]),
        // Only admins give an account to other groups as well.
        ("POST", "/api/v1/manage/accounts", "/api/v1/manage/accounts".into(), json!({ "provider": "claude", "label": "x", "scope": "group", "group": g, "groups": [ops] }), admins(201)),
        ("POST", "/api/v1/manage/accounts", "/api/v1/manage/accounts".into(), json!({ "provider": "claude", "label": "x", "scope": "shared" }), admins(201)),
        ("POST", "/api/v1/manage/accounts/bulk", "/api/v1/manage/accounts/bulk".into(), json!({ "accounts": [{ "provider": "claude", "label": "x" }], "scope": "group", "group": g }), only_mgr(201)),
        ("PATCH", "/api/v1/manage/accounts/{id}", format!("/api/v1/manage/accounts/{ga}"), json!({ "label": "new" }), [200, 404, 403, 403, 401, 404, 200]),
        ("PATCH", "/api/v1/manage/accounts/{id}", format!("/api/v1/manage/accounts/{ga}"), json!({ "enabled": false }), [200, 404, 403, 403, 401, 404, 200]),
        ("PATCH", "/api/v1/manage/accounts/{id}", format!("/api/v1/manage/accounts/{gb}"), json!({ "label": "new" }), [404, 200, 404, 404, 401, 404, 200]),
        // A manager acting on an account of the whole installation that the group may see.
        ("PATCH", "/api/v1/manage/accounts/{id}", "/api/v1/manage/accounts/claude-01".into(), json!({ "label": "new" }), [403, 404, 403, 403, 401, 404, 200]),
        ("POST", "/api/v1/manage/accounts/{id}/delete", format!("/api/v1/manage/accounts/{ga}/delete"), json!({ "keep_history": true }), [204, 404, 403, 403, 401, 404, 204]),
        ("POST", "/api/v1/manage/accounts/{id}/delete", "/api/v1/manage/accounts/claude-01/delete".into(), json!({ "keep_history": true }), [403, 404, 403, 403, 401, 404, 204]),
        ("POST", "/api/v1/manage/accounts/{id}/owner", format!("/api/v1/manage/accounts/{ga}/owner"), json!({ "owner": f.id("manager") }), admins(200)),
        ("POST", "/api/v1/manage/accounts/{id}/owner", "/api/v1/manage/accounts/claude-01/owner".into(), json!({ "owner": null, "group": g }), admins(200)),
        ("POST", "/api/v1/manage/accounts/{id}/owner", format!("/api/v1/manage/accounts/{ga}/owner"), json!({ "owner": null }), admins(200)),
        ("POST", "/api/v1/manage/accounts/{id}/share", format!("/api/v1/manage/accounts/{ga}/share"), json!({ "all": true, "groups": [] }), [403, 404, 403, 403, 401, 404, 403]),
        ("POST", "/api/v1/login/start", "/api/v1/login/start".into(), json!({ "account_id": ga }), [201, 404, 403, 403, 401, 404, 201]),
        ("POST", "/api/v1/login/start", "/api/v1/login/start".into(), json!({ "account_id": "claude-01" }), [403, 404, 403, 403, 401, 404, 201]),
        ("POST", "/api/v1/use/start", "/api/v1/use/start".into(), acc(ga), [200, 404, 200, 200, 401, 404, 200]),
        // Anybody's mark: the group's managers and admins.
        ("POST", "/api/v1/use/stop", "/api/v1/use/stop".into(), json!({ "kind": "account", "id": ga, "person_id": f.id("group grant") }), [200, 403, 200, 403, 401, 403, 200]),
        ("POST", "/api/v1/use/stop", "/api/v1/use/stop".into(), json!({ "kind": "account", "id": "claude-01", "person_id": f.id("group grant") }), [403, 403, 200, 403, 401, 403, 200]),
        ("PATCH", "/api/v1/settings", "/api/v1/settings".into(), json!({ "group_account_limit": 3 }), admins(200)),
        ("GET", "/api/v1/audit", "/api/v1/audit".into(), Value::Null, admins(200)),
        ("PATCH", "/api/v1/people/{id}", format!("/api/v1/people/{}", f.id("group grant")), json!({ "role": "admin" }), admins(200)),
        ("PUT", "/api/v1/notices/shared/accounts/{id}", format!("/api/v1/notices/shared/accounts/{ga}"), json!({ "off": true }), admins(404)),
    ]
}

#[tokio::test(flavor = "multi_thread")]
async fn group_accounts_and_group_managers_against_every_requester() {
    let n = rows(&gfixture()).len();
    let mut wrong = vec![];
    let mut covered = HashSet::new();
    for i in 0..n {
        for (w, who) in WHO.iter().enumerate() {
            let x = gfixture();
            let (method, template, uri, body, want) = rows(&x).swap_remove(i);
            covered.insert((method, template));
            let body = if body.is_null() { String::new() } else { body.to_string() };
            let (c, v) = x.f.go(x.who(who), method, &uri, &body).await;
            if c.as_u16() != want[w] {
                wrong.push(format!("{who}: {method} {uri} {body}: {c} instead of {} {v}", want[w]));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    // Every route about groups is in here.
    for r in table().iter().filter(|r| r.path.starts_with("/api/v1/team") || r.path.ends_with("/managers")) {
        assert!(covered.contains(&(r.method, r.path)), "{} {} has no row", r.method, r.path);
    }
}

#[tokio::test]
async fn what_members_and_managers_see_of_a_group_account() {
    let x = gfixture();
    let find = |v: &Value, id: &str| v["accounts"].as_array().unwrap().iter().find(|a| a["account_id"] == id).cloned();
    for who in ["group grant", "manager", "admin"] {
        let (_, v) = x.f.go(who, "GET", "/api/v1/accounts", "").await;
        let a = find(&v, &x.ga).unwrap_or_else(|| panic!("{who}"));
        assert_eq!((a["shared"].as_bool(), a["group"]["name"].as_str(), a["can_manage"].as_bool()), (Some(true), Some("Dev"), Some(who != "group grant")), "{who}");
        // Who may clear anybody's mark gets the ids of the people.
        assert_eq!(a["use"].to_string().contains("person_id"), who != "group grant", "{who}");
        assert!(find(&v, &x.gb).is_none() || who == "admin", "{who}");
    }
    let (_, v) = x.f.go("group grant", "GET", "/api/v1/accounts", "").await;
    assert_eq!(find(&v, &x.ga).unwrap()["via"], json!(["Dev"]));
    // A wall of the group shows it; one of everything too.
    let (_, me) = x.f.go("manager", "GET", "/api/v1/me", "").await;
    assert_eq!(me["manages"], json!([{ "id": x.f.group, "name": "Dev" }]));
    let (_, me) = x.f.go("former manager", "GET", "/api/v1/me", "").await;
    assert_eq!(me["manages"], json!([]));
    let (_, t) = x.f.go("manager", "GET", &format!("/api/v1/team/{}", x.f.group), "").await;
    let names: Vec<&str> = t["candidates"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"nora") && !names.contains(&"Ann") && !names.contains(&"gina"), "{names:?}");
    assert!(t["candidates"].to_string().find("@").is_none(), "outsiders by name only");
    assert_eq!(t["accounts"], json!([x.ga]));
    // The manager's log: only what is about the group.
    let r = x.f.go("manager", "PATCH", &format!("/api/v1/manage/accounts/{}", x.ga), r#"{"label":"Team A2"}"#).await;
    assert_eq!(r.0, StatusCode::OK);
    x.f.go("admin", "PATCH", "/api/v1/manage/accounts/codex-01", r#"{"label":"elsewhere"}"#).await;
    let (_, l) = x.f.go("manager", "GET", &format!("/api/v1/team/{}/audit", x.f.group), "").await;
    let s = l.to_string();
    assert!(s.contains("Team A2") && !s.contains("elsewhere"), "{s}");
}

#[tokio::test]
async fn a_group_keeps_its_accounts_when_managers_change_and_is_deleted_only_empty() {
    let x = gfixture();
    let g = x.f.group.clone();
    // Demoted, deleted: the accounts stay with the group.
    let r = x.f.go("admin", "POST", &format!("/api/v1/groups/{g}/managers"), &json!({ "person_id": x.f.id("manager"), "manager": false }).to_string()).await;
    assert_eq!(r.0, StatusCode::NO_CONTENT);
    assert_eq!(x.f.go("manager", "PATCH", &format!("/api/v1/manage/accounts/{}", x.ga), r#"{"label":"x"}"#).await.0, StatusCode::FORBIDDEN);
    let r = x.f.go("admin", "POST", &format!("/api/v1/people/{}/delete", x.f.id("manager")), r#"{"keep_history":false}"#).await;
    assert_eq!(r.0, StatusCode::OK);
    assert_eq!(with_db_now(&x.f.st, |c| Ok(registry::live(c, &x.ga)?.unwrap().group_id)), Some(g.clone()));
    let r = x.f.go("admin", "POST", &format!("/api/v1/groups/{g}/delete"), "{}").await;
    assert_eq!((r.0, r.1["code"].as_str()), (StatusCode::CONFLICT, Some("group_has_accounts")));
    // Moved to the whole installation: then the group can go.
    let r = x.f.go("admin", "POST", &format!("/api/v1/manage/accounts/{}/owner", x.ga), &json!({ "owner": null }).to_string()).await;
    assert_eq!((r.0, r.1["group_id"].clone()), (StatusCode::OK, Value::Null));
    assert_eq!(x.f.go("admin", "POST", &format!("/api/v1/groups/{g}/delete"), "{}").await.0, StatusCode::NO_CONTENT);
    // A limit per group, counted like own accounts.
    with_db_now(&x.f.st, |c| Ok(settings::set(c, "group_limit", &1)?));
    let body = json!({ "provider": "claude", "label": "one more", "scope": "group", "group": x.ops }).to_string();
    let r = x.f.go("other manager", "POST", "/api/v1/manage/accounts", &body).await;
    assert_eq!((r.0, r.1["code"].as_str()), (StatusCode::CONFLICT, Some("group_limit")));
}

#[tokio::test]
async fn an_invite_through_a_group_puts_the_new_person_into_it_as_a_user() {
    let x = gfixture();
    let g = x.f.group.clone();
    let (c, v) = x.f.go("manager", "POST", &format!("/api/v1/team/{g}/invites"), r#"{"email":"newbie@x.test"}"#).await;
    assert_eq!(c, StatusCode::CREATED);
    let token = v["link"]["token"].as_str().unwrap().to_string();
    let p = with_db_now(&x.f.st, |c| people::join(c, &token, "Newbie", "argon2id$x", now_ts()));
    assert!(!p.admin);
    assert!(with_db_now(&x.f.st, |c| Ok(people::is_member(c, &g, &p.id)?)));
    // Invites of a manager end with the role.
    let (_, v) = x.f.go("manager", "POST", &format!("/api/v1/team/{g}/invites"), r#"{"email":"later@x.test"}"#).await;
    let later = v["link"]["token"].as_str().unwrap().to_string();
    with_db_now(&x.f.st, |c| people::set_manager(c, &g, &x.f.id("manager"), false));
    assert!(with_db_now(&x.f.st, |c| Ok(people::open_link(c, &later, true, now_ts())?.is_err())));
}

#[tokio::test]
async fn a_manager_learns_no_addresses_from_members_or_invites() {
    let x = gfixture();
    let g = x.f.group.clone();
    // Added by the manager: name, state and role in the group, no address and
    // no last visit. Admins still see them.
    let add = json!({ "person_id": x.f.id("no grant"), "member": true }).to_string();
    assert_eq!(x.f.go("manager", "POST", &format!("/api/v1/team/{g}/people"), &add).await.0, StatusCode::NO_CONTENT);
    let (_, t) = x.f.go("manager", "GET", &format!("/api/v1/team/{g}"), "").await;
    let members = t["members"].as_array().unwrap();
    assert!(members.iter().any(|m| m["id"] == x.f.id("no grant").as_str()));
    for m in members {
        assert!(m.get("email").is_none() && m.get("last_seen_at").is_none() && m["name"].is_string() && m["manager"].is_boolean(), "{m}");
    }
    assert!(!t["members"].to_string().contains('@'), "{}", t["members"]);
    let (_, t) = x.f.go("admin", "GET", &format!("/api/v1/team/{g}"), "").await;
    assert!(t["members"].as_array().unwrap().iter().all(|m| m["email"].is_string()));
    // Registered or invited already: one answer for both, to managers only.
    let ann = with_db_now(&x.f.st, |c| Ok(people::get(c, &x.f.id("admin"))?.email));
    for email in [ann.as_str(), "joiner@x.test"] {
        let (c, v) = x.f.go("manager", "POST", &format!("/api/v1/team/{g}/invites"), &json!({ "email": email }).to_string()).await;
        assert_eq!((c, v["code"].as_str()), (StatusCode::CONFLICT, Some("invite_refused")), "{email}");
    }
    let (_, v) = x.f.go("admin", "POST", &format!("/api/v1/team/{g}/invites"), &json!({ "email": ann }).to_string()).await;
    assert_eq!(v["code"], "email_taken");
}

#[tokio::test]
async fn a_manager_adds_removes_and_invites_at_a_limited_pace() {
    let x = gfixture();
    let g = x.f.group.clone();
    let nobody = x.f.id("no grant");
    for i in 0..team::MEMBER_CHANGES_PER_HOUR {
        let b = json!({ "person_id": nobody, "member": i % 2 == 0 }).to_string();
        assert_eq!(x.f.go("manager", "POST", &format!("/api/v1/team/{g}/people"), &b).await.0, StatusCode::NO_CONTENT, "{i}");
    }
    let b = json!({ "person_id": nobody, "member": true }).to_string();
    let (c, v) = x.f.go("manager", "POST", &format!("/api/v1/team/{g}/people"), &b).await;
    assert_eq!((c, v["code"].as_str()), (StatusCode::TOO_MANY_REQUESTS, Some("too_many_changes")));
    assert_eq!(x.f.go("admin", "POST", &format!("/api/v1/team/{g}/people"), &b).await.0, StatusCode::NO_CONTENT, "admins are not paced");
    // Every change is in the group's log.
    let (_, l) = x.f.go("admin", "GET", &format!("/api/v1/team/{g}/audit"), "").await;
    let n = l.to_string().matches("group_add").count() + l.to_string().matches("group_remove").count();
    assert!(n > team::MEMBER_CHANGES_PER_HOUR, "{n}");
    for i in 0..team::INVITES_PER_HOUR {
        let (c, _) = x.f.go("manager", "POST", &format!("/api/v1/team/{g}/invites"), &json!({ "email": format!("n{i}@x.test") }).to_string()).await;
        assert_eq!(c, StatusCode::CREATED, "{i}");
    }
    let (c, v) = x.f.go("manager", "POST", &format!("/api/v1/team/{g}/invites"), r#"{"email":"over@x.test"}"#).await;
    assert_eq!((c, v["code"].as_str()), (StatusCode::TOO_MANY_REQUESTS, Some("too_many_changes")));
}

#[tokio::test]
async fn a_manager_of_two_groups_invites_and_adds_into_both_or_one() {
    let x = gfixture();
    let (g, mia) = (x.f.group.clone(), x.f.id("manager"));
    let lab = with_db_now(&x.f.st, |c| {
        let lab = people::add_group(c, "Lab", now_ts())?;
        people::group_person(c, &lab, &mia, true)?;
        people::set_manager(c, &lab, &mia, true)?;
        Ok(lab)
    });
    let invite = |email: &str, groups: Value| json!({ "email": email, "groups": groups }).to_string();
    let accept = |token: &str, name: &str| {
        let (t, n) = (token.to_string(), name.to_string());
        with_db_now(&x.f.st, move |c| people::join(c, &t, &n, "argon2id$x", now_ts()))
    };
    let member = |g: &str, p: &str| with_db_now(&x.f.st, |c| Ok(people::is_member(c, g, p)?));
    // Into both: the answer names both; the new person is a user in both.
    let (c, v) = x.f.go("manager", "POST", "/api/v1/team/invites", &invite("both@x.test", json!([g, lab]))).await;
    assert_eq!(c, StatusCode::CREATED, "{v}");
    assert_eq!(v["invite"]["group_names"], json!(["Dev", "Lab"]));
    let r = x.f.go("anonymous", "POST", "/api/v1/invite/accept", &json!({ "token": v["link"]["token"], "name": "Both", "password": "correct horse battery" }).to_string()).await;
    assert_eq!(r.0, StatusCode::CREATED, "{}", r.1);
    let p = with_db_now(&x.f.st, |c| Ok(people::by_email(c, "both@x.test")?.unwrap()));
    assert!(!p.admin && member(&g, &p.id) && member(&lab, &p.id));
    let (_, l) = x.f.go("manager", "GET", &format!("/api/v1/team/{lab}/audit"), "").await;
    assert!(l.to_string().contains("invite_join"), "{l}");
    // Into one.
    let (_, v) = x.f.go("manager", "POST", "/api/v1/team/invites", &invite("one@x.test", json!([lab]))).await;
    let p = accept(v["link"]["token"].as_str().unwrap(), "One");
    assert!(!member(&g, &p.id) && member(&lab, &p.id));
    // One group that is not the manager's refuses the whole request.
    let (c, _) = x.f.go("manager", "POST", "/api/v1/team/invites", &invite("mix@x.test", json!([g, x.ops]))).await;
    assert_eq!(c, StatusCode::FORBIDDEN);
    assert!(with_db_now(&x.f.st, |c| Ok(people::invites(c)?.iter().all(|l| l.email != "mix@x.test"))));
    // Adding somebody who has joined: to both at once.
    let nobody = x.f.id("no grant");
    let b = json!({ "person_id": nobody, "groups": [g, lab] }).to_string();
    assert_eq!(x.f.go("manager", "POST", "/api/v1/team/people", &b).await.0, StatusCode::NO_CONTENT);
    assert!(member(&g, &nobody) && member(&lab, &nobody));
    // The other manager of Ops sees an invite into Dev and Ops only with Ops.
    let (_, v) = x.f.go("admin", "POST", "/api/v1/team/invites", &invite("shared@x.test", json!([g, x.ops]))).await;
    let id = v["invite"]["id"].as_str().unwrap().to_string();
    let (_, t) = x.f.go("other manager", "GET", &format!("/api/v1/team/{}", x.ops), "").await;
    let i = t["invites"].as_array().unwrap().iter().find(|i| i["id"] == id.as_str()).unwrap().clone();
    assert_eq!((i["groups"].clone(), i["group_names"].clone(), i["all_mine"].clone()), (json!([x.ops]), json!(["Ops"]), json!(false)));
    // So no new link for it, and cancelling only takes Ops out.
    let r = x.f.go("other manager", "POST", &format!("/api/v1/team/{}/invites/{id}/renew", x.ops), "{}").await;
    assert_eq!(r.0, StatusCode::FORBIDDEN);
    assert_eq!(x.f.go("other manager", "POST", &format!("/api/v1/team/{}/invites/{id}/delete", x.ops), "{}").await.0, StatusCode::NO_CONTENT);
    assert_eq!(with_db_now(&x.f.st, |c| Ok(people::invite_by_id(c, &id)?.groups)), vec![g.clone()]);
}

async fn two_group_invite(x: &GFix, email: &str, groups: [&str; 2]) -> (String, String) {
    let (c, v) = x.f.go("manager", "POST", "/api/v1/team/invites", &json!({ "email": email, "groups": groups }).to_string()).await;
    assert_eq!(c, StatusCode::CREATED, "{v}");
    (v["invite"]["id"].as_str().unwrap().to_string(), v["link"]["token"].as_str().unwrap().to_string())
}

#[tokio::test]
async fn an_invite_only_puts_into_groups_its_maker_still_manages() {
    let x = gfixture();
    let (g, mia) = (x.f.group.clone(), x.f.id("manager"));
    let lab = with_db_now(&x.f.st, |c| {
        let lab = people::add_group(c, "Lab", now_ts())?;
        people::group_person(c, &lab, &mia, true)?;
        people::set_manager(c, &lab, &mia, true)?;
        Ok(lab)
    });
    // Demoted in Lab: the invite keeps Dev only.
    let (id, token) = two_group_invite(&x, "a@x.test", [&g, &lab]).await;
    with_db_now(&x.f.st, |c| people::set_manager(c, &lab, &mia, false));
    assert_eq!(with_db_now(&x.f.st, |c| Ok(people::invite_by_id(c, &id)?.groups)), vec![g.clone()]);
    let p = with_db_now(&x.f.st, |c| people::join(c, &token, "A", "argon2id$x", now_ts()));
    assert!(with_db_now(&x.f.st, |c| Ok(people::is_member(c, &g, &p.id)? && !people::is_member(c, &lab, &p.id)?)));
    // Checked again on accepting, whatever changed in between: no group left
    // means the invite has expired.
    with_db_now(&x.f.st, |c| people::set_manager(c, &lab, &mia, true));
    let (_, token) = two_group_invite(&x, "b@x.test", [&g, &lab]).await;
    with_db_now(&x.f.st, |c| Ok(c.execute("DELETE FROM group_managers WHERE person_id = ?1", [&mia])?));
    let r = x.f.go("admin", "POST", "/api/v1/invite/open", &json!({ "token": token }).to_string()).await;
    assert_eq!((r.0, r.1["code"].as_str()), (StatusCode::GONE, Some("invite_groups_gone")));
    let err = with_db_now(&x.f.st, |c| Ok(people::join(c, &token, "B", "argon2id$x", now_ts()).err().map(|e| e.code())));
    assert_eq!(err, Some("invite_groups_gone"));
}

#[tokio::test]
async fn adding_to_several_groups_counts_once_per_group() {
    let x = gfixture();
    let (g, mia) = (x.f.group.clone(), x.f.id("manager"));
    let lab = with_db_now(&x.f.st, |c| {
        let lab = people::add_group(c, "Lab", now_ts())?;
        people::group_person(c, &lab, &mia, true)?;
        people::set_manager(c, &lab, &mia, true)?;
        Ok(lab)
    });
    let nobody = x.f.id("no grant");
    for i in 0..team::MEMBER_CHANGES_PER_HOUR - 1 {
        let b = json!({ "person_id": nobody, "member": i % 2 == 0 }).to_string();
        assert_eq!(x.f.go("manager", "POST", &format!("/api/v1/team/{g}/people"), &b).await.0, StatusCode::NO_CONTENT);
    }
    let b = json!({ "person_id": nobody, "groups": [g, lab] }).to_string();
    let (c, v) = x.f.go("manager", "POST", "/api/v1/team/people", &b).await;
    assert_eq!((c, v["code"].as_str()), (StatusCode::TOO_MANY_REQUESTS, Some("too_many_changes")), "one left, two asked");
    let b = json!({ "person_id": nobody, "groups": [lab] }).to_string();
    assert_eq!(x.f.go("manager", "POST", "/api/v1/team/people", &b).await.0, StatusCode::NO_CONTENT);
}
