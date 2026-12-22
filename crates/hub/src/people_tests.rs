//! Signing in, sessions, people and notices through the API.

use crate::access_tests::{fixture, with_db_now, Fix};
use crate::mail::tests::{read_mail, read_parts, serve, Fake};
use crate::tests::{call, call_from, test_app_cfg, BASIC, BASIC_LOGIN, BROWSER, GW, GW_TOKEN, INGEST, LOGIN_PW, NO_AUTH_POST};
use crate::*;
use aiscouter_hub::alerts;
use axum::body::Body;
use serde_json::{json, Value};
use std::sync::mpsc;
use tower::ServiceExt;

/// A browser with its cookies.
#[derive(Clone, Default)]
struct Browser {
    jar: Vec<(String, String)>,
    peer: String,
    extra: Vec<(&'static str, String)>,
    last: Vec<String>,
}

impl Browser {
    fn new(peer: &str) -> Browser {
        Browser { peer: peer.into(), ..Browser::default() }
    }
    async fn go(&mut self, app: &Router, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        let mut b = Request::builder().method(method).uri(uri).header("x-aiscouter-request", "2").header("content-type", "application/json").header("host", "10.1.2.3:8080");
        if !self.jar.is_empty() {
            b = b.header("cookie", self.jar.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("; "));
        }
        for (k, v) in &self.extra {
            b = b.header(*k, v);
        }
        let mut req = b.body(Body::from(if body.is_null() { String::new() } else { body.to_string() })).unwrap();
        req.extensions_mut().insert(ConnectInfo(Peer { addr: SocketAddr::new(self.peer.parse().unwrap(), 1), tls: false, front: false }));
        let res = app.clone().oneshot(req).await.unwrap();
        self.last = res.headers().get_all(header::SET_COOKIE).iter().map(|v| v.to_str().unwrap().to_string()).collect();
        for c in &self.last {
            let (k, v) = c.split(';').next().unwrap().split_once('=').unwrap();
            self.jar.retain(|x| x.0 != k);
            if !v.is_empty() {
                self.jar.push((k.into(), v.into()));
            }
        }
        let code = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 23).await.unwrap();
        (code, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }
    async fn post(&mut self, app: &Router, uri: &str, body: Value) -> (StatusCode, Value) {
        self.go(app, "POST", uri, body).await
    }
    async fn get(&mut self, app: &Router, uri: &str) -> (StatusCode, Value) {
        self.go(app, "GET", uri, Value::Null).await
    }
    async fn sign_in(&mut self, app: &Router, email: &str, pw: &str) -> StatusCode {
        self.post(app, "/api/v1/signin", json!({ "email": email, "password": pw })).await.0
    }
    fn session(&self) -> Option<String> {
        self.jar.iter().find(|c| c.0 == "aiscouter_session").map(|c| c.1.clone())
    }
}

const PW: &str = "correct horse";

async fn set_up(app: &Router) -> Browser {
    let mut b = Browser::new("192.0.2.10");
    let (c, v) = b.post(app, "/api/v1/setup", json!({ "login_password": LOGIN_PW, "email": "Ann@X.test", "name": "Ann", "password": PW })).await;
    assert_eq!((c, v["person"]["role"].as_str(), v["person"]["email"].as_str()), (StatusCode::CREATED, Some("admin"), Some("ann@x.test")));
    b
}

/// Invite, join and return the new person's browser and id.
async fn join(app: &Router, admin: &mut Browser, email: &str, role: &str, groups: Value) -> (Browser, String) {
    let (c, v) = admin.post(app, "/api/v1/invites", json!({ "email": email, "role": role, "groups": groups })).await;
    assert_eq!(c, StatusCode::CREATED, "{v}");
    let mut b = Browser::new("192.0.2.77");
    let (c, v) = b.post(app, "/api/v1/invite/accept", json!({ "token": v["link"]["token"], "name": email.split('@').next(), "password": PW })).await;
    assert_eq!(c, StatusCode::CREATED, "{v}");
    let id = v["person"]["id"].as_str().unwrap().to_string();
    (b, id)
}

fn app() -> (Router, AppState) {
    test_app_cfg(Some("s3cret"), Some(LOGIN_PW), false, Some(GW_TOKEN))
}

#[tokio::test]
async fn setup_once_with_the_login_password() {
    let (app, _) = app();
    let mut b = Browser::new("192.0.2.1");
    let (_, v) = b.get(&app, "/api/v1/me").await;
    assert_eq!((v["access"].as_str(), v["setup_needed"].as_bool(), v["setup_possible"].as_bool(), v["insecure"].as_bool()), (Some("none"), Some(true), Some(true), Some(true)));
    let body = |pw: &str, new: &str| json!({ "login_password": pw, "email": "a@x.test", "name": "A", "password": new });
    assert_eq!(b.post(&app, "/api/v1/setup", body("s3cret", PW)).await.1["code"], "bad_password", "the view password is not enough");
    assert_eq!(b.post(&app, "/api/v1/setup", body(LOGIN_PW, "short")).await.1["code"], "password_too_short");
    let mut a = set_up(&app).await;
    assert_eq!(b.post(&app, "/api/v1/setup", body(LOGIN_PW, PW)).await.1["code"], "setup_done");
    let (_, v) = a.get(&app, "/api/v1/me").await;
    assert_eq!((v["access"].as_str(), v["setup_needed"].as_bool(), v["show_http_hint"].as_bool()), (Some("person"), Some(false), Some(true)));
    // The hint about plain HTTP: put away once, gone for good.
    assert_eq!(a.go(&app, "PATCH", "/api/v1/me", json!({ "http_hint_seen": true })).await.0, StatusCode::OK);
    let (_, v) = a.get(&app, "/api/v1/me").await;
    assert_eq!((v["show_http_hint"].as_bool(), v["insecure"].as_bool()), (Some(false), Some(true)));
    // All accounts from before are shared.
    let (_, v) = a.get(&app, "/api/v1/accounts").await;
    assert!(v["accounts"].as_array().unwrap().len() == 3 && v["accounts"].as_array().unwrap().iter().all(|x| x["shared"] == true));
    // Without a login password nobody can set anything up.
    let (none, _) = test_app_cfg(None, None, false, None);
    assert_eq!(b.post(&none, "/api/v1/setup", body("", PW)).await.1["code"], "not_configured");
}

#[tokio::test]
async fn the_login_password_ends_with_the_first_admin_and_the_view_password_when_an_admin_says_so() {
    let (app, st) = app();
    st.login.touch_gateway(Instant::now());
    let view = [("authorization", BASIC), NO_AUTH_POST[0]];
    let unlock = || call(&app, "POST", "/api/v1/login/unlock", &NO_AUTH_POST, r#"{"password":"l0gin-secret"}"#);
    let (c, v) = unlock().await;
    assert_eq!(c, StatusCode::OK, "before: as ever");
    let tok = v["token"].as_str().unwrap().to_string();
    let th = [view[0], view[1], NO_AUTH_POST[1], ("x-aiscouter-unlock", tok.as_str())];
    assert_eq!(call(&app, "GET", "/api/v1/manage/backup", &th, "").await.0, StatusCode::OK);
    let mail = r#"{"account_id":"claude-01","provider":"claude","status":"ok","email":"own@mail.test","collected_at":"x"}"#;
    call(&app, "POST", "/api/v1/ingest", &INGEST, mail).await;
    assert!(call(&app, "GET", "/api/v1/accounts", &view, "").await.1.to_string().contains("own@mail.test"), "the present page before the setup");

    let mut a = set_up(&app).await;
    // Password and token are worth nothing from now on, on any route.
    for h in [&BROWSER[..], &[BROWSER[1], BROWSER[2], th[3]][..]] {
        for r in table().iter().filter(|r| r.path.starts_with("/api/") && !matches!(r.right, Right::Public | Right::Ingest | Right::Gateway | Right::Script)) {
            let (c, v) = call(&app, r.method, &r.path.replace("{id}", "claude-01").replace("{sid}", "x"), h, "{}").await;
            assert!([401, 403, 404].contains(&c.as_u16()) && v["code"] != "locked", "{} {}: {c} {v}", r.method, r.path);
        }
    }
    assert_eq!(unlock().await.0, StatusCode::NOT_FOUND);
    // Looking goes on, without addresses.
    assert_eq!(call(&app, "GET", "/", &view, "").await.0, StatusCode::OK);
    let (c, v) = call(&app, "GET", "/api/v1/accounts", &view, "").await;
    assert_eq!((c, v["accounts"].as_array().unwrap().len()), (StatusCode::OK, 3));
    assert!(!v.to_string().contains("@mail.test"));
    let (_, v) = call(&app, "GET", "/api/v1/login/config", &view, "").await;
    assert_eq!((v["can_manage"].as_bool(), v["manage_enabled"].as_bool()), (Some(false), Some(false)));
    assert_eq!(a.go(&app, "PATCH", "/api/v1/settings", json!({ "shared_passwords": false })).await.1["shared_passwords"], false);
    assert_eq!(call(&app, "GET", "/api/v1/accounts", &view, "").await.1["code"], "signed_out");
    assert_eq!(call(&app, "GET", "/", &[], "").await.0, StatusCode::OK, "the page itself asks nobody any more");
    assert_eq!(a.get(&app, "/api/v1/accounts").await.0, StatusCode::OK);

    // No admin is left who can sign in (a restored backup): back to the start,
    // but what was switched off stays off, and nothing is open to everybody.
    st.db.lock().unwrap().execute("UPDATE people SET password = NULL", []).unwrap();
    assert_eq!(unlock().await.0, StatusCode::OK);
    assert_eq!(call(&app, "GET", "/api/v1/accounts", &view, "").await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn the_setup_asks_about_the_view_password() {
    for (keep, want) in [(json!(true), 200), (Value::Null, 200), (json!(false), 401)] {
        let (app, _) = app();
        let mut b = json!({ "login_password": LOGIN_PW, "email": "a@x.test", "name": "A", "password": PW });
        if !keep.is_null() {
            b["keep_view_password"] = keep;
        }
        assert_eq!(Browser::new("192.0.2.1").post(&app, "/api/v1/setup", b).await.0, StatusCode::CREATED);
        assert_eq!(call(&app, "GET", "/api/v1/accounts", &[("authorization", BASIC)], "").await.0.as_u16(), want);
    }
}

#[tokio::test]
async fn nobody_guesses_the_login_password_without_a_brake() {
    let (app, st) = app();
    let mut a = set_up(&app).await;
    let (mut u, _) = join(&app, &mut a, "u@x.test", "user", json!([])).await;
    let mon = a.post(&app, "/api/v1/monitors", json!({ "name": "W", "scope": "all" })).await.1["link"]["token"].as_str().unwrap().to_string();
    let guess = json!({ "password": "nope" });
    assert_eq!(u.post(&app, "/api/v1/login/unlock", guess.clone()).await.0, StatusCode::NOT_FOUND);
    // No admin can sign in any more: the route is back, with a brake for all.
    st.db.lock().unwrap().execute("UPDATE people SET password = NULL WHERE role = 'admin'", []).unwrap();
    let mut m = Browser::new("192.0.2.50");
    m.extra = vec![("x-aiscouter-monitor", mon)];
    for _ in 0..3 {
        assert_eq!(m.post(&app, "/api/v1/login/unlock", json!({ "password": LOGIN_PW })).await.0, StatusCode::FORBIDDEN, "not with a monitor link");
    }
    assert_eq!(u.get(&app, "/api/v1/me").await.1["access"], "person");
    for uri in ["/api/v1/login/unlock", "/api/v1/setup"] {
        let body = if uri.ends_with("setup") { json!({ "login_password": "nope", "email": "e@x.test", "name": "E", "password": PW }) } else { guess.clone() };
        u.peer = if uri.ends_with("setup") { "192.0.2.60".into() } else { "192.0.2.61".into() };
        for _ in 0..limiter::ADDRESS.free {
            assert_eq!(u.post(&app, uri, body.clone()).await.1["code"], "bad_password");
        }
        assert_eq!(u.post(&app, uri, body).await.1["code"], "too_many_attempts", "{uri}");
    }
}

#[tokio::test]
async fn without_a_view_password_reading_ends_with_the_first_admin() {
    let (app, _) = test_app_cfg(None, Some(LOGIN_PW), false, Some(GW_TOKEN));
    assert_eq!(call(&app, "GET", "/api/v1/accounts", &[], "").await.0, StatusCode::OK);
    set_up(&app).await;
    assert_eq!(call(&app, "GET", "/api/v1/accounts", &[], "").await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(call(&app, "GET", "/api/v1/accounts", &[("authorization", BASIC_LOGIN)], "").await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn sessions_cannot_be_planted_and_end_when_they_should() {
    let (app, st) = app();
    let mut a = set_up(&app).await;
    let first = a.session().unwrap();
    assert!(a.last.iter().all(|c| c.contains("HttpOnly") && c.contains("SameSite=Lax") && c.contains("Path=/") && !c.contains("Secure")), "{:?}", a.last);
    // Fixation: a token that somebody else chose is never taken over.
    let planted = "ab".repeat(32);
    let mut v = Browser::new("192.0.2.2");
    v.jar.push(("aiscouter_session".into(), planted.clone()));
    assert_eq!(v.sign_in(&app, "ANN@x.test", PW).await, StatusCode::OK);
    assert_ne!(v.session().unwrap(), planted);
    let mut thief = Browser::new("192.0.2.3");
    thief.jar.push(("aiscouter_session".into(), planted));
    assert_eq!(thief.get(&app, "/api/v1/accounts").await.0, StatusCode::UNAUTHORIZED);
    // Signing in again replaces the session of this browser.
    let old = v.clone();
    assert_eq!(v.sign_in(&app, "ann@x.test", PW).await, StatusCode::OK);
    assert_eq!(old.clone().get(&app, "/api/v1/accounts").await.0, StatusCode::UNAUTHORIZED);
    let (_, l) = v.get(&app, "/api/v1/me/sessions").await;
    let l = l["sessions"].as_array().unwrap().clone();
    assert_eq!((l.len(), l.iter().filter(|s| s["current"] == true).count()), (2, 1));
    assert!(!json!(l).to_string().contains(&first));
    // Ending another device's session, and signing out.
    let other = l.iter().find(|s| s["current"] == false).unwrap()["id"].as_str().unwrap();
    assert_eq!(v.post(&app, &format!("/api/v1/me/sessions/{other}/end"), json!({})).await.0, StatusCode::NO_CONTENT);
    assert_eq!(a.get(&app, "/api/v1/accounts").await.0, StatusCode::UNAUTHORIZED);
    let copy = v.clone();
    assert_eq!(v.post(&app, "/api/v1/signout", json!({})).await.0, StatusCode::NO_CONTENT);
    assert!(v.session().is_none());
    assert_eq!(copy.clone().get(&app, "/api/v1/accounts").await.0, StatusCode::UNAUTHORIZED, "ended on the hub, not only in the browser");
    // A new password: this device goes on under a new token, others are out.
    let (mut x, mut y) = (Browser::new("192.0.2.4"), Browser::new("192.0.2.5"));
    x.sign_in(&app, "ann@x.test", PW).await;
    y.sign_in(&app, "ann@x.test", PW).await;
    let before = x.clone();
    assert_eq!(x.post(&app, "/api/v1/me/password", json!({ "old": "wrong", "new": "another horse" })).await.1["code"], "bad_password");
    assert_eq!(x.post(&app, "/api/v1/me/password", json!({ "old": PW, "new": "another horse" })).await.0, StatusCode::NO_CONTENT);
    assert_eq!(x.get(&app, "/api/v1/accounts").await.0, StatusCode::OK);
    for b in [&mut y, &mut before.clone()] {
        assert_eq!(b.get(&app, "/api/v1/accounts").await.0, StatusCode::UNAUTHORIZED);
    }
    assert_eq!(y.sign_in(&app, "ann@x.test", PW).await, StatusCode::UNAUTHORIZED);
    let rows: i64 = st.db.lock().unwrap().query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0)).unwrap();
    assert_eq!(rows, 1);
}

#[tokio::test]
async fn a_sign_in_on_a_wall_screen_is_short() {
    let (app, st) = app();
    let mut a = set_up(&app).await;
    assert_eq!(a.get(&app, "/api/v1/me").await.1["board_session"], false, "a normal sign-in stays as it was");
    let mut w = Browser::new("192.0.2.6");
    let (c, _) = w.post(&app, "/api/v1/signin", json!({ "email": "ann@x.test", "password": PW, "board": true })).await;
    assert_eq!(c, StatusCode::OK);
    assert!(w.last.iter().any(|c| c.starts_with("aiscouter_session=") && c.contains(&format!("Max-Age={}", people::BOARD_LIFE))), "{:?}", w.last);
    assert_eq!(w.get(&app, "/api/v1/me").await.1["board_session"], true);
    let (_, l) = w.get(&app, "/api/v1/me/sessions").await;
    assert_eq!(l["sessions"].as_array().unwrap().iter().filter(|s| s["board"] == true).count(), 1);
    let (_, log) = a.get(&app, "/api/v1/audit").await;
    assert!(log.to_string().contains("signin_board"), "{log}");
    let used = |st: &AppState| -> i64 { st.db.lock().unwrap().query_row("SELECT used_at FROM sessions WHERE board = 1", [], |r| r.get(0)).unwrap() };
    let back = |st: &AppState, secs: i64| st.db.lock().unwrap().execute("UPDATE sessions SET used_at = ?1 WHERE board = 1", [now_ts() - secs]).unwrap();
    // The screen's own refreshes do not keep it alive; a change made with it does.
    back(&st, 600);
    let before = used(&st);
    assert_eq!(w.get(&app, "/api/v1/accounts").await.0, StatusCode::OK);
    assert_eq!(used(&st), before);
    w.post(&app, "/api/v1/me/sessions/s-none/end", json!({})).await;
    assert!(used(&st) > before);
    back(&st, people::BOARD_IDLE + 1);
    assert_eq!(w.get(&app, "/api/v1/accounts").await.0, StatusCode::UNAUTHORIZED, "30 minutes without a change");
    // Eight hours in any case.
    let mut w = Browser::new("192.0.2.6");
    w.post(&app, "/api/v1/signin", json!({ "email": "ann@x.test", "password": PW, "board": true })).await;
    st.db.lock().unwrap().execute("UPDATE sessions SET created_at = ?1 WHERE board = 1", [now_ts() - people::BOARD_LIFE]).unwrap();
    assert_eq!(w.get(&app, "/api/v1/accounts").await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(a.get(&app, "/api/v1/accounts").await.0, StatusCode::OK);
}

#[tokio::test]
async fn cookies_follow_the_scheme() {
    let (_, mut st) = app();
    let mut cfg = crate::tests::cfg(Some("s3cret"));
    cfg.trusted_proxies = vec![gate::Net4or6::parse("198.51.100.0/24").unwrap()];
    st.cfg = Arc::new(cfg);
    let app = router(st);
    set_up(&app).await;
    let mut p = Browser::new("198.51.100.1");
    p.extra = vec![("x-forwarded-proto", "https".into()), ("x-forwarded-for", "203.0.113.9".into()), ("x-forwarded-host", "scouter.example.com".into())];
    assert_eq!(p.sign_in(&app, "ann@x.test", PW).await, StatusCode::OK);
    assert!(p.last.iter().all(|c| c.starts_with("__Host-aiscouter_") && c.contains("; Secure")), "{:?}", p.last);
    let (_, v) = p.get(&app, "/api/v1/me").await;
    assert_eq!((v["https"].as_bool(), v["insecure"].as_bool(), v["show_http_hint"].as_bool()), (Some(true), Some(false), Some(false)));
    let (_, v) = p.get(&app, "/api/v1/me/sessions").await;
    assert_eq!(v["sessions"].as_array().unwrap().iter().find(|s| s["current"] == true).unwrap()["ip"], "203.0.113.9");
    // Links lead where the admin is; a set address wins.
    let (_, v) = p.post(&app, "/api/v1/monitors", json!({ "name": "Wall", "scope": "all" })).await;
    let t = v["link"]["token"].as_str().unwrap();
    assert_eq!(v["link"]["url"], format!("https://scouter.example.com/monitor#{t}"));
    assert_eq!(p.go(&app, "PATCH", "/api/v1/settings", json!({ "public_url": "http://scouter.example.com:8080/" })).await.1["public_url"], "http://scouter.example.com:8080");
    let (_, v) = p.post(&app, "/api/v1/monitors", json!({ "name": "Wall 2", "scope": "all" })).await;
    assert!(v["link"]["url"].as_str().unwrap().starts_with("http://scouter.example.com:8080/monitor#"));
    // By address over plain HTTP everything works the same.
    let mut q = Browser::new("192.0.2.9");
    assert_eq!(q.sign_in(&app, "ann@x.test", PW).await, StatusCode::OK);
    assert_eq!(q.go(&app, "PATCH", "/api/v1/settings", json!({ "public_url": null })).await.1["public_url"], Value::Null);
    let (_, v) = q.post(&app, "/api/v1/invites", json!({ "email": "n@x.test", "role": "user" })).await;
    assert!(v["link"]["url"].as_str().unwrap().starts_with("http://10.1.2.3:8080/invite#"));
}

#[tokio::test]
async fn guessing_is_slowed_down_but_never_locks_the_real_person_out() {
    let (app, st) = app();
    let mut a = set_up(&app).await;
    // Unknown address and wrong password answer alike.
    let mut x = Browser::new("198.51.100.1");
    let (c1, v1) = x.post(&app, "/api/v1/signin", json!({ "email": "ann@x.test", "password": "nope" })).await;
    let (c2, v2) = x.post(&app, "/api/v1/signin", json!({ "email": "nobody@x.test", "password": "nope" })).await;
    assert_eq!((c1, &v1), (c2, &v2));
    assert_eq!(v1["code"], "bad_credentials");
    // Many addresses guess one account: the account is blocked for strangers,
    // even with the right password, and an unknown account behaves the same.
    for email in ["ann@x.test", "nobody@x.test"] {
        for i in 0..9 {
            assert_eq!(Browser::new(&format!("198.51.100.{}", 10 + i)).sign_in(&app, email, "nope").await, StatusCode::UNAUTHORIZED);
        }
        assert_eq!(Browser::new("198.51.100.99").sign_in(&app, email, PW).await, StatusCode::TOO_MANY_REQUESTS, "{email}");
    }
    // The person's own browser still gets in, and so does everybody else.
    a.post(&app, "/api/v1/signout", json!({})).await;
    assert_eq!(a.sign_in(&app, "ann@x.test", PW).await, StatusCode::OK);
    let (mut u, uid) = join(&app, &mut a, "u@x.test", "user", json!([])).await;
    // A known browser is no free ticket either: it has its own count.
    for _ in 0..10 {
        assert_eq!(u.sign_in(&app, "u@x.test", "nope").await, StatusCode::UNAUTHORIZED);
    }
    assert_eq!(u.sign_in(&app, "u@x.test", PW).await, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(Browser::new("198.51.100.50").sign_in(&app, "u@x.test", PW).await, StatusCode::OK, "others were not counted");
    // Many at the same moment do not slip through.
    let tries = (0..40).map(|_| {
        let app = app.clone();
        tokio::spawn(async move { Browser::new("203.0.113.2").sign_in(&app, "u@x.test", "nope").await })
    });
    let mut let_in = 0;
    for t in tries.collect::<Vec<_>>() {
        let_in += usize::from(t.await.unwrap() == StatusCode::UNAUTHORIZED);
    }
    assert!(let_in <= 10, "{let_in}");
    // A reset link opens the way again at once.
    let (_, v) = a.post(&app, &format!("/api/v1/people/{uid}/reset-link"), json!({})).await;
    assert_eq!(Browser::new("198.51.100.60").post(&app, "/api/v1/reset/accept", json!({ "token": v["link"]["token"], "password": "brand new one" })).await.0, StatusCode::NO_CONTENT);
    assert_eq!(Browser::new("198.51.100.61").sign_in(&app, "u@x.test", "brand new one").await, StatusCode::OK);
    // What was typed is nowhere in the log.
    let (_, v) = a.get(&app, "/api/v1/audit?kind=signin").await;
    let log = v.to_string();
    assert!(log.contains("signin_failed") && !log.contains("nope") && !log.contains("nobody@x.test") && !log.contains("p3@x.test"), "{log}");
    drop(st);
}

#[tokio::test]
async fn one_address_for_everybody_does_not_lock_everybody_out() {
    // Docker Desktop: every client comes from one address. It is the gateway's
    // or another one of the container network, and need not be a private one.
    everybody_behind("198.51.100.1", Some("198.51.100.1"), None).await;
    everybody_behind("203.0.113.1", Some("203.0.113.1"), None).await;
    everybody_behind("203.0.113.9", Some("203.0.113.1"), Some("203.0.113.0/24")).await;
}

async fn everybody_behind(gw: &str, gateway: Option<&str>, net: Option<&str>) {
    let (_, mut st) = app();
    let mut cfg = crate::tests::cfg(Some("s3cret"));
    cfg.gateway_ip = gateway.map(|g| g.parse().unwrap());
    cfg.container_nets = net.into_iter().map(|n| gate::Net4or6::parse(n).unwrap()).collect();
    st.cfg = Arc::new(cfg);
    let app = router(st.clone());
    let mut a = set_up(&app).await;
    a.peer = gw.into();
    let (mut u, uid) = join(&app, &mut a, "u@x.test", "user", json!([])).await;
    u.peer = gw.into();
    // One person fails ten times: only that account has to wait.
    for _ in 0..10 {
        assert_eq!(Browser::new(gw).sign_in(&app, "u@x.test", "nope").await, StatusCode::UNAUTHORIZED);
    }
    assert_eq!(Browser::new(gw).sign_in(&app, "u@x.test", PW).await, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(Browser::new(gw).sign_in(&app, "ann@x.test", PW).await, StatusCode::OK);
    let bad = [("authorization", "Basic Ondyb25n"), NO_AUTH_POST[0]];
    for _ in 0..10 {
        call_from(&app, gw, "GET", "/api/v1/accounts", &bad, "").await;
    }
    let view = [("authorization", BASIC), NO_AUTH_POST[0]];
    assert_eq!(call_from(&app, gw, "GET", "/api/v1/accounts", &view, "").await.0, StatusCode::OK);
    // Somebody who knows the view password cannot reset the count with it.
    let mut tries = 0;
    while call_from(&app, gw, "GET", "/api/v1/accounts", &bad, "").await.0 == StatusCode::UNAUTHORIZED {
        call_from(&app, gw, "GET", "/api/v1/accounts", &view, "").await;
        tries += 1;
        assert!(tries <= limiter::ADDRESS.free, "endless guessing");
    }
    // The address is at its limit. Sessions and known browsers go on.
    assert_eq!(Browser::new(gw).sign_in(&app, "new@x.test", PW).await, StatusCode::TOO_MANY_REQUESTS);
    for b in [&mut a, &mut u] {
        assert_eq!(b.get(&app, "/api/v1/accounts").await.0, StatusCode::OK);
    }
    u.post(&app, "/api/v1/signout", json!({})).await;
    assert_eq!(u.sign_in(&app, "u@x.test", PW).await, StatusCode::OK);
    // The log and the settings say that the address names nobody.
    let (_, v) = a.get(&app, "/api/v1/audit?kind=signin").await;
    let e = v["entries"].as_array().unwrap().iter().find(|e| e["action"] == "signin_failed").unwrap().clone();
    assert_eq!(e["args"], json!(["u", gw, "shared"]));
    assert_eq!(a.get(&app, "/api/v1/settings").await.1["client_addresses_shared"], true);
    // The hint about plain HTTP depends on the connection, not on the range.
    assert_eq!(a.get(&app, "/api/v1/me").await.1["insecure"], true);
    assert_eq!(a.get(&app, "/api/v1/me/sessions").await.1["sessions"].as_array().unwrap().len(), 2);
    drop((st, uid));
}

#[tokio::test]
async fn with_a_certificate_plain_http_takes_no_password() {
    let (_, mut st) = app();
    let mut cfg = crate::tests::cfg(Some("s3cret"));
    (cfg.tls, cfg.gateway_ip, cfg.admin_token) = (true, Some("10.0.0.1".parse().unwrap()), Some(crate::access_tests::SCRIPT.into()));
    st.cfg = Arc::new(cfg);
    let app = router(st);
    let send = |peer: &str, tls: bool, method: &str, uri: &str, hs: &[(&str, &str)], body: &str| {
        let mut b = Request::builder().method(method).uri(uri).header("host", "hub.example.com:8080");
        for (k, v) in hs {
            b = b.header(*k, *v);
        }
        let mut r = b.body(Body::from(body.to_string())).unwrap();
        r.extensions_mut().insert(ConnectInfo(Peer { addr: SocketAddr::new(peer.parse().unwrap(), 1), tls, front: false }));
        let app = app.clone();
        async move { app.oneshot(r).await.unwrap() }
    };
    let code = |r: &Response| r.status().as_u16();
    let get = |r: &Response, n: header::HeaderName| r.headers().get(n).map(|v| v.to_str().unwrap().to_string());
    // Pages lead to HTTPS, even for somebody who brings the password along.
    for uri in ["/", "/signin", "/admin?x=1"] {
        let r = send("10.0.0.9", false, "GET", uri, &[("authorization", BASIC)], "").await;
        assert_eq!((code(&r), get(&r, header::LOCATION)), (307, Some(format!("https://hub.example.com:8080{uri}"))));
    }
    // Not one route of the API is answered, but health and the worker's.
    let snap = r#"{"account_id":"claude-01","provider":"claude","status":"ok","collected_at":"x"}"#;
    for r in table().iter().filter(|r| r.path.starts_with("/api/") && !matches!(r.right, Right::Ingest | Right::Gateway)) {
        for h in [&BROWSER[..], &[("authorization", "Bearer admin-token-0123456789")][..]] {
            let res = send("10.0.0.9", false, r.method, &r.path.replace(['{', '}'], ""), h, "{}").await;
            assert_eq!(code(&res), 403, "{} {}", r.method, r.path);
        }
    }
    assert_eq!(code(&send("203.0.113.9", false, "GET", "/healthz", &[], "").await), 200);
    for (peer, want) in [("10.0.0.3", 204), ("10.0.0.1", 403), ("203.0.113.9", 403)] {
        assert_eq!(code(&send(peer, false, "POST", "/api/v1/ingest", &INGEST, snap).await), want, "{peer}: the gateway stands for clients outside");
    }
    // Over HTTPS all is well. HSTS only once the public address is this one.
    let up = json!({ "login_password": LOGIN_PW, "email": "a@x.test", "name": "A", "password": PW }).to_string();
    let r = send("203.0.113.9", true, "POST", "/api/v1/setup", &NO_AUTH_POST, &up).await;
    assert_eq!((code(&r), get(&r, header::STRICT_TRANSPORT_SECURITY)), (201, None));
    let cookie = get(&r, header::SET_COOKIE).unwrap().split(';').next().unwrap().to_string();
    let hs = [NO_AUTH_POST[0], NO_AUTH_POST[1], ("cookie", cookie.as_str())];
    for (url, want) in [("https://other.example.com", false), ("http://hub.example.com:8080", false), ("https://hub.example.com:8080", true)] {
        assert_eq!(code(&send("203.0.113.9", true, "PATCH", "/api/v1/settings", &hs, &json!({ "public_url": url }).to_string()).await), 200);
        let r = send("203.0.113.9", true, "GET", "/api/v1/me", &hs, "").await;
        assert_eq!(get(&r, header::STRICT_TRANSPORT_SECURITY).is_some(), want, "{url}");
    }
}

#[tokio::test]
async fn nobody_floods_the_collector_with_new_and_deleted_accounts() {
    let (app, st) = app();
    let mut a = set_up(&app).await;
    let (mut u, _) = join(&app, &mut a, "u@x.test", "user", json!([])).await;
    // The worker is away: nothing that is deleted makes room.
    let mut made = 0;
    let end = loop {
        let (c, v) = u.post(&app, "/api/v1/manage/accounts", json!({ "provider": "claude", "label": "x" })).await;
        if c != StatusCode::CREATED {
            break v["code"].clone();
        }
        made += 1;
        assert!(made <= 10);
        u.post(&app, &format!("/api/v1/manage/accounts/{}/delete", v["account_id"].as_str().unwrap()), json!({ "keep_history": false })).await;
    };
    assert_eq!((made, end), (10, json!("own_limit")));
    // With a fast worker the number per hour is the limit.
    let mut codes = vec![];
    for _ in 0..15 {
        let (_, d) = call(&app, "GET", "/api/v1/collector/desired?wait=0", &INGEST, "").await;
        call(&app, "POST", "/api/v1/collector/report", &INGEST, &json!({ "revision": 1, "workers": [], "deleted": d["delete"] }).to_string()).await;
        let (_, v) = u.post(&app, "/api/v1/manage/accounts", json!({ "provider": "claude", "label": "x" })).await;
        match v["account_id"].as_str() {
            Some(id) => drop(u.post(&app, &format!("/api/v1/manage/accounts/{id}/delete"), json!({ "keep_history": false })).await),
            None => codes.push(v["code"].clone()),
        }
    }
    assert!(codes.len() >= 5 && codes.iter().all(|c| c == "too_many_creations"), "{codes:?}");
    assert_eq!(a.post(&app, "/api/v1/manage/accounts", json!({ "provider": "claude", "label": "x" })).await.0, StatusCode::CREATED);
    drop(st);
}

#[tokio::test]
async fn reports_of_any_length_are_taken() {
    let (app, st) = app();
    with_db_now(&st, |c| {
        c.execute_batch("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 3000)
            INSERT INTO managed (account_id, provider, created_at, deleted_at, delete_ready) SELECT 'claude-x' || i, 'claude', 1, 1, 1 FROM n;")?;
        Ok(())
    });
    // An older worker that has collected a long list sends it in one piece.
    let ids: Vec<String> = (1..=2500).map(|i| format!("claude-x{i}")).collect();
    assert_eq!(call(&app, "POST", "/api/v1/collector/report", &INGEST, &json!({ "revision": 1, "workers": [], "deleted": ids }).to_string()).await.0, StatusCode::NO_CONTENT);
    assert_eq!(registry::pending(&st.db.lock().unwrap()).unwrap().len(), 500);
    // The new one in parts; the states are taken over when all have come.
    let w = |r: std::ops::Range<usize>| r.map(|i| json!({ "account_id": format!("w{i}"), "state": "error" })).collect::<Vec<_>>();
    let broken = || st.collector.health(Instant::now()).1.len();
    for (part, range, want) in [(0, 0..200, 0), (1, 200..400, 0), (2, 400..450, 450), (0, 0..200, 450)] {
        call(&app, "POST", "/api/v1/collector/report", &INGEST, &json!({ "revision": 1, "workers": w(range), "part": part, "parts": 3 }).to_string()).await;
        assert_eq!(broken(), want, "part {part}");
    }
}

#[tokio::test]
async fn a_user_has_one_login_at_a_time() {
    let (app, st) = app();
    st.login.touch_gateway(Instant::now());
    let mut a = set_up(&app).await;
    let (mut u, _) = join(&app, &mut a, "u@x.test", "user", json!([])).await;
    let (_, v) = u.post(&app, "/api/v1/manage/accounts/bulk", json!({ "accounts": [{ "provider": "claude", "label": "1" }, { "provider": "codex", "label": "2" }] })).await;
    let id = |i: usize| json!({ "account_id": v["created"][i]["account_id"] });
    let (c, first) = u.post(&app, "/api/v1/login/start", id(0)).await;
    assert_eq!(c, StatusCode::CREATED);
    let (c, v2) = u.post(&app, "/api/v1/login/start", id(1)).await;
    assert_eq!((c, v2["code"].as_str(), &v2["session_id"]), (StatusCode::CONFLICT, Some("own_login_active"), &first["session_id"]));
    for x in ["claude-01", "codex-01"] {
        assert_eq!(a.post(&app, "/api/v1/login/start", json!({ "account_id": x })).await.0, StatusCode::CREATED, "admins are not limited");
    }
}

#[tokio::test]
async fn an_invite_by_hand_from_link_to_first_look() {
    let (app, _) = app();
    let mut a = set_up(&app).await;
    let (_, g) = a.post(&app, "/api/v1/groups", json!({ "name": "Dev" })).await;
    let gid = g["id"].as_str().unwrap().to_string();
    a.post(&app, &format!("/api/v1/groups/{gid}/items"), json!({ "kind": "account", "id": "claude-01", "member": true })).await;
    assert_eq!(a.post(&app, "/api/v1/invites", json!({ "email": "not an address", "role": "user" })).await.1["code"], "invalid_email");
    assert_eq!(a.post(&app, "/api/v1/invites", json!({ "email": "u@x.test", "role": "root" })).await.1["code"], "invalid_role");
    let (_, v) = a.post(&app, "/api/v1/invites", json!({ "email": "U@x.test", "role": "user", "groups": [gid] })).await;
    let (t, id) = (v["link"]["token"].as_str().unwrap().to_string(), v["invite"]["id"].as_str().unwrap().to_string());
    assert!(v["mail"].is_null());
    assert_eq!(a.post(&app, "/api/v1/invites", json!({ "email": "u@x.test", "role": "user" })).await.1["code"], "already_invited");
    // The list never shows the link again; a new one can be made.
    let (_, v) = a.get(&app, "/api/v1/people").await;
    assert!(!v.to_string().contains(&t) && v["invites"][0]["email"] == "u@x.test");
    let (_, v) = a.post(&app, &format!("/api/v1/invites/{id}/renew"), json!({})).await;
    let t2 = v["link"]["token"].as_str().unwrap().to_string();
    let mut u = Browser::new("192.0.2.20");
    assert_eq!(u.post(&app, "/api/v1/invite/open", json!({ "token": t })).await.0, StatusCode::GONE);
    let (c, v) = u.post(&app, "/api/v1/invite/open", json!({ "token": t2 })).await;
    assert_eq!(c, StatusCode::OK);
    assert_eq!((v["by"].as_str(), v["email"].as_str(), &v["groups"], v["shared_accounts"].as_u64()), (Some("Ann"), Some("u@x.test"), &json!(["Dev"]), Some(1)));
    assert_eq!(u.post(&app, "/api/v1/invite/accept", json!({ "token": t2, "name": " ", "password": PW })).await.1["code"], "empty_name");
    assert_eq!(u.post(&app, "/api/v1/invite/accept", json!({ "token": t2, "name": "Uma", "password": "short" })).await.1["code"], "password_too_short");
    assert_eq!(u.post(&app, "/api/v1/invite/accept", json!({ "token": t2, "name": "Uma", "password": PW })).await.0, StatusCode::CREATED);
    let (_, v) = u.get(&app, "/api/v1/accounts").await;
    assert_eq!((v["accounts"].as_array().unwrap().len(), v["accounts"][0]["via"].clone()), (1, json!(["Dev"])));
    let (c, v) = u.post(&app, "/api/v1/invite/accept", json!({ "token": t2, "name": "Eve", "password": PW })).await;
    assert_eq!((c, v["by"].as_str()), (StatusCode::GONE, Some("Ann")));
    assert_eq!(a.post(&app, "/api/v1/invites", json!({ "email": "u@x.test", "role": "user" })).await.1["code"], "email_taken");
}

#[tokio::test]
async fn suspending_stops_everything_and_resuming_restores_it() {
    let (app, st) = app();
    let mut a = set_up(&app).await;
    let (mut u, uid) = join(&app, &mut a, "u@x.test", "user", json!([])).await;
    let (_, v) = u.post(&app, "/api/v1/manage/accounts", json!({ "provider": "claude", "label": "Mine" })).await;
    let mine = v["account_id"].as_str().unwrap().to_string();
    st.login.touch_gateway(Instant::now());
    let (_, v) = u.post(&app, "/api/v1/login/start", json!({ "account_id": mine })).await;
    let sid = v["session_id"].as_str().unwrap().to_string();
    let enabled = || async {
        let v = call(&app, "GET", "/api/v1/collector/desired?wait=0", &INGEST, "").await.1;
        v["accounts"].as_array().unwrap().iter().find(|x| x["account_id"] == mine.as_str()).unwrap()["enabled"].clone()
    };
    assert_eq!(enabled().await, true);
    // A login that is being watched ends for the watcher as well.
    let mut poll = u.clone();
    let (app2, sid2) = (app.clone(), sid.clone());
    call(&app, "GET", "/api/v1/gateway/next?wait=0", &GW, "").await;
    let waiting = tokio::spawn(async move { poll.get(&app2, &format!("/api/v1/login/sessions/{sid2}?state=running")).await.0 });
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(a.post(&app, &format!("/api/v1/people/{uid}/suspend"), json!({})).await.1["state"], "suspended");
    assert_eq!(waiting.await.unwrap(), StatusCode::NOT_FOUND);
    assert_eq!(enabled().await, false);
    assert_eq!(u.get(&app, "/api/v1/accounts").await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(u.sign_in(&app, "u@x.test", "nope").await, StatusCode::UNAUTHORIZED, "not told without the password");
    let (c, v) = u.post(&app, "/api/v1/signin", json!({ "email": "u@x.test", "password": PW })).await;
    assert_eq!((c, v["code"].as_str()), (StatusCode::FORBIDDEN, Some("suspended")));
    let (_, inp) = call(&app, "GET", &format!("/api/v1/gateway/sessions/{sid}/input?wait=0"), &GW, "").await;
    assert_eq!(inp["cancel"], true);
    let (_, v) = a.get(&app, "/api/v1/accounts").await;
    assert_eq!(v["accounts"].as_array().unwrap().iter().find(|x| x["account_id"] == mine.as_str()).unwrap()["enabled"], false);
    assert_eq!(a.post(&app, &format!("/api/v1/people/{uid}/resume"), json!({})).await.1["state"], "active");
    assert_eq!(enabled().await, true);
    assert_eq!(u.sign_in(&app, "u@x.test", PW).await, StatusCode::OK);
}

#[tokio::test]
async fn admins_cannot_lock_themselves_out() {
    let (app, st) = app();
    let mut a = set_up(&app).await;
    let aid = a.get(&app, "/api/v1/me").await.1["person"]["id"].as_str().unwrap().to_string();
    let (mut b, bid) = join(&app, &mut a, "b@x.test", "admin", json!([])).await;
    for (m, u, body) in [("PATCH", "", json!({ "role": "user" })), ("POST", "/suspend", json!({})), ("POST", "/delete", json!({ "keep_history": false }))] {
        assert_eq!(a.go(&app, m, &format!("/api/v1/people/{aid}{u}"), body).await.1["code"], "self", "{u}");
    }
    let (_, v) = a.get(&app, "/api/v1/people").await;
    let lock = |v: &Value, id: &str| v["people"].as_array().unwrap().iter().find(|p| p["id"] == id).unwrap()["locked"].clone();
    assert_eq!((lock(&v, &aid), lock(&v, &bid)), (json!("self"), Value::Null));
    // Each demotes the other at the same moment: one of them stays.
    let (pa, pb) = (format!("/api/v1/people/{aid}"), format!("/api/v1/people/{bid}"));
    let (r1, r2) = tokio::join!(a.go(&app, "PATCH", &pb, json!({ "role": "user" })), b.go(&app, "PATCH", &pa, json!({ "role": "user" })));
    assert_eq!([r1.0, r2.0].iter().filter(|c| **c == StatusCode::OK).count(), 1, "{r1:?} {r2:?}");
    let n: i64 = st.db.lock().unwrap().query_row("SELECT COUNT(*) FROM people WHERE role = 'admin'", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn removing_a_person_with_accounts_while_the_worker_is_away() {
    let (app, st) = app();
    let mut a = set_up(&app).await;
    let (mut u, uid) = join(&app, &mut a, "u@x.test", "user", json!([])).await;
    let (_, v) = u.post(&app, "/api/v1/manage/accounts/bulk", json!({ "accounts": [{ "provider": "claude", "label": "One" }, { "provider": "codex", "label": "Two" }] })).await;
    let ids: Vec<String> = v["created"].as_array().unwrap().iter().map(|x| x["account_id"].as_str().unwrap().into()).collect();
    for (i, p) in [(0, "claude"), (1, "codex")] {
        let s = json!({ "account_id": ids[i], "provider": p, "status": "ok", "collected_at": "x", "windows": [{ "kind": "weekly", "used_percent": 5 }] });
        assert_eq!(call(&app, "POST", "/api/v1/ingest", &INGEST, &s.to_string()).await.0, StatusCode::NO_CONTENT);
    }
    let (c, v) = a.post(&app, &format!("/api/v1/people/{uid}/delete"), json!({ "keep_history": true })).await;
    assert_eq!((c, v["deleted_accounts"].as_u64()), (StatusCode::OK, Some(2)));
    assert_eq!(u.get(&app, "/api/v1/accounts").await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(u.sign_in(&app, "u@x.test", PW).await, StatusCode::UNAUTHORIZED);
    // Nobody has collected the work yet: it stays visible as pending.
    let (_, v) = a.get(&app, "/api/v1/manage/accounts").await;
    assert_eq!(v["accounts"].as_array().unwrap().iter().filter(|x| x["deleting"] == true).count(), 2);
    let (_, d) = call(&app, "GET", "/api/v1/collector/desired?wait=0", &INGEST, "").await;
    let mut want = ids.clone();
    want.sort();
    assert_eq!(d["delete"], json!(want));
    call(&app, "POST", "/api/v1/collector/report", &INGEST, &json!({ "revision": 1, "workers": [], "deleted": ids }).to_string()).await;
    assert_eq!(call(&app, "GET", "/api/v1/collector/desired?wait=0", &INGEST, "").await.1["delete"], json!([]));
    let left: i64 = st.db.lock().unwrap().query_row("SELECT (SELECT COUNT(*) FROM sessions WHERE person_id = ?1) + (SELECT COUNT(*) FROM notice_plans WHERE owner = ?1) + (SELECT COUNT(*) FROM people WHERE id = ?1)", [&uid], |r| r.get(0)).unwrap();
    assert_eq!(left, 0);
    let (_, v) = a.get(&app, "/api/v1/stats/week").await;
    assert_eq!(v["accounts"].as_array().unwrap().iter().filter(|x| x["removed"] == true && x["shared"] == false).count(), 2, "kept, for admins");
}

#[tokio::test]
async fn own_accounts_have_a_limit_and_say_nothing_about_others() {
    let (app, _) = app();
    let mut a = set_up(&app).await;
    assert_eq!(a.go(&app, "PATCH", "/api/v1/settings", json!({ "own_account_limit": 2 })).await.0, StatusCode::OK);
    let (mut u, _) = join(&app, &mut a, "u@x.test", "user", json!([])).await;
    let add = |l: &str| json!({ "provider": "claude", "label": l });
    let (_, v) = u.post(&app, "/api/v1/manage/accounts", add("01")).await;
    assert!(!v["account_id"].as_str().unwrap().contains("01-2"), "claude-01 exists, but that is not u's business");
    assert_eq!(u.post(&app, "/api/v1/manage/accounts", add("b")).await.0, StatusCode::CREATED);
    assert_eq!(u.post(&app, "/api/v1/manage/accounts", add("c")).await.1["code"], "own_limit");
    assert_eq!(u.get(&app, "/api/v1/manage/accounts").await.1["max_accounts"], 2);
    assert_eq!(a.post(&app, "/api/v1/manage/accounts", add("c")).await.1["account_id"], "claude-c", "team accounts are not counted");
}

#[tokio::test]
async fn api_keys_are_accounts_without_a_mark() {
    let (app, st) = app();
    let mut a = set_up(&app).await;
    let (mut u, _) = join(&app, &mut a, "u@x.test", "user", json!([])).await;
    let new = |p: &str, l: &str| json!({ "provider": p, "label": l, "scope": "shared" });
    // LiteLLM needs an address, and only an admin sets it.
    assert_eq!(a.post(&app, "/api/v1/manage/accounts", new("litellm", "k")).await.1["code"], "no_litellm_url");
    let url = async |c: &mut Browser, v: Value| c.go(&app, "PATCH", "/api/v1/settings", json!({ "litellm_url": v })).await;
    assert_eq!(url(&mut u, json!("http://192.0.2.7:4000")).await.0, StatusCode::FORBIDDEN);
    for bad in ["ftp://192.0.2.7", "http://user:pw@192.0.2.7", "http://192.0.2.7/?a=1", "http://192.0.2.7/#x", "http://192.0.2.7/../x", "192.0.2.7:4000", "http://"] {
        assert_eq!(url(&mut a, json!(bad)).await.1["code"], "invalid_service_url", "{bad}");
    }
    assert_eq!(url(&mut a, json!(" http://192.0.2.7:4000/llm/ ")).await.1["litellm_url"], "http://192.0.2.7:4000/llm");
    let (c, v) = a.post(&app, "/api/v1/manage/accounts", new("litellm", "k")).await;
    assert_eq!(c, StatusCode::CREATED, "{v}");
    let id = v["account_id"].as_str().unwrap().to_string();

    // The gateway gets the address with the job, the browser never does.
    st.login.touch_gateway(Instant::now());
    let (c, v) = a.post(&app, "/api/v1/login/start", json!({ "account_id": id })).await;
    assert_eq!(c, StatusCode::CREATED, "{v}");
    let job = st.login.take_job(Instant::now(), None, 1).unwrap();
    assert_eq!((job.provider.as_str(), job.base_url.as_deref()), ("litellm", Some("http://192.0.2.7:4000/llm")));

    // Money without a budget is data; a snapshot of an older collector has none.
    let snap = |spend: Value, windows: Value| json!({ "account_id": id, "provider": "litellm", "status": "ok", "collected_at": "x", "windows": windows, "spend": spend }).to_string();
    let store = |body: String| { let mut s: Snapshot = serde_json::from_str(&body).unwrap(); s.instance = None; let r = vec![None; s.windows.len()]; db::ingest(&mut st.db.lock().unwrap(), &s, now_ts(), &r, 100, false).unwrap() };
    store(snap(json!({ "currency": "USD", "total": 3.5 }), json!([])));
    let mine = async |a: &mut Browser| a.get(&app, "/api/v1/accounts").await.1["accounts"].as_array().unwrap().iter().find(|x| x["account_id"] == id.as_str()).unwrap().clone();
    let v = mine(&mut a).await;
    assert_eq!((&v["spend"], &v["status"], &v["stale"]), (&json!({ "currency": "USD", "total": 3.5 }), &json!("ok"), &json!(false)));
    assert!(v["last_ok_at"].is_string() && v["use"].is_null() && v["can_use"] == false);
    store(snap(json!({ "currency": "USD", "period": 5.0, "limit": 10.0 }), json!([{ "kind": "budget", "used_percent": 50.0 }])));
    assert_eq!(mine(&mut a).await["windows"][0]["kind"], "budget");
    // The budget was taken away: its window goes too.
    store(snap(json!({ "currency": "USD", "total": 6.0 }), json!([])));
    assert_eq!(mine(&mut a).await["windows"], json!([]));
    let (c, _) = a.post(&app, "/api/v1/use/start", json!({ "kind": "account", "id": id })).await;
    assert!(c.is_client_error());
    let weeks = a.get(&app, "/api/v1/stats/week").await.1;
    assert!(weeks["accounts"].as_array().unwrap().iter().all(|x| x["account_id"] != id.as_str()));
    assert_eq!(url(&mut a, json!(null)).await.1["litellm_url"], Value::Null);
}

#[tokio::test]
async fn the_monitor_row_length_is_a_setting_everybody_receives() {
    let (app, _) = app();
    let mut a = set_up(&app).await;
    assert_eq!(a.get(&app, "/api/v1/settings").await.1["board_columns"], 10, "the default");
    assert_eq!(a.get(&app, "/api/v1/accounts").await.1["board_columns"], 10);
    for bad in [-1, 17] {
        assert_eq!(a.go(&app, "PATCH", "/api/v1/settings", json!({ "board_columns": bad })).await.1["code"], "invalid_limit");
    }
    let (c, v) = a.go(&app, "PATCH", "/api/v1/settings", json!({ "board_columns": 6 })).await;
    assert_eq!((c, &v["board_columns"]), (StatusCode::OK, &json!(6)));
    let (mut u, _) = join(&app, &mut a, "u@x.test", "user", json!([])).await;
    assert_eq!(u.get(&app, "/api/v1/accounts").await.1["board_columns"], 6, "the wall of any viewer");
    assert_eq!(u.go(&app, "PATCH", "/api/v1/settings", json!({ "board_columns": 3 })).await.0, StatusCode::FORBIDDEN);
    assert_eq!(a.go(&app, "PATCH", "/api/v1/settings", json!({ "board_columns": 0 })).await.1["board_columns"], 0, "0: as many as fit");
}

#[tokio::test]
async fn the_mark_in_use() {
    let f = fixture();
    let item = json!({ "kind": "account", "id": "claude-01" }).to_string();
    let (_, v) = f.go("direct grant", "POST", "/api/v1/use/start", &item).await;
    let users = v["use"]["users"].as_array().unwrap().clone();
    assert_eq!((users.len(), users[0]["me"].as_bool(), users[0]["name"].as_str(), users[0]["extend_secs"].as_i64()), (3, Some(true), Some("dora"), Some(10800)));
    for want in [true, true, true, false] {
        let (c, v) = f.go("direct grant", "POST", "/api/v1/use/extend", &item).await;
        assert_eq!((c == StatusCode::OK, v["code"].is_null()), (want, want), "{v}"); // 3 + 3 x 3 = 12 hours
    }
    let dora = f.id("direct grant");
    let clear = json!({ "kind": "account", "id": "claude-01", "person_id": dora }).to_string();
    assert_eq!(f.go("group grant", "POST", "/api/v1/use/stop", &clear).await.0, StatusCode::FORBIDDEN);
    let (_, v) = f.go("admin", "POST", "/api/v1/use/stop", &clear).await;
    assert_eq!(v["use"]["users"].as_array().unwrap().len(), 2);
    // Who loses access is not shown any more.
    let off = json!({ "person_id": f.id("group grant"), "member": false }).to_string();
    f.go("admin", "POST", &format!("/api/v1/groups/{}/people", f.group), &off).await;
    let (_, v) = f.go("monitor", "GET", "/api/v1/accounts", "").await;
    assert_eq!(v["accounts"].as_array().unwrap().iter().find(|a| a["account_id"] == "claude-01").unwrap()["use"]["users"].as_array().unwrap().len(), 1);
    // Times: checked against each other, own ones per item, or no mark at all.
    let set = |b: Value| { let f = &f; async move { f.go("admin", "PATCH", "/api/v1/shared/use", &b.to_string()).await } };
    let t = |a: i64, e: i64, m: Value| json!({ "auto_off_min": a, "extend_min": e, "max_min": m });
    let (c, v) = set(json!({ "kind": "account", "id": "claude-01", "times": t(60, 30, json!(50)) })).await;
    assert_eq!((c, v["code"].as_str(), v["field"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("time_over_max"), Some("auto_off_min")));
    let (_, v) = set(json!({ "kind": "account", "id": "claude-01", "times": t(60, 30, Value::Null) })).await;
    assert_eq!((v["own_times"].as_bool(), v["times"]["max_min"].is_null()), (Some(true), true));
    assert_eq!(set(json!({ "kind": "account", "id": "claude-01", "times": null })).await.1["own_times"], false);
    set(json!({ "kind": "account", "id": "claude-01", "enabled": false })).await;
    assert_eq!(f.go("direct grant", "POST", "/api/v1/use/start", &item).await.1["code"], "use_off");
    let (_, v) = f.go("admin", "GET", "/api/v1/audit?kind=acct", "").await;
    let actions: Vec<&str> = v["entries"].as_array().unwrap().iter().map(|e| e["action"].as_str().unwrap()).collect();
    assert_eq!(actions, ["use_off", "use_item_default", "use_item_times", "use_cleared"]);
}

#[tokio::test]
async fn looking_through_somebody_elses_eyes() {
    let f = fixture();
    let (_, me) = f.go("preview", "GET", "/api/v1/me", "").await;
    assert_eq!((me["access"].as_str(), me["person"]["name"].as_str()), (Some("preview"), Some("gina")));
    let (_, theirs) = f.go("group grant", "GET", "/api/v1/accounts", "").await;
    let (_, shown) = f.go("preview", "GET", "/api/v1/accounts", "").await;
    let ids = |v: &Value| v["accounts"].as_array().unwrap().iter().map(|a| (a["account_id"].clone(), a["via"].clone())).collect::<Vec<_>>();
    assert_eq!(ids(&theirs), ids(&shown));
    assert_eq!((shown["accounts"][0]["can_use"].as_bool(), shown["accounts"][0]["use"]["users"][0]["me"].as_bool()), (Some(false), Some(false)));
    // Only admins, only real and active people.
    let cookie = |who: &str| f.headers(who).pop().unwrap().1;
    let go = |who: &'static str, id: String| { let (f, c) = (&f, cookie(who)); async move { call(&f.app, "GET", "/api/v1/accounts", &[("cookie", &c), ("x-aiscouter-view-as", &id)], "").await } };
    assert_eq!(go("group grant", f.id("owner")).await.1["code"], "forbidden");
    assert_eq!(go("admin", "p-none".into()).await.1["code"], "unknown_person");
    assert_eq!(go("admin", f.id("suspended")).await.1["code"], "suspended");
}

// ---- notices ---------------------------------------------------------------

/// Google Chat on this machine. Answers each request with the next status.
fn chat(statuses: &'static [u16]) -> (SocketAddr, mpsc::Receiver<(Instant, String, Value)>) {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for (i, mut s) in l.incoming().flatten().enumerate() {
            let (mut got, mut buf) = (Vec::new(), [0u8; 4096]);
            let (head, body) = loop {
                let n = s.read(&mut buf).unwrap_or(0);
                got.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&got).into_owned();
                if let Some((h, b)) = text.split_once("\r\n\r\n") {
                    let want: usize = h.lines().find_map(|l| l.strip_prefix("Content-Length: ")).unwrap().parse().unwrap();
                    if b.len() >= want {
                        break (h.to_string(), b.to_string());
                    }
                }
                if n == 0 {
                    break (String::new(), String::new());
                }
            };
            let _ = tx.send((Instant::now(), head, serde_json::from_str(&body).unwrap_or(Value::Null)));
            let code = statuses.get(i).copied().unwrap_or(200);
            let extra = if code == 302 { "location: http://127.0.0.1:1/\r\n" } else { "" };
            let _ = s.write_all(format!("HTTP/1.1 {code} X\r\n{extra}content-length: 2\r\n\r\n{{}}").as_bytes());
        }
    });
    (addr, rx)
}

const HOOK: &str = "https://chat.googleapis.com/v1/spaces/SPACE1/messages?key=HOOKKEY&token=HOOKTOKEN";

fn with_net(f: Fix, chat: Option<SocketAddr>, ca: Option<&str>) -> Fix {
    let mut st = f.st.clone();
    let mut net = wire::Net::new(ca.map(str::as_bytes)).unwrap();
    net.fake_chat = chat;
    st.net = Arc::new(net);
    Fix { app: router(st.clone()), st, ..f }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_problem_and_its_end_arrive_in_google_chat_and_by_mail() {
    let (addr, rx) = chat(&[]);
    let server = serve(Fake { starttls: true, auth: "PLAIN", ..Fake::default() });
    let f = with_net(fixture(), Some(addr), Some(&server.ca));
    let ok = |r: (StatusCode, Value)| {
        assert!(r.0.is_success(), "{r:?}");
        r.1
    };
    let smtp = json!({ "host": "localhost", "port": server.port, "security": "starttls", "user": "hub", "from": "hub@x.test", "from_name": "스카우터" });
    let v = ok(f.go("admin", "PATCH", "/api/v1/settings", &json!({ "smtp": smtp, "smtp_password": "MAILSECRET", "public_url": "https://scouter.example.com" }).to_string()).await);
    assert_eq!((v["smtp"]["password_set"].as_bool(), v.to_string().contains("MAILSECRET")), (Some(true), false));
    assert_eq!(ok(f.go("admin", "POST", "/api/v1/settings/smtp/test", "{}").await), json!({ "sent": true }));
    assert_eq!(read_mail(&server.mails.recv_timeout(Duration::from_secs(5)).unwrap()).0, "aiscouter 시험 메일");

    let ch = ok(f.go("admin", "POST", "/api/v1/notices/shared/channels", &json!({ "kind": "google_chat", "name": "Ops", "url": HOOK }).to_string()).await);
    assert_eq!((ch["url_hint"].as_str(), ch["url_set"].as_bool()), (Some("https://chat.googleapis.com/..."), Some(true)));
    let id = ch["id"].as_str().unwrap().to_string();
    let plan = json!({ "action": { "to": { "channels": [id], "mail": true, "people": [f.id("group grant"), f.id("no grant")] } } });
    ok(f.go("admin", "PUT", "/api/v1/notices/shared", &plan.to_string()).await);
    assert_eq!(ok(f.go("admin", "POST", &format!("/api/v1/notices/shared/channels/{id}/test"), "{}").await)["sent"], true);
    let (_, head, _) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(head.starts_with("POST /v1/spaces/SPACE1/messages?key=HOOKKEY&token=HOOKTOKEN HTTP/1.1") && head.contains("Host: chat.googleapis.com") && head.contains("application/json; charset=UTF-8"), "{head}");

    // `claude-01` needs a login; its name tries to be clever.
    with_db_now(&f.st, |c| {
        c.execute("UPDATE managed SET label = '<users/all> *x* kim@mail.test' WHERE account_id = 'claude-01'", [])?;
        c.execute("UPDATE accounts SET status = 'auth_error' WHERE account_id = 'claude-01'", [])?;
        Ok(())
    });
    notify::tick(&f.st).await;
    assert!(rx.try_recv().is_err(), "not yet");
    with_db_now(&f.st, |c| Ok(c.execute("UPDATE incidents SET since = since - 600", [])?));
    notify::tick(&f.st).await;
    let (_, _, b) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    let text = b["fallbackText"].as_str().unwrap();
    assert_eq!(b["text"], "*aiscouter: 확인이 필요합니다*\n‹users/all› ∗x∗ •••");
    let w = &b["cardsV2"][0]["card"]["sections"][0]["widgets"];
    assert_eq!(w[0]["decoratedText"], json!({ "topLabel": "Claude", "wrapText": true, "text": "&lt;users/all&gt; *x* •••: 로그인이 만료되었습니다. 화면에서 다시 로그인하세요.",
        "startIcon": { "iconUrl": "https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/claude-color.png", "altText": "Claude" } }));
    assert_eq!(w[1]["textParagraph"]["text"], "<a href=\"https://scouter.example.com\">https://scouter.example.com</a>");
    assert!(text.contains("‹users/all› ∗x∗ •••: 로그인이 만료") && text.ends_with("https://scouter.example.com"), "{text}");
    let thread = b["thread"]["threadKey"].as_str().unwrap().to_string();
    let mails: Vec<_> = (0..3).map(|_| server.mails.recv_timeout(Duration::from_secs(5)).unwrap()).collect();
    assert!(server.mails.try_recv().is_err(), "nothing for the one without a grant");
    let to: Vec<&str> = mails.iter().flat_map(|m| m.lines()).filter_map(|l| l.strip_prefix("To: ")).collect();
    assert_eq!({ let mut t = to.clone(); t.sort(); t }, ["ann@x.test", "gina@x.test", "paul@x.test"], "both admins and the group");
    assert!(read_mail(&mails[0]).2.contains("로그인이 만료") && !read_mail(&mails[0]).2.contains("mail.test"));
    let parts = read_parts(&mails[0]);
    let html = String::from_utf8(parts[1].1.clone()).unwrap();
    assert!(html.contains("&lt;users/all&gt; *x* •••: 로그인이") && !html.contains("<users") && html.contains("src=\"cid:claude.mark@aiscouter\"") && !html.contains("codex"), "{html}");
    assert_eq!(parts.len(), 3, "text, HTML and the one mark that is used");
    assert!(parts[2].0.contains("Content-ID: <claude.mark@aiscouter>") && parts[2].1.starts_with(b"\x89PNG") && mails[0].len() < 10_000);

    with_db_now(&f.st, |c| Ok(c.execute("UPDATE accounts SET status = 'ok' WHERE account_id = 'claude-01'", [])?));
    notify::tick(&f.st).await;
    let (_, head, b) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(b["fallbackText"].as_str().unwrap().contains("다시 정상") && b["thread"]["threadKey"] == thread.as_str());
    assert!(head.contains("&messageReplyOption=REPLY_MESSAGE_FALLBACK_TO_NEW_THREAD HTTP/1.1"), "{head}");

    let v = ok(f.go("group grant", "GET", "/api/v1/me/notices", "").await);
    assert_eq!((v["unread"].as_u64(), v["notices"][0]["event"].as_str(), v["notices"][1]["lines"][0]["cause"].as_str()), (Some(2), Some("recovered"), Some("login")));
    f.go("group grant", "POST", "/api/v1/me/notices/read", &json!({ "up_to": v["notices"][1]["id"] }).to_string()).await;
    assert_eq!(ok(f.go("group grant", "GET", "/api/v1/me", "").await)["unread"], 1);
    assert_eq!(ok(f.go("no grant", "GET", "/api/v1/me/notices", "").await)["notices"], json!([]));
    // No answer of any route gives a secret back, to nobody.
    for r in table().iter().filter(|r| r.method == "GET" && !r.path.contains('{') && r.path.starts_with("/api/")) {
        for who in ["admin", "owner"] {
            let t = f.go(who, "GET", r.path, "").await.1.to_string();
            for s in ["HOOKKEY", "HOOKTOKEN", "MAILSECRET", "argon2id", &f.monitor] {
                assert!(!t.contains(s), "{s} in {}", r.path);
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn invites_and_resets_by_mail() {
    let server = serve(Fake { implicit: true, ..Fake::default() });
    let f = with_net(fixture(), None, Some(&server.ca));
    let mail_me = json!({ "email": "new2@x.test", "role": "user", "send_mail": true }).to_string();
    assert_eq!(f.go("admin", "POST", "/api/v1/invites", &mail_me).await.1["code"], "no_smtp");
    let plain = json!({ "smtp": { "host": "localhost", "port": server.port, "security": "none", "from": "hub@x.test" } });
    assert_eq!(f.go("admin", "PATCH", "/api/v1/settings", &plain.to_string()).await.1["code"], "plain_smtp_not_allowed");
    let smtp = json!({ "smtp": { "host": "localhost", "port": server.port, "security": "tls", "from": "hub@x.test" }, "public_url": "http://10.0.0.5:8080" });
    assert_eq!(f.go("admin", "PATCH", "/api/v1/settings", &smtp.to_string()).await.0, StatusCode::OK);
    let (_, v) = f.go("admin", "POST", "/api/v1/invites", &mail_me).await;
    assert_eq!(v["mail"], json!({ "sent": true }));
    let (subject, _, text) = read_mail(&server.mails.recv_timeout(Duration::from_secs(5)).unwrap());
    assert!(subject == "aiscouter 초대" && text.contains(v["link"]["url"].as_str().unwrap()) && text.contains("http://10.0.0.5:8080/invite#"));
    let (_, v) = f.go("admin", "POST", &format!("/api/v1/people/{}/reset-link", f.id("owner")), r#"{"send_mail":true}"#).await;
    assert_eq!(v["mail"]["sent"], true);
    assert!(read_mail(&server.mails.recv_timeout(Duration::from_secs(5)).unwrap()).2.contains("/reset#"));
    // The mail fails: the link is there to be copied all the same.
    let gone = json!({ "smtp": { "host": "localhost", "port": 1, "security": "tls", "from": "hub@x.test" } });
    f.go("admin", "PATCH", "/api/v1/settings", &gone.to_string()).await;
    let (c, v) = f.go("admin", "POST", "/api/v1/invites", &mail_me.replace("new2", "new3")).await;
    assert_eq!((c, &v["mail"]["error"], v["link"]["token"].as_str().map(str::len)), (StatusCode::CREATED, &json!("cannot_connect"), Some(64)));
    assert_eq!(f.go("admin", "POST", "/api/v1/settings/smtp/test", "{}").await.1["error"], "cannot_connect");
}

#[tokio::test(flavor = "multi_thread")]
async fn google_chat_is_paced_retried_and_never_redirected() {
    let (addr, rx) = chat(&[429, 302, 200]);
    let f = with_net(fixture(), Some(addr), None);
    let send = |n: usize| {
        with_db_now(&f.st, |c| {
            for _ in 0..n {
                let b = json!({ "event": "problem", "at": "x", "lines": [{ "account_id": "claude-01", "name": "a", "cause": "login" }] }).to_string();
                c.execute("INSERT INTO outbox (owner, channel, body, next_at, created_at) VALUES ('', ?1, ?2, ?3, ?3)", rusqlite::params![f.channel, b, now_ts()])?;
            }
            Ok(())
        })
    };
    let left = || f.st.db.lock().unwrap().query_row("SELECT COUNT(*) FROM outbox", [], |r| r.get::<_, i64>(0)).unwrap();
    send(1);
    notify::deliver(&f.st).await;
    assert_eq!((left(), rx.recv().unwrap().1.is_empty()), (1, false), "429: again later");
    let (_, v) = f.go("admin", "GET", "/api/v1/notices/shared", "").await;
    assert_eq!(v["channels"][0]["last_error"], "http_error (429)");
    f.st.db.lock().unwrap().execute("DELETE FROM outbox", []).unwrap();
    send(1);
    notify::deliver(&f.st).await;
    assert_eq!(left(), 0, "a redirect is an error, not a way to another server");
    rx.recv().unwrap();
    send(3);
    notify::deliver(&f.st).await;
    let t: Vec<Instant> = (0..3).map(|_| rx.recv().unwrap().0).collect();
    assert!(t.windows(2).all(|w| w[1] - w[0] >= Duration::from_millis(1000)), "one per second and space");
    // Somebody's own notices are counted, so that nobody floods.
    f.st.db.lock().unwrap().execute("UPDATE channels SET url = 'x'", []).unwrap();
    with_db_now(&f.st, |c| {
        for _ in 0..40 {
            let b = json!({ "event": "problem", "at": "x", "lines": [{ "account_id": f.mine, "name": "a", "cause": "login" }] }).to_string();
            c.execute("INSERT INTO outbox (owner, channel, body, next_at, created_at) VALUES (?1, ?2, ?3, ?4, ?4)", rusqlite::params![f.id("owner"), f.own_channel, b, now_ts()])?;
        }
        Ok(())
    });
    notify::deliver(&f.st).await;
    notify::deliver(&f.st).await;
    assert_eq!(left(), 10);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mail_server_that_hangs_holds_up_nothing_else() {
    // It takes connections and never says a word.
    let dead = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let (addr, rx) = chat(&[]);
    let f = with_net(fixture(), Some(addr), None);
    let smtp = json!({ "host": "localhost", "port": dead.local_addr().unwrap().port(), "security": "tls", "from": "hub@x.test" });
    f.go("admin", "PATCH", "/api/v1/settings", &json!({ "smtp": smtp }).to_string()).await;
    let plan = json!({ "action": { "to": { "channels": [f.channel], "mail": true } } });
    f.go("admin", "PUT", "/api/v1/notices/shared", &plan.to_string()).await;
    with_db_now(&f.st, |c| {
        // A long queue of letters in front of everything else.
        for _ in 0..300 {
            let b = json!({ "event": "problem", "at": "x", "lines": [{ "account_id": "claude-01", "name": "a", "cause": "login" }] }).to_string();
            c.execute("INSERT INTO outbox (owner, person_id, body, next_at, created_at) VALUES ('', ?1, ?2, ?3, ?3)", rusqlite::params![f.id("admin"), b, now_ts()])?;
        }
        c.execute("UPDATE accounts SET status = 'auth_error' WHERE account_id = 'claude-01'", [])?;
        Ok(())
    });
    let t = Instant::now();
    let engine = tokio::spawn(notify::run_every(f.st.clone(), Duration::from_millis(200)));
    tokio::time::sleep(Duration::from_millis(500)).await;
    with_db_now(&f.st, |c| Ok(c.execute("UPDATE incidents SET since = since - 600", [])?));
    // Only a later round can tell this, while the mail server still hangs.
    let (_, _, b) = tokio::task::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(10)).unwrap()).await.unwrap();
    assert!(b["fallbackText"].as_str().unwrap().contains("로그인이 만료") && t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
    assert!(f.st.lanes.lock().unwrap().contains("mail"), "still waiting for the server, once");
    engine.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_space_that_takes_no_cards_gets_text_from_then_on() {
    let (addr, rx) = chat(&[400, 200, 200, 403, 404, 200]);
    let f = with_net(fixture(), Some(addr), None);
    let send = || with_db_now(&f.st, |c| {
        let l = |id: &str, w: &str| json!({ "account_id": id, "name": "same", "window": w, "used_percent": 96.0 });
        let b = json!({ "event": "usage", "at": "x", "thread": "t1", "lines": [l("claude-01", "weekly"), l("codex-01", "weekly"), l("claude-01", "five_hour")] }).to_string();
        Ok(c.execute("INSERT INTO outbox (owner, channel, body, next_at, created_at) VALUES ('', ?1, ?2, ?3, ?3)", rusqlite::params![f.channel, b, now_ts()])?)
    });
    let state = || async { let v = f.go("admin", "GET", "/api/v1/notices/shared", "").await.1; (v["channels"][0]["plain_text"].as_bool().unwrap(), v["channels"][0]["last_error"].clone()) };
    let card = |b: &Value| b["cardsV2"][0]["card"]["sections"][0]["widgets"].as_array().cloned();
    // The card is refused, the text is taken: delivered, and remembered.
    send();
    notify::deliver(&f.st).await;
    let (_, head, b) = rx.recv().unwrap();
    let w = card(&b).unwrap();
    assert_eq!((w.len(), w[0]["decoratedText"]["text"].as_str(), w[1]["decoratedText"]["topLabel"].as_str()), (2, Some("same 주간 96% 사용<br>same 5시간 96% 사용"), Some("Codex")), "one row for each account");
    assert!(head.contains("REPLY_MESSAGE_FALLBACK_TO_NEW_THREAD") && b["thread"]["threadKey"] == "aiscouter-t1");
    let (_, head, b) = rx.recv().unwrap();
    assert!(card(&b).is_none() && b["text"].as_str().unwrap().contains("same 주간 96% 사용\n") && b["thread"]["threadKey"] == "aiscouter-t1" && head.contains("messageReplyOption"), "{b}");
    assert_eq!(state().await, (true, Value::Null));
    send();
    notify::deliver(&f.st).await;
    assert!(card(&rx.recv().unwrap().2).is_none(), "not tried again");
    // A test tries. Here nothing gets through, which says nothing about cards.
    let test = || f.go("admin", "POST", Box::leak(format!("/api/v1/notices/shared/channels/{}/test", f.channel).into_boxed_str()), "{}");
    assert_eq!(test().await.1["sent"], false);
    let w = card(&rx.recv().unwrap().2).unwrap();
    assert_eq!((w[1]["decoratedText"]["startIcon"]["altText"].as_str(), w[2]["decoratedText"]["startIcon"]["altText"].as_str()), (Some("Claude"), Some("Codex")), "the test shows both icons");
    assert!(card(&rx.recv().unwrap().2).is_none());
    assert_eq!(state().await, (true, json!("http_error (404)")));
    // Taken now: cards from here on.
    assert_eq!(test().await.1["sent"], true);
    rx.recv().unwrap();
    assert_eq!(state().await, (false, Value::Null));
    // Without icons, or with those of another server.
    let base = |v: Value| f.go("admin", "PATCH", "/api/v1/settings", Box::leak(json!({ "icon_base": v }).to_string().into_boxed_str()));
    assert_eq!(base(json!("http://x.test/")).await.1["code"], "invalid_icon_base");
    for (set, want) in [(json!(""), None), (json!("https://img.x.test/i"), Some("https://img.x.test/i/claude-color.png")), (Value::Null, Some("https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/claude-color.png"))] {
        assert_eq!(base(set).await.0, StatusCode::OK);
        send();
        notify::deliver(&f.st).await;
        let w = card(&rx.recv().unwrap().2).unwrap();
        assert_eq!((w[0]["decoratedText"]["startIcon"]["iconUrl"].as_str(), w[0]["decoratedText"]["topLabel"].as_str()), (want, Some("Claude")));
    }
    // Another address is asked anew.
    f.st.db.lock().unwrap().execute("UPDATE channels SET plain = 1", []).unwrap();
    f.go("admin", "PATCH", &format!("/api/v1/notices/shared/channels/{}", f.channel), &json!({ "name": "x" }).to_string()).await;
    assert!(state().await.0);
    f.go("admin", "PATCH", &format!("/api/v1/notices/shared/channels/{}", f.channel), &json!({ "url": HOOK }).to_string()).await;
    assert!(!state().await.0);
}

const SLACK: &str = "https://hooks.slack.com/services/T0/B0/SLACKSECRET";
const TEAMS: &str = "https://env1.example.environment.api.powerplatform.com:443/powerautomate/automations/direct/workflows/w1/triggers/manual/paths/invoke?api-version=1&sig=TEAMSECRET";

#[tokio::test(flavor = "multi_thread")]
async fn slack_and_teams_get_their_own_messages() {
    let (addr, rx) = chat(&[200, 202, 200, 202, 429, 503, 400, 403]);
    let f = with_net(fixture(), Some(addr), None);
    let mut ids = vec![];
    for (kind, url, code) in [("slack", SLACK, "invalid_slack_url"), ("teams", TEAMS, "invalid_teams_url")] {
        let add = |who: &'static str, whose: &str, b: Value| { let (f, p) = (&f, format!("/api/v1/notices/{whose}/channels")); async move { f.go(who, "POST", &p, &b.to_string()).await } };
        let (c, v) = add("admin", "shared", json!({ "kind": kind, "name": kind, "url": url })).await;
        assert_eq!(c, StatusCode::CREATED);
        assert!(!v.to_string().contains("SECRET") && v["kind"] == kind, "{v}");
        ids.push(v["id"].as_str().unwrap().to_string());
        // Anybody may have their own, as with Google Chat.
        assert_eq!(add("owner", "own", json!({ "kind": kind, "name": kind, "url": url })).await.0, StatusCode::CREATED);
        assert_eq!(add("admin", "shared", json!({ "kind": kind, "name": "x", "url": url, "allow_private": true })).await.1["code"], "invalid_body");
        for bad in [HOOK, "https://hooks.example.com/services/T0/B0/x", &url.replace("https:", "http:")] {
            let v = add("admin", "shared", json!({ "kind": kind, "name": "x", "url": bad })).await.1;
            assert!(v["code"] == code && v["error"].as_str().unwrap().contains("https"), "{v}");
        }
        assert_eq!(f.go("admin", "PATCH", &format!("/api/v1/notices/shared/channels/{}", ids.last().unwrap()), &json!({ "url": HOOK }).to_string()).await.1["code"], code);
    }
    let test = |id: &str| { let (f, p) = (&f, format!("/api/v1/notices/shared/channels/{id}/test")); async move { f.go("admin", "POST", &p, "{}").await.1 } };
    let send = |id: &str, names: Vec<String>| {
        let lines: Vec<Value> = names.iter().enumerate().map(|(i, n)| json!({ "account_id": if i == 0 { "claude-01".into() } else { format!("none-{i}") }, "provider": "claude", "name": n, "cause": "login" })).collect();
        let b = json!({ "event": "problem", "at": "x", "lines": lines }).to_string();
        with_db_now(&f.st, |c| Ok(c.execute("INSERT INTO outbox (owner, channel, body, next_at, created_at) VALUES ('', ?1, ?2, ?3, ?3)", rusqlite::params![id, b, now_ts()])?))
    };
    let left = || f.st.db.lock().unwrap().query_row("SELECT COUNT(*) FROM outbox", [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(test(&ids[0]).await, json!({ "sent": true }));
    let (_, head, b) = rx.recv().unwrap();
    assert!(head.starts_with("POST /services/T0/B0/SLACKSECRET HTTP/1.1") && head.contains("Host: hooks.slack.com"), "{head}");
    assert!(b["text"].as_str().unwrap().starts_with("aiscouter: ") && b["blocks"][0]["type"] == "header", "{b}");
    assert_eq!(test(&ids[1]).await, json!({ "sent": true }), "Workflows answers 202");
    let (_, head, b) = rx.recv().unwrap();
    assert!(head.contains("sig=TEAMSECRET") && head.contains("api.powerplatform.com"), "{head}");
    assert_eq!((b["type"].as_str(), b["attachments"][0]["contentType"].as_str(), b["attachments"][0]["content"]["type"].as_str()), (Some("message"), Some("application/vnd.microsoft.card.adaptive"), Some("AdaptiveCard")));
    // A name stays a name: no mention, link or formatting, and no mail domain.
    let evil = "<!channel> *b* [x](https://evil.test) & joe@mail.example.com";
    for id in &ids {
        send(id, vec![evil.into()]);
        notify::deliver(&f.st).await;
    }
    let b = rx.recv().unwrap().2;
    let text = b["text"].as_str().unwrap();
    assert!(!text.contains('<') && !text.contains('*') && text.contains("&amp;") && b["mrkdwn"] == false, "{b}");
    assert!(b["blocks"].as_array().unwrap().iter().filter(|x| x.to_string().contains("evil.test")).all(|x| x["text"]["type"] == "plain_text"), "{b}");
    assert!(!b.to_string().contains("mail.example.com"), "{b}");
    let b = rx.recv().unwrap().2;
    assert!(!b.to_string().contains("mail.example.com") && !b.to_string().contains("\"TextBlock\"") && !b.to_string().contains("\"entities\""), "{b}");
    assert!(b.to_string().contains("[x](https://evil.test)"), "shown as it is, in a block without Markdown: {b}");
    assert_eq!(left(), 0);
    // Busy or broken: again later. Refused: not again.
    for (id, stays) in [(&ids[0], 1), (&ids[1], 1), (&ids[0], 0), (&ids[1], 0)] {
        send(id, vec!["a".into()]);
        notify::deliver(&f.st).await;
        rx.recv().unwrap();
        assert_eq!(left(), stays);
        f.st.db.lock().unwrap().execute("DELETE FROM outbox", []).unwrap();
    }
    let v = f.go("admin", "GET", "/api/v1/notices/shared", "").await.1;
    assert!(!v.to_string().contains("SECRET") && v.to_string().contains("http_error (400)") && v.to_string().contains("http_error (403)"), "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn generic_webhooks_go_only_where_they_may() {
    let (addr, rx) = chat(&[]);
    let f = with_net(fixture(), None, None);
    let add = |url: String, private: bool| {
        let f = &f;
        async move { f.go("admin", "POST", "/api/v1/notices/shared/channels", &json!({ "kind": "generic", "name": "G", "url": url, "allow_private": private }).to_string()).await }
    };
    assert_eq!(add("http://hook.example.com/x".into(), false).await.1["code"], "https_required");
    for url in ["https://127.0.0.1/x", "https://10.0.0.1/x", "https://169.254.169.254/latest", "https://[::1]/x"] {
        assert_eq!(add(url.into(), false).await.1["code"], "address_not_allowed", "{url}");
    }
    assert_eq!(add("http://169.254.169.254/latest".into(), true).await.1["code"], "address_not_allowed");
    assert_eq!(add("http://8.8.8.8/x".into(), true).await.1["code"], "address_not_allowed", "plain HTTP only inside");
    let test = |id: &Value| {
        let (f, u) = (&f, format!("/api/v1/notices/shared/channels/{}/test", id.as_str().unwrap()));
        async move { f.go("admin", "POST", &u, "{}").await.1 }
    };
    // A name is looked up at every message and the address checked then.
    let (_, v) = add(format!("https://localhost:{}/x", addr.port()), false).await;
    assert_eq!(test(&v["id"]).await["error"], "address_not_allowed");
    let (_, v) = add(format!("http://localhost:{}/hook?secret=GENSECRET", addr.port()), true).await;
    assert!(!v.to_string().contains("GENSECRET"));
    assert_eq!(test(&v["id"]).await, json!({ "sent": true }));
    let (_, head, b) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(head.starts_with("POST /hook?secret=GENSECRET") && b["source"] == "aiscouter" && b["event"] == "test" && b["url"].is_null(), "{b}");
    assert_eq!((b["accounts"][0]["provider"].as_str(), b["accounts"][1]["provider"].as_str(), b.get("cardsV2")), (Some("claude"), Some("codex"), None));
    for url in ["https://evil.test/v1/spaces/A/messages?key=K1&token=T1", "http://chat.googleapis.com/v1/spaces/A/messages?key=K1&token=T1"] {
        let b = json!({ "kind": "google_chat", "name": "C", "url": url }).to_string();
        assert_eq!(f.go("admin", "POST", "/api/v1/notices/shared/channels", &b).await.1["code"], "invalid_chat_url");
    }
    assert_eq!(f.go("admin", "POST", "/api/v1/notices/shared/channels", r#"{"kind":"other","name":"C","url":"https://x.test/"}"#).await.1["code"], "invalid_kind");
}

#[tokio::test]
async fn everybody_sets_their_own_notices() {
    let f = fixture();
    let (_, v) = f.go("owner", "GET", "/api/v1/notices/own", "").await;
    assert_eq!((v["plan"]["usage"]["windows"]["weekly"].clone(), v["plan"]["usage"]["windows"]["five_hour"]["on"].as_bool()), (json!({ "on": true, "threshold": 95, "repeat": "every_1" }), Some(false)));
    assert_eq!((v["accounts"].as_array().unwrap().len(), v["channels"].as_array().unwrap().len(), v["mail_available"].as_bool()), (1, 1, Some(false)));
    assert!(!v.to_string().contains("KKK"));
    let mut plan = v["plan"].clone();
    plan["usage"]["windows"]["weekly"] = json!({ "on": true, "threshold": 80, "repeat": "every_n", "every": 5 });
    plan["usage"]["to"]["channels"] = json!([f.own_channel]);
    let (c, v) = f.go("owner", "PUT", "/api/v1/notices/own", &plan.to_string()).await;
    assert_eq!((c, v["plan"].clone()), (StatusCode::OK, plan.clone()));
    for (path, bad, code) in [
        ("/usage/windows/weekly/every", json!(51), "invalid_repeat"),
        ("/usage/windows/weekly/threshold", json!(40), "invalid_threshold"),
        ("/usage/to/channels", json!([f.channel]), "unknown_channel"),
        ("/usage/to/people", json!([f.id("admin")]), "not_allowed"),
        ("/action/after_min", json!(0), "invalid_after_min"),
        ("/quiet/from", json!("25:00"), "invalid_quiet_hours"),
    ] {
        let mut p = plan.clone();
        *p.pointer_mut(path).unwrap() = bad;
        assert_eq!(f.go("owner", "PUT", "/api/v1/notices/own", &p.to_string()).await.1["code"], code, "{path}");
    }
    // Admins see that notices are on, not where they go.
    let (_, v) = f.go("admin", "GET", &format!("/api/v1/people/{}", f.id("owner")), "").await;
    assert_eq!(v["notices"], json!({ "action": true, "usage": true }));
    assert!(!v.to_string().contains("chat.googleapis"));
    let (_, v) = f.go("admin", "GET", "/api/v1/notices/shared", "").await;
    assert!(!v.to_string().contains(&f.own_channel) && !v.to_string().contains(&f.mine));
    // Three of one's own, no more.
    let b = json!({ "kind": "google_chat", "name": "C", "url": HOOK }).to_string();
    for want in [StatusCode::CREATED, StatusCode::CREATED, StatusCode::CONFLICT] {
        assert_eq!(f.go("owner", "POST", "/api/v1/notices/own/channels", &b).await.0, want);
    }
    // Other starting values: for those who come from now on.
    let mut d = alerts::Plan::default();
    d.usage.windows.weekly.threshold = 70;
    f.go("admin", "PATCH", "/api/v1/settings", &json!({ "notice_defaults": d }).to_string()).await;
    assert_eq!(f.go("no grant", "GET", "/api/v1/notices/own", "").await.1["plan"]["usage"]["windows"]["weekly"]["threshold"], 95);
}

#[tokio::test]
async fn the_mail_password_stays_with_its_server() {
    let f = fixture();
    let set = |b: Value| { let f = &f; async move { f.go("admin", "PATCH", "/api/v1/settings", &b.to_string()).await.1 } };
    let smtp = |host: &str, name: &str| json!({ "host": host, "port": 587, "security": "starttls", "user": "u", "from": "hub@x.test", "from_name": name });
    assert_eq!(set(json!({ "smtp": smtp("a.test", ""), "smtp_password": "MAILSECRET" })).await["smtp"]["password_set"], true);
    assert_eq!(set(json!({ "smtp": smtp("a.test", "Hub") })).await["smtp"]["password_set"], true);
    assert_eq!(set(json!({ "smtp": smtp("b.test", "Hub") })).await["smtp"]["password_set"], false);
    assert_eq!(set(json!({ "smtp": null })).await["smtp"], Value::Null);
    let (_, v) = f.go("admin", "GET", "/api/v1/audit", "").await;
    assert!(!v.to_string().contains("MAILSECRET"));
}

#[tokio::test]
async fn the_backup_of_an_admin_has_people_but_no_secret() {
    let f = fixture();
    with_db_now(&f.st, |c| {
        settings::set_raw(c, settings::SMTP_PASSWORD, Some("MAILSECRET"))?;
        Ok(())
    });
    let mut b = Request::builder().uri("/api/v1/manage/backup");
    for (k, v) in f.headers("admin") {
        b = b.header(k, v);
    }
    let res = f.app.clone().oneshot(b.body(Body::empty()).unwrap()).await.unwrap();
    let body = axum::body::to_bytes(res.into_body(), 1 << 24).await.unwrap();
    let has = |n: &str| body.windows(n.len()).any(|w| w == n.as_bytes());
    assert!(has("gina@x.test"));
    for s in ["argon2id", "KKK", "TTT", "MAILSECRET", LOGIN_PW] {
        assert!(!has(s), "{s}");
    }
    assert_eq!(f.go("admin", "GET", "/api/v1/audit?kind=system", "").await.1["entries"][0]["action"], "backup");
}

#[tokio::test]
async fn writes_need_the_header_and_json_everywhere() {
    let f = fixture();
    let cookie = f.headers("admin").pop().unwrap().1;
    // Personal tokens are bearer secrets that a browser never adds by itself.
    for r in table().iter().filter(|r| r.method != "GET" && !matches!(r.right, Right::Ingest | Right::Gateway | Right::Script | Right::Token)) {
        let uri = r.path.replace("{id}", "x").replace("{sid}", "x");
        for h in [vec![("cookie", cookie.as_str()), ("content-type", "application/json")], vec![("cookie", cookie.as_str()), ("x-aiscouter-request", "1"), ("content-type", "text/plain")]] {
            assert_eq!(call_from(&f.app, "192.0.2.200", r.method, &uri, &h, "{}").await.0, StatusCode::FORBIDDEN, "{} {uri}", r.method);
        }
    }
}

#[tokio::test]
async fn an_admin_has_accounts_of_their_own_like_everybody() {
    let (app, st) = app();
    let mut a = set_up(&app).await;
    a.go(&app, "PATCH", "/api/v1/settings", json!({ "own_account_limit": 2 })).await;
    let (mut b, _) = join(&app, &mut a, "b@x.test", "admin", json!([])).await;
    let (mut u, _) = join(&app, &mut a, "u@x.test", "user", json!([])).await;
    let path = "/api/v1/manage/accounts";
    let bulk = |scope: Value| { let mut v = json!({ "accounts": [{ "provider": "claude", "label": "Mine" }] }); if !scope.is_null() { v["scope"] = scope; } v };
    // Shared unless said otherwise, with a readable id; own ones get a random id.
    let (_, v) = a.post(&app, path, json!({ "provider": "claude", "label": "team" })).await;
    assert_eq!((v["account_id"].as_str(), v["owner_id"].is_null()), (Some("claude-team"), true));
    let (_, v) = a.post(&app, &format!("{path}/bulk"), bulk(json!("own"))).await;
    let mine = v["created"][0].clone();
    let (id, me) = (mine["account_id"].as_str().unwrap().to_string(), a.get(&app, "/api/v1/me").await.1["person"]["id"].clone());
    assert_eq!(mine["owner_id"], me);
    assert!(id.len() == "claude-".len() + 12 && !id.contains("mine"), "{id}");
    assert_eq!(u.post(&app, &format!("{path}/bulk"), bulk(json!("shared"))).await.1["code"], "not_allowed");
    assert_eq!(a.post(&app, path, json!({ "provider": "claude", "label": "x", "scope": "everybody" })).await.1["code"], "invalid_body");
    // The scope is said once for the whole request.
    assert_eq!(a.post(&app, &format!("{path}/bulk"), json!({ "accounts": [{ "provider": "claude", "label": "x", "scope": "own" }] })).await.1["code"], "invalid_body");
    // The personal limit holds for an admin's own accounts, not for shared ones.
    assert_eq!(a.post(&app, &format!("{path}/bulk"), bulk(json!("own"))).await.0, StatusCode::CREATED);
    assert_eq!(a.post(&app, &format!("{path}/bulk"), bulk(json!("own"))).await.1["code"], "own_limit");
    assert_eq!(a.post(&app, &format!("{path}/bulk"), bulk(Value::Null)).await.0, StatusCode::CREATED);
    let (_, own) = a.get(&app, &format!("{path}?scope=own")).await;
    assert_eq!((own["accounts"].as_array().unwrap().len(), own["max_accounts"].as_i64()), (2, Some(2)));
    assert!(own["accounts"].as_array().unwrap().iter().all(|x| x["owner_id"] == me));
    assert!(a.get(&app, &format!("{path}?scope=shared")).await.1["accounts"].as_array().unwrap().iter().all(|x| x["owner_id"].is_null()));
    assert_eq!(a.get(&app, path).await.1["max_accounts"], 100);
    assert_eq!(b.get(&app, &format!("{path}?scope=own")).await.1["accounts"], json!([]));
    // Their notices are the person's own, not the shared plan's.
    let has = |v: &Value| v["accounts"].as_array().unwrap().iter().any(|x| x["account_id"] == id.as_str());
    assert!(has(&a.get(&app, "/api/v1/notices/own").await.1) && !has(&a.get(&app, "/api/v1/notices/shared").await.1) && !has(&b.get(&app, "/api/v1/notices/own").await.1));
    let (_, v) = a.get(&app, "/api/v1/audit?kind=acct").await;
    let said: Vec<&Value> = v["entries"].as_array().unwrap().iter().map(|e| &e["args"]).collect();
    assert_eq!(said, [&json!(["Mine", "shared"]), &json!(["Mine", "own"]), &json!(["Mine", "own"]), &json!(["team", "shared"])]);

    // Another role changes nothing about whose an account is.
    let rows = || { let st = st.clone(); with_db_now(&st, |c| Ok(registry::living(c)?.into_iter().map(|m| (m.account_id, m.owner)).collect::<Vec<_>>())) };
    let before = rows();
    let who = format!("/api/v1/people/{}", me.as_str().unwrap());
    assert_eq!(b.go(&app, "PATCH", &who, json!({ "role": "user" })).await.0, StatusCode::OK);
    assert_eq!(rows(), before);
    let see = |v: &Value| v["accounts"].as_array().unwrap().len();
    assert_eq!(see(&a.get(&app, path).await.1), 2, "a user now, with the same two accounts");
    assert_eq!(b.go(&app, "PATCH", &who, json!({ "role": "admin" })).await.0, StatusCode::OK);
    assert_eq!(rows(), before);
    assert_eq!(see(&a.get(&app, &format!("{path}?scope=own")).await.1), 2);
    // They go with the person, and the shared ones stay.
    let (_, v) = b.post(&app, &format!("{who}/delete"), json!({ "keep_history": false })).await;
    assert_eq!(v["deleted_accounts"], 2);
    assert!(rows().iter().all(|r| r.1.is_none()) && rows().len() == before.len() - 2);
}

/// Everything about `id` that `who` can ask for.
async fn probes(f: &Fix, who: &str, id: &str) -> Vec<(StatusCode, Value)> {
    let mut out = vec![];
    for (m, u, b) in [
        ("GET", format!("/api/v1/history?kind=weekly&account_id={id}"), json!(null)),
        ("PATCH", format!("/api/v1/manage/accounts/{id}"), json!({ "enabled": true })),
        ("POST", format!("/api/v1/manage/accounts/{id}/delete"), json!({ "keep_history": false })),
        ("POST", format!("/api/v1/manage/accounts/{id}/owner"), json!({ "owner": null })),
        ("POST", "/api/v1/login/start".into(), json!({ "account_id": id })),
        ("POST", "/api/v1/use/start".into(), json!({ "kind": "account", "id": id })),
        ("PUT", format!("/api/v1/notices/own/accounts/{id}"), json!({ "off": true })),
    ] {
        out.push(f.go(who, m, &u, &if b.is_null() { String::new() } else { b.to_string() }).await);
    }
    out
}

#[tokio::test]
async fn an_account_changes_hands_and_back() {
    let f = fixture();
    let (id, dora, nora) = ("claude-01", f.id("direct grant"), f.id("no grant"));
    let give = |id: &str, to: Value| { let (f, u) = (&f, format!("/api/v1/manage/accounts/{id}/owner")); async move { f.go("admin", "POST", &u, &json!({ "owner": to }).to_string()).await } };
    let sees = |who: &'static str| { let f = &f; async move { f.go(who, "GET", "/api/v1/accounts", "").await.1["accounts"].as_array().unwrap().iter().filter(|a| a["account_id"] == id).cloned().collect::<Vec<_>>() } };
    let history = || with_db_now(&f.st, |c| Ok(c.query_row("SELECT COUNT(*) FROM samples WHERE account_id = 'claude-01'", [], |r| r.get::<_, i64>(0))?));
    f.go("admin", "PUT", "/api/v1/notices/shared/accounts/claude-01", r#"{"off":true}"#).await;
    f.go("admin", "PATCH", "/api/v1/shared/use", r#"{"kind":"account","id":"claude-01","times":{"auto_off_min":60,"extend_min":30,"max_min":null}}"#).await;
    let before = history();

    // Shared -> nora's. Groups, grants, marks and special settings end.
    let (c, v) = give(id, json!(nora)).await;
    assert_eq!((c, v["account_id"].as_str(), v["owner_id"].as_str(), v["label"].as_str()), (StatusCode::OK, Some(id), Some(nora.as_str()), Some(id)));
    assert_eq!(history(), before, "the history stays");
    let left: i64 = with_db_now(&f.st, |c| {
        Ok(c.query_row("SELECT (SELECT COUNT(*) FROM grants WHERE item_id = ?1) + (SELECT COUNT(*) FROM group_items WHERE item_id = ?1) + (SELECT COUNT(*) FROM uses WHERE item_id = ?1) + (SELECT COUNT(*) FROM use_items WHERE item_id = ?1) + (SELECT COUNT(*) FROM notice_items WHERE account_id = ?1)", [id], |r| r.get(0))?)
    });
    assert_eq!(left, 0);
    let mine = sees("no grant").await;
    assert_eq!((mine[0]["mine"].as_bool(), mine[0]["can_manage"].as_bool(), mine[0]["use"].is_null()), (Some(true), Some(true), true));
    assert!(f.go("no grant", "GET", "/api/v1/notices/own", "").await.1.to_string().contains(id));
    assert!(!f.go("admin", "GET", "/api/v1/shared", "").await.1.to_string().contains(id));
    // For everybody else it is as if it had never existed, though they know its id.
    for who in ["group grant", "direct grant", "owner"] {
        assert!(sees(who).await.is_empty(), "{who}");
        assert_eq!(probes(&f, who, id).await, probes(&f, who, "claude-99").await, "{who}");
        assert!(!f.go(who, "GET", "/api/v1/stats/week", "").await.1.to_string().contains(id), "{who}");
    }
    for who in ["monitor", "shared view"] {
        assert!(sees(who).await.is_empty());
        assert_eq!(f.go(who, "GET", "/api/v1/history?kind=weekly&account_id=claude-01", "").await.0, StatusCode::NOT_FOUND);
    }

    // nora's -> dora's -> shared: everybody concerned is told, the admin who did it is not.
    assert_eq!(give(id, json!(dora)).await.0, StatusCode::OK);
    assert!(sees("no grant").await.is_empty() && sees("direct grant").await.len() == 1);
    assert_eq!(give(id, Value::Null).await.0, StatusCode::OK);
    let told = |who: &'static str| { let f = &f; async move { f.go(who, "GET", "/api/v1/me/notices", "").await.1 } };
    let (n, d) = (told("no grant").await, told("direct grant").await);
    let kinds = |v: &Value| v["notices"].as_array().unwrap().iter().flat_map(|n| n["lines"].as_array().unwrap()).map(|l| (l["moved"].as_str().unwrap().to_string(), l["name"].clone(), l["by"].clone(), l["account_id"].is_null())).collect::<Vec<_>>();
    let l = |m: &str, gone: bool| (m.to_string(), json!(id), json!("Ann"), gone);
    assert_eq!(kinds(&n), [l("to_you", false), l("to_other", true)]);
    assert_eq!(kinds(&d), [l("to_you", false), l("to_shared", true)]);
    assert_eq!((n["unread"].as_u64(), n["notices"].as_array().unwrap().len(), n["notices"][0]["event"].as_str()), (Some(1), 1, Some("ownership")), "several at once are one notice");
    assert!(d["notices"][0]["text"].as_str().unwrap().contains("로그인도 함께"));
    assert_eq!(told("admin").await["unread"], 0);
    // Back where it was, but nobody gets their access back by itself.
    assert!(sees("direct grant").await.is_empty() && sees("group grant").await.is_empty());
    assert_eq!(sees("admin").await[0]["shared"], true);
    assert_eq!(f.go("admin", "POST", &format!("/api/v1/groups/{}/items", f.group), r#"{"kind":"account","id":"claude-01","member":true}"#).await.0, StatusCode::NO_CONTENT);
    assert_eq!(sees("group grant").await.len(), 1);
    // To oneself: listed, but not as news.
    assert_eq!(give(id, json!(f.id("admin"))).await.0, StatusCode::OK);
    let a = told("admin").await;
    assert_eq!((a["unread"].as_u64(), a["notices"][0]["read"].as_bool(), a["notices"][0]["lines"][0]["moved"].as_str()), (Some(0), Some(true), Some("to_you")));
    // The same again changes nothing.
    assert_eq!(give(id, json!(f.id("admin"))).await.0, StatusCode::OK);
    let (_, v) = f.go("admin", "GET", "/api/v1/audit?kind=acct", "").await;
    let said: Vec<&Value> = v["entries"].as_array().unwrap().iter().filter(|e| e["action"] == "account_owner").map(|e| &e["args"]).collect();
    assert_eq!(said, [&json!([id, "", "Ann"]), &json!([id, "dora", ""]), &json!([id, "nora", "dora"]), &json!([id, "", "nora"])]);
}

#[tokio::test]
async fn who_cannot_receive_an_account_and_when_it_cannot_move() {
    let f = fixture();
    let give = |id: &str, to: Value| { let (f, u) = (&f, format!("/api/v1/manage/accounts/{id}/owner")); async move { f.go("admin", "POST", &u, &json!({ "owner": to }).to_string()).await } };
    assert_eq!(give("claude-01", json!(f.id("suspended"))).await.1["code"], "receiver_suspended");
    assert_eq!(give("claude-01", json!("p-none")).await.1["code"], "unknown_person");
    // The limit of the receiver, also when an account only comes back.
    f.go("admin", "PATCH", "/api/v1/settings", r#"{"own_account_limit":1}"#).await;
    assert_eq!(give("claude-01", json!(f.id("owner"))).await.1["code"], "receiver_limit");
    assert_eq!(give("claude-01", json!(f.id("no grant"))).await.0, StatusCode::OK);
    assert_eq!(give("codex-01", json!(f.id("no grant"))).await.1["code"], "receiver_limit");
    // A login that is running, of whichever side.
    let sid = f.st.login.start(&f.mine, "claude", "x".into(), Instant::now()).unwrap();
    assert_eq!(give(&f.mine, Value::Null).await.1["code"], "login_active");
    assert_eq!(f.go("owner", "GET", &format!("/api/v1/login/sessions/{sid}?wait=0"), "").await.0, StatusCode::OK, "nothing has changed");
    f.st.login.cancel(&sid, Instant::now());
    assert_eq!(give(&f.mine, Value::Null).await.0, StatusCode::OK);
    // What the earlier login printed is gone; the former owner starts no new one.
    assert_eq!(f.go("admin", "GET", &format!("/api/v1/login/sessions/{sid}"), "").await.0, StatusCode::NOT_FOUND);
    assert_eq!(f.go("owner", "POST", "/api/v1/login/start", &json!({ "account_id": f.mine }).to_string()).await.0, StatusCode::NOT_FOUND);

    // Deleting the receiver deletes what they were given, like any own account.
    let (_, v) = f.go("admin", "POST", &format!("/api/v1/people/{}/delete", f.id("no grant")), r#"{"keep_history":false}"#).await;
    assert_eq!(v["deleted_accounts"], 1);
    assert_eq!(give("claude-01", Value::Null).await.1["code"], "unknown_account", "too late to undo");
    let (_, d) = f.go("ingest", "GET", "/api/v1/collector/desired?wait=0", "").await;
    assert!(d["delete"].as_array().unwrap().contains(&json!("claude-01")));
}

#[tokio::test]
async fn an_account_of_a_suspended_person_is_collected_again_once_it_is_shared() {
    let f = fixture();
    let on = || { let f = &f; async move { f.go("ingest", "GET", "/api/v1/collector/desired?wait=0", "").await.1["accounts"].as_array().unwrap().iter().find(|a| a["account_id"] == f.mine.as_str()).unwrap()["enabled"] == true } };
    f.go("admin", "POST", &format!("/api/v1/people/{}/suspend", f.id("owner")), "{}").await;
    assert!(!on().await);
    assert_eq!(f.go("admin", "POST", &format!("/api/v1/manage/accounts/{}/owner", f.mine), r#"{"owner":null}"#).await.0, StatusCode::OK);
    assert!(on().await);
}

#[tokio::test]
async fn with_a_certificate_plain_http_can_still_be_allowed() {
    let (_, mut st) = app();
    let mut cfg = crate::tests::cfg(Some("s3cret"));
    (cfg.tls, cfg.plain_http, cfg.gateway_ip) = (true, true, Some("10.0.0.1".parse().unwrap()));
    st.cfg = Arc::new(cfg);
    let app = router(st);
    let send = |tls: bool, method: &str, uri: &str, hs: &[(&str, &str)], body: &str| {
        let mut b = Request::builder().method(method).uri(uri).header("host", "hub.example.com:8080");
        for (k, v) in hs {
            b = b.header(*k, *v);
        }
        let mut r = b.body(Body::from(body.to_string())).unwrap();
        r.extensions_mut().insert(ConnectInfo(Peer { addr: SocketAddr::new("203.0.113.9".parse().unwrap(), 1), tls, front: false }));
        let app = app.clone();
        async move { app.oneshot(r).await.unwrap() }
    };
    for tls in [false, true] {
        let r = send(tls, "GET", "/", &[("authorization", BASIC)], "").await;
        assert_eq!((r.status(), r.headers().get(header::LOCATION)), (StatusCode::OK, None), "tls={tls}: no way to https");
        assert_eq!(send(tls, "GET", "/api/v1/me", &BROWSER, "").await.status(), StatusCode::OK, "tls={tls}");
    }
    let up = json!({ "login_password": LOGIN_PW, "email": "a@x.test", "name": "A", "password": PW }).to_string();
    let r = send(false, "POST", "/api/v1/setup", &NO_AUTH_POST, &up).await;
    assert_eq!(r.status(), StatusCode::CREATED, "as without a certificate");
    assert!(!r.headers().get(header::SET_COOKIE).unwrap().to_str().unwrap().contains("Secure"), "Secure only over HTTPS");
}

#[tokio::test]
async fn the_worker_in_a_container_network_of_any_range_goes_on_without_tls() {
    let (_, mut st) = app();
    let mut cfg = crate::tests::cfg(Some("s3cret"));
    cfg.tls = true;
    cfg.gateway_ip = Some("203.0.113.1".parse().unwrap());
    cfg.container_nets = vec![gate::Net4or6::parse("203.0.113.0/24").unwrap()];
    st.cfg = Arc::new(cfg);
    let app = router(st);
    let ask = |ip: &'static str| { let app = app.clone(); async move { call_from(&app, ip, "GET", "/api/v1/collector/desired?wait=0", &INGEST, "").await.0 } };
    assert_eq!(ask("203.0.113.3").await, StatusCode::OK, "the worker");
    assert_eq!(ask("203.0.113.1").await, StatusCode::FORBIDDEN, "clients outside come from the gateway");
    assert_eq!(ask("198.51.100.3").await, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn sharing_the_view_of_an_own_account() {
    let f = fixture();
    let (olga, gina, nora) = (f.id("owner"), f.id("group grant"), f.id("no grant"));
    let share = |who: &'static str, all: bool, groups: Value| { let (f, u) = (&f, format!("/api/v1/manage/accounts/{}/share", f.mine)); async move { f.go(who, "POST", &u, &json!({ "all": all, "groups": groups }).to_string()).await } };
    let sees = |who: &'static str| { let f = &f; async move { f.go(who, "GET", "/api/v1/accounts", "").await.1["accounts"].as_array().unwrap().iter().find(|a| a["account_id"] == f.mine.as_str()).cloned() } };
    let member = |p: &str, on: bool| { let (f, b) = (&f, json!({ "person_id": p, "member": on }).to_string()); async move { f.go("admin", "POST", &format!("/api/v1/groups/{}/people", f.group), &b).await.0 } };
    let mark = json!({ "kind": "account", "id": f.mine });
    let go = |who: &'static str, what: &'static str, b: Value| { let f = &f; async move { f.go(who, "POST", &format!("/api/v1/use/{what}"), &b.to_string()).await } };

    // Only groups one belongs to; whether another one exists is not told.
    assert_eq!(share("owner", false, json!([f.group])).await.1["code"], "unknown_group");
    assert_eq!(share("owner", false, json!(["g-none"])).await.1["code"], "unknown_group");
    let options = |v: Value| v["share_options"].clone();
    assert_eq!(options(f.go("owner", "GET", "/api/v1/manage/accounts", "").await.1), json!({ "all": true, "groups": [] }));
    member(&olga, true).await;
    assert_eq!(options(f.go("owner", "GET", "/api/v1/manage/accounts", "").await.1)["groups"][0]["name"], "Dev");
    assert_eq!(options(f.go("admin", "GET", "/api/v1/manage/accounts", "").await.1)["groups"].as_array().unwrap().len(), 1, "an admin: any");
    assert_eq!(go("owner", "start", mark.clone()).await.1["code"], "unknown_item", "no mark while nobody else sees it");
    assert_eq!(share("owner", false, json!([f.group])).await.1["sharing"]["groups"][0]["name"], "Dev");
    assert!(sees("group grant").await.is_some() && sees("no grant").await.is_none());

    // The mark: for everybody who sees it; the owner may stop anybody's.
    for who in ["owner", "group grant"] {
        assert_eq!(go(who, "start", mark.clone()).await.0, StatusCode::OK, "{who}");
    }
    assert_eq!(go("no grant", "start", mark.clone()).await.0, StatusCode::NOT_FOUND);
    let a = sees("group grant").await.unwrap();
    assert!(a["use"]["users"].as_array().unwrap().len() == 2 && !a["use"].to_string().contains("person_id"));
    assert!(sees("owner").await.unwrap()["use"].to_string().contains(&gina));
    let of = |p: &str| { let mut b = mark.clone(); b["person_id"] = json!(p); b };
    assert_eq!(go("group grant", "stop", of(&olga)).await.0, StatusCode::FORBIDDEN);
    assert_eq!(go("owner", "stop", of(&gina)).await.1["use"]["users"].as_array().unwrap().len(), 1);
    assert_eq!(go("owner", "stop", json!({ "kind": "account", "id": "claude-01", "person_id": gina })).await.0, StatusCode::FORBIDDEN, "only on one's own");
    go("group grant", "start", mark.clone()).await;

    // Leaving the group ends the sharing with it, and the marks; joining again does not bring it back.
    member(&olga, false).await;
    assert!(sees("group grant").await.is_none());
    member(&olga, true).await;
    assert!(sees("group grant").await.is_none());
    let marks = || with_db_now(&f.st, |c| Ok(c.query_row("SELECT COUNT(*) FROM uses WHERE item_id = ?1", [&f.mine], |r| r.get::<_, i64>(0))?));
    assert_eq!(marks(), 0);

    // With all. The admin may narrow it and end it, not extend it.
    assert_eq!(share("owner", true, json!([f.group])).await.0, StatusCode::OK);
    assert!(sees("no grant").await.is_some() && sees("monitor").await.is_none() && sees("shared view").await.is_none());
    go("no grant", "start", mark.clone()).await;
    go("owner", "start", mark.clone()).await;
    assert_eq!(share("admin", false, json!([f.group])).await.0, StatusCode::OK);
    assert!(sees("no grant").await.is_none() && sees("group grant").await.is_some());
    assert_eq!(marks(), 1, "nora's ended, olga's goes on");
    assert_eq!(share("admin", true, json!([])).await.1["code"], "not_allowed");
    assert_eq!(share("admin", false, json!([])).await.0, StatusCode::OK);
    assert_eq!(share("group grant", false, json!([])).await.0, StatusCode::NOT_FOUND);
    assert_eq!(marks(), 0);

    // The admins' switch for "with all" ends what there is.
    share("owner", true, json!([])).await;
    f.go("admin", "PATCH", "/api/v1/settings", r#"{"share_with_all":false}"#).await;
    assert!(sees("no grant").await.is_none());
    assert_eq!(share("owner", true, json!([])).await.1["code"], "share_all_off");
    f.go("admin", "PATCH", "/api/v1/settings", r#"{"share_with_all":true}"#).await;
    assert!(sees("no grant").await.is_none());

    share("owner", true, json!([])).await;
    // Another owner starts with nobody, also when it comes back.
    let owner = |to: Value| { let (f, u) = (&f, format!("/api/v1/manage/accounts/{}/owner", f.mine)); async move { f.go("admin", "POST", &u, &json!({ "owner": to }).to_string()).await.0 } };
    for to in [json!(nora), json!(olga)] {
        assert_eq!(owner(to).await, StatusCode::OK);
        assert!(sees("direct grant").await.is_none());
    }
    // A deleted group is nobody's.
    with_db_now(&f.st, |c| people::group_person(c, &f.group, &olga, true));
    share("owner", false, json!([f.group])).await;
    assert!(sees("group grant").await.is_some());
    f.go("admin", "POST", &format!("/api/v1/groups/{}/delete", f.group), "{}").await;
    assert_eq!(sees("owner").await.unwrap()["sharing"], json!({ "all": false, "groups": [] }));

    // Suspended: hidden, and there again afterwards.
    share("owner", true, json!([])).await;
    for (what, there) in [("suspend", false), ("resume", true)] {
        f.go("admin", "POST", &format!("/api/v1/people/{olga}/{what}"), "{}").await;
        assert_eq!(sees("no grant").await.is_some(), there, "{what}");
    }

    let (_, v) = f.go("admin", "GET", "/api/v1/audit?kind=perm&limit=200", "").await;
    let said: Vec<(&Value, &Value)> = v["entries"].as_array().unwrap().iter().filter(|e| e["action"] == "account_share").map(|e| (&e["who"], &e["args"])).collect();
    let l = "Private";
    assert_eq!(said[said.len() - 4..], [(&json!("Ann"), &json!([l, "olga", "nobody", ""])), (&json!("Ann"), &json!([l, "olga", "groups", "Dev"])), (&json!("olga"), &json!([l, "olga", "all", "Dev"])), (&json!("olga"), &json!([l, "olga", "groups", "Dev"]))]);
}

#[tokio::test]
async fn an_admin_shares_with_any_group_and_a_user_again_only_with_theirs() {
    let f = fixture();
    let url = format!("/api/v1/manage/accounts/{}/share", f.boss);
    assert_eq!(f.go("admin", "POST", &url, &json!({ "all": false, "groups": [f.group] }).to_string()).await.0, StatusCode::OK);
    let sees = || { let f = &f; async move { f.go("group grant", "GET", "/api/v1/accounts", "").await.1.to_string().contains(f.boss.as_str()) } };
    assert!(sees().await);
    assert_eq!(f.go("other admin", "PATCH", &format!("/api/v1/people/{}", f.id("admin")), r#"{"role":"user"}"#).await.0, StatusCode::OK);
    assert!(!sees().await, "not a member of that group");
}

// ---- who may reach the hub -------------------------------------------------

/// Docker Desktop may show every client with one address that is neither the
/// gateway nor in the container's network.
const STAND_IN: &str = "203.0.113.15";

fn desktop() -> (Router, AppState) {
    let (_, mut st) = app();
    let mut cfg = crate::tests::cfg(Some("s3cret"));
    (cfg.in_container, cfg.gateway_ip) = (true, Some("198.51.100.1".parse().unwrap()));
    cfg.container_nets = vec![gate::Net4or6::parse("198.51.100.0/24").unwrap()];
    cfg.front_secret = Some("front-secret-0123".into());
    st.cfg = Arc::new(cfg);
    (router(st.clone()), st)
}

/// People who signed in elsewhere before, so that nothing has been seen yet.
async fn signed_in_before() -> (Router, AppState, Browser, Browser) {
    let (app, mut st) = desktop();
    let mut a = set_up(&app).await;
    let (u, _) = join(&app, &mut a, "u@x.test", "user", json!([])).await;
    st.reach = Arc::new(reach::Reach::new(&st.db.lock().unwrap()).unwrap());
    (router(st.clone()), st, a, u)
}

const RANGES: &str = "/api/v1/settings/ranges";

async fn told(app: &Router, a: &mut Browser) -> (String, String) {
    let v = a.get(app, RANGES).await.1;
    (v["told_apart"].as_str().unwrap().into(), v["reason"].as_str().unwrap().into())
}

fn want(a: &str, b: &str) -> (String, String) {
    (a.into(), b.into())
}

async fn put(app: &Router, a: &mut Browser, l: &[&str]) -> (StatusCode, Value) {
    a.go(app, "PUT", RANGES, json!({ "ranges": l.iter().map(|r| json!({ "range": r, "note": "n" })).collect::<Vec<_>>() })).await
}

#[tokio::test]
async fn whether_addresses_tell_clients_apart_is_seen_not_assumed() {
    let (app, st, mut a, mut u) = signed_in_before().await;
    (a.peer, u.peer) = (STAND_IN.into(), STAND_IN.into());
    assert_eq!(told(&app, &mut a).await, want("unknown", "one_browser"));
    let (c, v) = put(&app, &mut a, &[STAND_IN]).await;
    assert_eq!((c, v["code"].as_str()), (StatusCode::CONFLICT, Some("addresses_unclear")));
    u.get(&app, "/api/v1/accounts").await;
    assert_eq!(told(&app, &mut a).await, want("no", "one_address"), "two browsers, one address");
    // The log names no culprit then, and the settings say why.
    Browser::new(STAND_IN).sign_in(&app, "u@x.test", "nope").await;
    let (_, v) = a.get(&app, "/api/v1/audit?kind=signin").await;
    assert_eq!(v["entries"][0]["args"], json!(["u", STAND_IN, "shared"]));
    assert_eq!(a.get(&app, "/api/v1/settings").await.1["client_addresses_shared"], true);
    // The worker, the gateway and this machine prove nothing, nor does a header.
    for ip in ["198.51.100.3", "198.51.100.1", "127.0.0.1"] {
        Browser::new(ip).get(&app, "/signin").await;
    }
    call_from(&app, STAND_IN, "GET", "/signin", &[("x-forwarded-for", "203.0.113.99")], "").await;
    assert_eq!(told(&app, &mut a).await, want("no", "one_address"));
    // Opened from a computer with an address of its own: that settles it.
    Browser::new("192.0.2.9").get(&app, "/signin").await;
    assert_eq!(told(&app, &mut a).await, want("yes", "seen"));
    let v = a.get(&app, RANGES).await.1;
    assert_eq!((v["own_address"].as_str(), v["seen"][1]["address"].as_str(), v["seen"][0]["browsers"].as_u64()), (Some(STAND_IN), Some("192.0.2.9"), Some(2)));
    // Clients still get past the configured aiscouter-front; the worker does not count.
    let n = v["direct"]["count"].as_u64().unwrap();
    call_from(&app, "198.51.100.3", "GET", "/signin", &[], "").await;
    call_from(&app, "127.0.0.1", "GET", "/signin", &[], "").await;
    let mut q = Request::builder().uri("/signin").body(Body::empty()).unwrap();
    q.extensions_mut().insert(ConnectInfo(Peer { addr: "192.0.2.7:1".parse().unwrap(), tls: false, front: true }));
    app.clone().oneshot(q).await.unwrap();
    assert_eq!(a.get(&app, RANGES).await.1["direct"]["count"], n + 1, "only this question itself");
    // Behind aiscouter-front the question does not arise.
    st.reach.note(&st.cfg, &gate::Conn::of(&HeaderMap::new(), None, &[]), None);
    let conn = gate::Conn::of(&HeaderMap::new(), Some(Peer { addr: "192.0.2.7:1".parse().unwrap(), tls: false, front: true }), &[]);
    assert_eq!((st.reach.told(&st.cfg, &conn), st.reach.shared(&st.cfg, &conn)), (reach::Told::Yes("front"), false));
    // Nor on a machine without a container.
    let (app, _) = self::app();
    let mut a = set_up(&app).await;
    assert_eq!(told(&app, &mut a).await, want("yes", "native"));
    assert!(a.get(&app, RANGES).await.1["direct"].is_null(), "nothing to get past");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reset_and_a_save_at_the_same_time_leave_memory_and_database_alike() {
    use aiscouter_hub::ranges::{self, Allowed};
    let (app, st, mut a, _) = signed_in_before().await;
    a.peer = "192.0.2.7".into();
    Browser::new("192.0.2.8").get(&app, "/signin").await;
    for i in 0..30u8 {
        // Another program empties the list, the hub reads it again, an admin saves.
        let st2 = st.clone();
        let other = tokio::task::spawn_blocking(move || {
            for _ in 0..20 {
                let c = st2.db.lock().unwrap();
                ranges::save(&c, &[]).unwrap();
                drop(c);
                let c = st2.db.lock().unwrap();
                st2.reach.read_again(&c).unwrap();
            }
        });
        assert_eq!(put(&app, &mut a, &["192.0.2.0/24", &format!("198.51.100.{i}")]).await.0, StatusCode::OK);
        other.await.unwrap();
        let c = st.db.lock().unwrap();
        assert_eq!(st.reach.now(), Allowed::of(&ranges::load(&c).unwrap()), "round {i}");
    }
}

#[tokio::test]
async fn only_allowed_addresses_reach_anything() {
    let (app, st, mut a, mut u) = signed_in_before().await;
    (a.peer, u.peer) = ("192.0.2.7".into(), "192.0.2.208".into());
    u.get(&app, "/api/v1/accounts").await;
    // Somebody is waiting when it happens.
    let poll = { let app = app.clone(); tokio::spawn(async move { call_from(&app, "192.0.2.209", "GET", "/api/v1/gateway/next", &GW, "").await }) };
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!poll.is_finished());
    // Mistakes are told by line, and nobody shuts themselves out.
    let (c, v) = put(&app, &mut a, &["192.0.2.0/25", "office", "192.0.2.0/40"]).await;
    assert_eq!((c, &v["code"], &v["lines"]), (StatusCode::UNPROCESSABLE_ENTITY, &json!("invalid_ranges"), &json!([{ "index": 1, "code": "invalid_range" }, { "index": 2, "code": "invalid_prefix" }])));
    let (c, v) = put(&app, &mut a, &["192.0.2.128/25"]).await;
    assert_eq!((c, v["code"].as_str(), v["address"].as_str()), (StatusCode::CONFLICT, Some("own_address_outside"), Some("192.0.2.7")));
    assert_eq!(u.get(&app, "/api/v1/accounts").await.0, StatusCode::OK, "nothing has changed yet");
    let (c, v) = put(&app, &mut a, &["192.0.2.9/25", "2001:db8::/32"]).await;
    assert_eq!((c, &v["ranges"][0]), (StatusCode::OK, &json!({ "range": "192.0.2.0/25", "note": "n" })));
    let (c, v) = tokio::time::timeout(Duration::from_secs(2), poll).await.expect("the poll ends at once").unwrap();
    assert_eq!((c, v["code"].as_str()), (StatusCode::FORBIDDEN, Some("address_refused")));
    // Not even a session, the right token or a route that does not exist.
    let out = "192.0.2.209";
    assert_eq!(u.get(&app, "/api/v1/accounts").await.1["code"], "address_refused");
    for r in table().iter().map(|r| (r.method, r.path.replace("{id}", "x").replace("{sid}", "x").replace("{account_id}", "x"))).chain([("GET", "/nothing".into()), ("PUT", "/".into())]) {
        for h in [&GW[..], &INGEST[..], &[("x-forwarded-for", "192.0.2.7")][..]] {
            let (c, v) = call_from(&app, out, r.0, &r.1, h, "").await;
            assert_eq!((c, v["code"].as_str()), (StatusCode::FORBIDDEN, Some("address_refused")), "{r:?}");
        }
    }
    // A browser gets a page, which says nothing about what is here.
    let mut q = Request::builder().uri("/").header("accept", "text/html,*/*").body(Body::empty()).unwrap();
    q.extensions_mut().insert(ConnectInfo(Peer { addr: "192.0.2.209:1".parse().unwrap(), tls: false, front: true }));
    let res = app.clone().oneshot(q).await.unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    assert!(!format!("{:?}", res.headers()).to_lowercase().contains("aiscouter"));
    let page = String::from_utf8(axum::body::to_bytes(res.into_body(), 9999).await.unwrap().to_vec()).unwrap();
    assert!(page.contains("192.0.2.209") && !page.to_lowercase().contains("scouter") && page.len() < 600, "{page}");
    // Those inside: the same address in either form; the worker and the health check.
    assert_eq!(call_from(&app, "::ffff:192.0.2.100", "GET", "/signin", &[], "").await.0, StatusCode::OK);
    assert_eq!(call_from(&app, "2001:db8::1", "GET", "/signin", &[], "").await.0, StatusCode::OK);
    let snap = r#"{"account_id":"claude-01","provider":"claude","status":"ok","collected_at":"x"}"#;
    for (ip, route, want) in [("198.51.100.3", "/api/v1/ingest", StatusCode::NO_CONTENT), ("198.51.100.1", "/api/v1/ingest", StatusCode::FORBIDDEN), (STAND_IN, "/api/v1/ingest", StatusCode::FORBIDDEN), ("198.51.100.3", "/api/v1/signin", StatusCode::FORBIDDEN)] {
        assert_eq!(call_from(&app, ip, "POST", route, &INGEST, snap).await.0, want, "{ip} {route}");
    }
    assert_eq!(call_from(&app, "127.0.0.1", "GET", "/healthz", &[], "").await.0, StatusCode::OK);
    assert_eq!(call_from(&app, "127.0.0.1", "GET", "/", &[], "").await.0, StatusCode::FORBIDDEN);
    // Counted for the settings, one entry in the log: the change.
    let v = a.get(&app, RANGES).await.1;
    assert!(v["refused"]["total"].as_u64().unwrap() > 200 && v["refused"]["last"].as_array().unwrap().iter().any(|x| x["address"] == out && x["count"].as_u64().unwrap() > 200), "{}", v["refused"]);
    let log = a.get(&app, "/api/v1/audit?kind=system").await.1;
    assert_eq!((log["entries"].as_array().unwrap().len(), &log["entries"][0]["action"], &log["entries"][0]["args"]), (1, &json!("ranges_set"), &json!(["192.0.2.0/25, 2001:db8::/32"])));
    // Failed attempts from outside do not count for anybody's limit.
    assert!(st.limiter.blocked(&limiter::key(out.parse().unwrap()), Instant::now()).is_none());
    // `aiscouter-tools reset-ranges` is another program.
    aiscouter_hub::ranges::save(&st.db.lock().unwrap(), &[]).unwrap();
    tokio::time::sleep(Duration::from_millis(2100)).await;
    assert_eq!(u.get(&app, "/api/v1/accounts").await.0, StatusCode::OK);
    // Everybody: always possible, in all spellings.
    for l in [&["0.0.0.0"][..], &["::/0"], &[]] {
        assert_eq!(put(&app, &mut a, l).await.0, StatusCode::OK);
        assert_eq!(u.get(&app, "/api/v1/accounts").await.0, StatusCode::OK);
    }
}
