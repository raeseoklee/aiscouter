//! Codex (ChatGPT subscription) adapter.
//!
//! Reads the credential file the Codex CLI writes (`<data_dir>/auth.json` with
//! `CODEX_HOME=<data_dir>`), refreshes tokens when needed and polls the
//! (undocumented) `wham/usage` endpoint. Login is done by the official CLI via
//! the login gateway; this agent is the only process using the credential.

use super::util::*;
use super::{Collected, Provider, ProviderError};
use serde_json::Value;
use std::path::{Path, PathBuf};
use aiscouter_core::{ResetCredits, Window};

const CLIENT_ID: &str = "app_EMoamEEZ73f0CkXaXp7hrann";
const API_BASE: &str = "https://chatgpt.com/backend-api";
const TOKEN_URL: &str = "https://auth.openai.com/oauth/token";
const REFRESH_MARGIN_SECS: i64 = 5 * 60;
const MAX_REFRESH_AGE_SECS: i64 = 8 * 86_400;
const FIVE_H: i64 = 18_000;
const WEEK: i64 = 604_800;
/// Credit details are refetched at most this often (or when the count changes).
const CREDITS_REFETCH_SECS: i64 = 3600;
const CREDITS_TIMEOUT_SECS: u64 = 4;
const MAX_CREDITS: usize = 20;
const MAX_CREDIT_COUNT: u64 = 1000;

/// In-memory cache of the credit details (expiry list only; ids are never read).
#[derive(Default)]
struct CreditCache {
    count: u64,
    fetched_at: i64,
    expires: Vec<String>,
}

pub struct Endpoints {
    pub api_base: String,
    pub token_url: String,
}

impl Endpoints {
    fn production() -> Self {
        Endpoints { api_base: API_BASE.into(), token_url: TOKEN_URL.into() }
    }
}

pub struct Codex {
    path: PathBuf,
    ep: Endpoints,
    http: Http,
    rs: RefreshState,
    credits: Option<CreditCache>,
}

impl Codex {
    pub fn new(data_dir: &Path) -> Self {
        #[cfg(feature = "fake-vendor")]
        if let Ok(base) = std::env::var("AISCOUTER_FAKE_VENDOR") {
            return Self::with_endpoints(data_dir, Endpoints { token_url: format!("{base}/oauth/token"), api_base: base });
        }
        Self::build(data_dir, Endpoints::production(), Http::new())
    }

    #[cfg(any(test, feature = "fake-vendor"))]
    pub fn with_endpoints(data_dir: &Path, ep: Endpoints) -> Self {
        Self::build(data_dir, ep, Http::new_insecure())
    }

    fn build(data_dir: &Path, ep: Endpoints, http: Http) -> Self {
        Codex { path: data_dir.join("auth.json"), ep, http, rs: RefreshState::default(), credits: None }
    }

    fn usage(&self, token: &str, account_id: Option<&str>) -> Result<Resp, ProviderError> {
        let auth = format!("Bearer {token}");
        let mut h = vec![("Authorization", auth.as_str())];
        if let Some(a) = account_id {
            h.push(("chatgpt-account-id", a));
        }
        self.http.get(&format!("{}/wham/usage", self.ep.api_base), &h)
    }

    /// Usage-reset credits: the count comes from the usage response; the
    /// details (expiries) are a best-effort read-only extra. Any failure there
    /// reports the count without expiries and never touches the credentials.
    fn reset_credits(&mut self, usage: &Value, access: &str, account_id: Option<&str>, now: i64) -> Option<ResetCredits> {
        let count = usage.get("rate_limit_reset_credits")?.get("available_count")?.as_u64()?.min(MAX_CREDIT_COUNT);
        if count == 0 {
            self.credits = None;
            return Some(ResetCredits { available: 0, expires_at: vec![] });
        }
        let due = match &self.credits {
            Some(c) => c.count != count || now - c.fetched_at >= CREDITS_REFETCH_SECS || c.fetched_at > now,
            None => true,
        };
        if due {
            let auth = format!("Bearer {access}");
            let mut h = vec![("Authorization", auth.as_str())];
            if let Some(a) = account_id {
                h.push(("chatgpt-account-id", a));
            }
            let url = format!("{}/wham/rate-limit-reset-credits", self.ep.api_base);
            let fetched = self
                .http
                .get_quick(&url, &h, CREDITS_TIMEOUT_SECS)
                .ok()
                .filter(|r| r.status == 200)
                .and_then(|r| r.json())
                .map(|v| parse_credit_expiries(&v, now));
            // A failed fetch keeps older expiries while the count is unchanged,
            // and is not retried before the next refetch time.
            let kept = match (&fetched, self.credits.take()) {
                (None, Some(old)) if old.count == count => old.expires,
                _ => Vec::new(),
            };
            self.credits = Some(CreditCache { count, fetched_at: now, expires: fetched.unwrap_or(kept) });
        }
        let expires = self.credits.as_ref().map(|c| c.expires.clone()).unwrap_or_default();
        // Expiries already past are dropped on every collect, cached or not.
        let expires_at = expires.into_iter().filter(|e| parse_unix(e).is_some_and(|t| t > now)).collect();
        Some(ResetCredits { available: count as u32, expires_at })
    }

    /// Refresh the tokens, write the credential file, return the new access token.
    fn refresh(&mut self, cred: &mut Value, from_401: bool) -> Result<String, ProviderError> {
        self.rs.gate(from_401, now_unix())?;
        let rt = cred
            .pointer("/tokens/refresh_token")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| ProviderError::Auth("no refresh token; log in again".into()))?
            .to_string();
        let dir = self.path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
        probe_writable(dir)?;
        let body = serde_json::json!({"client_id": CLIENT_ID, "grant_type": "refresh_token", "refresh_token": rt}).to_string();
        // From here until the new token is saved the process must not end.
        let _section = crate::critical::enter();
        let r = self.http.post(&self.ep.token_url, "application/json", body)?;
        if r.status != 200 {
            if r.status == 400 || r.status == 401 {
                self.rs.mark_rejected();
            }
            if let Some(code) = reused_code(&r) {
                return Err(ProviderError::Auth(format!("refresh token unusable ({code}); log in again")));
            }
            if r.status == 400 || r.status == 401 {
                return Err(ProviderError::Auth(format!("token refresh rejected (HTTP {}); log in again", r.status)));
            }
            return Err(common_status_error(&r, "token endpoint"));
        }
        let v = r.json().ok_or_else(|| ProviderError::Other("token response is not JSON".into()))?;
        let t = cred
            .get_mut("tokens")
            .and_then(Value::as_object_mut)
            .ok_or_else(|| ProviderError::Auth(NOT_LOGGED_IN.into()))?;
        for k in ["id_token", "access_token", "refresh_token"] {
            if let Some(s) = v.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()) {
                t.insert(k.into(), Value::String(s.to_string()));
            }
        }
        let access = t.get("access_token").and_then(Value::as_str).unwrap_or_default().to_string();
        if let Some(o) = cred.as_object_mut() {
            o.insert("last_refresh".into(), Value::String(fmt_utc(now_unix()).unwrap_or_default()));
        }
        if access.is_empty() {
            return Err(ProviderError::Auth("no access token after refresh; log in again".into()));
        }
        self.rs.commit(&self.path, cred, now_unix());
        Ok(access)
    }
}

/// Known permanent refresh-token failures in an error body.
fn reused_code(r: &Resp) -> Option<&'static str> {
    let text = String::from_utf8_lossy(&r.body).to_lowercase();
    ["refresh_token_reused", "refresh_token_expired", "refresh_token_invalidated"].into_iter().find(|c| text.contains(c))
}

fn needs_refresh(cred: &Value, access: &str, now: i64) -> bool {
    if let Some(exp) = jwt_claims(access).and_then(|c| num(c.get("exp"))) {
        return exp as i64 - now < REFRESH_MARGIN_SECS;
    }
    cred.get("last_refresh").and_then(Value::as_str).and_then(parse_unix).is_some_and(|t| now - t > MAX_REFRESH_AGE_SECS)
}

impl Codex {
    fn collect_inner(&mut self) -> Result<Collected, ProviderError> {
        let mut cred = self.rs.load(&self.path)?;
        let tok = |c: &Value, k: &str| c.get("tokens").and_then(|t| t.get(k)).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
        let mut access = tok(&cred, "access_token").ok_or_else(|| ProviderError::Auth(NOT_LOGGED_IN.into()))?;
        let mut refreshed = false;
        if needs_refresh(&cred, &access, now_unix()) {
            access = self.refresh(&mut cred, false)?;
            refreshed = true;
        }
        let account_id = tok(&cred, "account_id").or_else(|| tok(&cred, "id_token").and_then(|t| account_id_from_jwt(&t)));
        let mut r = self.usage(&access, account_id.as_deref())?;
        if r.status == 401 && !refreshed {
            access = self.refresh(&mut cred, true)?;
            r = self.usage(&access, account_id.as_deref())?;
        }
        match r.status {
            200 => {}
            401 => return Err(ProviderError::Auth("usage endpoint rejected the token; log in again".into())),
            403 => return Err(ProviderError::Other(FORBIDDEN.into())),
            _ => return Err(common_status_error(&r, "usage endpoint")),
        }
        let v = r.json().ok_or_else(|| ProviderError::Other("usage response is not JSON".into()))?;
        let plan = v.get("plan_type").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
        let email = tok(&cred, "id_token").and_then(|t| email_from_jwt(&t));
        let windows = parse_usage(&v, now_unix());
        if windows.is_empty() {
            return Err(ProviderError::Other("no usage windows in response".into()));
        }
        let reset_credits = self.reset_credits(&v, &access, account_id.as_deref(), now_unix());
        Ok(Collected { email, org: account_id, plan, windows, reset_credits, spend: None })
    }
}

impl Provider for Codex {
    fn collect(&mut self) -> Result<Collected, ProviderError> {
        let res = self.collect_inner();
        match self.rs.persist_error() {
            Some(e) => Err(e),
            None => res,
        }
    }

    fn login(&mut self) -> Result<(), ProviderError> {
        println!("codex login is done by the official CLI, not by this agent.");
        println!("Log in from the dashboard, or in the worker container: aiscouter-gateway login <account_id>");
        Ok(())
    }

    fn credential_file(&self) -> Option<PathBuf> {
        Some(self.path.clone())
    }
}

/// Expiry timestamps of the credits that are still available: soonest first,
/// null or unparsable expiries omitted, past ones omitted, at most 20.
/// Only `status`, `expires_at` are read.
fn parse_credit_expiries(v: &Value, now: i64) -> Vec<String> {
    let mut ts: Vec<i64> = v
        .get("credits")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|c| c.get("status").and_then(Value::as_str) == Some("available"))
        .filter_map(|c| c.get("expires_at").and_then(Value::as_str).and_then(parse_unix))
        .filter(|t| *t > now)
        .collect();
    ts.sort_unstable();
    ts.into_iter().take(MAX_CREDITS).filter_map(fmt_utc).collect()
}

pub fn email_from_jwt(jwt: &str) -> Option<String> {
    let c = jwt_claims(jwt)?;
    c.get("email")
        .or_else(|| c.get("https://api.openai.com/profile").and_then(|p| p.get("email")))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn account_id_from_jwt(jwt: &str) -> Option<String> {
    let c = jwt_claims(jwt)?;
    c.get("https://api.openai.com/auth")?.get("chatgpt_account_id")?.as_str().map(str::to_string)
}

/// Kind and label for a window of `secs` seconds.
pub fn classify(secs: i64) -> (String, String) {
    let near = |t: i64| (secs - t).abs() * 10 <= t;
    if near(FIVE_H) {
        ("five_hour".into(), "5h".into())
    } else if near(WEEK) {
        ("weekly".into(), "7d".into())
    } else {
        let m = secs / 60;
        let label = if m > 0 && m % 1440 == 0 {
            format!("{}d", m / 1440)
        } else if m > 0 && m % 60 == 0 {
            format!("{}h", m / 60)
        } else {
            format!("{m}m")
        };
        (format!("window_{m}m"), label)
    }
}

fn parse_window(w: &Value, now: i64, fallback: &str) -> Option<(String, String, Window)> {
    let used = num(w.get("used_percent"))?;
    let (kind, label) = match num(w.get("limit_window_seconds")).map(|f| f as i64).filter(|s| *s > 0) {
        Some(s) => classify(s),
        None => (format!("window_{fallback}"), fallback.to_string()),
    };
    let reset = num(w.get("reset_at")).map(|f| f as i64).or_else(|| num(w.get("reset_after_seconds")).map(|s| now + s as i64));
    let win = Window { kind: kind.clone(), label: label.clone(), used_percent: used, resets_at: reset.and_then(fmt_utc) };
    Some((kind, label, win))
}

fn windows_of(rl: &Value, now: i64, prefix: Option<&str>, out: &mut Vec<Window>) {
    for key in ["primary_window", "secondary_window"] {
        let Some(w) = rl.get(key).filter(|w| w.is_object()) else { continue };
        let fb = if key == "primary_window" { "primary" } else { "secondary" };
        if let Some((kind, label, mut win)) = parse_window(w, now, fb) {
            if let Some(p) = prefix {
                win.kind = format!("extra:{p}:{kind}");
                win.label = format!("{p} {label}");
            }
            if !out.iter().any(|o| o.kind == win.kind) {
                out.push(win);
            }
        }
    }
}

fn clean_id(s: &str) -> String {
    s.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).take(32).collect()
}

pub fn parse_usage(v: &Value, now: i64) -> Vec<Window> {
    let mut out = Vec::new();
    if let Some(rl) = v.get("rate_limit").filter(|r| r.is_object()) {
        windows_of(rl, now, None, &mut out);
    }
    if let Some(extra) = v.get("additional_rate_limits").and_then(Value::as_array) {
        for e in extra {
            let id = ["metered_feature", "limit_name", "id", "name"].iter().find_map(|k| e.get(*k).and_then(Value::as_str)).map(clean_id).filter(|s| !s.is_empty());
            let rl = e.get("rate_limit").filter(|r| r.is_object()).unwrap_or(e);
            if let Some(id) = id {
                windows_of(rl, now, Some(&id), &mut out);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::testsrv::*;
    use super::*;
    use serde_json::json;

    const USAGE: &str = r#"{"plan_type":"pro","rate_limit":{"allowed":true,"limit_reached":false,
      "primary_window":{"used_percent":12,"limit_window_seconds":18000,"reset_after_seconds":3600,"reset_at":1767582000},
      "secondary_window":{"used_percent":33.5,"limit_window_seconds":604800,"reset_after_seconds":7200}},
      "credits":{"has_credits":false},
      "additional_rate_limits":[{"limit_name":"GPT-5 Spark","metered_feature":"codex_spark",
        "rate_limit":{"primary_window":{"used_percent":1,"limit_window_seconds":18000,"reset_at":1767582000},"secondary_window":null}},
        {"junk":true}, 5]}"#;

    #[test]
    fn parses_full_response() {
        let w = parse_usage(&serde_json::from_str(USAGE).unwrap(), 1_000_000);
        let k: Vec<_> = w.iter().map(|w| (w.kind.as_str(), w.label.as_str(), w.used_percent)).collect();
        assert_eq!(
            k,
            vec![("five_hour", "5h", 12.0), ("weekly", "7d", 33.5), ("extra:codex_spark:five_hour", "codex_spark 5h", 1.0)]
        );
        assert_eq!(w[0].resets_at.as_deref(), Some("2026-01-05T03:00:00Z"));
        assert_eq!(w[1].resets_at, fmt_utc(1_000_000 + 7200));
    }

    #[test]
    fn swapped_and_null_windows() {
        let v = json!({"rate_limit":{"primary_window":{"used_percent":50,"limit_window_seconds":604800,"reset_at":0},
            "secondary_window":{"used_percent":9,"limit_window_seconds":17000}}});
        let w = parse_usage(&v, 0);
        assert_eq!((w[0].kind.as_str(), w[1].kind.as_str()), ("weekly", "five_hour"));
        assert!(parse_usage(&json!({"rate_limit":{"primary_window":null,"secondary_window":null}}), 0).is_empty());
        assert!(parse_usage(&json!({"rate_limit":null}), 0).is_empty());
        assert!(parse_usage(&json!({}), 0).is_empty());
    }

    #[test]
    fn classify_windows() {
        assert_eq!(classify(18_000).0, "five_hour");
        assert_eq!(classify(19_700).0, "five_hour");
        assert_eq!(classify(20_000), ("window_333m".into(), "333m".into()));
        assert_eq!(classify(604_000).0, "weekly");
        assert_eq!(classify(86_400), ("window_1440m".into(), "1d".into()));
        assert_eq!(classify(10_800), ("window_180m".into(), "3h".into()));
        assert_eq!(classify(2_592_000), ("window_43200m".into(), "30d".into()));
    }

    #[test]
    fn jwt_email_and_nested() {
        let mk = |claims: Value| format!("e30.{}.sig", b64url_encode(claims.to_string().as_bytes()));
        assert_eq!(email_from_jwt(&mk(json!({"email":"a@x.test"}))).as_deref(), Some("a@x.test"));
        assert_eq!(email_from_jwt(&mk(json!({"https://api.openai.com/profile":{"email":"b@x.test"}}))).as_deref(), Some("b@x.test"));
        assert_eq!(email_from_jwt(&mk(json!({}))), None);
    }

    #[test]
    fn refresh_decision() {
        let now = 1_000_000;
        let jwt = |exp: i64| format!("e30.{}.s", b64url_encode(json!({"exp": exp}).to_string().as_bytes()));
        assert!(needs_refresh(&json!({}), &jwt(now + 100), now));
        assert!(!needs_refresh(&json!({}), &jwt(now + 3600), now));
        let old = fmt_utc(now - 9 * 86_400).unwrap();
        let fresh = fmt_utc(now - 86_400).unwrap();
        assert!(needs_refresh(&json!({"last_refresh": old}), "opaque", now));
        assert!(!needs_refresh(&json!({"last_refresh": fresh}), "opaque", now));
        assert!(!needs_refresh(&json!({}), "opaque", now));
    }

    fn b64url_encode(b: &[u8]) -> String {
        const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut s = String::new();
        for c in b.chunks(3) {
            let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            for i in 0..=c.len() {
                s.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            }
        }
        s
    }

    fn setup(name: &str, access: &str) -> (PathBuf, PathBuf) {
        let d = std::env::temp_dir().join(format!("sw-codex-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("auth.json");
        let id = format!("e30.{}.s", b64url_encode(json!({"email":"me@x.test"}).to_string().as_bytes()));
        let c = json!({"OPENAI_API_KEY": null, "tokens": {"id_token": id, "access_token": access,
            "refresh_token": "test-refresh-token", "account_id": "acct-1", "extra": "keep"},
            "last_refresh": "2026-01-01T00:00:00Z", "unknown": {"a": [1]}});
        std::fs::write(&p, c.to_string()).unwrap();
        (d, p)
    }

    fn jwt_exp(exp: i64) -> String {
        format!("e30.{}.s", b64url_encode(json!({"exp": exp}).to_string().as_bytes()))
    }

    fn client(d: &Path, base: &str) -> Codex {
        Codex::with_endpoints(d, Endpoints { api_base: base.into(), token_url: format!("{base}/oauth/token") })
    }

    fn refresh_ok() -> String {
        json!({"access_token": jwt_exp(now_unix() + 3600), "refresh_token": "test-refresh-new"}).to_string()
    }

    #[test]
    fn expired_token_refreshes_then_polls() {
        let (d, p) = setup("exp", &jwt_exp(1000));
        let (base, log) = serve(vec![reply(200, &refresh_ok()), reply(200, USAGE)]);
        let out = client(&d, &base).collect().unwrap();
        assert_eq!(out.plan.as_deref(), Some("pro"));
        assert_eq!(out.email.as_deref(), Some("me@x.test"));
        assert_eq!(out.windows.len(), 3);
        let log = log.lock().unwrap();
        assert!(log[0].starts_with("POST /oauth/token"));
        assert!(log[0].contains("\"refresh_token\":\"test-refresh-token\""));
        assert!(log[0].contains("app_EMoamEEZ73f0CkXaXp7hrann"));
        assert!(log[1].starts_with("GET /wham/usage"));
        assert!(log[1].contains("chatgpt-account-id: acct-1"));
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        assert_eq!(saved["tokens"]["refresh_token"], "test-refresh-new");
        assert_ne!(saved["tokens"]["access_token"], json!(jwt_exp(1000)));
        assert_eq!(saved["tokens"]["extra"], "keep");
        assert_eq!(saved["tokens"]["account_id"], "acct-1");
        assert_eq!(saved["unknown"]["a"][0], 1);
        assert_ne!(saved["last_refresh"], "2026-01-01T00:00:00Z");
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn usage_401_refreshes_and_retries() {
        let (d, p) = setup("401", &jwt_exp(now_unix() + 86_400));
        let (base, log) = serve(vec![reply(401, "{}"), reply(200, &refresh_ok()), reply(200, USAGE)]);
        assert_eq!(client(&d, &base).collect().unwrap().windows.len(), 3);
        assert_eq!(log.lock().unwrap().len(), 3);
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        assert_eq!(saved["tokens"]["refresh_token"], "test-refresh-new");
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn token_endpoint_400_is_auth() {
        let (d, _) = setup("400", &jwt_exp(1000));
        let (base, _) = serve(vec![reply(400, r#"{"error":{"code":"refresh_token_reused","message":"x"}}"#)]);
        match client(&d, &base).collect() {
            Err(ProviderError::Auth(m)) => assert!(m.contains("refresh_token_reused")),
            other => panic!("{other:?}"),
        }
        let (d2, _) = setup("400b", &jwt_exp(1000));
        let (base2, _) = serve(vec![reply(401, "nope")]);
        assert!(matches!(client(&d2, &base2).collect(), Err(ProviderError::Auth(_))));
        std::fs::remove_dir_all(&d).ok();
        std::fs::remove_dir_all(&d2).ok();
    }

    #[test]
    fn forbidden_and_empty_are_errors() {
        let (d, _) = setup("403", &jwt_exp(now_unix() + 86_400));
        let (base, _) = serve(vec![reply(403, "{}")]);
        assert!(matches!(client(&d, &base).collect(), Err(ProviderError::Other(m)) if m.contains("forbidden (403)")));
        let (base, _) = serve(vec![reply(200, "{}")]);
        assert!(matches!(client(&d, &base).collect(), Err(ProviderError::Other(m)) if m.contains("no usage windows")));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn rejected_refresh_is_not_retried_and_401_is_throttled() {
        let (d, _) = setup("rej", &jwt_exp(1000));
        let (base, log) = serve(vec![reply(400, "{}")]);
        let mut c = client(&d, &base);
        assert!(matches!(c.collect(), Err(ProviderError::Auth(_))));
        assert!(matches!(c.collect(), Err(ProviderError::Auth(_))));
        assert_eq!(log.lock().unwrap().len(), 1);
        let (d2, p2) = setup("thr", &jwt_exp(now_unix() + 86_400));
        let (base2, log2) = serve(vec![reply(401, "{}")]);
        let mut c2 = client(&d2, &base2);
        c2.rs.load(&p2).unwrap();
        c2.rs.commit(&p2, &read_cred(&p2).unwrap(), now_unix());
        assert!(matches!(c2.collect(), Err(ProviderError::Auth(_))));
        assert_eq!(log2.lock().unwrap().len(), 1);
        std::fs::remove_dir_all(&d).ok();
        std::fs::remove_dir_all(&d2).ok();
    }

    #[test]
    fn usage_429_carries_retry_after() {
        let (d, _) = setup("429", &jwt_exp(now_unix() + 86_400));
        let mut s = reply(429, "{}");
        s.headers.push(("Retry-After", "120".into()));
        let (base, log) = serve(vec![s]);
        assert!(matches!(client(&d, &base).collect(), Err(ProviderError::RateLimited(Some(120)))));
        assert_eq!(log.lock().unwrap().len(), 1);
        std::fs::remove_dir_all(&d).ok();
    }

    fn usage_with_credits(n: &str) -> String {
        let mut v: Value = serde_json::from_str(USAGE).unwrap();
        v["rate_limit_reset_credits"] = serde_json::from_str(n).unwrap();
        v.to_string()
    }

    fn details(items: &str) -> String {
        format!(r#"{{"credits":{items},"available_count":1,"total_earned_count":0}}"#)
    }

    fn future(days: i64) -> String {
        fmt_utc(now_unix() + days * 86_400).unwrap().replace('Z', ".841365Z")
    }

    const SECRET_ID: &str = "cred-id-must-not-leak-123";

    fn credit(status: &str, exp: Option<String>) -> String {
        let e = exp.map(|e| format!("\"{e}\"")).unwrap_or("null".into());
        format!(r#"{{"id":"{SECRET_ID}","reset_type":"codex_rate_limits","status":"{status}","expires_at":{e},"title":"Full reset"}}"#)
    }

    #[test]
    fn credits_count_zero_or_missing_makes_no_details_call() {
        let (d, _) = setup("cr0", &jwt_exp(now_unix() + 86_400));
        let zero = usage_with_credits(r#"{"available_count":0,"applicable_available_count":0}"#);
        let (base, log) = serve(vec![reply(200, &zero), reply(200, USAGE), reply(200, &usage_with_credits(r#"{"available_count":null}"#))]);
        let mut c = client(&d, &base);
        assert_eq!(c.collect().unwrap().reset_credits, Some(ResetCredits { available: 0, expires_at: vec![] }));
        assert_eq!(c.collect().unwrap().reset_credits, None, "missing field = unknown");
        assert_eq!(c.collect().unwrap().reset_credits, None, "null = unknown");
        assert_eq!(log.lock().unwrap().len(), 3);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn credits_details_fetched_once_cached_and_refetched_on_change() {
        let (d, _) = setup("cr1", &jwt_exp(now_unix() + 86_400));
        let one = usage_with_credits(r#"{"available_count":1}"#);
        let two = usage_with_credits(r#"{"available_count":2}"#);
        let late = future(20);
        let soon = future(2);
        let list1 = details(&format!("[{},{},{},{},{}]",
            credit("available", Some(late.clone())), credit("used", Some(future(5))),
            credit("available", Some(fmt_utc(now_unix() - 60).unwrap())), credit("available", None),
            credit("available", Some(soon.clone()))));
        let list2 = details(&format!("[{}]", credit("available", Some(soon.clone()))));
        let (base, log) = serve(vec![
            reply(200, &one), reply(200, &list1),
            reply(200, &one),
            reply(200, &two), reply(200, &list2),
        ]);
        let mut c = client(&d, &base);
        let a = c.collect().unwrap().reset_credits.unwrap();
        assert_eq!(a.available, 1);
        assert_eq!(a.expires_at, vec![normalize_rfc3339(&soon).unwrap(), normalize_rfc3339(&late).unwrap()]);
        assert!(a.expires_at.iter().all(|e| !e.contains('.')), "whole seconds");
        let json = serde_json::to_string(&a).unwrap();
        assert!(!json.contains(SECRET_ID) && !json.contains("id"), "{json}");
        let b = c.collect().unwrap().reset_credits.unwrap();
        assert_eq!(b, a, "cached");
        let c3 = c.collect().unwrap().reset_credits.unwrap();
        assert_eq!(c3.available, 2);
        assert_eq!(c3.expires_at.len(), 1);
        let log = log.lock().unwrap();
        let paths: Vec<&str> = log.iter().map(|l| l.lines().next().unwrap()).collect();
        assert_eq!(paths.iter().filter(|p| p.contains("rate-limit-reset-credits")).count(), 2);
        assert!(paths.iter().all(|p| p.starts_with("GET ")), "{paths:?}");
        assert!(log[1].contains("chatgpt-account-id: acct-1") && log[1].contains("authorization: Bearer"));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn credits_refetched_after_an_hour() {
        let (d, _) = setup("cr2", &jwt_exp(now_unix() + 86_400));
        let one = usage_with_credits(r#"{"available_count":1}"#);
        let l = details(&format!("[{}]", credit("available", Some(future(3)))));
        let (base, log) = serve(vec![reply(200, &one), reply(200, &l), reply(200, &one), reply(200, &l)]);
        let mut c = client(&d, &base);
        c.collect().unwrap();
        c.credits.as_mut().unwrap().fetched_at -= CREDITS_REFETCH_SECS + 1;
        c.collect().unwrap();
        assert_eq!(log.lock().unwrap().len(), 4);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn credits_details_failure_keeps_the_snapshot_ok_with_count_only() {
        let (d, p) = setup("cr3", &jwt_exp(now_unix() + 86_400));
        let one = usage_with_credits(r#"{"available_count":1}"#);
        let (base, log) = serve(vec![reply(200, &one), reply(500, "boom"), reply(200, &one), reply(401, "{}")]);
        let mut c = client(&d, &base);
        let out = c.collect().unwrap();
        assert_eq!(out.windows.len(), 3);
        assert_eq!(out.reset_credits, Some(ResetCredits { available: 1, expires_at: vec![] }));
        // Not retried within the hour; a 401 would have to be a no-op anyway.
        assert_eq!(c.collect().unwrap().reset_credits.unwrap().available, 1);
        assert_eq!(log.lock().unwrap().len(), 3);
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        assert_eq!(saved["tokens"]["refresh_token"], "test-refresh-token", "no refresh caused by the details call");
        std::fs::remove_dir_all(&d).ok();
        // Unreachable details (connection refused after the usage call) is also harmless.
        let (d2, _) = setup("cr3b", &jwt_exp(now_unix() + 86_400));
        let (base2, _) = serve(vec![reply(200, &one), reply(200, "not json")]);
        let out = client(&d2, &base2).collect().unwrap();
        assert_eq!(out.reset_credits.unwrap().expires_at, Vec::<String>::new());
        std::fs::remove_dir_all(&d2).ok();
    }

    #[test]
    fn credit_expiries_are_capped_sorted_and_filtered() {
        let now = now_unix();
        let items: Vec<String> = (1..=30).rev().map(|d| credit("available", Some(future(d)))).collect();
        let v: Value = serde_json::from_str(&details(&format!("[{}]", items.join(",")))).unwrap();
        let e = parse_credit_expiries(&v, now);
        assert_eq!(e.len(), 20);
        assert!(e.windows(2).all(|w| w[0] < w[1]));
        assert!(parse_credit_expiries(&json!({"credits": "x"}), now).is_empty());
        assert!(parse_credit_expiries(&json!({}), now).is_empty());
    }

    #[test]
    fn missing_file_is_not_logged_in() {
        let d = std::env::temp_dir().join(format!("sw-codex-none-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert!(matches!(client(&d, "http://127.0.0.1:1").collect(), Err(ProviderError::Auth(m)) if m.starts_with("not logged in")));
        std::fs::remove_dir_all(&d).ok();
    }
}
