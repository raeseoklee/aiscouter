//! The usage report and its prices through the API.

use crate::group_tests::{gfixture, GFix};
use crate::*;
use aiscouter_hub::report::WEEK;
use serde_json::{json, Value};

/// Two finished weeks for `ga`, `gb` and `claude-01`; nothing for the others.
fn world() -> (GFix, i64) {
    let g = gfixture();
    let this = week_start(now_ts(), g.f.st.cfg.utc_offset_min, 0);
    crate::access_tests::with_db_now(&g.f.st, |c| {
        c.execute("DELETE FROM samples", [])?;
        for (id, a, b) in [(g.ga.as_str(), 20.0, 30.0), (g.gb.as_str(), 95.0, 97.0), ("claude-01", 50.0, 70.0)] {
            for (t, v) in [(this - 2 * WEEK + 60, a), (this - 60, b), (this + 1, 1.0)] {
                c.execute("INSERT INTO samples VALUES (?1, 'weekly', ?2, ?3, NULL)", rusqlite::params![id, t, v])?;
            }
        }
        c.execute("UPDATE managed SET label = '=cmd()' WHERE account_id = ?1", [&g.ga])?;
        Ok(())
    });
    (g, this)
}

fn row<'a>(v: &'a Value, id: &str) -> &'a Value {
    v["accounts"].as_array().unwrap().iter().find(|a| a["account_id"] == id).unwrap_or(&Value::Null)
}

async fn price(g: &GFix, id: &str, p: Value) -> (StatusCode, Value) {
    g.f.go("admin", "PUT", &format!("/api/v1/report/prices/{id}"), &json!({ "price": p }).to_string()).await
}

#[tokio::test]
async fn the_report_of_everything_and_of_one_group() {
    let (g, this) = world();
    assert_eq!(price(&g, &g.ga, json!({ "amount": 200, "currency": "usd" })).await.1["price"], json!({ "amount": 200.0, "currency": "USD" }));
    assert_eq!(price(&g, "claude-01", json!({ "amount": 30000, "currency": "KRW" })).await.0, StatusCode::OK);
    let (c, v) = g.f.go("admin", "GET", "/api/v1/report?weeks=8", "").await;
    assert_eq!((c, &v["weeks_asked"], &v["weeks"]), (StatusCode::OK, &json!(8), &json!(2)), "only as far as records go");
    let off = g.f.st.cfg.utc_offset_min * 60;
    assert_eq!((v["from"].as_str(), v["to"].as_str()), (Some(local_date(this - 2 * WEEK + off).as_str()), Some(local_date(this - 1 + off).as_str())));
    let a = row(&v, &g.ga);
    assert_eq!((&a["average_peak"], &a["class"], &a["weeks"], &a["unused"]["amount"]), (&json!(25.0), &json!("room"), &json!(2), &json!(150.0)));
    assert_eq!((&row(&v, &g.gb)["class"], &row(&v, "claude-01")["class"], &row(&v, "codex-01")["class"]), (&json!("short"), &json!("fit"), &json!("hold")));
    assert!(row(&v, &g.f.mine)["owner"].is_string(), "people's own accounts are in the whole report");
    let dev = v["groups"].as_array().unwrap().iter().find(|x| x["id"] == g.f.group.as_str()).unwrap();
    assert_eq!((&dev["accounts"], &dev["average_peak"], dev["prices"].as_array().unwrap().len()), (&json!(2), &json!(42.5), 2));

    // A manager: the group's accounts, no other group, no prices to set.
    let uri = format!("/api/v1/team/{}/report", g.f.group);
    let (c, v) = g.f.go("manager", "GET", &uri, "").await;
    let ids: Vec<_> = v["accounts"].as_array().unwrap().iter().map(|a| a["account_id"].as_str().unwrap().to_string()).collect();
    assert_eq!((c, ids.len(), ids.contains(&g.ga), ids.contains(&"claude-01".to_string())), (StatusCode::OK, 2, true, true));
    assert_eq!(v["groups"].as_array().unwrap().len(), 1);
    for (who, uri) in [("other manager", uri.as_str()), ("group grant", uri.as_str()), ("monitor", uri.as_str()), ("manager", "/api/v1/report"), ("group grant", "/api/v1/report"), ("monitor", "/api/v1/report")] {
        assert_eq!(g.f.go(who, "GET", uri, "").await.0, StatusCode::FORBIDDEN, "{who} {uri}");
    }
    assert_eq!(g.f.go("manager", "PUT", &format!("/api/v1/report/prices/{}", g.ga), r#"{"price":null}"#).await.0, StatusCode::FORBIDDEN);
    assert_eq!(g.f.go("admin", "GET", "/api/v1/report?weeks=5", "").await.1["code"], "invalid_weeks");
}

#[tokio::test]
async fn prices_are_checked_logged_and_go_with_the_account() {
    let (g, _) = world();
    for bad in [json!({ "amount": -1, "currency": "USD" }), json!({ "amount": 1, "currency": "=A1" })] {
        assert_eq!(price(&g, &g.ga, bad).await.1["code"], "invalid_price");
    }
    price(&g, &g.ga, json!({ "amount": 20, "currency": "USD" })).await;
    price(&g, &g.ga, json!({ "amount": 20, "currency": "USD" })).await;
    price(&g, &g.ga, Value::Null).await;
    let (_, v) = g.f.go("admin", "GET", "/api/v1/audit", "").await;
    let done: Vec<_> = v["entries"].as_array().unwrap().iter().filter_map(|e| e["action"].as_str().filter(|a| a.starts_with("price"))).collect();
    assert_eq!(done, ["price_clear", "price_set"], "the same price again is no change");
    price(&g, &g.ga, json!({ "amount": 20, "currency": "USD" })).await;
    g.f.go("admin", "POST", &format!("/api/v1/manage/accounts/{}/delete", g.ga), r#"{"keep_history":true}"#).await;
    let left = crate::access_tests::with_db_now(&g.f.st, |c| Ok(aiscouter_hub::report::prices(c)?.len()));
    assert_eq!(left, 0);
}

#[tokio::test]
async fn accounts_paid_by_use_stand_apart_and_the_csv_runs_nothing() {
    let (g, _) = world();
    crate::access_tests::with_db_now(&g.f.st, |c| Ok(c.execute("UPDATE managed SET provider = 'openrouter' WHERE account_id = 'claude-01'", [])?));
    let (_, v) = g.f.go("admin", "GET", "/api/v1/report", "").await;
    assert!(row(&v, "claude-01").is_null());
    assert_eq!(v["metered"][0]["account_id"], "claude-01");
    let spend = json!({ "currency": "USD", "month": 12.5, "total": 80, "period": 12.5, "limit": 50 });
    crate::access_tests::with_db_now(&g.f.st, |c| Ok(c.execute("UPDATE accounts SET spend = ?1 WHERE account_id = 'claude-01'", [spend.to_string()])?));
    let (_, v) = g.f.go("admin", "GET", "/api/v1/report", "").await;
    assert_eq!(v["metered"][0]["spend"], spend);
    assert_eq!(price(&g, "claude-01", json!({ "amount": 20, "currency": "USD" })).await.0, StatusCode::NOT_FOUND);

    let h = g.f.headers("admin");
    let mut b = Request::builder().method("GET").uri("/api/v1/report?format=csv&lang=en");
    for (k, v) in &h {
        b = b.header(*k, v);
    }
    let mut req = b.body(axum::body::Body::empty()).unwrap();
    req.extensions_mut().insert(ConnectInfo(Peer { addr: "192.0.2.1:1".parse().unwrap(), tls: false, front: false }));
    let res = tower::ServiceExt::oneshot(g.f.app.clone(), req).await.unwrap();
    assert!(res.headers()[header::CONTENT_TYPE].to_str().unwrap().starts_with("text/csv"));
    assert!(res.headers()[header::CONTENT_DISPOSITION].to_str().unwrap().contains("aiscouter-report-"));
    let text = String::from_utf8(axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap().to_vec()).unwrap();
    assert!(text.starts_with("\u{feff}Type,Name,"), "{text}");
    assert!(text.contains(",\"'=cmd()\",") || text.contains("Account,\"'=cmd()\""), "{text}");
    let paid = text.lines().find(|l| l.starts_with("Paid by use,")).unwrap_or_else(|| panic!("{text}"));
    assert!(paid.trim_end().ends_with(",USD,,12.5,80,12.5"), "{paid}");
    let width = text.lines().next().unwrap().matches(',').count();
    assert!(text.lines().last().unwrap().matches(',').count() == width);
}
