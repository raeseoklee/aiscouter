//! The forecast as the accounts API returns it.

use crate::access_tests::{fixture, with_db_now};
use crate::tests::call;
use crate::*;
use serde_json::Value;

async fn windows(f: &crate::access_tests::Fix) -> Value {
    let h = f.headers("admin");
    let h: Vec<_> = h.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let (c, v) = call(&f.app, "GET", "/api/v1/accounts", &h, "").await;
    assert_eq!(c, StatusCode::OK);
    v["accounts"].as_array().unwrap().iter().find(|a| a["account_id"] == "codex-01").unwrap()["windows"].clone()
}

/// Windows that climb 10 points in 20 minutes up to `used`, on record for more
/// than a day.
fn climb(f: &crate::access_tests::Fix, used: f64, status: &str, collected_ago: i64) {
    let now = now_ts();
    with_db_now(&f.st, |c| {
        c.execute("DELETE FROM samples WHERE account_id = 'codex-01'", [])?;
        let reset = fmt_ts(now + 4 * 3600);
        let w: Vec<_> = ["five_hour", "weekly", "budget", "weekly_model:x"]
            .iter()
            .map(|k| serde_json::json!({ "kind": k, "used_percent": used, "resets_at": reset }))
            .collect();
        c.execute(
            "UPDATE accounts SET windows = ?1, status = ?2, collected_at = ?3, updated_at = ?3, last_ok_at = ?3 WHERE account_id = 'codex-01'",
            rusqlite::params![serde_json::to_string(&w).unwrap(), status, now - collected_ago],
        )?;
        for k in ["five_hour", "weekly", "budget", "weekly_model:x"] {
            c.execute("INSERT INTO samples VALUES ('codex-01', ?1, ?2, ?3, NULL)", rusqlite::params![k, now - if k == "five_hour" { 1860 } else { 86_460 }, used - 11.0])?;
            for i in 0..3 {
                c.execute("INSERT INTO samples VALUES ('codex-01', ?1, ?2, ?3, NULL)", rusqlite::params![k, now - 600 * i, used - 5.0 * i as f64])?;
            }
        }
        Ok(())
    });
}

#[tokio::test]
async fn windows_carry_the_moment_they_run_out() {
    let f = fixture();
    climb(&f, 70.0, "ok", 0);
    let w = windows(&f).await;
    let has = |w: &Value, k: &str| w.as_array().unwrap().iter().find(|x| x["kind"] == k).unwrap().get("runs_out_at").is_some();
    // 30 points left at 30 an hour: an hour, long before the reset.
    assert!(has(&w, "five_hour") && has(&w, "weekly") && has(&w, "budget"), "{w}");
    assert!(!has(&w, "weekly_model:x"), "a single model's limit has none");
    for (used, status, ago, why) in [(100.0, "ok", 0, "used up"), (70.0, "auth_error", 0, "in trouble"), (70.0, "rate_limited", 0, "limited"), (70.0, "ok", 7200, "silent")] {
        climb(&f, used, status, ago);
        let w = windows(&f).await;
        assert!(!["five_hour", "weekly", "budget"].iter().any(|k| has(&w, k)), "{why}: {w}");
    }
    climb(&f, 70.0, "ok", 0);
    with_db_now(&f.st, |c| Ok(c.execute("UPDATE managed SET enabled = 0 WHERE account_id = 'codex-01'", [])?));
    let w = windows(&f).await;
    assert!(!has(&w, "weekly"), "paused: {w}");
}

#[tokio::test]
async fn a_young_window_has_none_and_an_admin_can_switch_it_off() {
    let f = fixture();
    let any = |w: &Value| w.as_array().unwrap().iter().any(|x| x.get("runs_out_at").is_some());
    climb(&f, 70.0, "ok", 0);
    assert!(any(&windows(&f).await));
    let set = |v: &'static str| f.go("admin", "PATCH", "/api/v1/settings", v);
    let (c, v) = set(r#"{"forecast":false}"#).await;
    assert_eq!((c, &v["forecast"]), (StatusCode::OK, &Value::Bool(false)));
    assert!(!any(&windows(&f).await), "switched off");
    assert_eq!(f.go("admin", "GET", "/api/v1/accounts", "").await.1["forecast"], false);
    set(r#"{"forecast":true}"#).await;
    assert!(any(&windows(&f).await), "and on again");
    with_db_now(&f.st, |c| Ok(c.execute("DELETE FROM samples WHERE account_id = 'codex-01' AND t < ?1", [now_ts() - 1500])?));
    assert!(!any(&windows(&f).await), "25 minutes on record");
}
