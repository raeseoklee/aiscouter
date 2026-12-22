//! Talking to the hub: a small trait (so tests can use an in-memory fake) and
//! the HTTP implementation (blocking `ureq`, bearer gateway token).

use serde_json::{json, Value};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub session_id: String,
    pub account_id: String,
    pub provider: String,
    /// Where the service lives, if an admin sets that (LiteLLM).
    pub base_url: Option<String>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Input {
    pub lines: Vec<String>,
    pub cancel: bool,
}

pub trait Hub: Send + Sync {
    /// Long-poll for the next login job (`None` = nothing queued). `live` is
    /// the set of sessions this gateway is still running (the hub fails
    /// running sessions missing from it); `free` the number of idle worker
    /// slots (0 = only report, take no job).
    fn next_job(&self, wait_secs: u64, live: &[String], free: usize) -> Result<Option<Job>, String>;
    /// Append CLI output (`seq` starts at 1 and increases by one per chunk).
    fn post_output(&self, sid: &str, seq: u64, text: &str) -> Result<(), String>;
    /// Long-poll for lines typed in the dashboard and the cancel flag.
    fn poll_input(&self, sid: &str, wait_secs: u64) -> Result<Input, String>;
    /// Report the end of a session.
    fn finish(&self, sid: &str, ok: bool, exit_code: Option<i32>, message: &str) -> Result<(), String>;
}

/// Session ids come from the hub; still check them before using them in a path.
pub fn valid_sid(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

pub struct HttpHub {
    base: String,
    token: String,
    agent: ureq::Agent,
}

const MAX_BODY: u64 = 256 * 1024;

impl HttpHub {
    pub fn new(base: &str, token: &str) -> Self {
        // ureq is built with `rustls-no-provider`; install ring once (only used
        // if the hub URL is https).
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(45)))
            .http_status_as_error(false)
            .user_agent(format!("aiscouter-gateway/{}", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        HttpHub { base: base.trim_end_matches('/').to_string(), token: token.to_string(), agent }
    }

    fn auth(&self) -> String {
        format!("Bearer {}", self.token)
    }

    fn read(mut r: ureq::http::Response<ureq::Body>) -> Result<(u16, Vec<u8>), String> {
        let status = r.status().as_u16();
        let body = r.body_mut().with_config().limit(MAX_BODY).read_to_vec().map_err(|e| format!("read body: {e}"))?;
        Ok((status, body))
    }

    fn get(&self, path: &str) -> Result<(u16, Vec<u8>), String> {
        let r = self
            .agent
            .get(format!("{}{path}", self.base))
            .header("Authorization", self.auth())
            .call()
            .map_err(|e| format!("hub unreachable: {e}"))?;
        Self::read(r)
    }

    fn post(&self, path: &str, body: &Value) -> Result<(u16, Vec<u8>), String> {
        let r = self
            .agent
            .post(format!("{}{path}", self.base))
            .header("Authorization", self.auth())
            .header("Content-Type", "application/json")
            .send(body.to_string())
            .map_err(|e| format!("hub unreachable: {e}"))?;
        Self::read(r)
    }
}

fn status_err(s: u16) -> String {
    match s {
        401 => "hub rejected the token (check AISCOUTER_GATEWAY_TOKEN)".into(),
        s => format!("hub returned HTTP {s}"),
    }
}

impl Hub for HttpHub {
    fn next_job(&self, wait_secs: u64, live: &[String], free: usize) -> Result<Option<Job>, String> {
        // Session ids are hex from the hub (checked with valid_sid): no escaping needed.
        let live: Vec<&str> = live.iter().map(String::as_str).filter(|s| valid_sid(s)).collect();
        let (s, body) = self.get(&format!("/api/v1/gateway/next?wait={wait_secs}&free={free}&live={}", live.join(",")))?;
        match s {
            204 => Ok(None),
            200 => {
                let v: Value = serde_json::from_slice(&body).map_err(|_| "hub sent an invalid job".to_string())?;
                let f = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
                let job = Job { session_id: f("session_id"), account_id: f("account_id"), provider: f("provider"), base_url: Some(f("base_url")).filter(|u| !u.is_empty()) };
                if !valid_sid(&job.session_id) {
                    return Err("hub sent an invalid session id".into());
                }
                Ok(Some(job))
            }
            s => Err(status_err(s)),
        }
    }

    fn post_output(&self, sid: &str, seq: u64, text: &str) -> Result<(), String> {
        let (s, _) = self.post(&format!("/api/v1/gateway/sessions/{sid}/output"), &json!({ "seq": seq, "text": text }))?;
        match s {
            200..=299 => Ok(()),
            s => Err(status_err(s)),
        }
    }

    fn poll_input(&self, sid: &str, wait_secs: u64) -> Result<Input, String> {
        let (s, body) = self.get(&format!("/api/v1/gateway/sessions/{sid}/input?wait={wait_secs}"))?;
        match s {
            200 => {
                let v: Value = serde_json::from_slice(&body).map_err(|_| "hub sent invalid input".to_string())?;
                let lines = v
                    .get("lines")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                    .unwrap_or_default();
                Ok(Input { lines, cancel: v.get("cancel").and_then(Value::as_bool).unwrap_or(false) })
            }
            // The session is gone on the hub (expired or the hub restarted).
            404 | 410 => Ok(Input { lines: vec![], cancel: true }),
            s => Err(status_err(s)),
        }
    }

    fn finish(&self, sid: &str, ok: bool, exit_code: Option<i32>, message: &str) -> Result<(), String> {
        let (s, _) = self.post(
            &format!("/api/v1/gateway/sessions/{sid}/finish"),
            &json!({ "ok": ok, "exit_code": exit_code, "message": message }),
        )?;
        match s {
            200..=299 | 404 => Ok(()),
            s => Err(status_err(s)),
        }
    }
}
