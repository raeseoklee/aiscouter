//! Accounts that are one API key: OpenRouter and LiteLLM. Both let a key read
//! its own spending and budget, so no admin key is needed. The login gateway
//! writes the key (`api-key.json`); it is only ever sent to the address that
//! stands beside it there (LiteLLM) or to OpenRouter.

use super::util::*;
use super::{Collected, Provider, ProviderError};
use aiscouter_core::provider::{BUDGET, KEY_FILE};
use aiscouter_core::{Spend, Window};
use serde_json::Value;
use std::path::{Path, PathBuf};
use time::{Duration, OffsetDateTime, Time};

const OPENROUTER: &str = "https://openrouter.ai/api/v1";
const REJECTED: &str = "the API key was rejected (401): enter the key again";
/// The hub takes no more than this.
const MAX_PERCENT: f64 = 999.0;

#[derive(Clone, Copy, PartialEq)]
enum Service {
    OpenRouter,
    LiteLlm,
}

pub struct ApiKey {
    path: PathBuf,
    service: Service,
    /// OpenRouter's address (LiteLLM's comes with the key).
    base: String,
}

impl ApiKey {
    pub fn openrouter(data_dir: &Path) -> Self {
        #[cfg(feature = "fake-vendor")]
        if let Ok(base) = std::env::var("AISCOUTER_FAKE_VENDOR") {
            return Self::build(data_dir, Service::OpenRouter, format!("{base}/api/v1"));
        }
        Self::build(data_dir, Service::OpenRouter, OPENROUTER.into())
    }

    pub fn litellm(data_dir: &Path) -> Self {
        Self::build(data_dir, Service::LiteLlm, String::new())
    }

    fn build(data_dir: &Path, service: Service, base: String) -> Self {
        ApiKey { path: data_dir.join(KEY_FILE), service, base }
    }
}

impl Provider for ApiKey {
    fn collect(&mut self) -> Result<Collected, ProviderError> {
        let (cred, _) = read_cred_fp(&self.path)?;
        let text = |k: &str| cred.get(k).and_then(Value::as_str).filter(|s| !s.is_empty());
        let key = text("key").ok_or_else(|| ProviderError::Auth(NOT_LOGGED_IN.into()))?;
        let url = match self.service {
            Service::OpenRouter => format!("{}/key", self.base),
            // Without a query: the key in the header is the one looked up, and
            // it stays out of the access logs on the way.
            Service::LiteLlm => format!("{}/key/info", text("base_url").ok_or_else(|| ProviderError::Auth(NOT_LOGGED_IN.into()))?),
        };
        // LiteLLM often runs inside a network without a certificate; the admin
        // who entered an http address was told what that means.
        let http = if url.starts_with("http://") { Http::plain_allowed() } else { Http::new() };
        let auth = format!("Bearer {key}");
        let r = http.get(&url, &[("Authorization", auth.as_str()), ("Accept", "application/json")])?;
        match (r.status, self.service) {
            (200, _) => {}
            (401, _) => return Err(ProviderError::Auth(REJECTED.into())),
            (403, Service::LiteLlm) => return Err(ProviderError::Other("LiteLLM does not let this key read its own data (403): allow the route /key/info for it".into())),
            (404, Service::LiteLlm) => return Err(ProviderError::Other("LiteLLM does not know this key (404): use a virtual key, not the master key".into())),
            _ => return Err(common_status_error(&r, "the key endpoint")),
        }
        let v = r.json().ok_or_else(|| ProviderError::Other("the key endpoint returned no JSON".into()))?;
        let got = match self.service {
            Service::OpenRouter => openrouter(&v, OffsetDateTime::now_utc()),
            Service::LiteLlm => litellm(&v),
        };
        got.ok_or_else(|| ProviderError::Other("the key endpoint returned an unexpected answer".into()))
    }

    fn credential_file(&self) -> Option<PathBuf> {
        Some(self.path.clone())
    }
}

/// How far a budget is used. One of 0 lets nothing through: used up.
fn used(spent: f64, limit: f64) -> f64 {
    if limit > 0.0 { (spent / limit * 100.0).clamp(0.0, MAX_PERCENT) } else { 100.0 }
}

fn budget(percent: f64, resets_at: Option<String>) -> Vec<Window> {
    vec![Window { kind: BUDGET.into(), label: String::new(), used_percent: percent, resets_at }]
}

fn collected(spend: Spend, windows: Vec<Window>) -> Option<Collected> {
    spend.valid().then(|| Collected { windows, spend: Some(spend), ..Default::default() })
}

/// The next start of a UTC day, week (Monday) or month.
fn next_reset(every: &str, now: OffsetDateTime) -> Option<String> {
    let today = now.date();
    let day = match every {
        "daily" => today.next_day()?,
        "weekly" => today + Duration::days(7 - i64::from(today.weekday().number_days_from_monday())),
        "monthly" => (today.replace_day(28).ok()? + Duration::days(4)).replace_day(1).ok()?,
        _ => return None,
    };
    fmt_utc(day.with_time(Time::MIDNIGHT).assume_utc().unix_timestamp())
}

/// `GET /key`: spending per UTC day, week and month, the key's own limit, and
/// budgets of its organization. The one closest to its end counts.
fn openrouter(v: &Value, now: OffsetDateTime) -> Option<Collected> {
    let d = v.get("data")?;
    let n = |k: &str| num(d.get(k));
    let total = n("usage")?;
    // (spent, limit, resets at)
    let own = n("limit").map(|limit| {
        let spent = n("limit_remaining").map_or(total, |left| limit - left);
        (spent, limit, d.get("limit_reset").and_then(Value::as_str).and_then(|e| next_reset(e, now)))
    });
    let org = d.get("effective_budget").and_then(|b| {
        let (limit, spent) = (num(b.get("limit_usd"))?, num(b.get("spend_usd"))?);
        Some((spent, limit, b.get("resets_at").and_then(Value::as_str).and_then(normalize_rfc3339)))
    });
    let tight = [own, org].into_iter().flatten().max_by(|a, b| used(a.0, a.1).total_cmp(&used(b.0, b.1)));
    let spend = Spend {
        currency: "USD".into(),
        day: n("usage_daily"),
        week: n("usage_weekly"),
        month: n("usage_monthly"),
        total: Some(total),
        period: tight.as_ref().map(|t| t.0),
        limit: tight.as_ref().map(|t| t.1),
        remaining: tight.as_ref().map(|t| t.1 - t.0),
    };
    collected(spend, tight.map(|(s, l, r)| budget(used(s, l), r)).unwrap_or_default())
}

/// `GET /key/info`: `spend` covers the current budget period if there is one,
/// else the life of the key.
fn litellm(v: &Value) -> Option<Collected> {
    let i = v.get("info")?;
    let spent = num(i.get("spend"))?;
    let text = |k: &str| i.get(k).and_then(Value::as_str).filter(|s| !s.is_empty());
    let limit = num(i.get("max_budget"));
    let periodic = text("budget_duration").is_some();
    let resets = text("budget_reset_at").filter(|_| periodic).and_then(|s| normalize_rfc3339(s).or_else(|| normalize_rfc3339(&format!("{s}Z"))));
    let spend = Spend {
        currency: "USD".into(),
        day: None,
        week: None,
        month: None,
        total: (!periodic).then_some(spent),
        period: (periodic || limit.is_some()).then_some(spent),
        limit,
        remaining: limit.map(|l| l - spent),
    };
    collected(spend, limit.map(|l| budget(used(spent, l), resets)).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::super::testsrv::{reply, serve};
    use super::*;
    use serde_json::json;

    const KEY: &str = "sk-secret-0123456789";

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sw-apikey-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn at(s: &str) -> OffsetDateTime {
        OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339).unwrap()
    }

    #[test]
    fn resets_are_utc_days_mondays_and_firsts() {
        let r = |e, t| next_reset(e, at(t)).unwrap();
        assert_eq!(r("daily", "2026-12-31T23:59:59Z"), "2027-01-01T00:00:00Z");
        assert_eq!(r("weekly", "2026-12-21T00:00:00Z"), "2026-12-28T00:00:00Z", "a Monday");
        assert_eq!(r("weekly", "2026-12-27T12:00:00Z"), "2026-12-28T00:00:00Z", "a Sunday");
        assert_eq!(r("monthly", "2026-12-31T10:00:00Z"), "2027-01-01T00:00:00Z");
        assert_eq!(r("monthly", "2027-02-01T00:00:00Z"), "2027-03-01T00:00:00Z");
        assert_eq!(next_reset("yearly", at("2027-02-01T00:00:00Z")), None);
    }

    #[test]
    fn openrouter_with_and_without_a_limit() {
        let now = at("2026-12-22T10:00:00Z");
        let c = openrouter(&json!({ "data": { "usage": 300.0, "usage_daily": 1.5, "usage_weekly": 9, "usage_monthly": 25.5, "limit": 100, "limit_remaining": 74.5, "limit_reset": "monthly" } }), now).unwrap();
        let s = c.spend.unwrap();
        assert_eq!((s.day, s.month, s.total, s.period, s.limit, s.remaining), (Some(1.5), Some(25.5), Some(300.0), Some(25.5), Some(100.0), Some(74.5)));
        assert_eq!((c.windows[0].kind.as_str(), c.windows[0].used_percent), ("budget", 25.5));
        assert_eq!(c.windows[0].resets_at.as_deref(), Some("2027-01-01T00:00:00Z"));

        let c = openrouter(&json!({ "data": { "usage": 3, "limit": null, "limit_remaining": null } }), now).unwrap();
        assert!(c.windows.is_empty(), "no limit is not 0%");
        assert_eq!(c.spend.unwrap().limit, None);

        // The organization's budget is nearer to its end than the key's own.
        let c = openrouter(&json!({ "data": { "usage": 10, "limit": 100, "limit_remaining": 90, "limit_reset": null, "effective_budget": { "limit_usd": 20, "spend_usd": 18, "resets_at": "2026-12-23T00:00:00.000Z" } } }), now).unwrap();
        assert_eq!(c.windows[0].used_percent, 90.0);
        assert_eq!(c.windows[0].resets_at.as_deref(), Some("2026-12-23T00:00:00Z"));
        assert!(openrouter(&json!({ "data": {} }), now).is_none() && openrouter(&json!([]), now).is_none());
    }

    #[test]
    fn litellm_with_and_without_a_budget() {
        let c = litellm(&json!({ "key": "x", "info": { "spend": 12.5, "max_budget": 50.0, "budget_duration": "30d", "budget_reset_at": "2027-01-01T00:00:00+00:00" } })).unwrap();
        assert_eq!((c.windows[0].used_percent, c.windows[0].resets_at.as_deref()), (25.0, Some("2027-01-01T00:00:00Z")));
        let s = c.spend.unwrap();
        assert_eq!((s.period, s.total, s.remaining), (Some(12.5), None, Some(37.5)), "not the key's whole life");
        // A naive time is UTC; a budget without a period never starts again.
        let c = litellm(&json!({ "info": { "spend": 60, "max_budget": 50, "budget_duration": "7d", "budget_reset_at": "2027-01-04T00:00:00" } })).unwrap();
        assert_eq!((c.windows[0].used_percent, c.windows[0].resets_at.as_deref()), (120.0, Some("2027-01-04T00:00:00Z")));
        assert_eq!(litellm(&json!({ "info": { "spend": 1, "max_budget": 50 } })).unwrap().windows[0].resets_at, None);
        assert_eq!(litellm(&json!({ "info": { "spend": 0, "max_budget": 0 } })).unwrap().windows[0].used_percent, 100.0);
        let c = litellm(&json!({ "info": { "spend": 0.0001, "max_budget": null } })).unwrap();
        assert!(c.windows.is_empty() && c.spend.unwrap().total == Some(0.0001));
        assert!(litellm(&json!({ "detail": "no" })).is_none());
    }

    #[test]
    fn requests_and_errors_without_the_key_in_them() {
        let d = dir("http");
        let mut p = ApiKey::litellm(&d);
        assert!(matches!(p.collect(), Err(ProviderError::Auth(m)) if m == NOT_LOGGED_IN));
        let echo = format!("{{\"error\":\"bad key {KEY}\"}}");
        let redirect = { let mut r = reply(302, ""); r.headers = vec![("Location", "http://127.0.0.1:1/".into())]; r };
        let (base, log) = serve(vec![reply(200, r#"{"info":{"spend":1,"max_budget":4}}"#), reply(401, &echo), reply(403, &echo), reply(404, &echo), reply(429, &echo), reply(500, &echo), redirect, reply(200, "no json")]);
        write_cred(&d.join(KEY_FILE), &json!({ "key": KEY, "base_url": base })).unwrap();
        assert_eq!(p.collect().unwrap().windows[0].used_percent, 25.0);
        assert!(matches!(p.collect(), Err(ProviderError::Auth(m)) if m == REJECTED));
        for want in ["403", "404", "", "500", "302", "no JSON"] {
            match p.collect() {
                Err(ProviderError::Other(m)) => assert!(m.contains(want) && !m.contains(KEY), "{m}"),
                Err(ProviderError::RateLimited(_)) => assert_eq!(want, ""),
                r => panic!("{want}: {r:?}"),
            }
        }
        let log = log.lock().unwrap();
        assert!(log[0].starts_with("GET /key/info HTTP/1.1"), "no query: {}", log[0]);
        assert!(log[0].contains(&format!("authorization: Bearer {KEY}")));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn openrouter_request() {
        let d = dir("or");
        let (base, log) = serve(vec![reply(200, r#"{"data":{"usage":2}}"#)]);
        write_cred(&d.join(KEY_FILE), &json!({ "key": KEY })).unwrap();
        let mut p = ApiKey::build(&d, Service::OpenRouter, format!("{base}/api/v1"));
        assert_eq!(p.collect().unwrap().spend.unwrap().total, Some(2.0));
        assert!(log.lock().unwrap()[0].starts_with("GET /api/v1/key HTTP/1.1"));
        std::fs::remove_dir_all(&d).ok();
    }
}
