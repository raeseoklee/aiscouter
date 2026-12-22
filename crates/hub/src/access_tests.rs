//! Every route against every kind of requester, and what each of them sees.

use crate::tests::{call, test_app_cfg, BASIC, BASIC_LOGIN, GW_TOKEN, LOGIN_PW};
use crate::*;
use aiscouter_hub::alerts;
use aiscouter_hub::people::Person;
use serde_json::{json, Value};

pub const SCRIPT: &str = "admin-token-0123456789";

/// An installation in use: team accounts `claude-01` (granted) and `codex-01`
/// (to nobody), `mine` of the owner, `boss` of the admin, `peer` of another
/// admin, and one of every kind of requester.
pub struct Fix {
    pub app: Router,
    pub st: AppState,
    pub people: Vec<(&'static str, Person, String)>,
    pub mine: String,
    pub boss: String,
    pub peer: String,
    pub group: String,
    pub monitor: String,
    pub monitor_id: String,
    pub invite: String,
    /// An open invite into `group` only.
    pub group_invite: String,
    pub channel: String,
    pub own_channel: String,
}

pub const WHO: [&str; 14] =
    ["anonymous", "no grant", "group grant", "direct grant", "owner", "suspended", "admin", "monitor", "ingest", "gateway", "script", "shared view", "shared login", "preview"];

pub fn with_db_now<T>(st: &AppState, f: impl FnOnce(&Connection) -> aiscouter_hub::Did<T>) -> T {
    aiscouter_hub::change(&mut st.db.lock().unwrap(), f).unwrap()
}

pub fn fixture() -> Fix {
    let (_, mut st) = test_app_cfg(Some("s3cret"), Some(LOGIN_PW), false, Some(GW_TOKEN));
    let mut cfg = crate::tests::cfg(Some("s3cret"));
    cfg.admin_token = Some(SCRIPT.into());
    st.cfg = Arc::new(cfg);
    st.login.touch_gateway(Instant::now());
    let now = now_ts();
    let (people, [mine, boss, peer], group, monitor, invite, channel, own_channel) = with_db_now(&st, |c| {
        let ann = people::setup(c, "ann@x.test", "Ann", "argon2id$x", now)?;
        let mut all = vec![("admin", ann.clone())];
        for (k, n) in [("no grant", "nora"), ("group grant", "gina"), ("direct grant", "dora"), ("owner", "olga"), ("suspended", "sven")] {
            let (_, t) = people::invite(c, &ann, &format!("{n}@x.test"), false, &[], now)?;
            all.push((k, people::join(c, &t, n, "argon2id$x", now)?));
        }
        let (_, t) = people::invite(c, &ann, "paul@x.test", true, &[], now)?;
        all.push(("other admin", people::join(c, &t, "Paul", "argon2id$x", now)?));
        let id = |k: &str| all.iter().find(|p| p.0 == k).unwrap().1.id.clone();
        let g = people::add_group(c, "Dev", now)?;
        people::group_item(c, &g, ACCOUNT, "claude-01", true)?;
        for k in ["group grant", "suspended"] {
            people::group_person(c, &g, &id(k), true)?;
        }
        people::grant(c, &id("direct grant"), ACCOUNT, "claude-01", true)?;
        let own = |who: &str| Ok::<_, aiscouter_hub::Fail>(registry::create_in(c, &[("claude".into(), "Private".into())], Some(&id(who)), now, 100, 10)?.remove(0).account_id);
        let own = [own("owner")?, own("admin")?, own("other admin")?];
        for (i, a) in ["claude-01", "codex-01", &own[0], &own[1], &own[2]].iter().enumerate() {
            c.execute("INSERT OR REPLACE INTO accounts (account_id, provider, label, email, status, collected_at, updated_at, last_ok_at) VALUES (?1, 'claude', ?1, ?1 || '@mail.test', 'ok', ?2, ?2, ?2)", rusqlite::params![a, now])?;
            c.execute("UPDATE managed SET label = ?1 WHERE account_id = ?1 AND owner IS NULL", [a])?;
            // 0 -> 10, 20, 30, 40, 50 points just now.
            for (t, v) in [(now - 60, 0.0), (now, 10.0 * (i as f64 + 1.0))] {
                c.execute("INSERT INTO samples VALUES (?1, 'weekly', ?2, ?3, NULL)", rusqlite::params![a, t, v])?;
            }
        }
        for k in ["admin", "group grant", "suspended"] {
            inuse::start(c, ACCOUNT, "claude-01", &id(k), now)?;
        }
        let mon = people::add_monitor(c, "Wall", None, now)?;
        let (inv, _) = people::invite(c, &ann, "new@x.test", false, &[], now)?;
        let (ginv, _) = people::invite(c, &ann, "team@x.test", false, std::slice::from_ref(&g), now)?;
        let ch = |owner: &str| alerts::add_channel(c, owner, "google_chat", "Chat", "https://chat.googleapis.com/v1/spaces/A/messages?key=KKK&token=TTT", false, now).map(|c| c.id);
        let (a, b) = (ch("")?, ch(&id("owner"))?);
        let mut with = vec![];
        for (k, p) in all {
            let t = people::start_session(c, &p.id, "", "", false, now)?;
            with.push((k, p, t));
        }
        // Suspended while signed in.
        c.execute("UPDATE people SET state = 'suspended' WHERE name = 'sven'", [])?;
        Ok((with, own, g, mon, (inv.id, ginv.id), a, b))
    });
    let (invite, group_invite) = invite;
    Fix { app: router(st.clone()), st, people, mine, boss, peer, group, monitor: monitor.1, monitor_id: monitor.0.id, invite, group_invite, channel, own_channel }
}

impl Fix {
    pub fn id(&self, who: &str) -> String {
        self.people.iter().find(|p| p.0 == who).unwrap().1.id.clone()
    }
    /// What the requester sends along.
    pub fn headers(&self, who: &str) -> Vec<(&'static str, String)> {
        let mut h = vec![("x-aiscouter-request", "1".to_string()), ("content-type", "application/json".into())];
        let bearer = |t: &str| ("authorization", format!("Bearer {t}"));
        match who {
            "anonymous" => {}
            "monitor" => h.push(("x-aiscouter-monitor", self.monitor.clone())),
            "ingest" => h.push(bearer(crate::tests::TOKEN)),
            "gateway" => h.push(bearer(GW_TOKEN)),
            "script" => h.push(bearer(SCRIPT)),
            "shared view" => h.push(("authorization", BASIC.into())),
            "shared login" => h.push(("authorization", BASIC_LOGIN.into())),
            "preview" => {
                h.extend(self.headers("admin").into_iter().skip(2));
                h.push(("x-aiscouter-view-as", self.id("group grant")));
            }
            p => h.push(("cookie", format!("aiscouter_session={}", self.people.iter().find(|x| x.0 == p).unwrap().2))),
        }
        h
    }
    pub async fn go(&self, who: &str, method: &str, uri: &str, body: &str) -> (StatusCode, Value) {
        let h = self.headers(who);
        let h: Vec<(&str, &str)> = h.iter().map(|(a, b)| (*a, b.as_str())).collect();
        call(&self.app, method, uri, &h, body).await
    }
}

/// Expected status for each of [`WHO`].
type Row = [u16; 14];

const fn all(c: u16) -> Row {
    [c; 14]
}
/// Admins only. A common password or a token is nobody in particular.
const fn admin(ok: u16) -> Row {
    [401, 403, 403, 403, 403, 401, ok, 403, 401, 401, 401, 401, 401, 403]
}
/// Everybody who is signed in; a preview may only look at usage.
const fn me(ok: u16) -> Row {
    [401, ok, ok, ok, ok, 401, ok, 403, 401, 401, 401, 401, 401, 403]
}
const fn token(which: usize, ok: u16) -> Row {
    let mut r = [401; 14];
    r[which] = ok;
    r
}

#[rustfmt::skip]
fn expectations(f: &Fix) -> Vec<(&'static str, &'static str, String, String, Row)> {
    let (u, g, m, i, ch, own) = (f.id("no grant"), &f.group, &f.monitor_id, &f.invite, &f.channel, &f.own_channel);
    let e = |m, t: &'static str, id: &str, b: Value, r| {
        let uri = match t.find('{') { Some(a) => format!("{}{id}{}", &t[..a], &t[t.find('}').unwrap() + 1..]), None => format!("{t}{id}") };
        (m, t, uri, if b.is_null() { String::new() } else { b.to_string() }, r)
    };
    let n = Value::Null;
    let o = || json!({});
    let dead = "0".repeat(64);
    // who:           anon none grp  dir  own  susp adm  mon  ing  gw   scr  view login prev
    // The login password has no rights beside an admin: like nobody.
    let read: Row  = [401, 200, 200, 200, 200, 401, 200, 200, 401, 401, 401, 200, 401, 200];
    let g_ok: Row  = [401, 404, 200, 200, 404, 401, 200, 200, 401, 401, 401, 200, 401, 200]; // granted team account
    let g_no: Row  = [401, 404, 404, 404, 404, 401, 200, 200, 401, 401, 401, 200, 401, 404]; // shared, granted to nobody
    let g_ad: Row  = [401, 404, 404, 404, 404, 401, 200, 404, 401, 401, 401, 404, 401, 404]; // of an admin, also of another one
    let g_my: Row  = [401, 404, 404, 404, 200, 401, 200, 404, 401, 401, 401, 404, 401, 404]; // the owner's own
    let mlist: Row = [401, 200, 200, 200, 200, 401, 200, 403, 401, 401, 401, 401, 401, 403];
    let make: Row  = [401, 201, 201, 201, 201, 401, 201, 403, 401, 401, 401, 401, 401, 403];
    let m_ok = |c| -> Row { [401, 404, 403, 403, 404, 401, c, 403, 401, 401, 401, 401, 401, 403] };
    let m_no = |c| -> Row { [401, 404, 404, 404, 404, 401, c, 403, 401, 401, 401, 401, 401, 403] };
    let m_my = |c| -> Row { [401, 404, 404, 404, c, 401, c, 403, 401, 401, 401, 401, 401, 403] };
    // An admin's own account: to every other person it is like any person's.
    let m_boss = |c| -> Row { [401, 404, 404, 404, 404, 401, c, 403, 401, 401, 401, 401, 401, 403] };
    let op = |c| -> Row    { [401, 403, 403, 403, 403, 401, c, 403, 401, 401, 401, 401, 401, 403] };
    let used: Row  = [401, 404, 200, 200, 404, 401, 200, 403, 401, 401, 401, 401, 401, 403];
    let hidden: Row = [401, 404, 404, 404, 404, 401, 200, 403, 401, 401, 401, 401, 401, 403];
    let owner_only = |c| -> Row { [401, 404, 404, 404, c, 401, 404, 403, 401, 401, 401, 401, 401, 403] };
    // Logging in is up to the person, even for admins.
    let own_login = |c, adm| -> Row { [401, 404, 404, 404, c, 401, adm, 403, 401, 401, 401, 401, 401, 403] };
    let acc = |a: &str| json!({ "kind": "account", "id": a });
    vec![
        e("GET", "/healthz", "", n.clone(), all(200)),
        e("GET", FONT_PATH, "", n.clone(), all(200)),
        e("GET", "/fonts/pretendard-license.txt", "", n.clone(), all(200)),
        // The browser's own dialog asks for the view password here.
        e("GET", "/", "", n.clone(), [401, 200, 200, 200, 200, 401, 200, 200, 401, 401, 401, 200, 401, 200]),
        e("GET", "/signin", "", n.clone(), all(200)),
        e("GET", "/setup", "", n.clone(), all(200)),
        e("GET", "/invite", "", n.clone(), all(200)),
        e("GET", "/reset", "", n.clone(), all(200)),
        e("GET", "/monitor", "", n.clone(), all(200)),
        e("GET", "/admin", "", n.clone(), all(200)),
        e("GET", "/team", "", n.clone(), all(200)),
        e("GET", "/help", "", n.clone(), all(200)),
        e("GET", "/help/img/{name}", "main.ko.webp", n.clone(), all(200)),
        e("GET", "/help/img/{name}", "nothing.webp", n.clone(), all(404)),
        e("GET", "/manifest.webmanifest", "", n.clone(), all(200)),
        e("GET", "/pwa/{name}", "icon-192.png", n.clone(), all(200)),
        e("GET", "/pwa/{name}", "nothing.png", n.clone(), all(404)),
        e("GET", "/sw.js", "", n.clone(), all(200)),

        e("GET", "/api/v1/accounts", "", n.clone(), read),
        e("GET", "/api/v1/stats/week", "", n.clone(), read),
        e("GET", "/api/v1/history", "?kind=weekly&account_id=claude-01", n.clone(), g_ok),
        e("GET", "/api/v1/history", "?kind=weekly&account_id=codex-01", n.clone(), g_no),
        e("GET", "/api/v1/history", &format!("?kind=weekly&account_id={}", f.mine), n.clone(), g_my),
        e("GET", "/api/v1/history", &format!("?kind=weekly&account_id={}", f.boss), n.clone(), g_ad),
        e("GET", "/api/v1/history", &format!("?kind=weekly&account_id={}", f.peer), n.clone(), g_ad),
        e("GET", "/api/v1/history", "?kind=weekly&account_id=nobody", n.clone(), [401, 404, 404, 404, 404, 401, 404, 404, 401, 401, 401, 404, 401, 404]),

        e("GET", "/api/v1/me", "", n.clone(), all(200)),
        e("POST", "/api/v1/setup", "", json!({ "login_password": LOGIN_PW, "email": "e@x.test", "name": "Eve", "password": "long enough" }), all(409)),
        e("POST", "/api/v1/signin", "", json!({ "email": "ann@x.test", "password": "wrong password" }), all(401)),
        e("POST", "/api/v1/signout", "", o(), all(204)),
        e("POST", "/api/v1/invite/open", "", json!({ "token": dead }), all(410)),
        e("POST", "/api/v1/invite/accept", "", json!({ "token": dead, "name": "Eve", "password": "long enough" }), all(410)),
        e("POST", "/api/v1/reset/open", "", json!({ "token": dead }), all(410)),
        e("POST", "/api/v1/reset/accept", "", json!({ "token": dead, "password": "long enough" }), all(410)),

        e("PATCH", "/api/v1/me", "", json!({ "mail_copies": false }), me(200)),
        e("POST", "/api/v1/me/password", "", json!({ "old": "wrong", "new": "long enough" }), me(403)),
        e("GET", "/api/v1/me/sessions", "", n.clone(), me(200)),
        e("POST", "/api/v1/me/sessions/{id}/end", "s-none", o(), me(404)),
        e("GET", "/api/v1/me/tokens", "", n.clone(), me(200)),
        e("POST", "/api/v1/me/tokens", "", json!({ "name": "Laptop", "password": "wrong password" }), me(403)),
        e("POST", "/api/v1/me/tokens/{id}/delete", "t-none", o(), me(404)),
        e("GET", "/api/v1/people/{id}/tokens", &u, n.clone(), admin(200)),
        ("POST", "/api/v1/people/{id}/tokens/{tid}/delete", format!("/api/v1/people/{u}/tokens/t-none/delete"), "{}".into(), admin(404)),
        // A personal token, and nothing else: no session, no password, no program's token.
        e("POST", "/api/v1/inuse/ping", "", json!({ "provider": "claude", "email": "claude-01@mail.test" }), all(401)),
        e("POST", "/mcp", "", json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }), all(401)),
        e("GET", "/mcp", "", n.clone(), all(405)),
        e("GET", "/hook/aiscouter-hook.sh", "", n.clone(), all(200)),
        e("GET", "/hook/aiscouter-hook.ps1", "", n.clone(), all(200)),
        e("GET", "/api/v1/me/notices", "", n.clone(), me(200)),
        e("POST", "/api/v1/me/notices/read", "", json!({ "up_to": 5 }), me(204)),
        e("POST", "/api/v1/use/start", "", acc("claude-01"), used),
        e("POST", "/api/v1/use/start", "", acc("codex-01"), hidden),
        e("POST", "/api/v1/use/start", "", acc(&f.mine), me(404)),
        e("POST", "/api/v1/use/start", "", acc(&f.boss), me(404)),
        e("POST", "/api/v1/use/extend", "", acc("claude-01"), [401, 404, 200, 409, 404, 401, 200, 403, 401, 401, 401, 401, 401, 403]),
        e("POST", "/api/v1/use/stop", "", acc("claude-01"), used),
        // Somebody else's mark: admins only.
        e("POST", "/api/v1/use/stop", "", json!({ "kind": "account", "id": "claude-01", "person_id": f.id("group grant") }), [401, 403, 200, 403, 403, 401, 200, 403, 401, 401, 401, 401, 401, 403]),
        // "Tell me when it opens": nothing here is spent, so who sees it hears 409.
        e("GET", "/api/v1/watches", "", n.clone(), me(200)),
        e("PUT", "/api/v1/watches/{account_id}", "claude-01", n.clone(), [401, 403, 409, 409, 403, 401, 409, 403, 401, 401, 401, 401, 401, 403]),
        e("PUT", "/api/v1/watches/{account_id}", &f.mine, n.clone(), [401, 403, 403, 403, 409, 401, 409, 403, 401, 401, 401, 401, 401, 403]),
        e("PUT", "/api/v1/watches/{account_id}", "codex-99", n.clone(), [401, 403, 403, 403, 403, 401, 403, 403, 401, 401, 401, 401, 401, 403]),
        e("DELETE", "/api/v1/watches/{account_id}", "claude-01", n.clone(), me(204)),

        e("GET", "/api/v1/manage/accounts", "", n.clone(), mlist),
        e("GET", "/api/v1/manage/accounts", "?scope=own", n.clone(), mlist),
        e("POST", "/api/v1/manage/accounts", "", json!({ "provider": "claude", "label": "x" }), make),
        e("POST", "/api/v1/manage/accounts", "", json!({ "provider": "claude", "label": "x", "groups": [g] }), [401, 403, 403, 403, 403, 401, 201, 403, 401, 401, 401, 401, 401, 403]),
        e("POST", "/api/v1/manage/accounts/bulk", "", json!({ "accounts": [{ "provider": "claude", "label": "x" }] }), make),
        // Whose it becomes: their own for everybody, shared for admins only.
        e("POST", "/api/v1/manage/accounts", "", json!({ "provider": "claude", "label": "x", "scope": "own" }), make),
        e("POST", "/api/v1/manage/accounts", "", json!({ "provider": "claude", "label": "x", "scope": "shared" }), op(201)),
        e("POST", "/api/v1/manage/accounts", "", json!({ "provider": "claude", "label": "x", "scope": "own", "groups": [g] }), me(403)),
        e("POST", "/api/v1/manage/accounts/bulk", "", json!({ "accounts": [{ "provider": "claude", "label": "x" }], "scope": "own" }), make),
        e("POST", "/api/v1/manage/accounts/bulk", "", json!({ "accounts": [{ "provider": "claude", "label": "x" }], "scope": "shared" }), op(201)),
        e("PATCH", "/api/v1/manage/accounts/{id}", "claude-01", json!({ "enabled": false }), m_ok(200)),
        e("PATCH", "/api/v1/manage/accounts/{id}", "codex-01", json!({ "enabled": false }), m_no(200)),
        e("PATCH", "/api/v1/manage/accounts/{id}", &f.mine, json!({ "label": "new" }), m_my(200)),
        e("POST", "/api/v1/manage/accounts/{id}/delete", "claude-01", json!({ "keep_history": true }), m_ok(204)),
        e("POST", "/api/v1/manage/accounts/{id}/delete", "codex-01", json!({ "keep_history": true }), m_no(204)),
        e("POST", "/api/v1/manage/accounts/{id}/delete", &f.mine, json!({ "keep_history": true }), m_my(204)),
        e("PATCH", "/api/v1/manage/accounts/{id}", &f.boss, json!({ "label": "new" }), m_boss(200)),
        e("PATCH", "/api/v1/manage/accounts/{id}", &f.peer, json!({ "enabled": false }), m_boss(200)),
        e("POST", "/api/v1/manage/accounts/{id}/delete", &f.boss, json!({ "keep_history": true }), m_boss(204)),
        e("POST", "/api/v1/manage/accounts/{id}/delete", &f.peer, json!({ "keep_history": true }), m_boss(204)),
        e("POST", "/api/v1/manage/accounts/{id}/share", &f.mine, json!({ "all": true, "groups": [] }), own_login(200, 403)),
        e("POST", "/api/v1/manage/accounts/{id}/share", &f.mine, json!({ "all": false, "groups": [] }), m_my(200)),
        e("POST", "/api/v1/manage/accounts/{id}/share", &f.boss, json!({ "all": false, "groups": [g] }), m_boss(200)),
        e("POST", "/api/v1/manage/accounts/{id}/share", &f.peer, json!({ "all": false, "groups": [g] }), m_boss(403)),
        // A team account has an access list of its own.
        e("POST", "/api/v1/manage/accounts/{id}/share", "claude-01", json!({ "all": true, "groups": [] }), m_ok(403)),
        e("POST", "/api/v1/manage/accounts/{id}/owner", "claude-01", json!({ "owner": u }), admin(200)),
        e("POST", "/api/v1/manage/accounts/{id}/owner", &f.mine, json!({ "owner": null }), admin(200)),
        e("POST", "/api/v1/manage/accounts/{id}/owner", &f.boss, json!({ "owner": u }), admin(200)),
        e("POST", "/api/v1/manage/accounts/{id}/owner", &f.peer, json!({ "owner": f.id("admin") }), admin(200)),
        e("POST", "/api/v1/manage/accounts/{id}/owner", "claude-01", json!({}), admin(422)),
        e("POST", "/api/v1/manage/accounts/{id}/owner", "claude-99", json!({ "owner": u }), admin(404)),
        e("POST", "/api/v1/manage/resume", "", o(), op(204)),
        e("GET", "/api/v1/manage/backup", "", n.clone(), op(200)),

        e("GET", "/api/v1/login/config", "", n.clone(), [403, 200, 200, 200, 200, 403, 200, 403, 403, 403, 403, 200, 403, 403]),
        e("POST", "/api/v1/login/unlock", "", json!({ "password": LOGIN_PW }), all(404)),
        e("POST", "/api/v1/login/lock", "", o(), all(404)),
        e("GET", "/api/v1/login/sessions", "", n.clone(), mlist),
        e("POST", "/api/v1/login/start", "", json!({ "account_id": "claude-01" }), m_ok(201)),
        e("POST", "/api/v1/login/start", "", json!({ "account_id": "codex-01" }), m_no(201)),
        e("POST", "/api/v1/login/start", "", json!({ "account_id": f.mine }), own_login(201, 403)),
        e("POST", "/api/v1/login/start", "", json!({ "account_id": f.boss }), m_boss(201)),
        e("POST", "/api/v1/login/start", "", json!({ "account_id": f.peer }), m_boss(403)),
        // SHARED, OWN, BOSS and PEER stand for login sessions that are running.
        e("GET", "/api/v1/login/sessions/{sid}", "SHARED", n.clone(), m_no(200)),
        e("GET", "/api/v1/login/sessions/{sid}", "OWN", n.clone(), owner_only(200)),
        e("GET", "/api/v1/login/sessions/{sid}", "BOSS", n.clone(), m_boss(200)),
        e("GET", "/api/v1/login/sessions/{sid}", "PEER", n.clone(), m_boss(404)),
        e("POST", "/api/v1/login/sessions/{sid}/input", "SHARED", json!({ "line": "x" }), m_no(204)),
        e("POST", "/api/v1/login/sessions/{sid}/input", "OWN", json!({ "line": "x" }), owner_only(204)),
        e("POST", "/api/v1/login/sessions/{sid}/input", "BOSS", json!({ "line": "x" }), m_boss(204)),
        e("POST", "/api/v1/login/sessions/{sid}/input", "PEER", json!({ "line": "x" }), m_boss(404)),
        e("POST", "/api/v1/login/sessions/{sid}/cancel", "SHARED", o(), m_no(204)),
        e("POST", "/api/v1/login/sessions/{sid}/cancel", "OWN", o(), owner_only(204)),
        e("POST", "/api/v1/login/sessions/{sid}/cancel", "BOSS", o(), m_boss(204)),
        e("POST", "/api/v1/login/sessions/{sid}/cancel", "PEER", o(), m_boss(404)),

        e("GET", "/api/v1/people", "", n.clone(), admin(200)),
        e("GET", "/api/v1/people/{id}", &u, n.clone(), admin(200)),
        e("PATCH", "/api/v1/people/{id}", &u, json!({ "role": "admin" }), admin(200)),
        e("POST", "/api/v1/people/{id}/suspend", &u, o(), admin(200)),
        e("POST", "/api/v1/people/{id}/resume", &u, o(), admin(200)),
        e("POST", "/api/v1/people/{id}/delete", &u, json!({ "keep_history": false }), admin(200)),
        e("POST", "/api/v1/people/{id}/reset-link", &u, o(), admin(201)),
        e("POST", "/api/v1/invites", "", json!({ "email": "z@x.test", "role": "admin" }), admin(201)),
        e("POST", "/api/v1/invites/{id}/renew", i, o(), admin(201)),
        e("POST", "/api/v1/invites/{id}/delete", i, o(), admin(204)),
        e("GET", "/api/v1/groups", "", n.clone(), admin(200)),
        e("POST", "/api/v1/groups", "", json!({ "name": "New" }), admin(201)),
        e("PATCH", "/api/v1/groups/{id}", g, json!({ "name": "New" }), admin(204)),
        e("POST", "/api/v1/groups/{id}/delete", g, o(), admin(204)),
        e("POST", "/api/v1/groups/{id}/people", g, json!({ "person_id": u, "member": true }), admin(204)),
        e("POST", "/api/v1/groups/{id}/items", g, json!({ "kind": "account", "id": "codex-01", "member": true }), admin(204)),
        // A person's own account cannot be shared.
        e("POST", "/api/v1/groups/{id}/items", g, json!({ "kind": "account", "id": f.mine, "member": true }), admin(404)),
        e("POST", "/api/v1/groups/{id}/managers", g, json!({ "person_id": f.id("group grant"), "manager": true }), admin(204)),
        // Nobody manages a group here: these are for admins only.
        e("GET", "/api/v1/team", "", n.clone(), me(200)),
        e("GET", "/api/v1/team/{id}", g, n.clone(), admin(200)),
        e("POST", "/api/v1/team/{id}/people", g, json!({ "person_id": u, "member": true }), admin(204)),
        e("POST", "/api/v1/team/{id}/invites", g, json!({ "email": "t@x.test" }), admin(201)),
        e("POST", "/api/v1/team/invites", "", json!({ "email": "t@x.test", "groups": [g] }), admin(201)),
        e("POST", "/api/v1/team/people", "", json!({ "person_id": u, "groups": [g] }), admin(204)),
        ("POST", "/api/v1/team/{id}/invites/{inv}/renew", format!("/api/v1/team/{g}/invites/{}/renew", f.group_invite), "{}".into(), admin(201)),
        ("POST", "/api/v1/team/{id}/invites/{inv}/delete", format!("/api/v1/team/{g}/invites/{}/delete", f.group_invite), "{}".into(), admin(204)),
        e("GET", "/api/v1/team/{id}/notices", g, n.clone(), admin(200)),
        e("PUT", "/api/v1/team/{id}/notices", g, group_plan(g), admin(200)),
        ("PUT", "/api/v1/team/{id}/notices/accounts/{acct}", format!("/api/v1/team/{g}/notices/accounts/claude-01"), json!({ "off": true }).to_string(), admin(404)),
        e("GET", "/api/v1/team/{id}/audit", g, n.clone(), admin(200)),
        e("GET", "/api/v1/team/{id}/report", g, n.clone(), admin(200)),
        e("GET", "/api/v1/report", "", n.clone(), admin(200)),
        e("GET", "/api/v1/report", "?format=csv", n.clone(), admin(200)),
        e("PUT", "/api/v1/report/prices/{id}", "claude-01", json!({ "price": { "amount": 20, "currency": "USD" } }), admin(200)),
        e("PUT", "/api/v1/report/prices/{id}", "claude-01", json!({}), admin(422)),
        e("PUT", "/api/v1/report/prices/{id}", "claude-99", json!({ "price": null }), admin(404)),
        e("POST", "/api/v1/grants", "", json!({ "person_id": u, "kind": "account", "id": "codex-01", "allowed": true }), admin(204)),
        e("POST", "/api/v1/grants", "", json!({ "person_id": u, "kind": "account", "id": f.mine, "allowed": true }), admin(404)),
        e("POST", "/api/v1/grants", "", json!({ "person_id": u, "kind": "account", "id": f.boss, "allowed": true }), admin(404)),
        e("GET", "/api/v1/shared", "", n.clone(), admin(200)),
        e("PATCH", "/api/v1/shared/use", "", json!({ "kind": "account", "id": "claude-01", "enabled": false }), admin(200)),
        e("GET", "/api/v1/monitors", "", n.clone(), admin(200)),
        e("POST", "/api/v1/monitors", "", json!({ "name": "M", "scope": "all" }), admin(201)),
        e("POST", "/api/v1/monitors/{id}/renew", m, o(), admin(201)),
        e("POST", "/api/v1/monitors/{id}/delete", m, o(), admin(204)),
        e("GET", "/api/v1/audit", "", n.clone(), admin(200)),
        e("GET", "/api/v1/settings", "", n.clone(), admin(200)),
        e("PATCH", "/api/v1/settings", "", json!({ "own_account_limit": 3 }), admin(200)),
        e("POST", "/api/v1/settings/smtp/test", "", o(), admin(409)),
        e("GET", "/api/v1/settings/ranges", "", n.clone(), admin(200)),
        e("PUT", "/api/v1/settings/ranges", "", json!({ "ranges": [] }), admin(200)),

        e("GET", "/api/v1/notices/shared", "", n.clone(), admin(200)),
        e("PUT", "/api/v1/notices/shared", "", o(), admin(200)),
        e("PUT", "/api/v1/notices/shared/accounts/{id}", "claude-01", json!({ "off": true }), admin(204)),
        // Admins do not set the notices of somebody's own account.
        e("PUT", "/api/v1/notices/shared/accounts/{id}", &f.mine, json!({ "off": true }), admin(404)),
        e("PUT", "/api/v1/notices/shared/accounts/{id}", &f.boss, json!({ "off": true }), admin(404)),
        e("POST", "/api/v1/notices/shared/channels", "", json!({ "kind": "generic", "name": "G", "url": "https://hook.example.com/x" }), admin(201)),
        e("PATCH", "/api/v1/notices/shared/channels/{id}", ch, json!({ "enabled": false }), admin(200)),
        e("PATCH", "/api/v1/notices/shared/channels/{id}", own, json!({ "enabled": false }), admin(404)),
        e("POST", "/api/v1/notices/shared/channels/{id}/delete", ch, o(), admin(204)),
        e("POST", "/api/v1/notices/shared/channels/{id}/test", ch, o(), admin(200)),
        e("GET", "/api/v1/notices/own", "", n.clone(), me(200)),
        e("PUT", "/api/v1/notices/own", "", o(), me(200)),
        e("PUT", "/api/v1/notices/own/accounts/{id}", &f.mine, json!({ "off": true }), owner_only(204)),
        e("PUT", "/api/v1/notices/own/accounts/{id}", &f.boss, json!({ "off": true }), m_boss(204)),
        e("PUT", "/api/v1/notices/own/accounts/{id}", &f.peer, json!({ "off": true }), me(404)),
        // Users cannot touch the notices of team accounts.
        e("PUT", "/api/v1/notices/own/accounts/{id}", "claude-01", json!({ "off": true }), me(404)),
        e("POST", "/api/v1/notices/own/channels", "", json!({ "kind": "google_chat", "name": "C", "url": "https://chat.googleapis.com/v1/spaces/B/messages?key=K1&token=T1" }), me(201)),
        e("POST", "/api/v1/notices/own/channels", "", json!({ "kind": "generic", "name": "C", "url": "https://hook.example.com/x" }), me(403)),
        e("PATCH", "/api/v1/notices/own/channels/{id}", own, json!({ "enabled": false }), owner_only(200)),
        e("POST", "/api/v1/notices/own/channels/{id}/delete", own, o(), owner_only(204)),
        e("POST", "/api/v1/notices/own/channels/{id}/test", own, o(), owner_only(200)),

        e("POST", "/api/v1/ingest", "", json!({ "account_id": "claude-01", "provider": "claude", "status": "ok", "collected_at": "x" }), token(8, 204)),
        e("GET", "/api/v1/collector/desired", "?wait=0", n.clone(), token(8, 200)),
        e("POST", "/api/v1/collector/report", "", json!({ "revision": 1, "workers": [] }), token(8, 204)),
        e("GET", "/api/v1/gateway/next", "?wait=0", n.clone(), token(9, 204)),
        e("POST", "/api/v1/gateway/sessions/{sid}/output", "SHARED", json!({ "seq": 1, "text": "x" }), token(9, 204)),
        e("GET", "/api/v1/gateway/sessions/{sid}/input", "SHARED", n.clone(), token(9, 200)),
        e("POST", "/api/v1/gateway/sessions/{sid}/finish", "SHARED", json!({ "ok": true }), token(9, 204)),
        e("DELETE", "/api/v1/accounts/{account_id}", "claude-01", n, token(10, 204)),
    ]
}

/// A plan for a group's notices that goes to its members.
pub fn group_plan(g: &str) -> Value {
    let to = json!({ "admins": false, "groups": [g] });
    json!({ "action": { "to": to }, "usage": { "to": to } })
}

/// A server on this machine in the place of Google Chat.
fn fake_chat() -> SocketAddr {
    use std::io::{Read, Write};
    static ADDR: OnceLock<SocketAddr> = OnceLock::new();
    *ADDR.get_or_init(|| {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let a = l.local_addr().unwrap();
        std::thread::spawn(move || {
            for mut s in l.incoming().flatten() {
                let _ = s.read(&mut [0u8; 4096]);
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\n{}");
            }
        });
        a
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn every_route_against_every_requester() {
    let covered = check(fixture, expectations).await;
    let routes: HashSet<_> = table().iter().map(|r| (r.method, r.path)).collect();
    assert_eq!(routes.difference(&covered).collect::<Vec<_>>(), Vec::<&(&str, &str)>::new(), "routes without an expectation");
    assert_eq!(covered.difference(&routes).collect::<Vec<_>>(), Vec::<&(&str, &str)>::new());
    assert_eq!(routes.len(), table().len());
}

type Rows = Vec<(&'static str, &'static str, String, String, Row)>;

async fn check(fixture: fn() -> Fix, expectations: fn(&Fix) -> Rows) -> HashSet<(&'static str, &'static str)> {
    let chat = fake_chat();
    let rows = expectations(&fixture()).len();
    let mut covered = HashSet::new();
    let mut wrong = vec![];
    for i in 0..rows {
        for (w, who) in WHO.iter().enumerate() {
            let mut f = fixture();
            let mut net = wire::Net::new(None).unwrap();
            net.fake_chat = Some(chat);
            f.st.net = Arc::new(net);
            f.app = router(f.st.clone());
            let (method, template, uri, body, want) = expectations(&f).swap_remove(i);
            let mut uri = uri;
            for (name, account) in [("SHARED", "codex-01"), ("OWN", f.mine.as_str()), ("BOSS", f.boss.as_str()), ("PEER", f.peer.as_str())] {
                if uri.contains(name) {
                    let sid = f.st.login.start(account, "claude", "x".into(), Instant::now()).unwrap();
                    f.st.login.take_job(Instant::now(), None, 1).unwrap();
                    f.st.login.gw_output(&sid, 1, "hello".into(), Instant::now()).unwrap();
                    uri = uri.replace(name, &sid);
                }
            }
            covered.insert((method, template));
            let (c, v) = f.go(who, method, &uri, &body).await;
            if c.as_u16() != want[w] {
                wrong.push(format!("{who}: {method} {uri} {body}: {c} instead of {} {v}", want[w]));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    covered
}

/// The same with accounts whose owners let others look. `own accounts of`:
/// olga (the "owner"), shared through the group Team; the admin, shared with
/// all; sven, suspended, shared with all. "group grant" is in Team, "direct
/// grant" was.
fn lent() -> Fix {
    let f = fixture();
    with_db_now(&f.st, |c| {
        let p = |k: &str| people::get(c, &f.id(k));
        let team = people::add_group(c, "Team", 1)?;
        for k in ["owner", "group grant", "direct grant"] {
            people::group_person(c, &team, &f.id(k), true)?;
        }
        let share = |by: &str, id: &str, all: bool, groups: Vec<String>| {
            let m = registry::live(c, id)?.unwrap();
            aiscouter_hub::share::set(c, &p(by)?, &m, &aiscouter_hub::share::Sharing { all, groups })
        };
        share("owner", &f.mine, false, vec![team.clone()])?;
        share("admin", &f.boss, true, vec![])?;
        // `peer` becomes the suspended person's, shared while they were active.
        c.execute("UPDATE managed SET owner = ?1 WHERE account_id = ?2", [&f.id("suspended"), &f.peer])?;
        share("suspended", &f.peer, true, vec![])?;
        people::group_person(c, &team, &f.id("direct grant"), false)?;
        Ok(())
    });
    f
}

#[rustfmt::skip]
fn lent_expectations(f: &Fix) -> Rows {
    // who:           anon none grp  dir  own  susp adm  mon  ing  gw   scr  view login prev
    let look: [Row; 3] = [
        [401, 404, 200, 404, 200, 401, 200, 404, 401, 401, 401, 404, 401, 200], // through the group; a former member sees nothing
        [401, 200, 200, 200, 200, 401, 200, 404, 401, 401, 401, 404, 401, 200], // with all: people who sign in, not walls or the view password
        [401, 404, 404, 404, 404, 401, 200, 404, 401, 401, 401, 404, 401, 404], // of somebody who is suspended
    ];
    let mut rows = vec![];
    for (id, see) in [&f.mine, &f.boss, &f.peer].into_iter().zip(look) {
        let mine = |who: usize| (id == &f.mine && who == 4) || (id == &f.boss && who == 6);
        // May be changed by the owner and, but for the login, by admins. Who only looks: 403.
        let write = |ok: u16, login: bool| -> Row { std::array::from_fn(|w| match see[w] { 200 if mine(w) || (w == 6 && !login) => ok, 200 => 403, _ if w == 7 || w == 13 => 403, _ if w == 11 => 401, x => x }) };
        // Everybody who sees it may say that they use it.
        let mark: Row = std::array::from_fn(|w| match see[w] { _ if w == 7 || w == 13 => 403, _ if w == 11 => 401, x => x });
        let uri = |s: &str| format!("/api/v1/manage/accounts/{id}{s}");
        rows.push(("GET", "/api/v1/history", format!("/api/v1/history?kind=weekly&account_id={id}"), String::new(), see));
        rows.push(("PATCH", "/api/v1/manage/accounts/{id}", uri(""), json!({ "label": "x" }).to_string(), write(200, false)));
        rows.push(("POST", "/api/v1/manage/accounts/{id}/delete", uri("/delete"), json!({ "keep_history": true }).to_string(), write(204, false)));
        rows.push(("POST", "/api/v1/manage/accounts/{id}/share", uri("/share"), json!({ "all": false, "groups": [] }).to_string(), write(200, false)));
        rows.push(("POST", "/api/v1/login/start", "/api/v1/login/start".into(), json!({ "account_id": id }).to_string(), write(201, true)));
        rows.push(("POST", "/api/v1/use/start", "/api/v1/use/start".into(), json!({ "kind": "account", "id": id }).to_string(), mark));
        rows.push(("PUT", "/api/v1/notices/own/accounts/{id}", format!("/api/v1/notices/own/accounts/{id}"), json!({ "off": true }).to_string(), std::array::from_fn(|w| if mine(w) { 204 } else if w == 7 || w == 13 { 403 } else if see[w] == 401 || w == 11 { 401 } else { 404 })));
    }
    rows
}

#[tokio::test(flavor = "multi_thread")]
async fn accounts_that_their_owners_share_the_view_of() {
    check(lent, lent_expectations).await;
    // What is shown, and what is not.
    let f = lent();
    let find = |v: &Value, id: &str| v["accounts"].as_array().unwrap().iter().find(|a| a["account_id"] == id).cloned();
    for (who, id, via) in [("group grant", &f.mine, json!(["Team"])), ("no grant", &f.boss, json!([null])), ("preview", &f.mine, json!(["Team"]))] {
        let (_, v) = f.go(who, "GET", "/api/v1/accounts", "").await;
        let a = find(&v, id).unwrap();
        assert_eq!((a["shared"].as_bool(), a["mine"].as_bool(), a["can_manage"].as_bool(), a["can_use"].as_bool()), (Some(false), Some(false), Some(false), Some(who != "preview")));
        assert!(a["email"].is_null() && a["error"].is_null() && a["sharing"].is_null() && a["owner"]["id"].is_null(), "{a}");
        assert_eq!((&a["via"], a["owner"]["name"].as_str()), (&via, Some(if id == &f.mine { "olga" } else { "Ann" })));
        assert!(f.go(who, "GET", "/api/v1/stats/week", "").await.1.to_string().contains(id.as_str()), "it counts in their week");
    }
    let (_, v) = f.go("admin", "GET", "/api/v1/accounts", "").await;
    let a = find(&v, &f.mine).unwrap();
    assert_eq!((a["sharing"]["groups"][0]["name"].as_str(), a["email"].is_null()), (Some("Team"), false), "admins see it whole");
    // It is never managed, listed or logged in by those who look.
    for p in ["/api/v1/manage/accounts", "/api/v1/notices/own", "/api/v1/login/sessions"] {
        assert!(!f.go("group grant", "GET", p, "").await.1.to_string().contains(f.mine.as_str()), "{p}");
    }
}

#[tokio::test]
async fn a_group_share_ends_with_the_owners_membership_however_that_ended() {
    let f = lent();
    let sees = |who: &'static str| { let f = &f; async move { f.go(who, "GET", "/api/v1/accounts", "").await.1.to_string().contains(f.mine.as_str()) } };
    assert!(sees("group grant").await);
    // Straight in the database: the share itself is still there.
    with_db_now(&f.st, |c| c.execute("DELETE FROM group_people WHERE person_id = ?1", [f.id("owner")]).map_err(Into::into));
    assert!(!sees("group grant").await && !sees("preview").await && sees("owner").await);
    assert_eq!(with_db_now(&f.st, |c| Ok(c.query_row("SELECT COUNT(*) FROM shares WHERE account_id = ?1", [&f.mine], |r| r.get::<_, i64>(0))?)), 1);
    // Admins share with any group.
    with_db_now(&f.st, |c| c.execute("UPDATE people SET role = 'admin' WHERE id = ?1", [f.id("owner")]).map_err(Into::into));
    assert!(sees("group grant").await);
}

#[tokio::test]
async fn everybody_gets_only_their_own_view() {
    let f = fixture();
    let sids: Vec<String> = ["claude-01", "codex-01", &f.mine, &f.boss].iter().map(|a| f.st.login.start(a, "claude", "x".into(), Instant::now()).unwrap()).collect();
    assert_eq!(sids.len(), 4);
    let (a, b, m, o, p) = ("claude-01", "codex-01", f.mine.as_str(), f.boss.as_str(), f.peer.as_str());
    for (who, see, manage) in [
        ("no grant", vec![], vec![]),
        ("group grant", vec![a], vec![]),
        ("direct grant", vec![a], vec![]),
        ("owner", vec![m], vec![m]),
        ("admin", vec![a, b, m, o, p], vec![a, b, m, o, p]),
        ("other admin", vec![a, b, m, o, p], vec![a, b, m, o, p]),
        ("monitor", vec![a, b], vec![]),
        ("shared view", vec![a, b], vec![]),
        ("preview", vec![a], vec![]),
    ] {
        let ids = |v: &Value, k: &str| {
            let mut l: Vec<String> = v[k].as_array().unwrap().iter().map(|a| a["account_id"].as_str().unwrap().to_string()).filter(|i| i != "mock-01").collect();
            l.sort();
            l
        };
        let mut see: Vec<String> = see.iter().map(|s| s.to_string()).collect();
        see.sort();
        let (_, v) = f.go(who, "GET", "/api/v1/accounts", "").await;
        assert_eq!(ids(&v, "accounts"), see, "{who}");
        for x in v["accounts"].as_array().unwrap().iter().filter(|x| x["account_id"] != "mock-01") {
            let id = x["account_id"].as_str().unwrap();
            assert_eq!(x["can_manage"], manage.contains(&id), "{who} {id}");
            assert_eq!(x["mine"], (who, id) == ("owner", m) || (who, id) == ("admin", o) || (who, id) == ("other admin", p), "{who} {id}");
            assert_eq!(x["shared"], id == a || id == b);
            // Emails are for people, never for a wall.
            assert_eq!(x["email"].is_null(), who == "monitor" || who == "shared view");
            if let Some(name) = [(m, "olga"), (o, "Ann"), (p, "Paul")].iter().find(|x| x.0 == id).map(|x| x.1) {
                assert_eq!((x["owner"]["name"].as_str(), x["use"].is_null(), x["can_use"].as_bool()), (Some(name), true, Some(false)));
            }
            if id == a {
                let names: Vec<&str> = x["use"]["users"].as_array().unwrap().iter().map(|u| u["name"].as_str().unwrap()).collect();
                let want = if who == "group grant" { vec!["gina", "Ann"] } else { vec!["Ann", "gina"] };
                assert_eq!(names.len(), 2, "{who}: the suspended person does not count");
                assert!(names == want || who != "group grant", "oneself first");
                assert_eq!(x["use"].to_string().contains("person_id"), who.ends_with("admin"), "{who}");
                // The view password shows names for the list and nothing more.
                assert_eq!(x["use"]["users"][0]["started_at"].is_null() && x["use"]["users"][0]["ends_at"].is_null(), who == "shared view", "{who}");
                assert_eq!(x["can_use"], ["admin", "other admin", "group grant", "direct grant"].contains(&who), "{who}");
                let via = match who {
                    "group grant" | "preview" => json!(["Dev"]),
                    "direct grant" => json!([null]),
                    _ => json!([]),
                };
                assert_eq!(x["via"], via, "{who}");
            }
        }
        assert_eq!(v.to_string().contains("@mail.test"), !["monitor", "shared view"].contains(&who) && !see.is_empty(), "{who}");
        // The sums of the week are over the visible accounts and nothing else.
        let (_, v) = f.go(who, "GET", "/api/v1/stats/week", "").await;
        let points = |id: &str| [a, b, m, o, p].iter().position(|x| *x == id).unwrap() as f64 * 10.0 + 10.0;
        let sum: f64 = v["fleet"]["weekly_consumed"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).sum();
        assert_eq!(sum, see.iter().map(|i| points(i)).sum::<f64>(), "{who}");
        assert_eq!(ids(&v, "accounts"), see, "{who}");
        let (c, v) = f.go(who, "GET", "/api/v1/login/sessions", "").await;
        if c == StatusCode::OK {
            let mut manage = manage.iter().map(|s| s.to_string()).collect::<Vec<_>>();
            manage.sort();
            // A login belongs to the person whose account it is.
            let runs: Vec<String> = manage.iter().filter(|i| *i != p && (*i == a || *i == b || (*i == m && who == "owner") || (*i == o && who == "admin"))).cloned().collect();
            assert_eq!(ids(&v, "sessions"), runs, "{who}");
            let (_, v) = f.go(who, "GET", "/api/v1/manage/accounts", "").await;
            assert_eq!(ids(&v, "accounts"), manage, "{who}");
        }
    }
    // A hidden account and one that does not exist answer alike.
    for (m, u, b) in [("GET", "/api/v1/history?kind=weekly&account_id=ID", ""), ("PATCH", "/api/v1/manage/accounts/ID", r#"{"enabled":true}"#), ("POST", "/api/v1/login/start", r#"{"account_id":"ID"}"#)] {
        let mut answers = vec![];
        for id in ["codex-01", "codex-99"] {
            answers.push(f.go("no grant", m, &u.replace("ID", id), &b.replace("ID", id)).await);
        }
        assert_eq!(answers[0], answers[1], "{u}");
        assert_eq!(answers[0].0, StatusCode::NOT_FOUND);
    }
}

#[tokio::test]
async fn kept_history_stays_with_those_who_could_see_it() {
    let f = fixture();
    let now = now_ts();
    with_db_now(&f.st, |c| {
        registry::delete_in(c, "claude-01", true, now)?;
        people::remove(c, &f.id("owner"), true, now)?;
        Ok(())
    });
    for (who, want) in [("group grant", vec!["claude-01"]), ("no grant", vec![]), ("admin", vec!["claude-01", "codex-01", f.mine.as_str(), f.boss.as_str(), f.peer.as_str()]), ("monitor", vec!["claude-01", "codex-01"])] {
        let (_, v) = f.go(who, "GET", "/api/v1/stats/week", "").await;
        let mut ids: Vec<&str> = v["accounts"].as_array().unwrap().iter().map(|a| a["account_id"].as_str().unwrap()).filter(|i| *i != "mock-01").collect();
        ids.sort();
        let mut want = want;
        want.sort();
        assert_eq!(ids, want, "{who}");
        let (_, v) = f.go(who, "GET", "/api/v1/accounts", "").await;
        assert!(!v.to_string().contains("claude-01"), "{who}");
    }
}

#[tokio::test]
async fn access_to_a_deleted_account_can_be_taken_back() {
    let f = fixture();
    with_db_now(&f.st, |c| Ok(registry::delete_in(c, "claude-01", true, now_ts())?));
    let weeks = |who: &'static str| { let f = &f; async move { f.go(who, "GET", "/api/v1/stats/week", "").await.1.to_string().contains("claude-01") } };
    assert!(weeks("direct grant").await && weeks("group grant").await);
    let (_, v) = f.go("admin", "GET", "/api/v1/shared", "").await;
    assert_eq!(v["removed"], json!([{ "kind": "account", "id": "claude-01", "provider": "claude", "label": "claude-01", "groups": [f.group], "direct": [f.id("direct grant")] }]));
    let grant = |on: bool| json!({ "person_id": f.id("direct grant"), "kind": "account", "id": "claude-01", "allowed": on }).to_string();
    assert_eq!(f.go("admin", "POST", "/api/v1/grants", &grant(true)).await.0, StatusCode::NOT_FOUND, "nothing new is given");
    assert_eq!(f.go("admin", "POST", "/api/v1/grants", &grant(false)).await.0, StatusCode::NO_CONTENT);
    let out = json!({ "kind": "account", "id": "claude-01", "member": false }).to_string();
    assert_eq!(f.go("admin", "POST", &format!("/api/v1/groups/{}/items", f.group), &out).await.0, StatusCode::NO_CONTENT);
    assert!(!weeks("direct grant").await && !weeks("group grant").await && weeks("admin").await);
    assert_eq!(f.go("direct grant", "GET", "/api/v1/history?kind=weekly&account_id=claude-01", "").await.0, StatusCode::NOT_FOUND);
}
