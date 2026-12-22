//! aiscouter-agent: polls one account's quota and POSTs snapshots to the hub
//! (`run`), or supervises one such process per account (`supervise`).

mod critical;
mod providers;
#[cfg(unix)]
mod supervise;

use providers::{hash64, mix64, Provider, ProviderError};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use aiscouter_core::{valid_account_id, Snapshot, STATUS_AUTH_ERROR, STATUS_ERROR, STATUS_OK, STATUS_RATE_LIMITED};
use time::{format_description::well_known::Rfc3339, OffsetDateTime};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const MAX_BACKOFF_SECS: u64 = 3600;

pub fn fmt_ts(t: i64) -> String {
    OffsetDateTime::from_unix_timestamp(t)
        .ok()
        .and_then(|d| d.format(&Rfc3339).ok())
        .unwrap_or_default()
}

fn log(msg: &str) {
    eprintln!("{} aiscouter-agent {msg}", fmt_ts(OffsetDateTime::now_utc().unix_timestamp()));
}

fn env(name: &str) -> Option<String> {
    aiscouter_core::env::var(name)
}

fn die(msg: &str) -> ! {
    eprintln!("aiscouter-agent: {msg}");
    std::process::exit(2);
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = mix64(self.0);
        self.0
    }
    /// Uniform-ish value in `[0, n)`.
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

struct Cfg {
    provider: String,
    account_id: String,
    label: Option<String>,
    hub_url: String,
    token: String,
    interval: u64,
    data_dir: PathBuf,
    /// Id of the supervisor, if this is one of its workers.
    instance: Option<String>,
}

/// `secret`: the token, when it did not come through the environment.
fn load_cfg(need_hub: bool, secret: Option<String>) -> Cfg {
    let provider = env("AISCOUTER_PROVIDER").unwrap_or_else(|| die("AISCOUTER_PROVIDER is required"));
    let account_id = env("AISCOUTER_ACCOUNT_ID").unwrap_or_else(|| {
        if need_hub {
            die("AISCOUTER_ACCOUNT_ID is required")
        } else {
            String::new()
        }
    });
    if need_hub && !valid_account_id(&account_id) {
        die("AISCOUTER_ACCOUNT_ID must match ^[a-z0-9][a-z0-9._-]{0,63}$");
    }
    let (hub_url, token) = if need_hub {
        (
            env("AISCOUTER_HUB_URL").unwrap_or_else(|| die("AISCOUTER_HUB_URL is required")),
            secret.or_else(|| env("AISCOUTER_TOKEN")).unwrap_or_else(|| die("AISCOUTER_TOKEN is required")),
        )
    } else {
        (String::new(), String::new())
    };
    let interval = env("AISCOUTER_INTERVAL_SECS").and_then(|v| v.parse().ok()).unwrap_or(300u64).max(60);
    Cfg {
        provider,
        account_id,
        label: env("AISCOUTER_LABEL"),
        hub_url: hub_url.trim_end_matches('/').to_string(),
        token,
        interval,
        data_dir: PathBuf::from(env("AISCOUTER_DATA_DIR").unwrap_or_else(|| "/data".into())),
        instance: env("AISCOUTER_INSTANCE"),
    }
}

fn make_provider(cfg: &Cfg) -> Box<dyn Provider> {
    providers::make(&cfg.provider, &cfg.data_dir).unwrap_or_else(|e| die(&e))
}

fn build_snapshot(cfg: &Cfg, res: Result<providers::Collected, ProviderError>) -> Snapshot {
    let mut s = Snapshot {
        account_id: cfg.account_id.clone(),
        provider: cfg.provider.clone(),
        label: cfg.label.clone(),
        email: None,
        plan: None,
        status: STATUS_OK.into(),
        error: None,
        collected_at: fmt_ts(OffsetDateTime::now_utc().unix_timestamp()),
        agent_version: Some(VERSION.into()),
        windows: Vec::new(),
        instance: cfg.instance.clone(),
        reset_credits: None,
        spend: None,
        org: None,
    };
    match res {
        Ok(c) => {
            s.email = c.email;
            s.org = c.org;
            s.plan = c.plan;
            s.windows = c.windows;
            s.reset_credits = c.reset_credits;
            s.spend = c.spend;
        }
        Err(e) => {
            let (status, msg) = match e {
                ProviderError::Auth(m) => (STATUS_AUTH_ERROR, m),
                ProviderError::RateLimited(r) => (
                    STATUS_RATE_LIMITED,
                    match r {
                        Some(n) => format!("rate limited by the provider (retry after {n}s)"),
                        None => "rate limited by the provider".into(),
                    },
                ),
                ProviderError::Other(m) => (STATUS_ERROR, m),
            };
            s.status = status.into();
            s.error = Some(msg.chars().take(200).collect());
        }
    }
    s
}

/// A failed POST to the hub: worth retrying (network, timeout, 5xx) or not
/// (the hub refused the snapshot: 4xx).
#[derive(Debug)]
enum PostError {
    Retry(String),
    Fatal(String),
}

impl std::fmt::Display for PostError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PostError::Retry(m) | PostError::Fatal(m) => f.write_str(m),
        }
    }
}

fn post(agent: &ureq::Agent, cfg: &Cfg, snap: &Snapshot) -> Result<(), PostError> {
    let body = serde_json::to_string(snap).map_err(|e| PostError::Fatal(e.to_string()))?;
    agent
        .post(format!("{}/api/v1/ingest", cfg.hub_url))
        .header("Authorization", format!("Bearer {}", cfg.token))
        .header("Content-Type", "application/json")
        .send(body)
        .map(|_| ())
        .map_err(|e| match e {
            ureq::Error::StatusCode(s) if s < 500 => PostError::Fatal(format!("hub answered HTTP {s}")),
            e => PostError::Retry(e.to_string()),
        })
}

/// Pauses before re-sending the same snapshot after a retryable failure.
const POST_RETRY_SECS: [u64; 3] = [10, 20, 40];

/// POST one snapshot; on a retryable failure send the SAME snapshot again
/// after 10 s, 20 s and 40 s (the vendor is not polled again for this).
/// Returns the number of attempts made, or the last error.
fn deliver(mut post: impl FnMut() -> Result<(), PostError>, mut sleep: impl FnMut(Duration)) -> Result<usize, String> {
    let mut attempts = 0;
    loop {
        attempts += 1;
        match post() {
            Ok(()) => return Ok(attempts),
            Err(PostError::Fatal(e)) => return Err(e),
            Err(PostError::Retry(e)) => match POST_RETRY_SECS.get(attempts - 1) {
                Some(secs) => sleep(Duration::from_secs(*secs)),
                None => return Err(e),
            },
        }
    }
}

/// One poll of the vendor and its delivery to the hub.
struct Cycle {
    snap: Snapshot,
    not_logged_in: bool,
    rate_limited: Option<Option<u64>>,
    ok: bool,
    /// Credential fingerprint right after an `Auth` result.
    auth_fp: Option<Option<u64>>,
    delivered: Result<usize, String>,
}

fn cycle(
    cfg: &Cfg,
    provider: &mut dyn Provider,
    post: impl FnMut(&Snapshot) -> Result<(), PostError>,
    sleep: impl FnMut(Duration),
) -> Cycle {
    let mut post = post;
    let res = provider.collect();
    let not_logged_in = matches!(res, Err(ProviderError::Auth(_)));
    // Taken before delivery: a login that lands while posts are retried is
    // still noticed as a change.
    let auth_fp = if not_logged_in { provider.credential_file().map(|p| providers::file_fingerprint(&p)) } else { None };
    let rate_limited = match &res {
        Err(ProviderError::RateLimited(r)) => Some(*r),
        _ => None,
    };
    let ok = res.is_ok();
    let snap = build_snapshot(cfg, res);
    let delivered = deliver(|| post(&snap), sleep);
    Cycle { snap, not_logged_in, rate_limited, ok, auth_fp, delivered }
}

/// Unreadable for the vendor CLIs, gone when the supervisor is gone. Returns the token the supervisor handed over;
/// it is read only once nobody else can look into this process.
#[cfg(unix)]
fn join_supervisor() -> Option<String> {
    use aiscouter_core::process;
    process::harden().unwrap_or_else(|e| die(&e));
    let secret = process::supervisor_secret();
    process::follow_supervisor();
    secret
}

#[cfg(not(unix))]
fn join_supervisor() -> Option<String> {
    None
}

/// The shared lock that tells the export and import tools that this process
/// may be using a login. Not while an interrupted import waits for repair: the
/// directories may be half exchanged then.
#[cfg(unix)]
fn lock_logins() -> Option<aiscouter_core::volume::FileLock> {
    use aiscouter_core::volume::{pending_imports, FileLock, Mode};
    let path = PathBuf::from(env("AISCOUTER_WORKERS_LOCK")?);
    let base = path.parent().unwrap_or(&path).to_path_buf();
    let mut told = false;
    loop {
        match FileLock::try_take(&path, Mode::Shared) {
            Ok(Some(l)) if pending_imports(&base).is_ok_and(|p| p.is_empty()) => return Some(l),
            Ok(_) => {}
            Err(e) => die(&format!("cannot lock {}: {e}", path.display())),
        }
        if !told {
            log("waiting: an export or import is using the logins");
            told = true;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

#[cfg(not(unix))]
fn lock_logins() {}

fn run() -> ! {
    let cfg = load_cfg(true, join_supervisor());
    let mut provider = make_provider(&cfg);
    critical::install_signal_handlers();
    let _lock = lock_logins();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .into();

    let nanos = OffsetDateTime::now_utc().unix_timestamp_nanos() as u64;
    let mut rng = Rng(hash64(&cfg.account_id) ^ (std::process::id() as u64) ^ nanos);
    let jitter = env("AISCOUTER_FIRST_POLL_SECS").and_then(|v| v.parse().ok()).unwrap_or_else(|| rng.below(31));
    log(&format!("{} starting (provider={}, interval={}s, first poll in {jitter}s)", cfg.account_id, cfg.provider, cfg.interval));

    let mut backoff: u64 = 1;
    let mut in_login = false;
    let cred_file = provider.credential_file();
    let mut due = Instant::now() + Duration::from_secs(jitter);
    // Some(fingerprint) while the last result was `Auth`: the credential file
    // is then checked locally every few seconds (no network).
    let mut auth_fp: Option<Option<u64>> = None;
    loop {
        let lock = login_in_progress(&cfg.data_dir);
        let cur = match (&auth_fp, &cred_file) {
            (Some(_), Some(p)) => Some(providers::file_fingerprint(p)),
            _ => None,
        };
        match decide(Instant::now(), due, lock, auth_fp, cur) {
            // A login is writing this account's credential right now: do not
            // call the vendor (no refresh, no rewrite) and post nothing, so the
            // hub keeps the previous status. Stale locks (crashed logins) are
            // ignored by `login_in_progress`.
            Next::WaitLock => {
                if !in_login {
                    log(&format!("{} login in progress; pausing collection", cfg.account_id));
                    in_login = true;
                }
                std::thread::sleep(Duration::from_secs(RECHECK_SECS));
                continue;
            }
            Next::Sleep(d) => {
                in_login = false;
                std::thread::sleep(d);
                continue;
            }
            Next::Collect { cred_changed } => {
                in_login = false;
                if cred_changed {
                    log(&format!("{} credential changed; collecting now", cfg.account_id));
                }
            }
        }
        let started = Instant::now();
        let c = cycle(&cfg, provider.as_mut(), |s| post(&agent, &cfg, s), std::thread::sleep);
        match &c.delivered {
            Ok(1) => log(&format!("{} posted status={} windows={}", cfg.account_id, c.snap.status, c.snap.windows.len())),
            Ok(n) => log(&format!("{} posted status={} windows={} (attempt {n})", cfg.account_id, c.snap.status, c.snap.windows.len())),
            Err(e) => log(&format!("{} post failed: {e}", cfg.account_id)),
        }
        let mut retry_after = 0;
        if c.ok {
            backoff = 1;
        } else if let Some(r) = c.rate_limited {
            backoff = (backoff * 2).min(64);
            retry_after = r.unwrap_or(0).min(MAX_BACKOFF_SECS);
        }
        let base = (cfg.interval * backoff).min(MAX_BACKOFF_SECS.max(cfg.interval));
        // +/- 10 %
        let span = base / 10;
        let secs = (base - span + rng.below(2 * span + 1)).max(retry_after);
        // Post retries count toward the interval; the next poll is due `secs`
        // after this one started.
        due = started + Duration::from_secs(secs);
        auth_fp = if c.not_logged_in && cred_file.is_some() { c.auth_fp } else { None };
    }
}

/// Seconds between local checks while a login lock is held or the account is
/// not logged in (local file reads only, no network).
const RECHECK_SECS: u64 = 3;

#[derive(Debug, PartialEq, Eq)]
enum Next {
    /// A login lock is held: check again in [`RECHECK_SECS`].
    WaitLock,
    Sleep(Duration),
    Collect { cred_changed: bool },
}

/// What the agent does next. `auth_fp` is the credential fingerprint taken
/// after the last `Auth` result (None if the last result was not `Auth`),
/// `cur_fp` the fingerprint now (only read while `auth_fp` is set). A
/// rejected credential is never retried before its file changes or the
/// normal interval is due.
fn decide(now: Instant, due: Instant, lock: bool, auth_fp: Option<Option<u64>>, cur_fp: Option<Option<u64>>) -> Next {
    if lock {
        return Next::WaitLock;
    }
    if let (Some(before), Some(cur)) = (auth_fp, cur_fp) {
        if cur != before {
            return Next::Collect { cred_changed: true };
        }
    }
    if now >= due {
        return Next::Collect { cred_changed: false };
    }
    let left = due - now;
    Next::Sleep(if auth_fp.is_some() { left.min(Duration::from_secs(RECHECK_SECS)) } else { left })
}

fn login_in_progress(data_dir: &std::path::Path) -> bool {
    aiscouter_core::login_lock::active(data_dir, OffsetDateTime::now_utc().unix_timestamp())
}

fn main() {
    let cmd = std::env::args().nth(1);
    match cmd.as_deref() {
        None | Some("run") => run(),
        #[cfg(unix)]
        Some("supervise") => supervise::run(),
        Some("login") => {
            let cfg = load_cfg(false, None);
            let mut p = make_provider(&cfg);
            if let Err(e) = p.login() {
                die(&format!("login failed: {e:?}"));
            }
        }
        Some("once") => {
            // Collect once and print the snapshot; handy for debugging.
            let cfg = load_cfg(false, None);
            let mut p = make_provider(&cfg);
            let snap = build_snapshot(&cfg, p.collect());
            println!("{}", serde_json::to_string_pretty(&snap).unwrap_or_default());
        }
        Some("version") | Some("--version") => println!("aiscouter-agent {VERSION}"),
        Some(other) => die(&format!("unknown command '{other}' (use: run | supervise | login | once | version)")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiscouter_core::login_lock;

    fn tmpdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sw-agent-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn fresh_lock_pauses_and_stale_lock_is_ignored() {
        let d = tmpdir("lock");
        assert!(!login_in_progress(&d));
        let now = OffsetDateTime::now_utc().unix_timestamp();
        std::fs::write(d.join(login_lock::FILE), login_lock::contents(now - 5, "gateway")).unwrap();
        assert!(login_in_progress(&d), "fresh lock pauses collection");
        std::fs::write(d.join(login_lock::FILE), login_lock::contents(now - 21 * 60, "gateway")).unwrap();
        assert!(!login_in_progress(&d), "stale lock (crashed login) is ignored");
        std::fs::remove_dir_all(&d).ok();
    }

    struct Counting {
        calls: usize,
        result: fn() -> Result<providers::Collected, ProviderError>,
        cred: Option<PathBuf>,
    }

    impl Provider for Counting {
        fn collect(&mut self) -> Result<providers::Collected, ProviderError> {
            self.calls += 1;
            (self.result)()
        }
        fn credential_file(&self) -> Option<PathBuf> {
            self.cred.clone()
        }
    }

    fn cfg() -> Cfg {
        Cfg {
            provider: "claude".into(),
            account_id: "claude-01".into(),
            label: None,
            hub_url: "http://127.0.0.1:9".into(),
            token: "t".into(),
            interval: 300,
            data_dir: PathBuf::from("/nonexistent"),
            instance: None,
        }
    }

    #[test]
    fn failed_post_retries_same_snapshot_without_polling_again() {
        let mut p = Counting { calls: 0, result: || Ok(providers::Collected::default()), cred: None };
        let mut posted: Vec<String> = vec![];
        let mut slept = vec![];
        let c = cycle(
            &cfg(),
            &mut p,
            |s| {
                posted.push(serde_json::to_string(s).unwrap());
                Err(PostError::Retry("connection refused".into()))
            },
            |d| slept.push(d.as_secs()),
        );
        assert_eq!(p.calls, 1, "the vendor is polled once per cycle");
        assert_eq!(slept, vec![10, 20, 40]);
        assert_eq!(posted.len(), 4);
        assert!(posted.iter().all(|x| x == &posted[0]), "the same snapshot is re-sent");
        assert!(c.delivered.is_err());

        // Success on the third attempt stops the retries.
        let mut n = 0;
        let mut slept = vec![];
        let r = deliver(
            || {
                n += 1;
                if n < 3 { Err(PostError::Retry("HTTP 502".into())) } else { Ok(()) }
            },
            |d| slept.push(d.as_secs()),
        );
        assert_eq!((r, slept), (Ok(3), vec![10, 20]));
        // A refused snapshot (4xx) is not retried.
        let mut slept = vec![];
        let r = deliver(|| Err(PostError::Fatal("hub answered HTTP 422".into())), |d| slept.push(d.as_secs()));
        assert!(r.is_err() && slept.is_empty());
        assert_eq!(deliver(|| Ok(()), |_| panic!("no sleep")), Ok(1));
    }

    #[test]
    fn new_credential_is_picked_up_within_3s_without_vendor_calls() {
        let d = tmpdir("fp");
        let cred = d.join(".credentials.json");
        let mut p = Counting { calls: 0, result: || Err(ProviderError::Auth("not logged in".into())), cred: Some(cred.clone()) };
        let c = cycle(&cfg(), &mut p, |_| Ok(()), |_| {});
        assert!(c.not_logged_in);
        let auth_fp = c.auth_fp;
        assert_eq!(auth_fp, Some(None), "no file yet");
        // Simulate the loop with a virtual clock: 300 s interval.
        let t0 = Instant::now();
        let due = t0 + Duration::from_secs(300);
        let mut now = t0;
        let mut checks = 0;
        let lock_dir = d.join("vol");
        std::fs::create_dir_all(&lock_dir).unwrap();
        let picked = loop {
            checks += 1;
            if checks == 4 {
                // A login starts: lock first, then the new credential.
                std::fs::write(lock_dir.join(login_lock::FILE), login_lock::contents(OffsetDateTime::now_utc().unix_timestamp(), "gateway")).unwrap();
                std::fs::write(&cred, r#"{"claudeAiOauth":{}}"#).unwrap();
            }
            if checks == 6 {
                std::fs::remove_file(lock_dir.join(login_lock::FILE)).unwrap();
            }
            let cur = Some(providers::file_fingerprint(&cred));
            match decide(now, due, login_in_progress(&lock_dir), auth_fp, cur) {
                Next::WaitLock => now += Duration::from_secs(RECHECK_SECS),
                Next::Sleep(s) => {
                    assert_eq!(s, Duration::from_secs(3), "local re-check every 3 s");
                    now += s;
                }
                Next::Collect { cred_changed } => break (cred_changed, now - t0),
            }
            assert!(checks < 200);
        };
        assert_eq!(picked, (true, Duration::from_secs(15)), "collected right after the lock went away");
        assert_eq!(p.calls, 1, "no vendor call while waiting");
        // Unchanged file: nothing until the interval is due.
        let fp = Some(providers::file_fingerprint(&cred));
        assert_eq!(decide(t0, due, false, fp, fp), Next::Sleep(Duration::from_secs(3)));
        assert_eq!(decide(due, due, false, fp, fp), Next::Collect { cred_changed: false });
        // Not an auth state: sleep the whole remaining interval.
        assert_eq!(decide(t0, due, false, None, None), Next::Sleep(Duration::from_secs(300)));
        assert_eq!(decide(due, due, true, None, None), Next::WaitLock);
        std::fs::remove_dir_all(&d).ok();
    }
}
