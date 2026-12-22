//! Claude subscription adapter.
//!
//! Reads the credential file Claude Code writes (`<data_dir>/.credentials.json`
//! with `CLAUDE_CONFIG_DIR=<data_dir>`), refreshes the OAuth token when needed
//! and polls the (undocumented) usage endpoint. Login is done by the official
//! CLI via the login gateway; this agent is the only process using the credential.

use super::util::*;
use super::{Collected, Provider, ProviderError};
use serde_json::Value;
use std::path::{Path, PathBuf};
use aiscouter_core::Window;

const CLIENT_ID: &str = "9d1c250a-e61b-44d9-88ed-5944d1962f5e";
const API_BASE: &str = "https://api.anthropic.com";
const TOKEN_URL: &str = "https://platform.claude.com/v1/oauth/token";
const BETA: &str = "oauth-2025-04-20";
const REFRESH_MARGIN_MS: i64 = 5 * 60 * 1000;
const EMAIL_EVERY_SECS: i64 = 24 * 3600;
const DEFAULT_SCOPES: &str = "user:profile user:inference user:sessions:claude_code user:mcp_servers user:file_upload";

pub struct Endpoints {
    pub api_base: String,
    pub token_url: String,
}

impl Endpoints {
    fn production() -> Self {
        Endpoints { api_base: API_BASE.into(), token_url: TOKEN_URL.into() }
    }
}

pub struct Claude {
    path: PathBuf,
    ep: Endpoints,
    http: Http,
    rs: RefreshState,
    email: Option<String>,
    org: Option<String>,
    profile_plan: Option<String>,
    email_checked_at: Option<i64>,
}

impl Claude {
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
        Claude {
            path: data_dir.join(".credentials.json"),
            ep,
            http,
            rs: RefreshState::default(),
            email: None,
            org: None,
            profile_plan: None,
            email_checked_at: None,
        }
    }

    fn get(&self, route: &str, token: &str) -> Result<Resp, ProviderError> {
        let auth = format!("Bearer {token}");
        self.http.get(&format!("{}{route}", self.ep.api_base), &[("Authorization", &auth), ("anthropic-beta", BETA)])
    }

    /// Refresh the token, write the credential file, return the new access token.
    fn refresh(&mut self, cred: &mut Value, from_401: bool) -> Result<String, ProviderError> {
        self.rs.gate(from_401, now_unix())?;
        let oauth = cred.get("claudeAiOauth").ok_or_else(|| ProviderError::Auth(NOT_LOGGED_IN.into()))?;
        let rt = oauth
            .get("refreshToken")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| ProviderError::Auth("no refresh token; log in again".into()))?
            .to_string();
        let scope = match oauth.get("scopes").and_then(Value::as_array) {
            Some(a) if !a.is_empty() => a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "),
            _ => DEFAULT_SCOPES.to_string(),
        };
        let dir = self.path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
        probe_writable(dir)?;
        let body = format!(
            "grant_type=refresh_token&refresh_token={}&client_id={CLIENT_ID}&scope={}",
            form_encode(&rt),
            form_encode(&scope)
        );
        // From here until the new token is saved the process must not end.
        let _section = crate::critical::enter();
        let r = self.http.post(&self.ep.token_url, "application/x-www-form-urlencoded", body)?;
        match r.status {
            200 => {}
            400 | 401 => {
                self.rs.mark_rejected();
                let why = oauth_error_code(&r).map(|c| format!(": {c}")).unwrap_or_default();
                return Err(ProviderError::Auth(format!("token refresh rejected (HTTP {}{why}); log in again", r.status)));
            }
            _ => return Err(common_status_error(&r, "token endpoint")),
        }
        let v = r.json().ok_or_else(|| ProviderError::Other("token response is not JSON".into()))?;
        let access = v
            .get("access_token")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| ProviderError::Other("token response lacks access_token".into()))?
            .to_string();
        let expires_in = num(v.get("expires_in")).unwrap_or(3600.0).clamp(60.0, 86_400.0) as i64;
        let o = cred.get_mut("claudeAiOauth").and_then(Value::as_object_mut).ok_or_else(|| ProviderError::Auth(NOT_LOGGED_IN.into()))?;
        o.insert("accessToken".into(), Value::String(access.clone()));
        if let Some(n) = v.get("refresh_token").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            o.insert("refreshToken".into(), Value::String(n.to_string()));
        }
        o.insert("expiresAt".into(), Value::from(now_unix() * 1000 + expires_in * 1000));
        self.rs.commit(&self.path, cred, now_unix());
        Ok(access)
    }

    fn maybe_email(&mut self, token: &str) {
        let now = now_unix();
        if self.email_checked_at.is_some_and(|t| now - t < EMAIL_EVERY_SECS) {
            return;
        }
        self.email_checked_at = Some(now);
        if let Ok(r) = self.get("/api/oauth/profile", token) {
            if r.status == 200 {
                let j = r.json();
                if let Some(e) = j.as_ref().and_then(parse_profile_email) {
                    self.email = Some(e);
                }
                if let Some(o) = j.as_ref().and_then(|v| v.get("organization")?.get("uuid")?.as_str().filter(|s| !s.is_empty()).map(str::to_string)) {
                    self.org = Some(o);
                }
                if let Some(p) = j.as_ref().and_then(parse_profile_plan) {
                    self.profile_plan = Some(p);
                }
            }
        }
    }
}

impl Claude {
    fn collect_inner(&mut self) -> Result<Collected, ProviderError> {
        let mut cred = self.rs.load(&self.path)?;
        let oauth = cred.get("claudeAiOauth").filter(|o| o.is_object()).ok_or_else(|| ProviderError::Auth(NOT_LOGGED_IN.into()))?;
        let mut token = oauth
            .get("accessToken")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| ProviderError::Auth(NOT_LOGGED_IN.into()))?
            .to_string();
        let expires_at = num(oauth.get("expiresAt")).map(|f| f as i64);
        let mut refreshed = false;
        if expires_at.is_some_and(|e| e - now_unix() * 1000 < REFRESH_MARGIN_MS) {
            token = self.refresh(&mut cred, false)?;
            refreshed = true;
        }
        let mut r = self.get("/api/oauth/usage", &token)?;
        if r.status == 401 && !refreshed {
            token = self.refresh(&mut cred, true)?;
            r = self.get("/api/oauth/usage", &token)?;
        }
        match r.status {
            200 => {}
            401 => return Err(ProviderError::Auth("usage endpoint rejected the token; log in again".into())),
            403 => {
                let scope = String::from_utf8_lossy(&r.body).to_lowercase().contains("scope");
                return Err(if scope {
                    ProviderError::Auth("token lacks user:profile scope; log in with the full login flow".into())
                } else {
                    ProviderError::Other(FORBIDDEN.into())
                });
            }
            _ => return Err(common_status_error(&r, "usage endpoint")),
        }
        let v = r.json().ok_or_else(|| ProviderError::Other("usage response is not JSON".into()))?;
        self.maybe_email(&token);
        let plan = self.profile_plan.clone().or_else(|| plan_from(cred.get("claudeAiOauth").unwrap_or(&Value::Null)));
        let windows = parse_usage(&v);
        if windows.is_empty() {
            return Err(ProviderError::Other("no usage windows in response".into()));
        }
        Ok(Collected { email: self.email.clone(), org: self.org.clone(), plan, windows, reset_credits: None, spend: None })
    }
}

impl Provider for Claude {
    fn collect(&mut self) -> Result<Collected, ProviderError> {
        let res = self.collect_inner();
        match self.rs.persist_error() {
            Some(e) => Err(e),
            None => res,
        }
    }

    fn login(&mut self) -> Result<(), ProviderError> {
        println!("claude login is done by the official CLI, not by this agent.");
        println!("Log in from the dashboard, or in the worker container: aiscouter-gateway login <account_id>");
        Ok(())
    }

    fn credential_file(&self) -> Option<PathBuf> {
        Some(self.path.clone())
    }
}

const WEEKLY_KEYS: [(&str, &str, &str, &str); 3] = [
    ("seven_day", "weekly", "7d", ""),
    ("seven_day_opus", "weekly_opus", "7d Opus", "opus"),
    ("seven_day_sonnet", "weekly_sonnet", "7d Sonnet", "sonnet"),
];

/// Prefer the precise percentage when it is a finite number.
fn precise_pct(w: &Value, precise: &str, plain: &str) -> Option<f64> {
    num(w.get(precise)).filter(|f| f.is_finite()).or_else(|| num(w.get(plain)))
}

fn window_from(w: &Value, kind: &str, label: &str, precise: &str, plain: &str) -> Option<Window> {
    let used_percent = precise_pct(w, precise, plain)?;
    let resets_at = w.get("resets_at").and_then(Value::as_str).and_then(normalize_rfc3339);
    Some(Window { kind: kind.into(), label: label.into(), used_percent, resets_at })
}

fn model_slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.truncate(32);
    out.trim_end_matches('-').to_string()
}

fn is_session_limit(e: &Value) -> bool {
    let kind = e.get("kind").and_then(Value::as_str).unwrap_or("");
    e.get("group").and_then(Value::as_str) == Some("session") || kind.starts_with("five_hour") || kind.starts_with("session")
}

pub fn parse_usage(v: &Value) -> Vec<Window> {
    let limits: &[Value] = v.get("limits").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    let mut out = Vec::new();

    // five_hour: a real object (even 0% with null resets_at), else a session-like
    // limits entry. Otherwise the account has no 5-hour limit: emit no window.
    let five = v.get("five_hour").filter(|w| w.is_object()).and_then(|w| window_from(w, "five_hour", "5h", "utilization_precise", "utilization"));
    let weekly = WEEKLY_KEYS.iter().filter_map(|(key, kind, label, m)| {
        let w = window_from(v.get(*key)?, kind, label, "utilization_precise", "utilization")?;
        Some((w, *m))
    });
    let weekly: Vec<(Window, &str)> = weekly.collect();
    let five_obj_present = v.get("five_hour").is_some_and(Value::is_object);
    let five = match five {
        Some(w) => Some(w),
        None if five_obj_present => None,
        None => limits
            .iter()
            .filter(|e| e.is_object() && is_session_limit(e))
            .find_map(|e| window_from(e, "five_hour", "5h", "percent_precise", "percent")),
    };
    out.extend(five);

    // per-model weekly limits from limits[]
    let mut extras: Vec<Window> = Vec::new();
    for e in limits.iter().filter(|e| e.is_object()) {
        if e.get("kind").and_then(Value::as_str) != Some("weekly_scoped") {
            continue;
        }
        let Some(name) = e.pointer("/scope/model/display_name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else { continue };
        let slug = model_slug(name);
        let Some(used) = precise_pct(e, "percent_precise", "percent").filter(|_| !slug.is_empty()) else { continue };
        let kind = format!("weekly_model:{slug}");
        if extras.iter().any(|w| w.kind == kind) {
            continue;
        }
        let label = format!("7d {}", name.chars().take(24).collect::<String>());
        let resets_at = e.get("resets_at").and_then(Value::as_str).and_then(normalize_rfc3339);
        extras.push(Window { kind, label, used_percent: used, resets_at });
    }
    let covers = |m: &str| !m.is_empty() && extras.iter().any(|w| w.kind.contains(m));
    for (w, m) in weekly {
        if !covers(m) {
            out.push(w);
        }
    }
    out.extend(extras);
    out
}

/// Plan name from the profile's `organization` object: the display name, else
/// Team / Enterprise by organization type. None lets the credential file decide.
pub fn parse_profile_plan(v: &Value) -> Option<String> {
    let org = v.get("organization").filter(|o| o.is_object())?;
    if let Some(n) = org.get("plan_display_name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
        return Some(n.chars().take(32).collect());
    }
    match org.get("organization_type").and_then(Value::as_str) {
        Some("claude_team") => Some("Team".into()),
        Some("claude_enterprise") => Some("Enterprise".into()),
        _ => None,
    }
}

pub fn plan_from(oauth: &Value) -> Option<String> {
    let s = |k: &str| oauth.get(k).and_then(Value::as_str).filter(|s| !s.is_empty());
    if s("subscriptionType") == Some("team") {
        return Some("Team".into());
    }
    if let Some(rest) = s("rateLimitTier").and_then(|t| t.strip_prefix("default_claude_")) {
        if rest.starts_with("max_") {
            return Some(rest.to_string());
        }
    }
    s("subscriptionType").map(str::to_string)
}

pub fn parse_profile_email(v: &Value) -> Option<String> {
    let a = v.get("account")?;
    ["email", "email_address"]
        .iter()
        .find_map(|k| a.get(*k).and_then(Value::as_str))
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::super::testsrv::*;
    use super::*;
    use serde_json::json;

    const USAGE: &str = r#"{"five_hour":{"utilization":42.7,"resets_at":"2026-05-23T17:30:00.5+00:00"},
      "seven_day":{"utilization":27.0,"resets_at":"2026-05-30T21:00:00+09:00"},
      "seven_day_sonnet":{"utilization":4.2,"resets_at":null},"seven_day_opus":null,
      "extra_usage":{"is_enabled":true,"monthly_limit":5000,"used_credits":250},"future_field":[1]}"#;

    #[test]
    fn parses_full_response() {
        let w = parse_usage(&serde_json::from_str(USAGE).unwrap());
        let kinds: Vec<_> = w.iter().map(|w| (w.kind.as_str(), w.label.as_str(), w.used_percent)).collect();
        assert_eq!(kinds, vec![("five_hour", "5h", 42.7), ("weekly", "7d", 27.0), ("weekly_sonnet", "7d Sonnet", 4.2)]);
        assert_eq!(w[0].resets_at.as_deref(), Some("2026-05-23T17:30:00Z"));
        assert_eq!(w[1].resets_at.as_deref(), Some("2026-05-30T12:00:00Z"));
        assert_eq!(w[2].resets_at, None);
    }

    #[test]
    fn parses_sparse_responses() {
        assert!(parse_usage(&json!({})).is_empty());
        assert!(parse_usage(&json!({"five_hour": null, "seven_day": {"resets_at": "x"}})).is_empty());
        assert!(parse_usage(&json!({"limits": "nope"})).is_empty());
        let w = parse_usage(&json!({"seven_day_opus": {"utilization": 100, "resets_at": "bad"}}));
        assert_eq!((w[0].kind.as_str(), w[0].used_percent, w[0].resets_at.clone()), ("weekly_opus", 100.0, None));
    }

    const LIVE_B: &str = r#"{"five_hour": null,
     "seven_day": {"utilization": 99, "utilization_precise": 98.4, "resets_at": "2026-12-17T04:59:59.506527+00:00", "limit_dollars": null, "locked_reason": null},
     "seven_day_opus": null, "seven_day_sonnet": null, "seven_day_oauth_apps": null,
     "extra_usage": {"is_enabled": false, "monthly_limit": null, "used_credits": null, "utilization": null},
     "limits": [
      {"kind": "weekly_all", "group": "weekly", "percent": 99, "severity": "critical", "resets_at": "2026-12-17T04:59:59.506527+00:00", "scope": null, "is_active": true, "percent_precise": 98.4},
      {"kind": "weekly_scoped", "group": "weekly", "percent": 40, "severity": "normal", "resets_at": "2026-12-17T04:59:59.506678+00:00", "scope": {"model": {"id": null, "display_name": "Fable"}, "surface": null}, "is_active": true, "percent_precise": 40.2}
     ]}"#;

    fn live_a(five: &str, session: &str) -> Value {
        let mut v: Value = serde_json::from_str(LIVE_B).unwrap();
        v["five_hour"] = serde_json::from_str(five).unwrap();
        v["limits"].as_array_mut().unwrap().insert(0, serde_json::from_str(session).unwrap());
        v
    }

    fn kp(w: &[Window]) -> Vec<(&str, &str, f64)> {
        w.iter().map(|w| (w.kind.as_str(), w.label.as_str(), w.used_percent)).collect()
    }

    #[test]
    fn account_a_idle_five_hour_object_is_a_zero_window() {
        let v = live_a(
            r#"{"utilization":0,"utilization_precise":0,"resets_at":null}"#,
            r#"{"kind":"session","group":"session","percent":0,"resets_at":null,"is_active":false}"#,
        );
        let w = parse_usage(&v);
        assert_eq!(kp(&w), vec![("five_hour", "5h", 0.0), ("weekly", "7d", 98.4), ("weekly_model:fable", "7d Fable", 40.2)]);
        assert_eq!(w[0].resets_at, None);
        assert_eq!(w[2].resets_at.as_deref(), Some("2026-12-17T04:59:59Z"));
    }

    #[test]
    fn account_a_in_use_prefers_precise() {
        let v = live_a(
            r#"{"utilization":13,"utilization_precise":12.6,"resets_at":"2026-12-16T10:00:00+00:00"}"#,
            r#"{"kind":"session","group":"session","percent":13,"percent_precise":12.6,"resets_at":"2026-12-16T10:00:00+00:00","is_active":true}"#,
        );
        let w = parse_usage(&v);
        assert_eq!(kp(&w)[0], ("five_hour", "5h", 12.6));
        assert_eq!(w[0].resets_at.as_deref(), Some("2026-12-16T10:00:00Z"));
        assert_eq!(w.len(), 3);
    }

    #[test]
    fn account_b_without_five_hour_emits_no_window() {
        let w = parse_usage(&serde_json::from_str(LIVE_B).unwrap());
        assert_eq!(kp(&w), vec![("weekly", "7d", 98.4), ("weekly_model:fable", "7d Fable", 40.2)]);
        // key absent behaves the same, no synthetic idle window
        let w = parse_usage(&json!({"seven_day": {"utilization": 5, "resets_at": null}}));
        assert_eq!(kp(&w), vec![("weekly", "7d", 5.0)]);
        let w = parse_usage(&serde_json::from_str(USAGE).unwrap());
        assert_eq!(w[0].used_percent, 42.7);
        assert_eq!(w.len(), 3);
    }

    #[test]
    fn limits_dedupe_session_and_defensive() {
        let w = parse_usage(&json!({"five_hour": null, "seven_day": {"utilization": 1}, "seven_day_opus": {"utilization": 9},
            "seven_day_sonnet": {"utilization": 8},
            "limits": [
              {"kind": "weekly_scoped", "percent": 50, "scope": {"model": {"display_name": "Claude Opus 4"}}},
              {"kind": "weekly_scoped", "percent": 50, "scope": {"model": {"display_name": "  "}}},
              {"kind": "weekly_scoped", "scope": {"model": {"display_name": "NoPct"}}},
              {"kind": "weekly_scoped", "percent": 3, "scope": null}, 7, null,
              {"kind": "x", "group": "session", "percent": 12.5, "resets_at": "2026-12-16T10:00:00Z"}]}));
        let k: Vec<_> = w.iter().map(|w| (w.kind.as_str(), w.used_percent)).collect();
        assert_eq!(k, vec![("five_hour", 12.5), ("weekly", 1.0), ("weekly_sonnet", 8.0), ("weekly_model:claude-opus-4", 50.0)]);
        assert_eq!(w[3].label, "7d Claude Opus 4");
        // session entry ignored when a real five_hour exists
        let w = parse_usage(&json!({"five_hour": {"utilization": 30}, "limits": [{"group": "session", "percent": 99}]}));
        assert_eq!(w[0].used_percent, 30.0);
    }

    #[test]
    fn plan_mapping() {
        let p = |v: Value| plan_from(&v);
        assert_eq!(p(json!({"subscriptionType":"max","rateLimitTier":"default_claude_max_20x"})).as_deref(), Some("max_20x"));
        assert_eq!(p(json!({"subscriptionType":"max","rateLimitTier":"default_claude_max_5x"})).as_deref(), Some("max_5x"));
        assert_eq!(p(json!({"subscriptionType":"pro","rateLimitTier":"default_claude_pro"})).as_deref(), Some("pro"));
        assert_eq!(p(json!({"subscriptionType":"pro"})).as_deref(), Some("pro"));
        assert_eq!(p(json!({})), None);
        // a team credential never shows a multiplier
        assert_eq!(p(json!({"subscriptionType":"team","rateLimitTier":"default_claude_max_5x"})).as_deref(), Some("Team"));
    }

    #[test]
    fn profile_plan_rules() {
        let a = json!({"organization": {"organization_type":"claude_max","rate_limit_tier":"default_claude_max_20x","seat_tier":null,"plan_display_name":"Ultra","plan_display_label":"Ultra plan"}});
        assert_eq!(parse_profile_plan(&a).as_deref(), Some("Ultra"));
        let b = json!({"organization": {"organization_type":"claude_team","rate_limit_tier":"default_claude_max_5x","seat_tier":"team_tier_1"}});
        assert_eq!(parse_profile_plan(&b).as_deref(), Some("Team"));
        let e = json!({"organization": {"organization_type":"claude_enterprise"}});
        assert_eq!(parse_profile_plan(&e).as_deref(), Some("Enterprise"));
        let blank = json!({"organization": {"organization_type":"claude_max","plan_display_name":"  "}});
        assert_eq!(parse_profile_plan(&blank), None);
        let long = json!({"organization": {"plan_display_name": "x".repeat(50)}});
        assert_eq!(parse_profile_plan(&long).unwrap().len(), 32);
        assert_eq!(parse_profile_plan(&json!({"account": {"email": "a@x.test"}})), None);
        assert_eq!(parse_profile_plan(&json!({"organization": null})), None);
    }

    #[test]
    fn failed_profile_keeps_cached_plan() {
        let mut c = Claude::new(Path::new("/nonexistent-aiscouter"));
        c.profile_plan = parse_profile_plan(&json!({"organization": {"plan_display_name": "Ultra"}}));
        // a later profile without a usable organization does not clear it
        if let Some(p) = parse_profile_plan(&json!({})) {
            c.profile_plan = Some(p);
        }
        let oauth = json!({"subscriptionType":"max","rateLimitTier":"default_claude_max_20x"});
        let plan = c.profile_plan.clone().or_else(|| plan_from(&oauth));
        assert_eq!(plan.as_deref(), Some("Ultra"));
        c.profile_plan = None;
        assert_eq!(c.profile_plan.clone().or_else(|| plan_from(&oauth)).as_deref(), Some("max_20x"));
    }

    #[test]
    fn profile_email() {
        assert_eq!(parse_profile_email(&json!({"account":{"email":"a@x.test"}})).as_deref(), Some("a@x.test"));
        assert_eq!(parse_profile_email(&json!({"account":{"email_address":"b@x.test"}})).as_deref(), Some("b@x.test"));
        assert_eq!(parse_profile_email(&json!({"account":{}})), None);
    }

    fn setup(name: &str, expires_at: i64) -> (PathBuf, PathBuf) {
        let d = std::env::temp_dir().join(format!("sw-claude-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join(".credentials.json");
        let c = json!({"claudeAiOauth": {"accessToken":"test-access-token","refreshToken":"test-refresh-token",
            "expiresAt": expires_at, "subscriptionType":"max","rateLimitTier":"default_claude_max_5x","extra":"keep"},
            "otherTopLevel": {"a": 1}});
        std::fs::write(&p, c.to_string()).unwrap();
        (d, p)
    }

    fn client(d: &Path, base: &str) -> Claude {
        Claude::with_endpoints(d, Endpoints { api_base: base.into(), token_url: format!("{base}/v1/oauth/token") })
    }

    const REFRESH_OK: &str = r#"{"access_token":"test-access-new","refresh_token":"test-refresh-new","expires_in":7200}"#;

    #[test]
    fn expired_token_refreshes_then_polls() {
        let (d, p) = setup("exp", 1000);
        let (base, log) = serve(vec![reply(200, REFRESH_OK), reply(200, USAGE), reply(200, r#"{"account":{"email":"me@x.test"}}"#)]);
        let mut c = client(&d, &base);
        let out = c.collect().unwrap();
        assert_eq!(out.windows.len(), 3);
        assert_eq!(out.plan.as_deref(), Some("max_5x"));
        assert_eq!(out.email.as_deref(), Some("me@x.test"));
        let log = log.lock().unwrap();
        assert!(log[0].starts_with("POST /v1/oauth/token"));
        assert!(log[0].contains("grant_type=refresh_token&refresh_token=test-refresh-token&client_id=9d1c250a"));
        assert!(log[1].starts_with("GET /api/oauth/usage"));
        assert!(log[1].contains("authorization: Bearer test-access-new"));
        assert!(log[1].contains("anthropic-beta: oauth-2025-04-20"));
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        let o = &saved["claudeAiOauth"];
        assert_eq!(o["accessToken"], "test-access-new");
        assert_eq!(o["refreshToken"], "test-refresh-new");
        assert!(o["expiresAt"].as_i64().unwrap() > now_unix() * 1000 + 3_600_000);
        assert_eq!(o["extra"], "keep");
        assert_eq!(saved["otherTopLevel"]["a"], 1);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn usage_401_refreshes_and_retries() {
        let far = (now_unix() + 86_400) * 1000;
        let (d, p) = setup("401", far);
        let (base, log) = serve(vec![reply(401, "{}"), reply(200, REFRESH_OK), reply(200, USAGE), reply(404, "{}")]);
        let mut c = client(&d, &base);
        assert_eq!(c.collect().unwrap().windows.len(), 3);
        assert_eq!(log.lock().unwrap().len(), 4);
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        assert_eq!(saved["claudeAiOauth"]["accessToken"], "test-access-new");
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn token_endpoint_400_is_auth() {
        let (d, _) = setup("400", 1000);
        let (base, _) = serve(vec![reply(400, r#"{"error":"invalid_grant","error_description":"secret stuff"}"#)]);
        match client(&d, &base).collect() {
            Err(ProviderError::Auth(m)) => {
                assert!(m.contains("invalid_grant"));
                assert!(!m.contains("secret"));
            }
            other => panic!("{other:?}"),
        }
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn usage_429_carries_retry_after_and_never_refreshes() {
        let far = (now_unix() + 86_400) * 1000;
        let (d, _) = setup("429", far);
        let mut s = reply(429, "{}");
        s.headers.push(("Retry-After", "77".into()));
        let (base, log) = serve(vec![s]);
        assert!(matches!(client(&d, &base).collect(), Err(ProviderError::RateLimited(Some(77)))));
        assert_eq!(log.lock().unwrap().len(), 1);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn usage_403_scope_vs_other() {
        let far = (now_unix() + 86_400) * 1000;
        let (d, _) = setup("403", far);
        let (base, _) = serve(vec![reply(403, r#"{"error":"missing scope user:profile"}"#)]);
        assert!(matches!(client(&d, &base).collect(), Err(ProviderError::Auth(m)) if m.contains("user:profile")));
        let (base, _) = serve(vec![reply(403, "<html>blocked</html>")]);
        assert!(matches!(client(&d, &base).collect(), Err(ProviderError::Other(m)) if m.contains("forbidden (403)")));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn zero_windows_is_error() {
        let far = (now_unix() + 86_400) * 1000;
        let (d, _) = setup("empty", far);
        let (base, _) = serve(vec![reply(200, "{}")]);
        assert!(matches!(client(&d, &base).collect(), Err(ProviderError::Other(m)) if m.contains("no usage windows")));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn rejected_refresh_token_is_not_retried_until_file_changes() {
        let (d, p) = setup("rej", 1000);
        let (base, log) = serve(vec![reply(400, r#"{"error":"invalid_grant"}"#)]);
        let mut c = client(&d, &base);
        assert!(matches!(c.collect(), Err(ProviderError::Auth(_))));
        assert!(matches!(c.collect(), Err(ProviderError::Auth(_))));
        assert_eq!(log.lock().unwrap().len(), 1, "second cycle must not call the token endpoint");
        // A re-login changes the file: the next cycle may refresh again.
        let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        v["claudeAiOauth"]["refreshToken"] = json!("test-refresh-relogin");
        std::fs::write(&p, v.to_string()).unwrap();
        let (base2, log2) = serve(vec![reply(200, REFRESH_OK), reply(200, USAGE), reply(404, "{}")]);
        c.ep = Endpoints { api_base: base2.clone(), token_url: format!("{base2}/v1/oauth/token") };
        assert_eq!(c.collect().unwrap().windows.len(), 3);
        assert!(log2.lock().unwrap()[0].contains("test-refresh-relogin"));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn usage_401_right_after_refresh_is_throttled() {
        let far = (now_unix() + 86_400) * 1000;
        let (d, p) = setup("thr", far);
        let (base, log) = serve(vec![reply(401, "{}")]);
        let mut c = client(&d, &base);
        // Pretend a refresh just happened.
        c.rs.load(&p).unwrap();
        c.rs.commit(&p, &read_cred(&p).unwrap(), now_unix());
        assert!(matches!(c.collect(), Err(ProviderError::Auth(_))));
        assert_eq!(log.lock().unwrap().len(), 1, "no token request after a recent refresh");
        std::fs::remove_dir_all(&d).ok();
    }

    #[cfg(unix)]
    #[test]
    fn readonly_data_dir_blocks_refresh() {
        use std::os::unix::fs::PermissionsExt;
        let (d, _) = setup("ro", 1000);
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o500)).unwrap();
        let (base, log) = serve(vec![]);
        let res = client(&d, &base).collect();
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(matches!(res, Err(ProviderError::Other(m)) if m.contains("not writable")));
        assert_eq!(log.lock().unwrap().len(), 0);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn missing_file_is_not_logged_in() {
        let d = std::env::temp_dir().join(format!("sw-claude-none-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert!(matches!(client(&d, "http://127.0.0.1:1").collect(), Err(ProviderError::Auth(m)) if m.starts_with("not logged in")));
        std::fs::remove_dir_all(&d).ok();
    }
}
