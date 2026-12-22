//! Several login sessions at once through the gateway's runner, with a fake
//! vendor CLI (a shell script) and an in-memory fake hub. No real CLI, no
//! network.

use std::collections::{HashMap, HashSet, VecDeque};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use aiscouter_core::login_lock;
use aiscouter_gateway::hub::{Hub, Input, Job};
use aiscouter_gateway::runner::Runner;
use aiscouter_gateway::session::{self, Config};

const SCRIPT: &str = r#"#!/bin/sh
echo "cfgdir=$CLAUDE_CONFIG_DIR"
printf 'Paste code here if prompted > '
read code
case "$code" in
  code-*)
    printf '{"who":"%s"}' "$code" > "$CLAUDE_CONFIG_DIR/.credentials.json"
    echo "Login successful for $code."
    exit 0 ;;
esac
echo "Invalid code"
exit 1
"#;

#[derive(Default)]
struct MultiHub {
    jobs: Mutex<VecDeque<Job>>,
    out: Mutex<HashMap<String, String>>,
    input: Mutex<HashMap<String, VecDeque<String>>>,
    cancel: Mutex<HashSet<String>>,
    finished: Mutex<Vec<(String, bool, String)>>,
    /// (live set, free) of every `next` poll.
    polls: Mutex<Vec<(Vec<String>, usize)>>,
}

impl MultiHub {
    fn text(&self, sid: &str) -> String {
        self.out.lock().unwrap().get(sid).cloned().unwrap_or_default()
    }
    fn send(&self, sid: &str, line: &str) {
        self.input.lock().unwrap().entry(sid.into()).or_default().push_back(line.into());
    }
    fn finished(&self, sid: &str) -> Option<(bool, String)> {
        self.finished.lock().unwrap().iter().find(|f| f.0 == sid).map(|f| (f.1, f.2.clone()))
    }
    fn order(&self) -> Vec<String> {
        self.finished.lock().unwrap().iter().map(|f| f.0.clone()).collect()
    }
}

impl Hub for MultiHub {
    fn next_job(&self, _: u64, live: &[String], free: usize) -> Result<Option<Job>, String> {
        let mut live = live.to_vec();
        live.sort();
        self.polls.lock().unwrap().push((live, free));
        if free > 0 {
            if let Some(j) = self.jobs.lock().unwrap().pop_front() {
                return Ok(Some(j));
            }
        }
        std::thread::sleep(Duration::from_millis(30));
        Ok(None)
    }
    fn post_output(&self, sid: &str, _: u64, text: &str) -> Result<(), String> {
        self.out.lock().unwrap().entry(sid.into()).or_default().push_str(text);
        Ok(())
    }
    fn poll_input(&self, sid: &str, _: u64) -> Result<Input, String> {
        std::thread::sleep(Duration::from_millis(40));
        let lines = self.input.lock().unwrap().get_mut(sid).map(|q| q.drain(..).collect()).unwrap_or_default();
        Ok(Input { lines, cancel: self.cancel.lock().unwrap().contains(sid) })
    }
    fn finish(&self, sid: &str, ok: bool, _: Option<i32>, msg: &str) -> Result<(), String> {
        self.finished.lock().unwrap().push((sid.into(), ok, msg.into()));
        Ok(())
    }
}

fn setup(name: &str, accounts: &[&str]) -> (PathBuf, Config) {
    let root = std::env::temp_dir().join(format!("sw-gw-cc-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for a in accounts {
        std::fs::create_dir_all(root.join("vol").join(a)).unwrap();
    }
    let script = root.join("fake-claude");
    std::fs::write(&script, SCRIPT).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut cfg = Config::new(root.join("vol"), vec![script.to_string_lossy().to_string()], vec!["/bin/false".into()]);
    cfg.home = root.join("home");
    cfg.tmp_dir = root.join("work");
    std::fs::create_dir_all(&cfg.home).unwrap();
    std::fs::create_dir_all(&cfg.tmp_dir).unwrap();
    cfg.path_env = "/usr/bin:/bin".into();
    cfg.timeout = Duration::from_secs(30);
    cfg.stable_prompt = Duration::from_millis(200);
    cfg.max_sessions = 4;
    (root, cfg)
}

fn job(sid: &str, acct: &str) -> Job {
    Job { session_id: sid.into(), account_id: acct.into(), provider: "claude".into(), base_url: None }
}

fn wait_for(what: &str, secs: u64, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(secs);
    while !f() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(30));
    }
}

fn empty(d: &std::path::Path) -> bool {
    std::fs::read_dir(d).unwrap().next().is_none()
}

fn lock_gone(cfg: &Config, acct: &str) -> bool {
    !cfg.volumes_dir.join(acct).join(login_lock::FILE).exists()
}

fn start(hub: &Arc<MultiHub>, cfg: Config, stop: &'static AtomicBool, active: &'static AtomicUsize) -> std::thread::JoinHandle<()> {
    let h: Arc<dyn Hub> = hub.clone();
    let mut r = Runner::new(h, Arc::new(cfg), stop, active, |_| {});
    r.poll_wait_secs = 0;
    std::thread::spawn(move || r.run())
}

#[test]
fn two_sessions_finish_in_opposite_order_independently() {
    static STOP: AtomicBool = AtomicBool::new(false);
    static ACTIVE: AtomicUsize = AtomicUsize::new(0);
    let (root, cfg) = setup("order", &["claude-01", "claude-02"]);
    let hub = Arc::new(MultiHub::default());
    hub.jobs.lock().unwrap().extend([job("sa", "claude-01"), job("sb", "claude-02")]);
    let t = start(&hub, cfg.clone(), &STOP, &ACTIVE);
    wait_for("both prompts", 15, || hub.text("sa").contains("Paste code") && hub.text("sb").contains("Paste code"));
    assert_eq!(ACTIVE.load(Ordering::SeqCst), 2);
    // Both locks are held at the same time, each in its own volume.
    assert!(!lock_gone(&cfg, "claude-01") && !lock_gone(&cfg, "claude-02"));
    // The second session (started later) finishes first.
    hub.send("sb", "code-bravo");
    wait_for("sb finished", 15, || hub.finished("sb").is_some());
    assert!(hub.finished("sa").is_none(), "sa keeps running");
    assert!(lock_gone(&cfg, "claude-02") && !lock_gone(&cfg, "claude-01"));
    // The poller reports `sa` as live and has free slots again.
    wait_for("poll with only sa live", 5, || hub.polls.lock().unwrap().iter().any(|(l, f)| l == &vec!["sa".to_string()] && *f == 3));
    hub.send("sa", "code-alpha");
    wait_for("sa finished", 15, || hub.finished("sa").is_some());
    assert_eq!(hub.order(), vec!["sb".to_string(), "sa".to_string()]);
    assert!(hub.finished("sa").unwrap().0 && hub.finished("sb").unwrap().0);
    // Independent output: each session saw only its own CLI.
    let (ta, tb) = (hub.text("sa"), hub.text("sb"));
    assert!(ta.contains("Login successful for") && tb.contains("Login successful for"));
    assert!(!ta.contains("code-bravo") && !tb.contains("code-alpha"), "typed codes are masked and never cross");
    let dir = |t: &str| t.lines().find_map(|l| l.strip_prefix("cfgdir=")).unwrap().to_string();
    assert_ne!(dir(&ta), dir(&tb));
    assert!(dir(&ta).starts_with(cfg.tmp_dir.to_str().unwrap()), "private dirs live in the work dir");
    // Independent credentials.
    let cred = |a: &str| std::fs::read_to_string(cfg.volumes_dir.join(a).join(".credentials.json")).unwrap();
    assert_eq!(cred("claude-01"), r#"{"who":"code-alpha"}"#);
    assert_eq!(cred("claude-02"), r#"{"who":"code-bravo"}"#);
    assert!(empty(&cfg.tmp_dir) && empty(&cfg.home), "private dirs removed");
    STOP.store(true, Ordering::SeqCst);
    t.join().unwrap();
    assert_eq!(ACTIVE.load(Ordering::SeqCst), 0);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn cancelling_one_leaves_the_other_running() {
    static STOP: AtomicBool = AtomicBool::new(false);
    static ACTIVE: AtomicUsize = AtomicUsize::new(0);
    let (root, cfg) = setup("cancel", &["claude-01", "claude-02"]);
    let hub = Arc::new(MultiHub::default());
    hub.jobs.lock().unwrap().extend([job("sa", "claude-01"), job("sb", "claude-02")]);
    let t = start(&hub, cfg.clone(), &STOP, &ACTIVE);
    wait_for("both prompts", 15, || hub.text("sa").contains("Paste code") && hub.text("sb").contains("Paste code"));
    hub.cancel.lock().unwrap().insert("sa".into());
    wait_for("sa cancelled", 15, || hub.finished("sa").is_some());
    assert_eq!(hub.finished("sa").unwrap(), (false, "cancelled".to_string()));
    assert!(lock_gone(&cfg, "claude-01"));
    assert!(hub.finished("sb").is_none() && !lock_gone(&cfg, "claude-02"), "sb unaffected");
    hub.send("sb", "code-bravo");
    wait_for("sb finished", 15, || hub.finished("sb").is_some());
    assert!(hub.finished("sb").unwrap().0, "{:?}\n{}", hub.finished("sb"), hub.text("sb"));
    STOP.store(true, Ordering::SeqCst);
    t.join().unwrap();
    assert!(empty(&cfg.tmp_dir) && empty(&cfg.home));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn shutdown_stops_every_session_and_cleans_up() {
    static STOP: AtomicBool = AtomicBool::new(false);
    static ACTIVE: AtomicUsize = AtomicUsize::new(0);
    let (root, cfg) = setup("stop", &["claude-01", "claude-02", "claude-03"]);
    let hub = Arc::new(MultiHub::default());
    hub.jobs.lock().unwrap().extend([job("sa", "claude-01"), job("sb", "claude-02"), job("sc", "claude-03")]);
    let t = start(&hub, cfg.clone(), &STOP, &ACTIVE);
    wait_for("three prompts", 15, || ["sa", "sb", "sc"].iter().all(|s| hub.text(s).contains("Paste code")));
    assert_eq!(ACTIVE.load(Ordering::SeqCst), 3);
    assert!(!empty(&cfg.tmp_dir));
    // What the SIGTERM handler does with sessions running: set the stop flag.
    let t0 = Instant::now();
    STOP.store(true, Ordering::SeqCst);
    t.join().unwrap(); // run() returns only after every worker cleaned up
    assert!(t0.elapsed() < Duration::from_secs(10));
    assert_eq!(ACTIVE.load(Ordering::SeqCst), 0);
    for (s, a) in [("sa", "claude-01"), ("sb", "claude-02"), ("sc", "claude-03")] {
        let (ok, msg) = hub.finished(s).expect("reported");
        assert!(!ok && msg.contains("shutting down"), "{s}: {msg}");
        assert!(lock_gone(&cfg, a), "{a} lock removed");
        assert!(!cfg.volumes_dir.join(a).join(".credentials.json").exists());
    }
    assert!(empty(&cfg.tmp_dir) && empty(&cfg.home), "every private dir removed");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn cap_limits_concurrent_sessions() {
    static STOP: AtomicBool = AtomicBool::new(false);
    static ACTIVE: AtomicUsize = AtomicUsize::new(0);
    let (root, mut cfg) = setup("cap", &["claude-01", "claude-02"]);
    cfg.max_sessions = 1;
    let hub = Arc::new(MultiHub::default());
    hub.jobs.lock().unwrap().extend([job("sa", "claude-01"), job("sb", "claude-02")]);
    let t = start(&hub, cfg.clone(), &STOP, &ACTIVE);
    wait_for("sa prompt", 15, || hub.text("sa").contains("Paste code"));
    std::thread::sleep(Duration::from_millis(300));
    assert!(hub.text("sb").is_empty(), "sb waits for a free slot");
    assert!(hub.polls.lock().unwrap().iter().any(|(l, f)| l == &vec!["sa".to_string()] && *f == 0), "at capacity the gateway still reports its live set");
    hub.send("sa", "code-alpha");
    wait_for("sb prompt", 20, || hub.text("sb").contains("Paste code"));
    hub.send("sb", "code-bravo");
    wait_for("sb finished", 15, || hub.finished("sb").is_some());
    STOP.store(true, Ordering::SeqCst);
    t.join().unwrap();
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn work_dir_and_limits_from_env() {
    let env = |pairs: &'static [(&'static str, &'static str)]| move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string());
    let c = session::config_from_env(env(&[])).unwrap();
    assert_eq!(c.tmp_dir, PathBuf::from("/tmp"));
    assert_eq!(c.home, PathBuf::from("/tmp"));
    assert_eq!(c.max_sessions, 4);
    assert_eq!(c.cmd_claude, vec!["claude", "auth", "login"]);
    let c = session::config_from_env(env(&[("AISCOUTER_WORK_DIR", "/work"), ("AISCOUTER_LOGIN_MAX_SESSIONS", "20"), ("AISCOUTER_LOGIN_TIMEOUT_SECS", "5")])).unwrap();
    assert_eq!(c.tmp_dir, PathBuf::from("/work"));
    assert_eq!(c.home, PathBuf::from("/tmp"), "HOME stays under /tmp");
    assert_eq!(c.max_sessions, 8);
    assert_eq!(c.timeout, Duration::from_secs(60));
    assert_eq!(session::config_from_env(env(&[("AISCOUTER_LOGIN_MAX_SESSIONS", "0")])).unwrap().max_sessions, 1);
}

#[test]
fn old_subwatch_names_still_configure_the_gateway() {
    let env = |pairs: &'static [(&'static str, &'static str)]| move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string());
    let c = session::config_from_env(env(&[("SUBWATCH_WORK_DIR", "/oldwork"), ("SUBWATCH_LOGIN_MAX_SESSIONS", "2")])).unwrap();
    assert_eq!((c.tmp_dir, c.max_sessions), (PathBuf::from("/oldwork"), 2));
    // The new name wins; an empty new name falls back to the old one.
    let c = session::config_from_env(env(&[("AISCOUTER_LOGIN_MAX_SESSIONS", "3"), ("SUBWATCH_LOGIN_MAX_SESSIONS", "2")])).unwrap();
    assert_eq!(c.max_sessions, 3);
    let c = session::config_from_env(env(&[("AISCOUTER_LOGIN_MAX_SESSIONS", ""), ("SUBWATCH_LOGIN_MAX_SESSIONS", "2")])).unwrap();
    assert_eq!(c.max_sessions, 2);
}
