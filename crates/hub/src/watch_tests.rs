//! "Tell me when it opens": the API, the field in the account list and the
//! firing in the round.

use crate::access_tests::{fixture, with_db_now, Fix};
use crate::*;
use aiscouter_hub::alerts::{self, Way, World};
use aiscouter_hub::settings::{Security, Smtp};
use aiscouter_hub::watches;
use serde_json::{json, Value};

const URI: &str = "/api/v1/watches/claude-01";

/// `claude-01` (granted to "group grant" and "direct grant") is spent: its
/// weekly window is full until `now + 3600`.
fn spent() -> (Fix, i64) {
    let f = fixture();
    let now = now_ts();
    with_db_now(&f.st, |c| {
        let ws = json!([
            { "kind": "five_hour", "used_percent": 20.0, "resets_at": fmt_ts(now + 600) },
            { "kind": "weekly", "used_percent": 100.0, "resets_at": fmt_ts(now + 3600) },
        ]);
        c.execute("UPDATE accounts SET windows = ?2 WHERE account_id = ?1", rusqlite::params!["claude-01", ws.to_string()])?;
        Ok(())
    });
    (f, now)
}

fn count(f: &Fix, sql: &str) -> i64 {
    with_db_now(&f.st, |c| Ok(c.query_row(sql, [], |r| r.get(0))?))
}

fn told(f: &Fix) -> i64 {
    count(f, "SELECT COUNT(*) FROM notices WHERE json_extract(body, '$.event') = 'watch_open'")
}

fn round(f: &Fix) {
    let w = World { now: now_ts(), stale_secs: f.st.cfg.stale_secs, worker: "online", ..World::default() };
    with_db_now(&f.st, |c| alerts::round(c, &w));
}

/// The reset is behind us (as if an hour went by).
fn reset_passed(f: &Fix) {
    with_db_now(&f.st, |c| Ok(c.execute("UPDATE watches SET waits_for = ?1", [now_ts() - 5])?));
}

async fn fresh_sample(f: &Fix, weekly: f64) {
    let body = json!({ "account_id": "claude-01", "provider": "claude", "status": "ok", "collected_at": "x",
        "windows": [{ "kind": "five_hour", "used_percent": 1.0 }, { "kind": "weekly", "used_percent": weekly }] });
    let h = [("authorization", format!("Bearer {}", crate::tests::TOKEN))];
    let h: Vec<(&str, &str)> = h.iter().map(|(a, b)| (*a, b.as_str())).collect();
    let (c, _) = crate::tests::call(&f.app, "POST", "/api/v1/ingest", &h, &body.to_string()).await;
    assert_eq!(c, StatusCode::NO_CONTENT);
}

fn watched(v: &Value, id: &str) -> Value {
    v["accounts"].as_array().unwrap().iter().find(|a| a["account_id"] == id).map(|a| a.get("watched").cloned().unwrap_or(Value::String("absent".into()))).unwrap()
}

#[tokio::test]
async fn watching_and_unwatching() {
    let (f, now) = spent();
    let (c, v) = f.go("group grant", "PUT", URI, "").await;
    assert_eq!(c, StatusCode::OK, "{v}");
    assert_eq!((v["account_id"].as_str(), v["waits_for"].as_i64()), (Some("claude-01"), Some(now + 3600)));
    let created = v["created_at"].as_i64().unwrap();
    // The same again changes nothing.
    let (c, again) = f.go("group grant", "PUT", URI, "").await;
    assert_eq!((c, again["created_at"].as_i64()), (StatusCode::OK, Some(created)));
    let (_, l) = f.go("group grant", "GET", "/api/v1/watches", "").await;
    assert_eq!(l, json!({ "watches": [v] }));
    assert_eq!(f.go("direct grant", "GET", "/api/v1/watches", "").await.1, json!({ "watches": [] }), "one's own only");

    // Hidden and missing answer alike.
    let a = f.go("no grant", "PUT", URI, "").await;
    let b = f.go("no grant", "PUT", "/api/v1/watches/claude-99", "").await;
    assert_eq!(a, b);
    assert_eq!((a.0, a.1["code"].as_str()), (StatusCode::FORBIDDEN, Some("forbidden")));
    assert_eq!(f.go("group grant", "PUT", "/api/v1/watches/codex-01", "").await.0, StatusCode::FORBIDDEN);
    // Usable now: nothing to wait for.
    let (c, v) = f.go("admin", "PUT", "/api/v1/watches/codex-01", "").await;
    assert_eq!((c, v["code"].as_str()), (StatusCode::CONFLICT, Some("not_waiting")));

    // In the list the page polls, for people who are signed in only.
    for (who, want) in [("group grant", json!(true)), ("direct grant", json!(false)), ("admin", json!(false)), ("monitor", json!("absent")), ("shared view", json!("absent")), ("preview", json!("absent"))] {
        let (_, v) = f.go(who, "GET", "/api/v1/accounts", "").await;
        assert_eq!(watched(&v, "claude-01"), want, "{who}");
    }

    assert_eq!(f.go("group grant", "DELETE", URI, "").await.0, StatusCode::NO_CONTENT);
    assert_eq!(f.go("group grant", "DELETE", URI, "").await.0, StatusCode::NO_CONTENT, "none: the same");
    assert_eq!(f.go("group grant", "GET", "/api/v1/watches", "").await.1, json!({ "watches": [] }));
    // Without the page's header: refused like every other change.
    let (c, _) = crate::tests::call(&f.app, "PUT", URI, &[("cookie", &f.headers("group grant")[2].1)], "").await;
    assert_eq!(c, StatusCode::FORBIDDEN, "the page's header is required");
}

#[tokio::test]
async fn at_most_twenty_and_not_too_often() {
    let (f, now) = spent();
    let me = f.id("group grant");
    with_db_now(&f.st, |c| {
        for i in 0..watches::MAX_PER_PERSON {
            c.execute("INSERT INTO watches VALUES (?1, ?2, ?3, ?3)", rusqlite::params![me, format!("x-{i}"), now])?;
        }
        Ok(())
    });
    let (c, v) = f.go("group grant", "PUT", URI, "").await;
    assert_eq!((c, v["code"].as_str()), (StatusCode::TOO_MANY_REQUESTS, Some("too_many")));
    // Removing makes room.
    assert_eq!(f.go("group grant", "DELETE", "/api/v1/watches/x-0", "").await.0, StatusCode::NO_CONTENT);
    assert_eq!(f.go("group grant", "PUT", URI, "").await.0, StatusCode::OK);
    // Changes per hour.
    assert!(f.st.sends.allow_many(&format!("watch:{me}"), 116, 120, Instant::now()));
    assert_eq!(f.go("group grant", "DELETE", URI, "").await.0, StatusCode::NO_CONTENT);
    let (c, v) = f.go("group grant", "DELETE", URI, "").await;
    assert_eq!((c, v["code"].as_str()), (StatusCode::TOO_MANY_REQUESTS, Some("too_many_requests")));
}

#[tokio::test]
async fn told_once_after_the_reset_with_a_fresh_sample() {
    let (f, _) = spent();
    assert_eq!(f.go("group grant", "PUT", URI, "").await.0, StatusCode::OK);
    // Before the reset nothing happens, whatever the last sample says.
    round(&f);
    assert_eq!((told(&f), count(&f, "SELECT COUNT(*) FROM watches")), (0, 1));
    reset_passed(&f);
    // After the reset, but no sample from after it yet.
    with_db_now(&f.st, |c| Ok(c.execute("UPDATE accounts SET last_ok_at = ?1 WHERE account_id = 'claude-01'", [now_ts() - 60])?));
    round(&f);
    assert_eq!(told(&f), 0);
    // A fresh sample that is still full.
    fresh_sample(&f, 100.0).await;
    round(&f);
    assert_eq!(told(&f), 0, "still spent");
    fresh_sample(&f, 4.0).await;
    round(&f);
    round(&f);
    assert_eq!((told(&f), count(&f, "SELECT COUNT(*) FROM watches")), (1, 0), "once, and the watch is gone");
    let (_, v) = f.go("group grant", "GET", "/api/v1/me/notices", "").await;
    let n = v["notices"].as_array().unwrap().iter().find(|n| n["event"] == "watch_open").unwrap().clone();
    assert_eq!(n["lines"], json!([{ "account_id": "claude-01", "name": "claude-01", "provider": "claude" }]));
    assert!(n["text"].as_str().unwrap().contains("Claude claude-01"), "{n}");
    assert_eq!(v["unread"], 1);
    assert_eq!(f.go("direct grant", "GET", "/api/v1/me/notices", "").await.1["notices"], json!([]), "nobody else");
    // Never to a channel.
    assert_eq!(count(&f, "SELECT COUNT(*) FROM outbox WHERE channel IS NOT NULL AND body LIKE '%watch_open%'"), 0);
}

#[tokio::test]
async fn by_mail_for_those_who_take_mail() {
    let (f, _) = spent();
    with_db_now(&f.st, |c| {
        let smtp = Smtp { host: "mail.example.com".into(), port: 25, security: Security::Tls, allow_plain: false, user: None, from: "hub@example.com".into(), from_name: String::new() };
        aiscouter_hub::settings::set(c, "smtp", &smtp)?;
        people::set_mail_notices(c, &f.id("direct grant"), false)?;
        Ok(())
    });
    for who in ["group grant", "direct grant"] {
        assert_eq!(f.go(who, "PUT", URI, "").await.0, StatusCode::OK);
    }
    reset_passed(&f);
    fresh_sample(&f, 4.0).await;
    round(&f);
    assert_eq!(told(&f), 2);
    // A mail for the one who takes them, kept by the outbox although the
    // account is not theirs.
    let due = with_db_now(&f.st, |c| Ok(alerts::due(c, now_ts())?));
    let mails: Vec<&str> = due.iter().filter_map(|d| match &d.way { Way::Mail(m) if d.body.event == alerts::Event::WatchOpen => Some(m.to.as_str()), _ => None }).collect();
    assert_eq!(mails, vec!["gina@x.test"]);
}

#[tokio::test]
async fn a_waiting_mail_stops_when_mail_is_turned_off() {
    let (f, _) = spent();
    with_db_now(&f.st, |c| {
        let smtp = Smtp { host: "mail.example.com".into(), port: 25, security: Security::Tls, allow_plain: false, user: None, from: "hub@example.com".into(), from_name: String::new() };
        Ok(aiscouter_hub::settings::set(c, "smtp", &smtp)?)
    });
    assert_eq!(f.go("group grant", "PUT", URI, "").await.0, StatusCode::OK);
    reset_passed(&f);
    fresh_sample(&f, 4.0).await;
    round(&f);
    assert_eq!(count(&f, "SELECT COUNT(*) FROM outbox WHERE body LIKE '%watch_open%'"), 1, "queued");
    // Mail turned off while the mail waits in the outbox (for example between tries).
    with_db_now(&f.st, |c| Ok(people::set_mail_notices(c, &f.id("group grant"), false)?));
    let due = with_db_now(&f.st, |c| Ok(alerts::due(c, now_ts())?));
    assert!(due.iter().all(|d| d.body.event != alerts::Event::WatchOpen), "not sent");
    assert_eq!(count(&f, "SELECT COUNT(*) FROM outbox WHERE body LIKE '%watch_open%'"), 0, "dropped");
}

#[tokio::test]
async fn dropped_when_the_person_or_the_account_goes() {
    for case in ["suspend", "delete person", "lost sight", "delete account"] {
        let (f, now) = spent();
        assert_eq!(f.go("group grant", "PUT", URI, "").await.0, StatusCode::OK, "{case}");
        let me = f.id("group grant");
        match case {
            "suspend" => assert_eq!(f.go("admin", "POST", &format!("/api/v1/people/{me}/suspend"), "{}").await.0, StatusCode::OK),
            "delete person" => assert_eq!(f.go("admin", "POST", &format!("/api/v1/people/{me}/delete"), r#"{"keep_history":false}"#).await.0, StatusCode::OK),
            "lost sight" => {
                with_db_now(&f.st, |c| people::group_person(c, &f.group, &me, false));
                assert_eq!(count(&f, "SELECT COUNT(*) FROM watches"), 1, "until the next round");
                assert_eq!(f.go("group grant", "GET", "/api/v1/watches", "").await.1, json!({ "watches": [] }), "not shown meanwhile");
                reset_passed(&f);
                fresh_sample(&f, 4.0).await;
                round(&f);
            }
            _ => with_db_now(&f.st, |c| Ok(registry::delete_in(c, "claude-01", true, now).map(|_| ())?)),
        }
        assert_eq!((count(&f, "SELECT COUNT(*) FROM watches"), told(&f)), (0, 0), "{case}");
    }
}
