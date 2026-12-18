//! `aiscouter-agent supervise`: the main process of the worker container. It
//! follows the account list of the hub and runs one collector process per
//! enabled account, plus the login gateway. Every child restarts on its own
//! with a growing pause; none of them can affect another. In the container it
//! is PID 1, so it also reaps processes that lost their parent.

use crate::log;
use aiscouter_core::volume::{self, FileLock, Mode, COLLECTOR_LOCK, EXPORTED_MARK, IMPORT_LOCK, WORKERS_LOCK};
use aiscouter_core::{env::var, login_lock, process, valid_account_id, CollectorReport, Desired, WorkerReport, PAUSED_EXPORTED};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// A stopping child is killed after this long. A collector that is refreshing
/// a token and a gateway with running logins need a moment; all others end at once.
const STOP_GRACE: Duration = Duration::from_secs(25);
const MAX_BACKOFF: Duration = Duration::from_secs(300);
/// A child that ran this long before it ended starts over with a short pause.
const HEALTHY: Duration = Duration::from_secs(600);
/// First polls are spread over at most this long.
const SPREAD_SECS: usize = 30;
const DELETE_RETRY: Duration = Duration::from_secs(5);
const HEARTBEAT: Duration = Duration::from_secs(20);
const TICK: Duration = Duration::from_millis(100);
/// Last account list, used while the hub is unreachable.
const LIST_FILE: &str = ".desired.json";

static STOP: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unit {
    Account { id: String, provider: String },
    Gateway,
}

impl Unit {
    /// Key in the process table; the gateway's is not a valid account id.
    fn key(&self) -> &str {
        match self {
            Unit::Account { id, .. } => id,
            Unit::Gateway => "login gateway",
        }
    }
}

pub trait Proc {
    fn pid(&self) -> u32;
    /// `Some(reason)` once the process ended (and was reaped).
    fn ended(&mut self) -> Option<String>;
    fn term(&mut self);
    fn kill(&mut self);
}

pub trait Spawner {
    fn spawn(&mut self, unit: &Unit, first_poll_secs: usize) -> io::Result<Box<dyn Proc>>;
}

/// 1, 2, 4, ... seconds, at most five minutes.
fn backoff(fails: u32) -> Duration {
    Duration::from_secs(1u64 << fails.saturating_sub(1).min(20)).min(MAX_BACKOFF)
}

struct Slot {
    unit: Unit,
    wanted: bool,
    first_poll: usize,
    proc: Option<Box<dyn Proc>>,
    started: Instant,
    stopping: Option<Instant>,
    restart_at: Instant,
    fails: u32,
    restarts: u32,
    error: Option<String>,
}

impl Slot {
    fn new(unit: Unit, first_poll: usize, now: Instant) -> Slot {
        Slot { unit, wanted: true, first_poll, proc: None, started: now, stopping: None, restart_at: now, fails: 0, restarts: 0, error: None }
    }

    fn failed(&mut self, why: String, ran: Duration, now: Instant) {
        self.fails = if ran >= HEALTHY { 1 } else { self.fails + 1 };
        let pause = backoff(self.fails);
        log(&format!("{}: {why}; restarting in {}s", self.unit.key(), pause.as_secs()));
        self.error = Some(why);
        self.restart_at = now + pause;
        self.restarts += 1;
        self.first_poll = 0;
    }

    fn state(&self) -> &'static str {
        match &self.proc {
            Some(_) if self.stopping.is_some() => "stopping",
            Some(_) => "running",
            None => "backoff",
        }
    }
}

pub struct Supervisor<S: Spawner> {
    base: PathBuf,
    spawner: S,
    slots: BTreeMap<String, Slot>,
    /// Requested deletions with the time of the next attempt and the last problem.
    deletes: BTreeMap<String, (Instant, Option<String>)>,
    /// Removed here, not yet confirmed to the hub.
    deleted: BTreeSet<String>,
    revision: i64,
    started: bool,
    instance: Option<String>,
    /// An interrupted import that was undone here, not yet confirmed to the hub.
    undone_import: Option<String>,
}

impl<S: Spawner> Supervisor<S> {
    pub fn new(base: &Path, spawner: S) -> Self {
        Supervisor { base: base.into(), spawner, slots: BTreeMap::new(), deletes: BTreeMap::new(), deleted: BTreeSet::new(), revision: 0, started: false, instance: None, undone_import: None }
    }

    pub fn start_gateway(&mut self, now: Instant) {
        self.slots.insert(Unit::Gateway.key().into(), Slot::new(Unit::Gateway, 0, now));
    }

    /// Take over a new account list. Accounts that are missing from it are
    /// stopped; a directory is removed only for an explicit deletion.
    pub fn apply(&mut self, d: &Desired, paused: bool, now: Instant) {
        self.revision = d.revision;
        let want: BTreeMap<&str, &str> = d
            .accounts
            .iter()
            .filter(|a| !paused && a.enabled && valid_account_id(&a.account_id))
            .map(|a| (a.account_id.as_str(), a.provider.as_str()))
            .collect();
        for (key, s) in self.slots.iter_mut().filter(|(_, s)| s.unit != Unit::Gateway) {
            s.wanted = want.contains_key(key.as_str());
        }
        let new: Vec<_> = want.iter().filter(|(id, _)| !self.slots.contains_key(**id)).collect();
        let spread = if self.started { new.len().min(SPREAD_SECS) } else { SPREAD_SECS };
        for (i, (id, provider)) in new.iter().enumerate() {
            let unit = Unit::Account { id: id.to_string(), provider: provider.to_string() };
            self.slots.insert(id.to_string(), Slot::new(unit, spread * i / new.len(), now));
        }
        self.started = true;
        // A deletion the hub does not ask for any more is not carried out (it
        // replaced its account list, for example by an import).
        self.deletes.retain(|id, _| d.delete.contains(id));
        self.deleted.retain(|id| d.delete.contains(id));
        for id in d.delete.iter().filter(|id| valid_account_id(id) && !want.contains_key(id.as_str())) {
            if !self.deleted.contains(id) {
                self.deletes.entry(id.clone()).or_insert((now, None));
            }
        }
    }

    /// One step of supervision; never blocks for long.
    pub fn tick(&mut self, now: Instant) {
        for s in self.slots.values_mut() {
            if let Some(why) = s.proc.as_mut().and_then(|p| p.ended()) {
                s.proc = None;
                if s.stopping.take().is_none() && s.wanted {
                    s.failed(why, now.duration_since(s.started), now);
                }
            }
            if let Some(p) = &mut s.proc {
                match s.stopping {
                    None if !s.wanted => {
                        p.term();
                        s.stopping = Some(now);
                    }
                    Some(t) if now.duration_since(t) >= STOP_GRACE => p.kill(),
                    _ => {}
                }
            } else if s.wanted && now >= s.restart_at {
                // Only one process per account: a new one starts after the
                // old one was reaped above.
                let made = match &s.unit {
                    Unit::Account { id, .. } => volume::account_dir(&self.base, id, true).map(|_| ()),
                    Unit::Gateway => Ok(()),
                };
                match made.and_then(|()| self.spawner.spawn(&s.unit, s.first_poll)) {
                    Ok(p) => {
                        s.proc = Some(p);
                        s.started = now;
                        s.first_poll = 0;
                    }
                    Err(e) => s.failed(format!("cannot start: {e}"), Duration::ZERO, now),
                }
            }
            if s.fails > 0 && s.proc.is_some() && now.duration_since(s.started) >= HEALTHY {
                s.fails = 0;
                s.error = None;
            }
        }
        self.slots.retain(|_, s| s.wanted || s.proc.is_some());
        self.delete_dirs(now);
    }

    fn delete_dirs(&mut self, now: Instant) {
        let due: Vec<String> = self.deletes.iter().filter(|(id, (at, _))| now >= *at && !self.slots.contains_key(*id)).map(|(id, _)| id.clone()).collect();
        for id in due {
            match self.delete_dir(&id) {
                Ok(()) => {
                    log(&format!("{id}: saved login removed"));
                    self.deletes.remove(&id);
                    self.deleted.insert(id);
                }
                Err(e) => {
                    let first = self.deletes.get(&id).is_none_or(|d| d.1.as_deref() != Some(&e));
                    if first {
                        log(&format!("{id}: cannot remove the saved login yet: {e}"));
                    }
                    self.deletes.insert(id, (now + DELETE_RETRY, Some(e)));
                }
            }
        }
    }

    fn delete_dir(&self, id: &str) -> Result<(), String> {
        // Not while the export tool reads the logins, nor while a login writes one.
        let _lock = FileLock::try_take(&self.base.join(WORKERS_LOCK), Mode::Shared).map_err(|e| e.to_string())?.ok_or("an export or import is running")?;
        if !volume::pending_imports(&self.base).map_err(|e| e.to_string())?.is_empty() {
            return Err("an interrupted import has to be repaired first".into());
        }
        if volume::account_dir(&self.base, id, false).is_ok_and(|d| login_lock::active(&d, login_lock::now_unix())) {
            return Err("a login is in progress".into());
        }
        volume::remove_account_dir(&self.base, id).map_err(|e| e.to_string())
    }

    pub fn report(&self) -> CollectorReport {
        let w = |id: &str, state: &str, restarts, error: &Option<String>| WorkerReport { account_id: id.into(), state: state.into(), restarts, error: error.clone() };
        let mut workers: Vec<_> = self.slots.iter().filter(|(_, s)| s.unit != Unit::Gateway).map(|(id, s)| w(id, s.state(), s.restarts, &s.error)).collect();
        workers.extend(self.deletes.iter().filter(|(_, (_, e))| e.is_some()).map(|(id, (_, e))| w(id, "error", 0, e)));
        CollectorReport { revision: self.revision, workers, deleted: self.deleted.iter().cloned().collect(), instance: self.instance.clone(), undone_import: self.undone_import.clone(), part: 0, parts: 0 }
    }

    pub fn pids(&self) -> Vec<u32> {
        self.slots.values().filter_map(|s| s.proc.as_ref().map(|p| p.pid())).collect()
    }

    /// The hub received this report.
    pub fn confirmed(&mut self, r: &CollectorReport) {
        for id in &r.deleted {
            self.deleted.remove(id);
        }
        if self.undone_import == r.undone_import {
            self.undone_import = None;
        }
    }

    pub fn stop_all(&mut self) {
        for s in self.slots.values_mut() {
            s.wanted = false;
        }
        self.deletes.clear();
    }

    pub fn idle(&self) -> bool {
        self.slots.is_empty()
    }
}

// ---- real processes --------------------------------------------------------

struct OsProc {
    /// Holds the write end of the child's stdin: it closes when this process
    /// dies in any way, and the child then ends too.
    child: Child,
}

impl Proc for OsProc {
    fn pid(&self) -> u32 {
        self.child.id()
    }
    fn ended(&mut self) -> Option<String> {
        match self.child.try_wait() {
            Ok(Some(st)) => Some(format!("ended unexpectedly ({st})")),
            Ok(None) => None,
            Err(e) => Some(format!("lost: {e}")),
        }
    }
    fn term(&mut self) {
        // SAFETY: the child has not been reaped, so the pid is still its own.
        unsafe { libc::kill(self.child.id() as libc::pid_t, libc::SIGTERM) };
    }
    fn kill(&mut self) {
        let _ = self.child.kill();
    }
}

struct OsSpawner {
    exe: PathBuf,
    gateway_exe: PathBuf,
    base: PathBuf,
    hub_url: String,
    token: String,
    gateway_token: String,
    instance: String,
}

impl Spawner for OsSpawner {
    fn spawn(&mut self, unit: &Unit, first_poll_secs: usize) -> io::Result<Box<dyn Proc>> {
        let mut cmd = match unit {
            Unit::Account { .. } => Command::new(&self.exe),
            Unit::Gateway => Command::new(&self.gateway_exe),
        };
        // Built from nothing. Each child gets only its own secret, and not in
        // the environment: that stays readable in /proc until the child has
        // made itself non-dumpable.
        let secret = match unit {
            Unit::Account { .. } => &self.token,
            Unit::Gateway => &self.gateway_token,
        };
        cmd.env_clear().env(process::SUPERVISED, "1").env("AISCOUTER_HUB_URL", &self.hub_url);
        let pass: &[&str] = match unit {
            Unit::Account { id, provider } => {
                cmd.arg("run")
                    .env("AISCOUTER_ACCOUNT_ID", id)
                    .env("AISCOUTER_PROVIDER", provider)
                    .env("AISCOUTER_DATA_DIR", self.base.join(id))
                    .env("AISCOUTER_INSTANCE", &self.instance)
                    .env("AISCOUTER_WORKERS_LOCK", self.base.join(WORKERS_LOCK))
                    .env("AISCOUTER_FIRST_POLL_SECS", first_poll_secs.to_string());
                &["AISCOUTER_INTERVAL_SECS", "AISCOUTER_USER_AGENT"]
            }
            Unit::Gateway => {
                cmd.env("AISCOUTER_VOLUMES_DIR", &self.base);
                if let Some(p) = std::env::var_os("PATH") {
                    cmd.env("PATH", p);
                }
                &["AISCOUTER_LOGIN_TIMEOUT_SECS", "AISCOUTER_LOGIN_MAX_SESSIONS", "AISCOUTER_WORK_DIR", "AISCOUTER_LOGIN_CMD_CLAUDE", "AISCOUTER_LOGIN_CMD_CODEX"]
            }
        };
        #[cfg(feature = "fake-vendor")]
        if let Some(v) = std::env::var_os("AISCOUTER_FAKE_VENDOR") {
            cmd.env("AISCOUTER_FAKE_VENDOR", v);
        }
        for name in pass {
            if let Some(v) = var(name) {
                cmd.env(name, v);
            }
        }
        let mut child = cmd.stdin(Stdio::piped()).spawn()?;
        // Fits into the pipe's buffer: never blocks. If it fails the child has
        // died already, which the next tick notices.
        if let Some(pipe) = &mut child.stdin {
            let _ = pipe.write_all(format!("{secret}\n").as_bytes());
        }
        Ok(Box::new(OsProc { child }))
    }
}

// ---- talking to the hub ----------------------------------------------------

struct Hub {
    url: String,
    token: String,
    agent: ureq::Agent,
}

impl Hub {
    fn new(url: &str, token: &str, timeout_secs: u64) -> Hub {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let agent = ureq::Agent::config_builder().max_redirects(0).timeout_global(Some(Duration::from_secs(timeout_secs))).http_status_as_error(false).build().into();
        Hub { url: url.trim_end_matches('/').into(), token: token.into(), agent }
    }

    /// `Ok(None)` = nothing new.
    fn desired(&self, rev: Option<i64>, wait: u64) -> Result<Option<Desired>, String> {
        let rev = rev.map(|r| format!("&rev={r}")).unwrap_or_default();
        let mut r = self
            .agent
            .get(format!("{}/api/v1/collector/desired?wait={wait}{rev}", self.url))
            .header("Authorization", format!("Bearer {}", self.token))
            .call()
            .map_err(|e| format!("hub unreachable: {e}"))?;
        match r.status().as_u16() {
            204 => Ok(None),
            200 => {
                let b = r.body_mut().with_config().limit(1 << 20).read_to_vec().map_err(|e| format!("hub unreachable: {e}"))?;
                serde_json::from_slice(&b).map(Some).map_err(|_| "the hub sent an invalid account list".into())
            }
            401 => Err("the hub rejected the token (check AISCOUTER_TOKEN)".into()),
            s => Err(format!("the hub answered HTTP {s}")),
        }
    }

    fn report(&self, r: &CollectorReport) -> bool {
        self.agent
            .post(format!("{}/api/v1/collector/report", self.url))
            .header("Authorization", format!("Bearer {}", self.token))
            .header("Content-Type", "application/json")
            .send(serde_json::to_string(r).unwrap_or_default())
            .is_ok_and(|r| r.status().is_success())
    }
}

enum Msg {
    List(Desired),
    /// The hub did not answer (sent once per outage).
    NoHub,
    /// This report, with news in it, reached the hub.
    Reported(CollectorReport),
}

fn follow(hub: &Hub, tx: &mpsc::Sender<Msg>) {
    let (mut rev, mut down, mut pause) = (None, false, 1u64);
    loop {
        // After an outage ask for the list at once instead of waiting.
        match hub.desired(rev, if rev.is_none() { 0 } else { 25 }) {
            Ok(d) => {
                if down {
                    log("hub reachable again");
                }
                (down, pause) = (false, 1);
                if let Some(d) = d {
                    rev = Some(d.revision);
                    let _ = tx.send(Msg::List(d));
                }
            }
            Err(e) => {
                if !down {
                    log(&format!("{e}; the workers go on with the last known list"));
                    let _ = tx.send(Msg::NoHub);
                }
                // It may be another hub, or the same one with other settings:
                // ask for the whole list again, whatever its revision is.
                (down, rev) = (true, None);
                std::thread::sleep(Duration::from_secs(pause));
                pause = (pause * 2).min(5);
            }
        }
    }
}

/// The newest report, sent on change and as a heartbeat.
type Outbox = Arc<(Mutex<CollectorReport>, Condvar)>;

fn send_reports(hub: &Hub, outbox: &Outbox, tx: &mpsc::Sender<Msg>) {
    let mut last: Option<CollectorReport> = None;
    loop {
        let r = {
            let g = outbox.0.lock().unwrap_or_else(|e| e.into_inner());
            let same = |r: &mut CollectorReport| last.as_ref() == Some(r);
            outbox.1.wait_timeout_while(g, HEARTBEAT, same).unwrap_or_else(|e| e.into_inner()).0.clone()
        };
        // Each part that arrived counts, also if a later one does not.
        let arrived = r.split().into_iter().all(|p| {
            let ok = hub.report(&p);
            if ok && (!p.deleted.is_empty() || p.undone_import.is_some()) {
                let _ = tx.send(Msg::Reported(p));
            }
            ok
        });
        if arrived {
            last = Some(r);
        } else {
            std::thread::sleep(Duration::from_secs(2));
        }
    }
}

// ---- files next to the accounts --------------------------------------------

fn save_list(base: &Path, d: &Desired) {
    if let Err(e) = serde_json::to_vec(d).map_err(io::Error::other).and_then(|j| volume::install_file(base, LIST_FILE, &j, None)) {
        log(&format!("cannot save the account list: {e}"));
    }
}

fn load_list(base: &Path) -> Option<Desired> {
    let (j, _) = volume::read_regular(&base.join(LIST_FILE), 1 << 20).ok()?;
    let mut d: Desired = serde_json::from_slice(&j).ok()?;
    // Deletions are carried out only on the hub's live word.
    d.delete.clear();
    Some(d)
}

/// Keep the mark in the volume in step with the hub, so that a worker that
/// starts while the hub is down does not use logins that moved elsewhere.
fn sync_mark(base: &Path, d: &Desired) {
    let mark = base.join(EXPORTED_MARK);
    if d.paused.as_deref() == Some(PAUSED_EXPORTED) {
        if !mark.exists() {
            let _ = std::fs::write(&mark, "");
        }
    } else {
        let _ = std::fs::remove_file(&mark);
    }
}

/// Repair an import that was interrupted. Only the hub's database knows whether
/// it was committed, and the answer counts only if it was given while nobody
/// else could import: so first the lock, then the question. `None` = not yet
/// (no hub, or the import is still running). Returns the id of an undone one.
fn repair_import(base: &Path, hub: &Hub) -> Option<Option<String>> {
    let _no_import = FileLock::try_take(&base.join(IMPORT_LOCK), Mode::Exclusive).ok()??;
    let _alone = FileLock::try_take(&base.join(WORKERS_LOCK), Mode::Exclusive).ok()??;
    let d = hub.desired(None, 0).ok()??;
    let mut undone = None;
    for id in volume::pending_imports(base).ok()? {
        let committed = d.import_id.as_deref() == Some(id.as_str());
        if let Err(e) = volume::recover_import(base, &id, committed) {
            log(&format!("cannot repair an interrupted import: {e}"));
            return None;
        }
        log(if committed { "an interrupted import was completed" } else { "an interrupted import was undone; the logins are as before" });
        if !committed {
            undone = Some(id);
        }
    }
    // Interrupted between the pause and the first file.
    Some(undone.or(d.import_pause))
}

/// As PID 1: reap processes whose parent ended (leftovers of a vendor CLI). The
/// supervisor's own children (`ours`) are left to their handles.
#[cfg(target_os = "linux")]
fn reap_strays(ours: &[u32]) {
    loop {
        // SAFETY: siginfo_t is plain data; waitid fills it in.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        // WNOWAIT: look first, so that an own child is not taken away.
        let r = unsafe { libc::waitid(libc::P_ALL, 0, &mut info, libc::WEXITED | libc::WNOHANG | libc::WNOWAIT) };
        let pid = unsafe { info.si_pid() };
        if r != 0 || pid == 0 || ours.contains(&(pid as u32)) {
            // An own one is reaped by the next tick; the rest follows then.
            return;
        }
        // SAFETY: reaps exactly the process found above.
        unsafe { libc::waitpid(pid, std::ptr::null_mut(), libc::WNOHANG) };
    }
}

#[cfg(not(target_os = "linux"))]
fn reap_strays(_: &[u32]) {}

fn install_signal_handlers() {
    extern "C" fn on_signal(_: libc::c_int) {
        STOP.store(true, Ordering::SeqCst);
    }
    let h = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
    // SAFETY: the handler only stores to an atomic.
    unsafe {
        libc::signal(libc::SIGTERM, h);
        libc::signal(libc::SIGINT, h);
    }
}

/// Why the login gateway is not started, if so.
fn gateway_off(exe: &Path) -> Option<&'static str> {
    if var("AISCOUTER_WEB_LOGIN").is_some_and(|v| v.eq_ignore_ascii_case("off")) {
        Some("web login is turned off (AISCOUTER_WEB_LOGIN=off)")
    } else if var("AISCOUTER_GATEWAY_TOKEN").is_none() {
        Some("AISCOUTER_GATEWAY_TOKEN is not set")
    } else if !exe.is_file() {
        Some("this installation has no aiscouter-gateway program")
    } else {
        None
    }
}

pub fn run() -> ! {
    // First of all: this process holds both tokens in its memory and in its
    // initial environment, and vendor CLIs will run under the same uid.
    process::harden().unwrap_or_else(|e| crate::die(&e));
    install_signal_handlers();
    let need = |n: &str| var(n).unwrap_or_else(|| crate::die(&format!("{n} is required")));
    let base = PathBuf::from(var("AISCOUTER_ACCOUNTS_DIR").unwrap_or_else(|| "/accounts".into()));
    let exe = std::env::current_exe().unwrap_or_else(|e| crate::die(&format!("cannot find the own program file: {e}")));
    let gateway_exe = var("AISCOUTER_GATEWAY_BIN").map(PathBuf::from).unwrap_or_else(|| exe.with_file_name("aiscouter-gateway"));
    let (hub_url, token) = (need("AISCOUTER_HUB_URL"), need("AISCOUTER_TOKEN"));
    let instance = volume::random_hex().unwrap_or_else(|e| crate::die(&format!("no random numbers from the system: {e}")));
    let _collector = match FileLock::take(&base.join(COLLECTOR_LOCK), Mode::Exclusive, Duration::from_secs(10)) {
        Ok(Some(l)) => l,
        Ok(None) => crate::die("another collector is running on this accounts directory"),
        Err(e) => crate::die(&format!("cannot use the accounts directory {}: {e}", base.display())),
    };
    // Finish interrupted removals, unless an import is using its work directory.
    if let Ok(Some(_l)) = FileLock::try_take(&base.join(WORKERS_LOCK), Mode::Exclusive) {
        volume::sweep_deleting(&base);
    }

    let off = gateway_off(&gateway_exe);
    if off.is_none() && !(process::starts_protected(&exe) && process::starts_protected(&gateway_exe)) {
        log("warning: the program files are readable for this user, so a login CLI could look into a collector in the moment it starts; make them execute-only (owned by root, mode 0711)");
    }
    let spawner = OsSpawner {
        exe,
        gateway_exe,
        base: base.clone(),
        hub_url: hub_url.clone(),
        token: token.clone(),
        gateway_token: var("AISCOUTER_GATEWAY_TOKEN").unwrap_or_default(),
        instance: instance.clone(),
    };
    let mut sup = Supervisor::new(&base, spawner);
    sup.instance = Some(instance);
    match off {
        None => sup.start_gateway(Instant::now()),
        Some(why) => log(&format!("login gateway not started: {why}")),
    }

    let (tx, rx) = mpsc::channel();
    let outbox: Outbox = Arc::default();
    let start = |name: &str, f: Box<dyn FnOnce() + Send>| {
        if std::thread::Builder::new().name(name.into()).spawn(f).is_err() {
            crate::die("cannot start a thread");
        }
    };
    let (h, t) = (Hub::new(&hub_url, &token, 40), tx.clone());
    start("follow-hub", Box::new(move || follow(&h, &t)));
    let (h, o) = (Hub::new(&hub_url, &token, 20), outbox.clone());
    start("report", Box::new(move || send_reports(&h, &o, &tx)));
    log(&format!("{} supervising {}", crate::VERSION, base.display()));

    let quick = Hub::new(&hub_url, &token, 5);
    let is_init = std::process::id() == 1;
    let mut have_list = false;
    let mut next_look = Instant::now();
    let mut paused_by_import = false;
    while !STOP.load(Ordering::SeqCst) {
        match rx.recv_timeout(TICK) {
            Ok(Msg::List(d)) => {
                sync_mark(&base, &d);
                save_list(&base, &d);
                let running = d.accounts.iter().filter(|a| a.enabled).count();
                match &d.paused {
                    Some(p) => log(&format!("account list {}: collection is paused ({p})", d.revision)),
                    None => log(&format!("account list {}: {} account(s), {running} enabled, {} to delete", d.revision, d.accounts.len(), d.delete.len())),
                }
                sup.apply(&d, d.paused.is_some(), Instant::now());
                paused_by_import = d.import_pause.is_some();
                have_list = true;
            }
            Ok(Msg::NoHub) if !have_list => {
                if let Some(d) = load_list(&base) {
                    let paused = d.paused.is_some() || base.join(EXPORTED_MARK).exists();
                    sup.apply(&d, paused, Instant::now());
                    have_list = true;
                }
            }
            Ok(Msg::NoHub) => {}
            Ok(Msg::Reported(r)) => sup.confirmed(&r),
            Err(_) => {}
        }
        sup.tick(Instant::now());
        if is_init {
            reap_strays(&sup.pids());
        }
        if Instant::now() >= next_look {
            // Collectors wait by themselves while this is unresolved.
            if paused_by_import || volume::pending_imports(&base).is_ok_and(|p| !p.is_empty()) {
                if let Some(Some(id)) = repair_import(&base, &quick) {
                    sup.undone_import = Some(id);
                }
            }
            next_look = Instant::now() + Duration::from_secs(2);
        }
        let r = sup.report();
        let mut g = outbox.0.lock().unwrap_or_else(|e| e.into_inner());
        if *g != r {
            *g = r;
            outbox.1.notify_all();
        }
    }
    log("stopping");
    sup.stop_all();
    while !sup.idle() {
        sup.tick(Instant::now());
        if is_init {
            reap_strays(&sup.pids());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    log("stopped");
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiscouter_core::DesiredAccount;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Default)]
    struct World {
        /// (key, first poll) of every start.
        starts: Vec<(String, usize)>,
        /// Processes told to end / killed / gone.
        termed: Vec<String>,
        killed: Vec<String>,
        gone: BTreeSet<String>,
        alive: BTreeSet<String>,
        /// Ignore SIGTERM.
        hung: BTreeSet<String>,
        refuse: BTreeSet<String>,
    }

    struct FakeProc(String, Rc<RefCell<World>>);

    impl Proc for FakeProc {
        fn pid(&self) -> u32 {
            0
        }
        fn ended(&mut self) -> Option<String> {
            let mut w = self.1.borrow_mut();
            let gone = w.gone.remove(&self.0);
            if gone {
                w.alive.remove(&self.0);
            }
            gone.then(|| "crashed".into())
        }
        fn term(&mut self) {
            let mut w = self.1.borrow_mut();
            w.termed.push(self.0.clone());
            if !w.hung.contains(&self.0) {
                w.gone.insert(self.0.clone());
            }
        }
        fn kill(&mut self) {
            let mut w = self.1.borrow_mut();
            w.killed.push(self.0.clone());
            w.gone.insert(self.0.clone());
        }
    }

    struct FakeSpawner(Rc<RefCell<World>>);

    impl Spawner for FakeSpawner {
        fn spawn(&mut self, u: &Unit, first: usize) -> io::Result<Box<dyn Proc>> {
            let mut w = self.0.borrow_mut();
            if w.refuse.contains(u.key()) {
                return Err(io::Error::other("no"));
            }
            assert!(w.alive.insert(u.key().into()), "two processes for {}", u.key());
            w.starts.push((u.key().into(), first));
            Ok(Box::new(FakeProc(u.key().into(), self.0.clone())))
        }
    }

    struct T {
        w: Rc<RefCell<World>>,
        s: Supervisor<FakeSpawner>,
        base: PathBuf,
        now: Instant,
    }

    impl T {
        fn new(name: &str) -> T {
            let base = std::env::temp_dir().join(format!("sw-sup-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&base);
            std::fs::create_dir_all(&base).unwrap();
            let w = Rc::new(RefCell::new(World::default()));
            T { s: Supervisor::new(&base, FakeSpawner(w.clone())), w, base, now: Instant::now() }
        }
        fn list(&mut self, on: &[&str], off: &[&str], delete: &[&str]) {
            let a = |id: &&str, enabled| DesiredAccount { account_id: id.to_string(), provider: "claude".into(), enabled };
            let accounts = on.iter().map(|i| a(i, true)).chain(off.iter().map(|i| a(i, false))).collect();
            let d = Desired { revision: self.s.revision + 1, paused: None, accounts, delete: delete.iter().map(|s| s.to_string()).collect(), ..Desired::default() };
            self.s.apply(&d, false, self.now);
            self.step(0);
        }
        fn step(&mut self, secs: u64) {
            self.now += Duration::from_secs(secs);
            self.s.tick(self.now);
        }
        fn alive(&self) -> Vec<String> {
            self.w.borrow().alive.iter().cloned().collect()
        }
        fn starts(&self, id: &str) -> usize {
            self.w.borrow().starts.iter().filter(|s| s.0 == id).count()
        }
        fn crash(&self, id: &str) {
            self.w.borrow_mut().gone.insert(id.into());
        }
        fn state(&self, id: &str) -> Option<String> {
            self.s.report().workers.into_iter().find(|w| w.account_id == id).map(|w| w.state)
        }
    }

    impl Drop for T {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    #[test]
    fn follows_the_list_and_spreads_first_polls() {
        use std::os::unix::fs::PermissionsExt;
        let mut t = T::new("follow");
        t.list(&["a", "b", "c"], &["d"], &[]);
        assert_eq!(t.alive(), ["a", "b", "c"]);
        assert_eq!(t.w.borrow().starts.iter().map(|s| s.1).collect::<Vec<_>>(), [0, 10, 20]);
        assert_eq!(std::fs::metadata(t.base.join("a")).unwrap().permissions().mode() & 0o777, 0o700);
        // A single account added later starts at once; b is paused, c is gone.
        t.list(&["a", "e"], &["b", "d"], &[]);
        t.step(1);
        assert_eq!(t.alive(), ["a", "e"]);
        assert_eq!(t.w.borrow().starts.last().unwrap(), &("e".to_string(), 0));
        assert_eq!(t.starts("a"), 1, "untouched");
        assert!(t.base.join("c").exists(), "leaving the list alone removes nothing");
        // An invalid id from the hub is ignored.
        t.list(&["a", "../x", ""], &[], &["..", "../x"]);
        t.step(1);
        assert_eq!(t.alive(), ["a"]);
        assert!(t.s.report().deleted.is_empty());
    }

    #[test]
    fn crashes_back_off_alone_and_recover() {
        let mut t = T::new("crash");
        t.s.start_gateway(t.now);
        t.list(&["a", "b"], &[], &[]);
        for (n, pause) in [1u64, 2, 4, 8, 16, 32, 64, 128, 256, 300, 300].into_iter().enumerate() {
            t.crash("a");
            t.step(0);
            assert_eq!(t.state("a").as_deref(), Some("backoff"));
            t.step(pause - 1);
            assert_eq!(t.starts("a"), n + 1, "still waiting");
            t.step(1);
            assert_eq!(t.starts("a"), n + 2, "restarted after {pause}s");
        }
        assert_eq!((t.starts("b"), t.starts("login gateway")), (1, 1), "nobody else noticed");
        // After ten healthy minutes the pause is short again.
        t.step(600);
        t.crash("a");
        t.step(0);
        t.step(1);
        assert_eq!(t.state("a").as_deref(), Some("running"));
        // The gateway crashes: collectors go on, and it comes back.
        t.crash("login gateway");
        t.step(0);
        assert_eq!(t.alive(), ["a", "b"]);
        t.step(1);
        assert_eq!(t.alive(), ["a", "b", "login gateway"]);
        assert!(t.s.report().workers.iter().all(|w| w.account_id != "login gateway"));
        // A process that cannot be started counts as a crash, not as a panic.
        t.w.borrow_mut().refuse.insert("b".into());
        t.crash("b");
        t.step(0);
        t.step(1);
        assert_eq!(t.state("b").as_deref(), Some("backoff"));
    }

    #[test]
    fn a_hung_process_is_killed_and_never_runs_twice() {
        let mut t = T::new("hang");
        t.w.borrow_mut().hung.insert("a".into());
        t.list(&["a", "b"], &[], &[]);
        t.list(&["b"], &["a"], &[]);
        assert_eq!(t.state("a").as_deref(), Some("stopping"));
        // Resumed while the old process is still there: wait for its end.
        t.list(&["a", "b"], &[], &[]);
        t.step(20);
        assert_eq!(t.starts("a"), 1);
        t.step(5);
        assert_eq!(t.w.borrow().killed, ["a"]);
        t.step(0);
        assert_eq!((t.starts("a"), t.state("a").as_deref()), (2, Some("running")), "an expected end has no pause");
        assert_eq!(t.w.borrow().termed, ["a"]);
    }

    #[test]
    fn deletion_stops_removes_and_reports_until_confirmed() {
        let mut t = T::new("del");
        t.w.borrow_mut().hung.insert("a".into());
        t.list(&["a", "b"], &[], &[]);
        std::fs::write(t.base.join("a/auth.json"), "x").unwrap();
        t.list(&["b"], &[], &["a"]);
        t.step(5);
        assert!(t.base.join("a/auth.json").exists(), "not before its process ended");
        t.step(20);
        // A login lock (from a gateway that lost contact) holds it back too.
        std::fs::write(t.base.join("a").join(login_lock::FILE), login_lock::contents(login_lock::now_unix(), "gateway")).unwrap();
        t.step(0);
        assert!(t.base.join("a").exists());
        assert_eq!(t.state("a").as_deref(), Some("error"));
        std::fs::remove_file(t.base.join("a").join(login_lock::FILE)).unwrap();
        t.step(5);
        assert!(!t.base.join("a").exists());
        assert!(t.base.join("b").exists());
        assert_eq!(t.s.report().deleted, ["a"]);
        // The hub asks again (the report was lost): still reported, no error.
        t.list(&["b"], &[], &["a"]);
        assert_eq!(t.s.report().deleted, ["a"]);
        let r = t.s.report();
        t.s.confirmed(&r);
        assert!(t.s.report().deleted.is_empty());
        // Parts of a long report are confirmed one by one.
        let many: Vec<String> = (0..450).map(|i| format!("m{i}")).collect();
        t.list(&["b"], &[], &many.iter().map(String::as_str).collect::<Vec<_>>());
        let parts = t.s.report().split();
        t.s.confirmed(&parts[1]);
        assert_eq!((parts.len(), t.s.report().deleted.len()), (3, 250));
        t.s.confirmed(&parts[0]);
        t.s.confirmed(&parts[2]);
        assert!(t.s.report().deleted.is_empty());
        // Nothing there (never logged in, or removed by hand): done at once.
        t.list(&["b"], &[], &["never-there"]);
        assert_eq!(t.s.report().deleted, ["never-there"]);
        // A symlink in place of the directory is refused and nothing is followed.
        let outside = t.base.join("outside.d");
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, t.base.join("evil")).unwrap();
        t.list(&["b"], &[], &["evil"]);
        assert!(outside.exists() && t.state("evil").as_deref() == Some("error"));
        // While the export tool holds the logins, nothing is removed.
        let l = FileLock::try_take(&t.base.join(WORKERS_LOCK), Mode::Exclusive).unwrap().unwrap();
        t.list(&["b"], &[], &["c"]);
        assert_eq!(t.state("c").as_deref(), Some("error"));
        drop(l);
        // The hub takes a deletion back before it was carried out.
        account_dir_with_login(&t.base, "c");
        t.list(&["b", "c"], &[], &[]);
        t.step(60);
        assert!(t.base.join("c/auth.json").exists());
        t.list(&["b"], &[], &[]);
        t.step(60);
        assert!(t.base.join("c/auth.json").exists(), "gone from the list, but nobody asks for its deletion");
        assert!(t.s.report().deleted.is_empty() && t.state("c").is_none());
        // Nothing is deleted while the directories may be half exchanged.
        std::fs::create_dir(t.base.join(".import-x")).unwrap();
        t.list(&["b"], &[], &["c"]);
        t.step(60);
        assert!(t.base.join("c/auth.json").exists());
        std::fs::remove_dir(t.base.join(".import-x")).unwrap();
        t.step(60);
        assert!(!t.base.join("c").exists());
    }

    fn account_dir_with_login(base: &Path, id: &str) {
        std::fs::write(volume::account_dir(base, id, true).unwrap().join("auth.json"), "x").unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn strays_are_reaped_and_own_children_are_not() {
        let state = |pid: u32| std::fs::read_to_string(format!("/proc/{pid}/stat")).ok().map(|s| s.rsplit(')').next().unwrap().trim().chars().next().unwrap());
        let wait_for = |pid: u32, want: Option<char>| {
            for _ in 0..200 {
                if state(pid) == want {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            panic!("{pid} is {:?}, not {want:?}", state(pid));
        };
        // SAFETY: from here on orphans of this process tree come to this process.
        unsafe { libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0) };
        let mut own = Command::new("true").spawn().unwrap();
        let out = Command::new("sh").args(["-c", "sleep 0.2 >/dev/null 2>&1 & echo $!"]).output().unwrap();
        let stray: u32 = String::from_utf8(out.stdout).unwrap().trim().parse().unwrap();
        wait_for(own.id(), Some('Z'));
        wait_for(stray, Some('Z'));
        reap_strays(&[own.id()]);
        assert_eq!(state(own.id()), Some('Z'), "still there for its handle");
        assert!(own.wait().unwrap().success());
        reap_strays(&[]);
        wait_for(stray, None);
    }

    #[test]
    fn stop_all_ends_everything() {
        let mut t = T::new("stop");
        t.s.start_gateway(t.now);
        t.w.borrow_mut().hung.insert("a".into());
        t.list(&["a", "b"], &[], &[]);
        t.s.stop_all();
        t.step(0);
        t.step(0);
        assert_eq!(t.alive(), ["a"]);
        assert!(!t.s.idle());
        t.step(25);
        t.step(0);
        assert!(t.s.idle() && t.alive().is_empty());
    }

    #[test]
    fn list_file_and_export_mark() {
        let t = T::new("file");
        assert!(load_list(&t.base).is_none());
        let mut d = Desired {
            revision: 4,
            paused: Some(PAUSED_EXPORTED.into()),
            accounts: vec![DesiredAccount { account_id: "a".into(), provider: "codex".into(), enabled: true }],
            delete: vec!["b".into()],
            ..Desired::default()
        };
        save_list(&t.base, &d);
        sync_mark(&t.base, &d);
        assert!(t.base.join(EXPORTED_MARK).exists());
        let got = load_list(&t.base).unwrap();
        assert_eq!((got.revision, got.accounts.len(), got.delete.len()), (4, 1, 0), "no deletion from a file");
        d.paused = None;
        sync_mark(&t.base, &d);
        assert!(!t.base.join(EXPORTED_MARK).exists());
        std::fs::write(t.base.join(LIST_FILE), "{broken").unwrap();
        assert!(load_list(&t.base).is_none());
    }
}
