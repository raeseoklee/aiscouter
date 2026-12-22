//! Accounts with an API key: the first line typed is saved, and shows up nowhere else.

use aiscouter_core::login_lock;
use aiscouter_gateway::hub::{Hub, Input, Job};
use aiscouter_gateway::session::{self, Config};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;
use std::time::Duration;

const KEY: &str = "sk-secret-0123456789";

#[derive(Default)]
struct Page {
    lines: Mutex<Vec<String>>,
    cancel: bool,
    said: Mutex<String>,
}

impl Hub for Page {
    fn next_job(&self, _: u64, _: &[String], _: usize) -> Result<Option<Job>, String> {
        Ok(None)
    }
    fn post_output(&self, _: &str, _: u64, text: &str) -> Result<(), String> {
        self.said.lock().unwrap().push_str(text);
        Ok(())
    }
    fn poll_input(&self, _: &str, _: u64) -> Result<Input, String> {
        std::thread::sleep(Duration::from_millis(10));
        Ok(Input { lines: self.lines.lock().unwrap().drain(..).collect(), cancel: self.cancel })
    }
    fn finish(&self, _: &str, _: bool, _: Option<i32>, msg: &str) -> Result<(), String> {
        self.said.lock().unwrap().push_str(msg);
        Ok(())
    }
}

fn setup(name: &str) -> (PathBuf, Config) {
    let root = std::env::temp_dir().join(format!("sw-gw-key-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("vol")).unwrap();
    let mut cfg = Config::new(root.join("vol"), vec!["/bin/false".into()], vec!["/bin/false".into()]);
    cfg.timeout = Duration::from_millis(300);
    (root, cfg)
}

fn run(cfg: &Config, provider: &str, url: Option<&str>, page: &Page) -> session::Outcome {
    let job = Job { session_id: "s1".into(), account_id: "k-1".into(), provider: provider.into(), base_url: url.map(Into::into) };
    session::run(page, cfg, &job, &AtomicBool::new(false))
}

fn page(line: &str) -> Page {
    Page { lines: Mutex::new(vec![line.into()]), ..Page::default() }
}

#[test]
fn the_key_is_saved_and_never_repeated() {
    let (root, cfg) = setup("ok");
    let file = cfg.volumes_dir.join("k-1/api-key.json");
    let p = page(&format!(" {KEY} "));
    let out = run(&cfg, "litellm", Some("http://192.0.2.7:4000"), &p);
    assert!(out.ok, "{out:?}");
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(v, serde_json::json!({ "key": KEY, "base_url": "http://192.0.2.7:4000" }));
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    assert!(!p.said.lock().unwrap().contains(KEY) && !out.message.contains(KEY));
    assert!(!cfg.volumes_dir.join("k-1").join(login_lock::FILE).exists());
    // OpenRouter has one address: whatever the job says is not kept.
    assert!(run(&cfg, "openrouter", Some("http://192.0.2.9"), &page(KEY)).ok);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("{{\"key\":\"{KEY}\"}}"));
    std::fs::remove_dir_all(root).ok();
}

#[test]
fn what_ends_without_a_key() {
    let (root, cfg) = setup("no");
    let file = cfg.volumes_dir.join("k-1/api-key.json");
    let bad = "sk-se cret-0123";
    let p = page(bad);
    let out = run(&cfg, "openrouter", None, &p);
    assert!(!out.ok && out.message.contains("does not look like") && !out.message.contains(bad));
    assert!(run(&cfg, "litellm", None, &page(KEY)).message.contains("address of LiteLLM"));
    assert_eq!(run(&cfg, "openrouter", None, &Page { cancel: true, ..Page::default() }).message, "cancelled");
    assert!(run(&cfg, "openrouter", None, &Page::default()).message.contains("in time"));
    assert!(!file.exists());
    std::fs::remove_dir_all(root).ok();
}
