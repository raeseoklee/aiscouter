//! One login session: run the vendor CLI under a pty on the account's volume,
//! stream its output to the hub, feed typed lines to it, report the result.

use crate::hub::{Hub, Job};
use crate::pty;
use crate::text::Forwarder;
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use aiscouter_core::volume::{self, EXPORTED_MARK, MAX_CREDENTIAL};
use aiscouter_core::{login_lock, provider, valid_account_id};
pub use aiscouter_core::volume::credential_name;

pub const LOCK_OWNER: &str = "gateway";
/// Owner of the lock of a login started with `aiscouter-gateway login`.
pub const TERMINAL_OWNER: &str = "terminal";
/// Name prefixes of the private directories of web logins.
const WORK_PREFIX: &str = "aiscouter-login";
const HOME_PREFIX: &str = "aiscouter-home";

#[derive(Debug, Clone)]
pub struct Config {
    pub volumes_dir: PathBuf,
    pub timeout: Duration,
    pub cmd_claude: Vec<String>,
    pub cmd_codex: Vec<String>,
    /// PATH for the child (the rest of the environment is not inherited).
    pub path_env: String,
    /// Where each session's private HOME (also the child's working directory)
    /// is created (mode 0700, random name, removed afterwards).
    pub home: PathBuf,
    /// Where the per-session private config dir is created (mode 0700);
    /// `AISCOUTER_WORK_DIR`. Kept off the system temp dir in the container
    /// because the Codex CLI refuses helper binaries under it.
    pub tmp_dir: PathBuf,
    /// Sessions run at the same time at most (`AISCOUTER_LOGIN_MAX_SESSIONS`).
    pub max_sessions: usize,
    pub cols: u16,
    pub rows: u16,
    /// Minimum time between output posts.
    pub flush_every: Duration,
    /// A prompt without newline is forwarded once unchanged this long.
    pub stable_prompt: Duration,
    pub max_output: usize,
    pub input_wait_secs: u64,
    /// Put in front of the CLI's command line ([`crate::launch`]); empty =
    /// start the CLI directly.
    pub launcher: Vec<String>,
}

impl Config {
    pub fn new(volumes_dir: PathBuf, cmd_claude: Vec<String>, cmd_codex: Vec<String>) -> Self {
        Config {
            volumes_dir,
            timeout: Duration::from_secs(900),
            cmd_claude,
            cmd_codex,
            path_env: "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin".into(),
            home: PathBuf::from("/tmp"),
            tmp_dir: PathBuf::from("/tmp"),
            max_sessions: 4,
            cols: 500,
            rows: 50,
            flush_every: Duration::from_millis(350),
            stable_prompt: Duration::from_millis(700),
            max_output: 256 * 1024,
            input_wait_secs: 2,
            launcher: vec![],
        }
    }
}

/// Default and bounds of `AISCOUTER_LOGIN_MAX_SESSIONS`.
pub const DEFAULT_MAX_SESSIONS: usize = 4;

/// Build the configuration from environment lookups (`get` returns trimmed,
/// non-empty values). Errors name the offending variable.
pub fn config_from_env(raw_get: impl Fn(&str) -> Option<String>) -> Result<Config, String> {
    // Canonical AISCOUTER_* names, falling back to the pre-rename SUBWATCH_* ones.
    let get = |name: &str| aiscouter_core::env::lookup(name, &raw_get);
    let volumes = PathBuf::from(get("AISCOUTER_VOLUMES_DIR").unwrap_or_else(|| "/vol".into()));
    let cmd = |name: &str, default: &str| {
        crate::text::split_cmd(&get(name).unwrap_or_else(|| default.into())).map_err(|e| format!("{name}: {e}"))
    };
    let mut cfg = Config::new(volumes, cmd("AISCOUTER_LOGIN_CMD_CLAUDE", "claude auth login")?, cmd("AISCOUTER_LOGIN_CMD_CODEX", "codex login --device-auth")?);
    let timeout = get("AISCOUTER_LOGIN_TIMEOUT_SECS").and_then(|v| v.parse::<u64>().ok()).unwrap_or(900).clamp(60, 1080);
    cfg.timeout = Duration::from_secs(timeout);
    cfg.max_sessions = get("AISCOUTER_LOGIN_MAX_SESSIONS").and_then(|v| v.parse::<usize>().ok()).unwrap_or(DEFAULT_MAX_SESSIONS).clamp(1, 8);
    if let Some(w) = get("AISCOUTER_WORK_DIR") {
        cfg.tmp_dir = PathBuf::from(w);
    }
    if let Some(p) = get("PATH") {
        cfg.path_env = p;
    }
    Ok(cfg)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub ok: bool,
    pub exit_code: Option<i32>,
    pub message: String,
}

fn fail(msg: impl Into<String>) -> Outcome {
    Outcome { ok: false, exit_code: None, message: msg.into() }
}

/// Lock file in the account volume; removed on drop.
pub struct LockGuard {
    path: PathBuf,
}

impl LockGuard {
    pub fn create(dir: &Path, now: i64) -> std::io::Result<Self> {
        Self::create_for(dir, now, LOCK_OWNER)
    }

    pub fn create_for(dir: &Path, now: i64, owner: &str) -> std::io::Result<Self> {
        let path = dir.join(login_lock::FILE);
        let _ = std::fs::remove_file(&path);
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600).custom_flags(libc::O_NOFOLLOW);
        }
        let mut f = opts.open(&path)?;
        f.write_all(login_lock::contents(now, owner).as_bytes())?;
        Ok(LockGuard { path })
    }
}

impl Drop for LockGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Remove locks a gateway left behind (crash / SIGKILL). There is one gateway,
/// so at startup none of its locks can be live.
pub fn remove_own_stale_locks(volumes_dir: &Path) -> usize {
    let Ok(rd) = std::fs::read_dir(volumes_dir) else { return 0 };
    let mut n = 0;
    for e in rd.flatten() {
        let dir = e.path();
        if !e.file_name().to_str().is_some_and(valid_account_id) || !e.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        if login_lock::read(&dir).is_some_and(|(_, owner)| owner == LOCK_OWNER)
            && std::fs::remove_file(dir.join(login_lock::FILE)).is_ok()
        {
            n += 1;
        }
    }
    n
}

/// Remove private directories of web logins that were interrupted the same way.
/// They can hold a credential the CLI had just written.
pub fn remove_stale_private_dirs(cfg: &Config) -> usize {
    let mut n = 0;
    for (base, prefix) in [(&cfg.tmp_dir, WORK_PREFIX), (&cfg.home, HOME_PREFIX)] {
        for e in std::fs::read_dir(base).into_iter().flatten().flatten() {
            let ours = e.file_name().to_str().and_then(|f| f.strip_prefix(prefix)).is_some_and(|r| r.starts_with('-'));
            if ours && e.file_type().is_ok_and(|t| t.is_dir()) && std::fs::remove_dir_all(e.path()).is_ok() {
                n += 1;
            }
        }
    }
    n
}

/// Private per-session directory (mode 0700, random name); the CLI's config
/// dir or HOME. Removed recursively on drop, whatever the outcome.
pub struct PrivateDir {
    path: PathBuf,
}

impl PrivateDir {
    pub fn create(base: &Path) -> std::io::Result<Self> {
        Self::create_named(base, WORK_PREFIX)
    }

    pub fn create_named(base: &Path, prefix: &str) -> std::io::Result<Self> {
        use std::os::unix::fs::DirBuilderExt;
        for _ in 0..8 {
            let path = base.join(format!("{prefix}-{}", volume::random_hex()?));
            match std::fs::DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => return Ok(PrivateDir { path }),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "no free private directory name"))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for PrivateDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// The CLI wrote a non-empty regular file (not a symlink) at `path`.
pub fn credential_present(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() > 0)
}

/// Copy `src` (in the private dir) to `<dir>/<name>` as opaque bytes, never
/// parsed or logged and never following a path in the volume.
pub fn install_credential(src: &Path, dir: &Path, name: &str) -> std::io::Result<()> {
    let (data, _) = volume::read_regular(src, MAX_CREDENTIAL)?;
    volume::install_file(dir, name, &data, None)
}

/// The account's directory in the accounts volume; created when a login is the
/// first to need it.
fn account_dir(volumes: &Path, id: &str, create: bool) -> Result<PathBuf, String> {
    if !valid_account_id(id) {
        return Err("invalid account id".into());
    }
    volume::account_dir(volumes, id, create).map_err(|e| format!("cannot use the account's directory: {e}"))
}

/// Check the job, find its login command and locate the account volume.
pub(crate) fn prepare<'a>(cfg: &'a Config, job: &Job) -> Result<(PathBuf, &'a [String], &'static str), String> {
    if !valid_account_id(&job.account_id) {
        return Err("invalid account id".into());
    }
    let cmd = match job.provider.as_str() {
        "claude" => &cfg.cmd_claude,
        "codex" => &cfg.cmd_codex,
        p if is_key(p) => return Err("this account has an API key instead of a login: enter it on the page".into()),
        p => return Err(format!("provider '{p}' has no login command")),
    };
    Ok((locate(cfg, job)?, cmd.as_slice(), credential_name(&job.provider).unwrap_or("credentials")))
}

fn is_key(p: &str) -> bool {
    provider::find(p).is_some_and(|p| p.login == provider::Login::Key)
}

/// The account's directory, if a login may write to it now.
fn locate(cfg: &Config, job: &Job) -> Result<PathBuf, String> {
    if !valid_account_id(&job.account_id) {
        return Err("invalid account id".into());
    }
    if cfg.volumes_dir.join(EXPORTED_MARK).exists() {
        return Err("the logins of this installation were exported to another machine; resume collection here first".into());
    }
    if volume::pending_imports(&cfg.volumes_dir).is_ok_and(|p| !p.is_empty()) {
        return Err("an import is in progress; try again in a moment".into());
    }
    let dir = account_dir(&cfg.volumes_dir, &job.account_id, true)?;
    if login_lock::active(&dir, login_lock::now_unix())
        && login_lock::read(&dir).is_some_and(|(_, owner)| owner != LOCK_OWNER)
    {
        return Err("another login (from a terminal) is in progress for this account".into());
    }
    Ok(dir)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    Exited,
    Cancelled,
    TimedOut,
    Stopped,
    /// A helper thread could not be created.
    NoThread,
}

/// Posts output chunks in order; a failed post is retried with the next one.
struct Sender<'a> {
    hub: &'a dyn Hub,
    sid: &'a str,
    seq: u64,
    pending: Option<String>,
}

impl Sender<'_> {
    fn send(&mut self, text: Option<String>) {
        let body = match (self.pending.take(), text) {
            (Some(mut p), Some(t)) => {
                p.push_str(&t);
                p
            }
            (Some(p), None) => p,
            (None, Some(t)) => t,
            (None, None) => return,
        };
        match self.hub.post_output(self.sid, self.seq + 1, &body) {
            Ok(()) => self.seq += 1,
            Err(_) => self.pending = Some(body),
        }
    }
}

/// Run one session to the end and report it to the hub (`finish`). `stop` is
/// set when the gateway itself is shutting down.
pub fn run(hub: &dyn Hub, cfg: &Config, job: &Job, stop: &AtomicBool) -> Outcome {
    if is_key(&job.provider) {
        let out = take_key(hub, cfg, job, stop).unwrap_or_else(fail);
        return report(hub, &job.session_id, out);
    }
    match prepare(cfg, job) {
        Ok((dir, argv, cred)) => run_cli(hub, cfg, job, &dir, argv, cred, stop),
        Err(m) => report(hub, &job.session_id, fail(m)),
    }
}

/// An account with an API key: no command runs, the first line typed is the
/// key. It goes into the account's directory and nowhere else: not into the
/// output, a message or a log. Whether it works shows with the next poll.
fn take_key(hub: &dyn Hub, cfg: &Config, job: &Job, stop: &AtomicBool) -> Result<Outcome, String> {
    let def = provider::find(&job.provider).ok_or("unknown provider")?;
    let name = def.credential.ok_or("unknown provider")?;
    if def.needs_url && job.base_url.is_none() {
        return Err(format!("the address of {} is not set", def.name));
    }
    let dir = locate(cfg, job)?;
    let _lock = LockGuard::create(&dir, login_lock::now_unix()).map_err(|e| format!("cannot write to the account volume ({})", e.kind()))?;
    let started = Instant::now();
    let line = loop {
        if stop.load(Ordering::Relaxed) {
            return Err("the login gateway is shutting down".into());
        }
        if started.elapsed() >= cfg.timeout {
            return Err("no key was entered in time".into());
        }
        match hub.poll_input(&job.session_id, cfg.input_wait_secs) {
            Ok(i) if i.cancel => return Err("cancelled".into()),
            Ok(i) => {
                if let Some(l) = i.lines.into_iter().next() {
                    break l;
                }
            }
            Err(_) => std::thread::sleep(Duration::from_secs(1)),
        }
    };
    let key = provider::clean_key(&line).ok_or("this does not look like an API key")?;
    let mut v = serde_json::json!({ "key": key });
    if let Some(u) = job.base_url.as_ref().filter(|_| def.needs_url) {
        v["base_url"] = serde_json::json!(u);
    }
    volume::install_file(&dir, name, v.to_string().as_bytes(), None).map_err(|e| format!("cannot save the key ({})", e.kind()))?;
    Ok(Outcome { ok: true, exit_code: None, message: "the key was saved".into() })
}

/// POST `finish` (a few retries) and hand the outcome back.
fn report(hub: &dyn Hub, sid: &str, out: Outcome) -> Outcome {
    for i in 0..5 {
        if hub.finish(sid, out.ok, out.exit_code, &out.message).is_ok() {
            break;
        }
        if i < 4 {
            std::thread::sleep(Duration::from_secs(1));
        }
    }
    out
}

/// The CLI's whole environment; nothing is inherited.
pub(crate) fn child_env(cfg: &Config, home: &str, config_dir: &str) -> Vec<(String, String)> {
    [
        ("PATH", cfg.path_env.as_str()),
        ("HOME", home),
        ("TERM", "xterm-256color"),
        ("NO_COLOR", "1"),
        ("BROWSER", "/bin/false"),
        ("LANG", "C.UTF-8"),
        ("CLAUDE_CONFIG_DIR", config_dir),
        ("CODEX_HOME", config_dir),
    ]
    .iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect()
}

fn run_cli(hub: &dyn Hub, cfg: &Config, job: &Job, dir: &Path, argv: &[String], cred: &str, stop: &AtomicBool) -> Outcome {
    let started = Instant::now();
    let lock = match LockGuard::create(dir, login_lock::now_unix()) {
        Ok(l) => l,
        Err(e) => {
            return report(
                hub,
                &job.session_id,
                fail(format!("cannot write to the account volume ({}); it must be writable by uid 65534", e.kind())),
            )
        }
    };
    // The CLI never sees the account volume: it works in a private dir that is
    // deleted afterwards, and only the credential file is copied over.
    let private = match PrivateDir::create(&cfg.tmp_dir) {
        Ok(p) => p,
        Err(e) => {
            drop(lock);
            return report(hub, &job.session_id, fail(format!("cannot create a private directory ({})", e.kind())));
        }
    };
    // Each session also gets its own HOME, so concurrent CLIs never share
    // files there.
    let home_dir = match PrivateDir::create_named(&cfg.home, HOME_PREFIX) {
        Ok(p) => p,
        Err(e) => {
            drop(private);
            drop(lock);
            return report(hub, &job.session_id, fail(format!("cannot create a private home directory ({})", e.kind())));
        }
    };
    let dir_s = private.path().to_string_lossy().to_string();
    let home = home_dir.path().to_string_lossy().to_string();
    let env = child_env(cfg, &home, &dir_s);
    let argv: Vec<String> = cfg.launcher.iter().chain(argv).cloned().collect();

    let mut pc = match pty::spawn(&argv, &env, home_dir.path(), cfg.cols, cfg.rows) {
        Ok(p) => p,
        Err(e) => {
            drop(home_dir);
            drop(private);
            drop(lock);
            let msg = format!("cannot start the login command '{}': {}", argv.first().map_or("", |s| s.as_str()), e.kind());
            return report(hub, &job.session_id, fail(msg));
        }
    };
    let pid = pc.child.id();
    let (Ok(reader), Ok(mut writer)) = (pc.master.try_clone(), pc.master.try_clone()) else {
        pty::kill_group(pid, libc::SIGKILL);
        let _ = pc.child.wait();
        drop(home_dir);
        drop(private);
        drop(lock);
        return report(hub, &job.session_id, fail("cannot set up the terminal"));
    };

    let done = AtomicBool::new(false);
    let cancel = AtomicBool::new(false);
    let (data_tx, data_rx) = mpsc::channel::<Vec<u8>>();
    let (mask_tx, mask_rx) = mpsc::channel::<String>();
    let sid = job.session_id.as_str();
    let mut fwd = Forwarder::new(cfg.max_output);
    let mut tx = Sender { hub, sid, seq: 0, pending: None };
    let mut end = End::Exited;
    let mut status: Option<std::process::ExitStatus> = None;

    let out = std::thread::scope(|s| {
        let done_r = &done;
        // Builder::spawn_scoped returns an error instead of panicking when the
        // OS cannot create a thread (a panic would abort every session).
        let reader_t = std::thread::Builder::new().name("pty-reader".into()).spawn_scoped(s, move || {
            let mut reader = reader;
            let fd = reader.as_raw_fd();
            let mut buf = [0u8; 8192];
            while !done_r.load(Ordering::Relaxed) {
                if !pty::wait_readable(fd, 100) {
                    continue;
                }
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        if data_tx.send(buf[..n].to_vec()).is_err() {
                            break;
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break, // EIO: the child side is closed
                }
            }
        });
        let (done_i, cancel_i) = (&done, &cancel);
        let input_t = std::thread::Builder::new().name("hub-input".into()).spawn_scoped(s, move || {
            while !done_i.load(Ordering::Relaxed) {
                match hub.poll_input(sid, cfg.input_wait_secs) {
                    Ok(inp) => {
                        for l in inp.lines {
                            // Register the mask before the CLI can echo the line.
                            let _ = mask_tx.send(l.clone());
                            let mut b = l.into_bytes();
                            b.push(b'\r');
                            let _ = writer.write_all(&b);
                        }
                        if inp.cancel {
                            cancel_i.store(true, Ordering::Relaxed);
                        }
                    }
                    Err(_) => {
                        for _ in 0..10 {
                            if done_i.load(Ordering::Relaxed) {
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(100));
                        }
                    }
                }
            }
        });

        if reader_t.is_err() || input_t.is_err() {
            // Without both helpers the session cannot work: stop the child.
            end = End::NoThread;
            status = Some(terminate(&mut pc.child, pid));
        }
        let mut last_post = Instant::now().checked_sub(cfg.flush_every).unwrap_or_else(Instant::now);
        let mut reader_done = false;
        let mut exited_at: Option<Instant> = if end == End::NoThread { Some(Instant::now()) } else { None };
        loop {
            let got = data_rx.recv_timeout(Duration::from_millis(50));
            let now = Instant::now();
            while let Ok(m) = mask_rx.try_recv() {
                fwd.add_mask(&m);
            }
            match got {
                Ok(d) => {
                    fwd.feed(&d, now);
                    while let Ok(d) = data_rx.try_recv() {
                        fwd.feed(&d, now);
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => reader_done = true,
            }
            if now.duration_since(last_post) >= cfg.flush_every {
                let t = fwd.take(now, cfg.stable_prompt);
                if t.is_some() || tx.pending.is_some() {
                    tx.send(t);
                    last_post = now;
                }
            }
            if status.is_none() {
                if let Ok(Some(st)) = pc.child.try_wait() {
                    status = Some(st);
                    exited_at = Some(now);
                }
            }
            if let Some(at) = exited_at {
                // Drain what the child wrote before exiting, briefly.
                if reader_done || end == End::NoThread || now.duration_since(at) > Duration::from_secs(1) {
                    break;
                }
                continue;
            }
            let why = if stop.load(Ordering::Relaxed) {
                Some(End::Stopped)
            } else if cancel.load(Ordering::Relaxed) {
                Some(End::Cancelled)
            } else if started.elapsed() >= cfg.timeout {
                Some(End::TimedOut)
            } else {
                None
            };
            if let Some(w) = why {
                end = w;
                status = Some(terminate(&mut pc.child, pid));
                exited_at = Some(Instant::now());
            }
        }
        // Stragglers in the child's process group do not outlive the session.
        pty::kill_group(pid, libc::SIGKILL);
        done.store(true, Ordering::Relaxed);
        let now = Instant::now();
        while let Ok(d) = data_rx.try_recv() {
            fwd.feed(&d, now);
        }
        let t = fwd.finish(now);
        tx.send(t);
        if tx.pending.is_some() {
            tx.send(None);
        }
        // Report before the input thread's long-poll returns (joined at the
        // end of the scope), so the dashboard sees the result at once.
        let code = status.and_then(|s| s.code());
        let cred_state = if end == End::Exited && code == Some(0) {
            if !credential_present(&private.path().join(cred)) {
                Cred::Missing
            } else {
                // Not created again: if it is gone, the account was deleted.
                match account_dir(&cfg.volumes_dir, &job.account_id, false)
                    .and_then(|d| install_credential(&private.path().join(cred), &d, cred).map_err(|e| e.kind().to_string()))
                {
                    Ok(()) => Cred::Stored,
                    Err(_) => Cred::StoreFailed,
                }
            }
        } else {
            Cred::Missing
        };
        drop(home_dir);
        drop(private);
        drop(lock);
        report(hub, sid, outcome(end, code, cred_state, cfg.timeout))
    });
    drop(pc);
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cred {
    Stored,
    Missing,
    StoreFailed,
}

fn outcome(end: End, code: Option<i32>, cred: Cred, timeout: Duration) -> Outcome {
    match end {
        End::Cancelled => Outcome { ok: false, exit_code: code, message: "cancelled".into() },
        End::Stopped => Outcome { ok: false, exit_code: code, message: "the login gateway is shutting down".into() },
        End::NoThread => Outcome { ok: false, exit_code: code, message: "the login gateway could not start a thread for the session".into() },
        End::TimedOut => Outcome {
            ok: false,
            exit_code: code,
            message: format!("timed out after {} s; the login command was stopped", timeout.as_secs()),
        },
        End::Exited if code == Some(0) && cred == Cred::Stored => {
            Outcome { ok: true, exit_code: code, message: "logged in: the credential file was written".into() }
        }
        End::Exited if code == Some(0) && cred == Cred::StoreFailed => Outcome {
            ok: false,
            exit_code: code,
            message: "the login succeeded but the credential file could not be stored in the account volume".into(),
        },
        End::Exited if code == Some(0) => Outcome {
            ok: false,
            exit_code: code,
            message: "the login command finished but did not write a new credential file".into(),
        },
        End::Exited => Outcome {
            ok: false,
            exit_code: code,
            message: match code {
                Some(c) => format!("the login command exited with code {c}"),
                None => "the login command was killed by a signal".into(),
            },
        },
    }
}

/// SIGTERM the child's process group, then SIGKILL after 3 s.
fn terminate(child: &mut std::process::Child, pid: u32) -> std::process::ExitStatus {
    pty::kill_group(pid, libc::SIGTERM);
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end {
        if let Ok(Some(st)) = child.try_wait() {
            return st;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    pty::kill_group(pid, libc::SIGKILL);
    let _ = child.kill();
    child.wait().unwrap_or_else(|_| std::os::unix::process::ExitStatusExt::from_raw(9))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sw-gw-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn lock_lifecycle() {
        let d = tmpdir("lock");
        let now = login_lock::now_unix();
        {
            let _g = LockGuard::create(&d, now).unwrap();
            assert!(login_lock::active(&d, now));
            assert_eq!(login_lock::read(&d).unwrap(), (now, LOCK_OWNER.to_string()));
        }
        assert!(!d.join(login_lock::FILE).exists(), "removed on drop");
        // Leftover gateway lock is cleaned at startup; a script lock is not.
        let acct = d.join("claude-01");
        std::fs::create_dir_all(&acct).unwrap();
        std::fs::write(acct.join(login_lock::FILE), login_lock::contents(now, LOCK_OWNER)).unwrap();
        let other = d.join("codex-01");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join(login_lock::FILE), login_lock::contents(now, "script")).unwrap();
        assert_eq!(remove_own_stale_locks(&d), 1);
        assert!(!acct.join(login_lock::FILE).exists());
        assert!(other.join(login_lock::FILE).exists());
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn prepare_checks() {
        let d = tmpdir("prep");
        let cfg = Config::new(d.clone(), vec!["true".into()], vec!["true".into()]);
        let job = |id: &str, p: &str| Job { session_id: "s".into(), account_id: id.into(), provider: p.into(), base_url: None };
        assert!(prepare(&cfg, &job("../etc", "claude")).unwrap_err().contains("invalid account id"));
        assert!(prepare(&cfg, &job("..", "claude")).unwrap_err().contains("invalid account id"));
        assert!(prepare(&cfg, &job(".", "claude")).unwrap_err().contains("invalid account id"));
        assert!(prepare(&cfg, &job("claude-01", "mock")).unwrap_err().contains("no login command"));
        assert!(!d.join("claude-01").exists());
        assert_eq!(prepare(&cfg, &job("claude-01", "claude")).unwrap().2, ".credentials.json");
        std::fs::write(d.join("claude-01").join(login_lock::FILE), login_lock::contents(login_lock::now_unix(), TERMINAL_OWNER)).unwrap();
        assert!(prepare(&cfg, &job("claude-01", "claude")).unwrap_err().contains("from a terminal"));
        assert!(d.join("claude-01").is_dir(), "a missing directory is created");
        std::fs::write(d.join(EXPORTED_MARK), "").unwrap();
        assert!(prepare(&cfg, &job("claude-02", "claude")).unwrap_err().contains("exported"));
        assert!(!d.join("claude-02").exists());
        std::fs::remove_file(d.join(EXPORTED_MARK)).unwrap();
        std::fs::create_dir(d.join(".import-x")).unwrap();
        assert!(prepare(&cfg, &job("claude-02", "claude")).unwrap_err().contains("import"));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn credential_present_and_install() {
        use std::os::unix::fs::PermissionsExt;
        let d = tmpdir("cred");
        let p = d.join("auth.json");
        assert!(!credential_present(&p));
        std::fs::write(&p, "").unwrap();
        assert!(!credential_present(&p), "empty file does not count");
        std::os::unix::fs::symlink(&p, d.join("link.json")).unwrap();
        std::fs::write(&p, "{}").unwrap();
        assert!(credential_present(&p));
        assert!(!credential_present(&d.join("link.json")), "a symlink does not count");

        let vol = d.join("vol");
        std::fs::create_dir_all(&vol).unwrap();
        install_credential(&p, &vol, "auth.json").unwrap();
        assert_eq!(std::fs::read_to_string(vol.join("auth.json")).unwrap(), "{}");
        let mode = std::fs::metadata(vol.join("auth.json")).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let leftovers: Vec<_> = std::fs::read_dir(&vol).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(leftovers.len(), 1, "no temp file left: {leftovers:?}");
        // A symlink as the source is refused.
        assert!(install_credential(&d.join("link.json"), &vol, "x.json").is_err());
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn private_dir_is_0700_and_removed() {
        use std::os::unix::fs::PermissionsExt;
        let d = tmpdir("priv");
        let p = PrivateDir::create(&d).unwrap();
        let path = p.path().to_path_buf();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o700);
        std::fs::write(path.join("f"), "x").unwrap();
        std::os::unix::fs::symlink("/etc", path.join("l")).unwrap();
        let q = PrivateDir::create(&d).unwrap();
        assert_ne!(q.path(), path);
        drop(p);
        assert!(!path.exists());
        assert!(std::path::Path::new("/etc").exists(), "symlink targets are not followed");
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn interrupted_private_dirs_are_removed_at_start() {
        let d = tmpdir("stale");
        let mut cfg = Config::new(d.join("vol"), vec![], vec![]);
        cfg.home = d.join("home");
        cfg.tmp_dir = d.join("work");
        for p in ["home/aiscouter-home-1", "work/aiscouter-login-2", "work/aiscouter-terminal-3", "work/other"] {
            std::fs::create_dir_all(d.join(p)).unwrap();
            std::fs::write(d.join(p).join("auth.json"), "x").unwrap();
        }
        assert_eq!(remove_stale_private_dirs(&cfg), 2);
        assert!(!d.join("home/aiscouter-home-1").exists() && !d.join("work/aiscouter-login-2").exists());
        assert!(d.join("work/aiscouter-terminal-3").exists() && d.join("work/other").exists(), "only its own");
        std::fs::remove_dir_all(&d).ok();
    }
}
