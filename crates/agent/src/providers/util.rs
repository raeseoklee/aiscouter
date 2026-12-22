//! Shared plumbing for the real adapters: HTTP, credential files, base64url,
//! timestamps. Nothing in here ever logs or returns a token.

use super::ProviderError;
use serde_json::Value;
use std::io::Write;
use std::path::Path;
use std::time::Duration;
use time::{format_description::well_known::Rfc3339, OffsetDateTime, UtcOffset};

pub const NOT_LOGGED_IN: &str = "not logged in: log in from the dashboard";
pub const FORBIDDEN: &str = "forbidden (403): the service may be rejecting this client; see AISCOUTER_USER_AGENT";
const MAX_BODY: u64 = 256 * 1024;

pub fn now_unix() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

pub fn user_agent() -> String {
    aiscouter_core::env::var("AISCOUTER_USER_AGENT")
        // Intentionally NOT renamed: vendors accept this exact string today.
        .unwrap_or_else(|| format!("subwatch-agent/{}", env!("CARGO_PKG_VERSION")))
}

pub struct Resp {
    pub status: u16,
    pub retry_after: Option<u64>,
    pub body: Vec<u8>,
}

impl Resp {
    pub fn json(&self) -> Option<Value> {
        serde_json::from_slice(&self.body).ok()
    }
}

pub struct Http {
    agent: ureq::Agent,
}

fn net_err(e: ureq::Error) -> ProviderError {
    let s: String = format!("network error: {e}").chars().take(150).collect();
    ProviderError::Other(s)
}

impl Http {
    /// Production client: https only, no redirects.
    pub fn new() -> Self {
        Self::build(true)
    }

    /// Also talks plain http: for an address an admin entered that way.
    pub fn plain_allowed() -> Self {
        Self::build(false)
    }

    /// Test client that may talk plain http to a local fake server.
    #[cfg(any(test, feature = "fake-vendor"))]
    pub fn new_insecure() -> Self {
        Self::build(false)
    }

    fn build(https_only: bool) -> Self {
        // ureq is built with `rustls-no-provider`; install ring once.
        #[allow(deprecated)] // the non-deprecated variant needs extra crypto features
        let _ = rustls::crypto::ring::default_provider().install_default();
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .https_only(https_only)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(20)))
            .http_status_as_error(false)
            .user_agent(user_agent())
            .build()
            .into();
        Http { agent }
    }

    fn finish(mut r: ureq::http::Response<ureq::Body>) -> Result<Resp, ProviderError> {
        let status = r.status().as_u16();
        let retry_after = r
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok());
        let body = r
            .body_mut()
            .with_config()
            .limit(MAX_BODY)
            .read_to_vec()
            .map_err(|_| ProviderError::Other("response body unreadable or too large".into()))?;
        Ok(Resp { status, retry_after, body })
    }

    pub fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<Resp, ProviderError> {
        let mut req = self.agent.get(url);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        Self::finish(req.call().map_err(net_err)?)
    }

    /// GET with a shorter total timeout than the default (optional extras).
    pub fn get_quick(&self, url: &str, headers: &[(&str, &str)], secs: u64) -> Result<Resp, ProviderError> {
        let mut req = self.agent.get(url).config().timeout_global(Some(Duration::from_secs(secs))).build();
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        Self::finish(req.call().map_err(net_err)?)
    }

    pub fn post(&self, url: &str, content_type: &str, body: String) -> Result<Resp, ProviderError> {
        let req = self.agent.post(url).header("Content-Type", content_type);
        Self::finish(req.send(body).map_err(net_err)?)
    }
}

/// Map an HTTP status that every endpoint treats the same way.
pub fn common_status_error(r: &Resp, what: &str) -> ProviderError {
    match r.status {
        429 => ProviderError::RateLimited(r.retry_after),
        s => ProviderError::Other(format!("{what} returned HTTP {s}")),
    }
}

/// Percent-encode for application/x-www-form-urlencoded values.
pub fn form_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// A short, safe error code from an OAuth error body (`{"error":"invalid_grant"}`),
/// or `None` if the body has no such field or it looks unusual.
pub fn oauth_error_code(r: &Resp) -> Option<String> {
    let v = r.json()?;
    let c = match v.get("error")? {
        Value::String(s) => s.clone(),
        o => o.get("code")?.as_str()?.to_string(),
    };
    (!c.is_empty() && c.len() <= 40 && c.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')).then_some(c)
}

// ---- credential files -------------------------------------------------

/// FNV-1a over bytes (in-memory change detection only).
fn hash_bytes(b: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for x in b {
        h ^= *x as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Read and parse a credential file; missing or unparseable means "not logged in".
/// Also returns a fingerprint of the file bytes (kept in memory only).
pub fn read_cred_fp(path: &Path) -> Result<(Value, u64), ProviderError> {
    let bytes = std::fs::read(path).map_err(|_| ProviderError::Auth(NOT_LOGGED_IN.into()))?;
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(v) if v.is_object() => Ok((v, hash_bytes(&bytes))),
        _ => Err(ProviderError::Auth(NOT_LOGGED_IN.into())),
    }
}

#[cfg(test)]
pub fn read_cred(path: &Path) -> Result<Value, ProviderError> {
    read_cred_fp(path).map(|x| x.0)
}

fn file_fp(path: &Path) -> Option<u64> {
    std::fs::read(path).ok().map(|b| hash_bytes(&b))
}

/// In-memory fingerprint of a file's bytes (`None` if unreadable). Used for
/// local change detection only; nothing is sent anywhere.
pub fn file_fingerprint(path: &Path) -> Option<u64> {
    file_fp(path)
}

#[cfg(unix)]
fn nofollow_flag() -> i32 {
    libc::O_NOFOLLOW
}

fn temp_path(dir: &Path, name: &str) -> std::path::PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let nanos = OffsetDateTime::now_utc().unix_timestamp_nanos() as u64;
    let r = super::mix64(nanos ^ ((std::process::id() as u64) << 32) ^ N.fetch_add(1, Ordering::Relaxed));
    dir.join(format!(".{name}.tmp{r:016x}"))
}

/// Create a fresh temp file (O_EXCL, no symlink following, mode 0600).
fn create_temp(tmp: &Path) -> std::io::Result<std::fs::File> {
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600).custom_flags(nofollow_flag());
    }
    opts.open(tmp)
}

/// Check that the directory accepts new files (create and remove a temp file).
pub fn probe_writable(dir: &Path) -> Result<(), ProviderError> {
    let tmp = temp_path(dir, "probe");
    match create_temp(&tmp) {
        Ok(f) => {
            drop(f);
            let _ = std::fs::remove_file(&tmp);
            Ok(())
        }
        Err(_) => Err(ProviderError::Other(
            "data dir is not writable; not refreshing the token (a refresh could not be saved)".into(),
        )),
    }
}

/// Atomically replace `path` with `value`: random temp file in the same dir
/// (mode 0600, O_EXCL), fsync, rename, fsync of the directory.
pub fn write_cred(path: &Path, value: &Value) -> Result<(), ProviderError> {
    let fail = |_: std::io::Error| ProviderError::Other("cannot write credential file".into());
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("cred");
    let tmp = temp_path(dir, name);
    let data = serde_json::to_vec_pretty(value).map_err(|_| ProviderError::Other("cannot serialise credentials".into()))?;
    let res = (|| {
        let mut f = create_temp(&tmp)?;
        f.write_all(&data)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)?;
        std::fs::File::open(dir)?.sync_all()
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res.map_err(fail)
}

/// In-memory refresh bookkeeping of one account (never persisted, never logged).
#[derive(Default)]
pub struct RefreshState {
    last_refresh: Option<i64>,
    /// Fingerprint of the credential file whose refresh token was rejected.
    rejected: Option<u64>,
    /// Fingerprint of the credential file as last read.
    cur_fp: u64,
    /// Refreshed credential that could not be written yet, with the fingerprint
    /// of the file it was derived from.
    pending: Option<(Value, u64)>,
}

const REFRESH_COOLDOWN_SECS: i64 = 30 * 60;

impl RefreshState {
    /// Load the credential for this cycle. A pending (unsaved) refreshed
    /// credential wins over the file and its write is retried, unless the file
    /// changed meanwhile (e.g. a re-login), in which case the file wins.
    pub fn load(&mut self, path: &Path) -> Result<Value, ProviderError> {
        let (file, fp) = read_cred_fp(path)?;
        self.cur_fp = fp;
        if let Some((p, base)) = self.pending.take() {
            if base == fp {
                if write_cred(path, &p).is_ok() {
                    self.cur_fp = file_fp(path).unwrap_or(0);
                } else {
                    self.pending = Some((p.clone(), base));
                }
                return Ok(p);
            }
        }
        Ok(file)
    }

    /// Decide whether a refresh may be attempted now.
    pub fn gate(&self, from_401: bool, now: i64) -> Result<(), ProviderError> {
        if self.rejected == Some(self.cur_fp) {
            return Err(ProviderError::Auth("refresh token was rejected; log in again".into()));
        }
        if from_401 && self.last_refresh.is_some_and(|t| now - t < REFRESH_COOLDOWN_SECS) {
            return Err(ProviderError::Auth("usage endpoint rejected a freshly refreshed token; log in again".into()));
        }
        Ok(())
    }

    /// The token endpoint rejected the refresh token of the current file.
    pub fn mark_rejected(&mut self) {
        self.rejected = Some(self.cur_fp);
    }

    /// Record a successful refresh and try to persist it; on failure keep it pending.
    pub fn commit(&mut self, path: &Path, cred: &Value, now: i64) {
        self.last_refresh = Some(now);
        if write_cred(path, cred).is_ok() {
            self.pending = None;
            self.cur_fp = file_fp(path).unwrap_or(0);
        } else {
            self.pending = Some((cred.clone(), self.cur_fp));
        }
    }

    /// Set while a refreshed token is held only in memory.
    pub fn persist_error(&self) -> Option<ProviderError> {
        self.pending.as_ref().map(|_| {
            ProviderError::Other(
                "cannot persist refreshed token to the data volume; check that it is writable (retrying every cycle)".into(),
            )
        })
    }
}

// ---- base64url / JWT --------------------------------------------------

/// Decode base64url (also accepts `+/` and trailing `=`).
pub fn b64url_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.trim_end_matches('=').bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return None,
        } as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// Payload (claims) of a JWT without any signature check.
pub fn jwt_claims(jwt: &str) -> Option<Value> {
    let payload = jwt.split('.').nth(1)?;
    serde_json::from_slice(&b64url_decode(payload)?).ok()
}

// ---- timestamps -------------------------------------------------------

pub fn fmt_utc(t: i64) -> Option<String> {
    OffsetDateTime::from_unix_timestamp(t).ok().and_then(|d| d.format(&Rfc3339).ok())
}

/// Normalise any RFC 3339 timestamp (fractions, offsets) to whole-second UTC.
pub fn normalize_rfc3339(s: &str) -> Option<String> {
    let d = OffsetDateTime::parse(s.trim(), &Rfc3339).ok()?;
    fmt_utc(d.to_offset(UtcOffset::UTC).unix_timestamp())
}

pub fn parse_unix(s: &str) -> Option<i64> {
    OffsetDateTime::parse(s.trim(), &Rfc3339).ok().map(|d| d.unix_timestamp())
}

/// JSON number (int or float) as f64.
pub fn num(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64).filter(|f| f.is_finite())
}

#[cfg(test)]
pub mod testsrv {
    //! Throwaway fake HTTP server on 127.0.0.1 serving a scripted list of responses.
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    pub struct Script {
        pub status: u16,
        pub headers: Vec<(&'static str, String)>,
        pub body: String,
    }

    pub fn reply(status: u16, body: &str) -> Script {
        Script { status, headers: vec![], body: body.into() }
    }

    /// Returns (base url, recorded requests). Each recorded request is
    /// "<request line>\n<headers>\n\n<body>" with header names lowercased.
    pub fn serve(script: Vec<Script>) -> (String, Arc<Mutex<Vec<String>>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let log = Arc::new(Mutex::new(Vec::new()));
        let log2 = log.clone();
        std::thread::spawn(move || {
            for sc in script {
                let Ok((mut s, _)) = l.accept() else { return };
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                let (head_end, clen) = loop {
                    let n = s.read(&mut tmp).unwrap_or(0);
                    if n == 0 {
                        break (buf.len(), 0);
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..p]).to_lowercase();
                        let cl = head
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0)))
                            .unwrap_or(0);
                        break (p + 4, cl);
                    }
                };
                while buf.len() < head_end + clen {
                    let n = s.read(&mut tmp).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                }
                let head = String::from_utf8_lossy(&buf[..head_end.saturating_sub(4)]).to_string();
                let mut lines = head.lines();
                let first = lines.next().unwrap_or("").to_string();
                let rest: Vec<String> = lines
                    .map(|l| match l.split_once(':') {
                        Some((k, v)) => format!("{}:{}", k.to_lowercase(), v),
                        None => l.to_string(),
                    })
                    .collect();
                let body = String::from_utf8_lossy(&buf[head_end.min(buf.len())..]).to_string();
                log2.lock().unwrap().push(format!("{first}\n{}\n\n{body}", rest.join("\n")));
                let mut resp = format!(
                    "HTTP/1.1 {} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
                    sc.status,
                    sc.body.len()
                );
                for (k, v) in &sc.headers {
                    resp.push_str(&format!("{k}: {v}\r\n"));
                }
                resp.push_str("\r\n");
                resp.push_str(&sc.body);
                let _ = s.write_all(resp.as_bytes());
                let _ = s.flush();
            }
        });
        (base, log)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn b64_with_and_without_padding() {
        assert_eq!(b64url_decode("aGVsbG8").unwrap(), b"hello");
        assert_eq!(b64url_decode("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(b64url_decode("aGk_-A").unwrap(), vec![b'h', b'i', 0x3f, 0xf8]);
        assert!(b64url_decode("a$b").is_none());
    }

    #[test]
    fn jwt_payload_decodes() {
        // header.payload.sig with payload {"exp":123,"email":"a@b.test"}
        let jwt = "e30.eyJleHAiOjEyMywiZW1haWwiOiJhQGIudGVzdCJ9.sig";
        let c = jwt_claims(jwt).unwrap();
        assert_eq!(c["exp"], 123);
        assert_eq!(c["email"], "a@b.test");
        assert!(jwt_claims("nodots").is_none());
    }

    #[test]
    fn timestamps_normalise() {
        assert_eq!(normalize_rfc3339("2026-05-23T17:30:00.123456+00:00").unwrap(), "2026-05-23T17:30:00Z");
        assert_eq!(normalize_rfc3339("2026-05-23T19:30:00+02:00").unwrap(), "2026-05-23T17:30:00Z");
        assert!(normalize_rfc3339("garbage").is_none());
    }

    #[test]
    fn form_encoding() {
        assert_eq!(form_encode("a b/c:d"), "a%20b%2Fc%3Ad");
    }

    #[test]
    fn missing_or_bad_cred_is_auth() {
        let d = std::env::temp_dir().join(format!("sw-util-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("x.json");
        assert!(matches!(read_cred(&p), Err(ProviderError::Auth(m)) if m.starts_with("not logged in")));
        std::fs::write(&p, "{not json").unwrap();
        assert!(matches!(read_cred(&p), Err(ProviderError::Auth(_))));
        std::fs::remove_dir_all(&d).ok();
    }

    #[cfg(unix)]
    #[test]
    fn write_cred_is_atomic_0600_and_preserves() {
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("sw-util-w-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("c.json");
        std::fs::write(&p, "{}").unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o644)).unwrap();
        let v = serde_json::json!({"keep": {"nested": [1, 2]}, "n": 1});
        write_cred(&p, &v).unwrap();
        assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(read_cred(&p).unwrap(), v);
        let leftovers: Vec<_> = std::fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(leftovers.len(), 1, "temp file must be gone: {leftovers:?}");
        std::fs::remove_dir_all(&d).ok();
    }

    fn tmpdir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("sw-util-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn refresh_state_gate_and_rejection() {
        let d = tmpdir("gate");
        let p = d.join("c.json");
        std::fs::write(&p, r#"{"a":1}"#).unwrap();
        let mut st = RefreshState::default();
        st.load(&p).unwrap();
        assert!(st.gate(true, 1000).is_ok());
        st.commit(&p, &serde_json::json!({"a": 2}), 1000);
        assert!(st.gate(false, 1100).is_ok(), "proactive refresh is not throttled");
        assert!(matches!(st.gate(true, 1000 + 29 * 60), Err(ProviderError::Auth(_))));
        assert!(st.gate(true, 1000 + 31 * 60).is_ok());
        st.mark_rejected();
        assert!(matches!(st.gate(false, 9999), Err(ProviderError::Auth(_))));
        st.load(&p).unwrap();
        assert!(st.gate(false, 9999).is_err(), "same file stays rejected");
        std::fs::write(&p, r#"{"a":3}"#).unwrap(); // re-login
        st.load(&p).unwrap();
        assert!(st.gate(false, 9999).is_ok(), "changed file clears the rejection");
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn refresh_state_keeps_unsaved_token_and_retries() {
        let d = tmpdir("pend");
        let p = d.join("c.json");
        std::fs::write(&p, r#"{"a":1}"#).unwrap();
        let mut st = RefreshState::default();
        st.load(&p).unwrap();
        // Make the write fail by pointing commit at a directory that does not exist.
        let bad = d.join("missing").join("c.json");
        st.commit(&bad, &serde_json::json!({"a": 2}), 1);
        assert!(st.persist_error().is_some());
        // Next cycle: still failing path -> pending stays and in-memory cred is used.
        let got = st.load(&p).unwrap();
        assert_eq!(got["a"], 2);
        assert!(st.persist_error().is_none(), "retry wrote to the real path");
        assert_eq!(read_cred(&p).unwrap()["a"], 2);
        std::fs::remove_dir_all(&d).ok();
    }

    #[cfg(unix)]
    #[test]
    fn probe_fails_on_readonly_dir() {
        use std::os::unix::fs::PermissionsExt;
        let d = tmpdir("ro");
        assert!(probe_writable(&d).is_ok());
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0);
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o500)).unwrap();
        let res = probe_writable(&d);
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(res.is_err());
        std::fs::remove_dir_all(&d).ok();
    }
}
