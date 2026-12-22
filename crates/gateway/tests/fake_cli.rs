//! Drives the session runner against a fake vendor CLI (a shell script) and an
//! in-memory fake hub. No real CLI and no network are involved.

use std::collections::VecDeque;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use aiscouter_core::login_lock;
use aiscouter_gateway::hub::{Hub, Input, Job};
use aiscouter_gateway::session::{self, Config};

const URL: &str = "https://example.com/authorize?code_challenge=Zx9yXq2Lm0Pp3Rr4Ss5Tt6Uu7Vv8Ww9Xx0Yy1Zz2Aa3B&code_challenge_method=S256&state=Qw1Er2Ty3Ui4Op5As6Df7Gh8Jk9Lz0Xc1Vb2Nm3Qw4E";

const SCRIPT: &str = r#"#!/bin/sh
echo "cfgdir=$CLAUDE_CONFIG_DIR"
echo "home=$HOME"
printf '\033[1mOpening browser to sign in...\033[0m\r\n'
echo "Browser didn't open? Use the url below to sign in:"
echo "@URL@"
printf 'Paste code here if prompted > '
read code
if [ "$code" = "test-code" ]; then
  printf '{"claudeAiOauth":{"accessToken":"x"}}' > "$CLAUDE_CONFIG_DIR/.credentials.json"
  echo "Login successful."
  exit 0
fi
echo "Invalid code"
exit 1
"#;

#[derive(Default)]
struct FakeHub {
    out: Mutex<Vec<(u64, String)>>,
    /// Lines handed out once the URL has been forwarded.
    input: Mutex<VecDeque<String>>,
    /// Ask for cancel once the URL has been forwarded.
    cancel_after_url: bool,
    finished: Mutex<Option<(bool, Option<i32>, String)>>,
}

impl FakeHub {
    fn text(&self) -> String {
        self.out.lock().unwrap().iter().map(|(_, t)| t.as_str()).collect()
    }
}

impl Hub for FakeHub {
    fn next_job(&self, _: u64, _: &[String], _: usize) -> Result<Option<Job>, String> {
        Ok(None)
    }
    fn post_output(&self, _: &str, seq: u64, text: &str) -> Result<(), String> {
        self.out.lock().unwrap().push((seq, text.to_string()));
        Ok(())
    }
    fn poll_input(&self, _: &str, _: u64) -> Result<Input, String> {
        std::thread::sleep(Duration::from_millis(50));
        if !self.text().contains("Paste code") {
            return Ok(Input::default());
        }
        Ok(Input { lines: self.input.lock().unwrap().drain(..).collect(), cancel: self.cancel_after_url })
    }
    fn finish(&self, _: &str, ok: bool, code: Option<i32>, msg: &str) -> Result<(), String> {
        *self.finished.lock().unwrap() = Some((ok, code, msg.to_string()));
        Ok(())
    }
}

fn setup(name: &str) -> (PathBuf, Config) {
    let root = std::env::temp_dir().join(format!("sw-gw-it-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let vol = root.join("vol");
    std::fs::create_dir_all(vol.join("claude-01")).unwrap();
    let home = root.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let script = root.join("fake-claude");
    std::fs::write(&script, SCRIPT.replace("@URL@", URL)).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut cfg = Config::new(vol, vec![script.to_string_lossy().to_string()], vec!["/bin/false".into()]);
    cfg.home = home;
    cfg.tmp_dir = root.join("tmp");
    std::fs::create_dir_all(&cfg.tmp_dir).unwrap();
    cfg.path_env = "/usr/bin:/bin".into();
    cfg.timeout = Duration::from_secs(20);
    cfg.stable_prompt = Duration::from_millis(200);
    (root, cfg)
}

fn job() -> Job {
    Job { session_id: "s1".into(), account_id: "claude-01".into(), provider: "claude".into(), base_url: None }
}

fn acct(cfg: &Config) -> PathBuf {
    cfg.volumes_dir.join("claude-01")
}

fn lock_gone(dir: &Path) -> bool {
    !dir.join(login_lock::FILE).exists()
}

/// No private session directory is left behind.
fn tmp_empty(cfg: &Config) -> bool {
    std::fs::read_dir(&cfg.tmp_dir).unwrap().next().is_none()
}

#[test]
fn correct_code_logs_in() {
    let (root, cfg) = setup("ok");
    let hub = FakeHub::default();
    hub.input.lock().unwrap().push_back("test-code".into());
    let stop = AtomicBool::new(false);
    let out = session::run(&hub, &cfg, &job(), &stop);
    let text = hub.text();
    assert!(out.ok, "{out:?}\n{text}");
    assert_eq!(out.exit_code, Some(0));
    assert!(text.contains(URL), "URL forwarded intact:\n{text}");
    assert!(text.contains("Opening browser to sign in..."), "ANSI stripped:\n{text}");
    assert!(!text.contains('\u{1b}'));
    assert!(text.contains("Login successful."));
    assert!(!text.contains("test-code"), "typed code is not echoed back:\n{text}");
    let seqs: Vec<u64> = hub.out.lock().unwrap().iter().map(|x| x.0).collect();
    assert_eq!(seqs, (1..=seqs.len() as u64).collect::<Vec<_>>());
    let cred = acct(&cfg).join(".credentials.json");
    assert_eq!(std::fs::read_to_string(&cred).unwrap(), r#"{"claudeAiOauth":{"accessToken":"x"}}"#);
    assert_eq!(std::fs::metadata(&cred).unwrap().permissions().mode() & 0o777, 0o600);
    // The CLI ran in a private dir under tmp_dir, never in the account volume.
    let cfgdir = text.lines().find_map(|l| l.strip_prefix("cfgdir=")).expect("cfgdir line");
    assert!(cfgdir.starts_with(cfg.tmp_dir.to_str().unwrap()), "{cfgdir}");
    assert!(!cfgdir.starts_with(cfg.volumes_dir.to_str().unwrap()), "{cfgdir}");
    assert!(tmp_empty(&cfg), "private dir removed");
    assert!(std::fs::read_dir(&cfg.home).unwrap().next().is_none(), "private home removed");
    let home_line = text.lines().find_map(|l| l.strip_prefix("home=")).expect("home line");
    assert!(home_line.starts_with(cfg.home.to_str().unwrap()) && home_line.len() > cfg.home.to_str().unwrap().len() + 1, "{home_line}");
    let names: Vec<_> = std::fs::read_dir(acct(&cfg)).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
    assert_eq!(names, vec![".credentials.json".to_string()], "only the credential is in the volume");
    assert!(lock_gone(&acct(&cfg)));
    assert!(hub.finished.lock().unwrap().as_ref().unwrap().0);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn wrong_code_fails() {
    let (root, cfg) = setup("bad");
    let hub = FakeHub::default();
    hub.input.lock().unwrap().push_back("nope-wrong".into());
    let out = session::run(&hub, &cfg, &job(), &AtomicBool::new(false));
    assert!(!out.ok);
    assert_eq!(out.exit_code, Some(1));
    assert!(out.message.contains("code 1"), "{}", out.message);
    assert!(hub.text().contains("Invalid code"));
    assert!(!acct(&cfg).join(".credentials.json").exists());
    assert!(lock_gone(&acct(&cfg)));
    assert!(tmp_empty(&cfg));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn timeout_kills_child_and_removes_lock() {
    let (root, mut cfg) = setup("timeout");
    cfg.timeout = Duration::from_secs(2);
    let hub = FakeHub::default(); // never sends input
    let t0 = Instant::now();
    let out = session::run(&hub, &cfg, &job(), &AtomicBool::new(false));
    assert!(!out.ok);
    assert!(out.message.contains("timed out"), "{}", out.message);
    assert!(t0.elapsed() < Duration::from_secs(10));
    assert!(lock_gone(&acct(&cfg)));
    assert!(tmp_empty(&cfg));
    assert!(hub.text().contains(URL));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn cancel_stops_the_child() {
    let (root, cfg) = setup("cancel");
    let hub = FakeHub { cancel_after_url: true, ..Default::default() };
    let t0 = Instant::now();
    let out = session::run(&hub, &cfg, &job(), &AtomicBool::new(false));
    assert!(!out.ok);
    assert_eq!(out.message, "cancelled");
    assert!(t0.elapsed() < Duration::from_secs(10));
    assert!(lock_gone(&acct(&cfg)));
    assert!(tmp_empty(&cfg));
    assert_eq!(hub.finished.lock().unwrap().as_ref().unwrap().2, "cancelled");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn gateway_shutdown_stops_the_child() {
    let (root, cfg) = setup("stop");
    let hub = FakeHub::default();
    let stop = AtomicBool::new(false);
    let out = std::thread::scope(|s| {
        s.spawn(|| {
            std::thread::sleep(Duration::from_millis(800));
            stop.store(true, Ordering::SeqCst);
        });
        session::run(&hub, &cfg, &job(), &stop)
    });
    assert!(!out.ok);
    assert!(out.message.contains("shutting down"));
    assert!(lock_gone(&acct(&cfg)));
    assert!(tmp_empty(&cfg));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn account_directory_is_created_but_never_through_a_symlink() {
    let (root, cfg) = setup("newdir");
    let hub = FakeHub::default();
    hub.input.lock().unwrap().push_back("test-code".into());
    let j = Job { account_id: "claude-02".into(), ..job() };
    let out = session::run(&hub, &cfg, &j, &AtomicBool::new(false));
    assert!(out.ok, "{}", out.message);
    let dir = cfg.volumes_dir.join("claude-02");
    assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
    assert!(dir.join(".credentials.json").is_file() && lock_gone(&dir));

    let elsewhere = root.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, cfg.volumes_dir.join("claude-03")).unwrap();
    let hub = FakeHub::default();
    let j = Job { account_id: "claude-03".into(), ..job() };
    let out = session::run(&hub, &cfg, &j, &AtomicBool::new(false));
    assert!(!out.ok && out.message.contains("account's directory"), "{}", out.message);
    assert!(hub.finished.lock().unwrap().is_some());
    assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_login_does_not_bring_back_a_directory_that_was_deleted_meanwhile() {
    let (root, cfg) = setup("gone");
    let hub = FakeHub::default();
    let out = std::thread::scope(|s| {
        let t = s.spawn(|| session::run(&hub, &cfg, &job(), &AtomicBool::new(false)));
        let end = Instant::now() + Duration::from_secs(10);
        while !hub.text().contains("Paste code") && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        std::fs::remove_dir_all(acct(&cfg)).unwrap();
        hub.input.lock().unwrap().push_back("test-code".into());
        t.join().unwrap()
    });
    assert!(!out.ok, "{}", out.message);
    assert!(!acct(&cfg).exists() && tmp_empty(&cfg));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn missing_command_fails_clearly() {
    let (root, mut cfg) = setup("nocmd");
    cfg.cmd_claude = vec![root.join("does-not-exist").to_string_lossy().to_string()];
    let hub = FakeHub::default();
    let out = session::run(&hub, &cfg, &job(), &AtomicBool::new(false));
    assert!(!out.ok);
    assert!(out.message.contains("cannot start the login command"), "{}", out.message);
    assert!(lock_gone(&acct(&cfg)));
    assert!(tmp_empty(&cfg));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn planted_symlink_is_replaced_not_followed() {
    let (root, cfg) = setup("symlink");
    let victim = root.join("victim.txt");
    std::fs::write(&victim, "keep me").unwrap();
    let cred = acct(&cfg).join(".credentials.json");
    std::os::unix::fs::symlink(&victim, &cred).unwrap();
    // Also a planted lock-style temp name must not matter.
    let hub = FakeHub::default();
    hub.input.lock().unwrap().push_back("test-code".into());
    let out = session::run(&hub, &cfg, &job(), &AtomicBool::new(false));
    assert!(out.ok, "{out:?}\n{}", hub.text());
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep me", "the symlink target is untouched");
    let m = std::fs::symlink_metadata(&cred).unwrap();
    assert!(m.is_file() && !m.file_type().is_symlink(), "replaced by a regular file");
    assert_eq!(std::fs::read_to_string(&cred).unwrap(), r#"{"claudeAiOauth":{"accessToken":"x"}}"#);
    assert!(tmp_empty(&cfg));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn symlinked_account_dir_is_refused() {
    let (root, cfg) = setup("symdir");
    let real = root.join("elsewhere");
    std::fs::create_dir_all(&real).unwrap();
    std::os::unix::fs::symlink(&real, cfg.volumes_dir.join("claude-03")).unwrap();
    let hub = FakeHub::default();
    let j = Job { account_id: "claude-03".into(), ..job() };
    let out = session::run(&hub, &cfg, &j, &AtomicBool::new(false));
    assert!(!out.ok);
    assert_eq!(std::fs::read_dir(&real).unwrap().count(), 0, "nothing written through the symlink");
    for bad in ["..", ".", ".x"] {
        let j = Job { account_id: bad.into(), ..job() };
        let out = session::run(&hub, &cfg, &j, &AtomicBool::new(false));
        assert!(!out.ok && out.message.contains("invalid account id"), "{bad}: {}", out.message);
    }
    std::fs::remove_dir_all(&root).ok();
}
