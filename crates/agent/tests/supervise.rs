//! The real supervisor with real worker processes (mock provider), a script as
//! the login gateway and a tiny in-process hub. No vendor is contacted.
#![cfg(unix)]

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const TOKEN: &str = "ingest-token-for-the-test";
const GW_TOKEN: &str = "gateway-token-for-the-test";

#[derive(Default)]
struct State {
    list: Value,
    snapshots: Vec<String>,
    report: Value,
    deleted: Vec<Value>,
    undone: Vec<Value>,
    instances: Vec<Value>,
    /// Answer everything with an error.
    broken: bool,
}

struct Hub {
    state: Arc<Mutex<State>>,
    url: String,
}

fn serve(state: &Mutex<State>, mut s: TcpStream) -> Option<()> {
    let mut r = BufReader::new(s.try_clone().ok()?);
    let (mut first, mut len, mut auth) = (String::new(), 0, false);
    r.read_line(&mut first).ok()?;
    loop {
        let mut l = String::new();
        r.read_line(&mut l).ok()?;
        let l = l.trim().to_ascii_lowercase();
        if l.is_empty() {
            break;
        }
        if let Some(v) = l.strip_prefix("content-length:") {
            len = v.trim().parse().ok()?;
        }
        auth |= l == format!("authorization: bearer {TOKEN}");
    }
    let mut body = vec![0; len];
    r.read_exact(&mut body).ok()?;
    let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let mut answer = |code: &str, b: &str| {
        let _ = write!(s, "HTTP/1.1 {code}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{b}", b.len());
    };
    if state.lock().unwrap().broken {
        answer("500 Internal Server Error", "");
    } else if !auth {
        answer("401 Unauthorized", "");
    } else if first.contains("/collector/desired") {
        let rev: i64 = first.split("rev=").nth(1).and_then(|x| x.split([' ', '&']).next()).and_then(|x| x.parse().ok()).unwrap_or(-1);
        let end = Instant::now() + Duration::from_millis(500);
        loop {
            let l = state.lock().unwrap().list.clone();
            if l["revision"].as_i64() != Some(rev) {
                answer("200 OK", &l.to_string());
                break;
            }
            if Instant::now() > end {
                answer("204 No Content", "");
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    } else {
        let mut g = state.lock().unwrap();
        if first.contains("/collector/report") {
            g.deleted.extend(body["deleted"].as_array().into_iter().flatten().cloned());
            g.undone.extend(body.get("undone_import").cloned());
            g.report = body;
        } else if first.contains("/ingest") {
            g.instances.push(body["instance"].clone());
            g.snapshots.push(body["account_id"].as_str().unwrap_or("").into());
        }
        drop(g);
        answer("204 No Content", "");
    }
    Some(())
}

impl Hub {
    fn start() -> Hub {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let state = Arc::new(Mutex::new(State::default()));
        let st = state.clone();
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let st = st.clone();
                std::thread::spawn(move || serve(&st, s));
            }
        });
        Hub { state, url }
    }
    fn list(&self, rev: i64, on: &[&str], delete: &[&str]) {
        let a: Vec<_> = on.iter().map(|i| json!({ "account_id": i, "provider": "mock", "enabled": true })).collect();
        self.state.lock().unwrap().list = json!({ "revision": rev, "paused": null, "accounts": a, "delete": delete });
    }
    fn posts(&self, id: &str) -> usize {
        self.state.lock().unwrap().snapshots.iter().filter(|s| *s == id).count()
    }
}

struct Site {
    root: PathBuf,
    sup: Option<Child>,
}

impl Site {
    fn new(name: &str) -> Site {
        let root = std::env::temp_dir().join(format!("sw-sup-it-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("accounts")).unwrap();
        let gw = root.join("gateway");
        let script = format!("#!/bin/sh\nenv > {0}/gw.env\nread -r secret\necho $secret > {0}/gw.secret\necho $$ > {0}/gw.pid\nexec sleep 600\n", root.display());
        std::fs::write(&gw, script).unwrap();
        std::fs::set_permissions(&gw, std::fs::Permissions::from_mode(0o755)).unwrap();
        Site { root, sup: None }
    }
    fn accounts(&self) -> PathBuf {
        self.root.join("accounts")
    }
    fn start(&mut self, url: &str, extra: &[(&str, &str)]) {
        let mut c = Command::new(env!("CARGO_BIN_EXE_aiscouter-agent"));
        c.arg("supervise")
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("AISCOUTER_HUB_URL", url)
            .env("AISCOUTER_TOKEN", TOKEN)
            .env("AISCOUTER_GATEWAY_TOKEN", GW_TOKEN)
            .env("AISCOUTER_ACCOUNTS_DIR", self.accounts())
            .env("AISCOUTER_GATEWAY_BIN", self.root.join("gateway"))
            .envs(extra.iter().copied())
            .stdin(Stdio::null())
            .stderr(Stdio::null());
        self.sup = Some(c.spawn().unwrap());
    }
    fn pid(&self) -> u32 {
        self.sup.as_ref().unwrap().id()
    }
    fn gw_pid(&self) -> Option<u32> {
        std::fs::read_to_string(self.root.join("gw.pid")).ok()?.trim().parse().ok()
    }
}

impl Drop for Site {
    fn drop(&mut self) {
        if let Some(mut c) = self.sup.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        if let Some(p) = self.gw_pid() {
            signal(p, libc::SIGKILL);
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn signal(pid: u32, sig: i32) -> bool {
    // SAFETY: plain kill; signal 0 only checks.
    unsafe { libc::kill(pid as libc::pid_t, sig) == 0 }
}

fn until(what: &str, secs: u64, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(secs);
    while !f() {
        assert!(Instant::now() < end, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// Worker processes of one supervisor (its `run` children).
fn workers(sup: u32) -> Vec<u32> {
    let out = Command::new("ps").args(["-axo", "pid=,ppid=,args="]).output().unwrap().stdout;
    String::from_utf8_lossy(&out)
        .lines()
        .filter_map(|l| {
            let mut f = l.split_whitespace();
            let (pid, ppid) = (f.next()?.parse().ok()?, f.next()?.parse::<u32>().ok()?);
            (ppid == sup && l.trim_end().ends_with(" run")).then_some(pid)
        })
        .collect()
}

#[test]
fn runs_restarts_deletes_and_stops() {
    let hub = Hub::start();
    hub.list(1, &["mock-a"], &[]);
    let mut s = Site::new("life");
    s.start(&hub.url, &[]);
    until("first snapshot", 10, || hub.posts("mock-a") == 1);
    until("gateway", 5, || s.gw_pid().is_some());
    // Each child gets only its own secret.
    let env = std::fs::read_to_string(s.root.join("gw.env")).unwrap();
    assert!(!env.contains(GW_TOKEN) && !env.contains(TOKEN), "no token in an environment: {env}");
    assert_eq!(std::fs::read_to_string(s.root.join("gw.secret")).unwrap().trim(), GW_TOKEN);
    assert!(env.contains(&format!("AISCOUTER_VOLUMES_DIR={}", s.accounts().display())));

    // A new account is picked up within three seconds.
    let t = Instant::now();
    hub.list(2, &["mock-a", "mock-b"], &[]);
    until("second account", 3, || hub.posts("mock-b") == 1);
    assert!(t.elapsed() < Duration::from_secs(3));
    assert!(s.accounts().join("mock-b").is_dir());

    // Killing every worker: they come back, the gateway is not touched.
    let (gw, old) = (s.gw_pid(), workers(s.pid()));
    assert_eq!(old.len(), 2);
    for p in &old {
        signal(*p, libc::SIGKILL);
    }
    until("workers are back", 10, || hub.posts("mock-a") == 2 && hub.posts("mock-b") == 2);
    assert_eq!(s.gw_pid(), gw);
    until("reported", 5, || hub.state.lock().unwrap().report["workers"][0]["restarts"] == 1);
    // And the other way round.
    let now = workers(s.pid());
    signal(gw.unwrap(), libc::SIGKILL);
    until("gateway is back", 10, || s.gw_pid() != gw);
    assert_eq!(workers(s.pid()), now);

    // Deletion: process gone, directory gone, reported.
    std::fs::write(s.accounts().join("mock-a/auth.json"), "x").unwrap();
    hub.list(3, &["mock-b"], &["mock-a"]);
    until("deletion reported", 5, || hub.state.lock().unwrap().deleted.contains(&json!("mock-a")));
    assert!(!s.accounts().join("mock-a").exists());
    assert_eq!(workers(s.pid()).len(), 1);

    // SIGTERM ends everything quickly.
    let gwpid = s.gw_pid().unwrap();
    let left = workers(s.pid());
    let t = Instant::now();
    signal(s.pid(), libc::SIGTERM);
    let st = s.sup.take().unwrap().wait().unwrap();
    assert!(st.success() && t.elapsed() < Duration::from_secs(5), "{st} after {:?}", t.elapsed());
    for p in left.iter().chain([&gwpid]) {
        assert!(!signal(*p, 0), "{p} is still there");
    }
}

#[test]
fn survives_a_hub_outage_and_leaves_no_orphans() {
    let hub = Hub::start();
    hub.list(7, &["mock-a", "mock-b"], &[]);
    let mut s = Site::new("outage");
    s.start(&hub.url, &[("AISCOUTER_WEB_LOGIN", "off")]);
    until("both run", 10, || workers(s.pid()).len() == 2);
    until("list saved", 5, || s.accounts().join(".desired.json").exists());
    assert!(s.gw_pid().is_none(), "web login is off");

    // SIGKILL: no chance to clean up, the workers still end by themselves.
    let orphans = workers(s.pid());
    let mut c = s.sup.take().unwrap();
    c.kill().unwrap();
    c.wait().unwrap();
    until("orphans end", 5, || orphans.iter().all(|p| !signal(*p, 0)));

    // Restarted while the hub is down: the last list is used.
    let dead = "http://127.0.0.1:9";
    s.start(dead, &[("AISCOUTER_WEB_LOGIN", "off")]);
    until("workers from the saved list", 10, || workers(s.pid()).len() == 2);
    assert!(std::fs::read_to_string(s.accounts().join(".desired.json")).unwrap().contains("\"revision\":7"));

    // Logins that were exported are not used, hub or no hub.
    signal(s.pid(), libc::SIGTERM);
    s.sup.take().unwrap().wait().unwrap();
    std::fs::write(Path::new(&s.accounts()).join(".exported"), "").unwrap();
    s.start(dead, &[("AISCOUTER_WEB_LOGIN", "off")]);
    std::thread::sleep(Duration::from_millis(1500));
    assert!(workers(s.pid()).is_empty());
}

#[test]
fn after_an_error_the_whole_list_is_fetched_again() {
    let hub = Hub::start();
    hub.list(5, &["mock-a"], &[]);
    let mut s = Site::new("refetch");
    s.start(&hub.url, &[("AISCOUTER_WEB_LOGIN", "off")]);
    until("collecting", 10, || hub.posts("mock-a") == 1);
    let g = hub.state.lock().unwrap();
    assert!(g.instances[0].is_string() && g.instances[0] == g.report["instance"], "snapshots carry the supervisor's id");
    drop(g);
    // The hub is restarted with open ingest: same revision, but paused.
    hub.state.lock().unwrap().broken = true;
    std::thread::sleep(Duration::from_millis(800));
    hub.state.lock().unwrap().list["paused"] = json!("open_ingest");
    hub.state.lock().unwrap().broken = false;
    until("collectors stop", 15, || workers(s.pid()).is_empty());
}

#[test]
fn a_pause_left_by_an_interrupted_import_ends() {
    use aiscouter_core::volume::{FileLock, Mode, IMPORT_LOCK};
    let hub = Hub::start();
    let mut s = Site::new("imp-pause");
    hub.list(3, &["mock-a"], &[]);
    {
        let mut g = hub.state.lock().unwrap();
        g.list["paused"] = json!("exported");
        g.list["import_pause"] = json!("beef");
    }
    // The tool is still there (waiting for the collectors to stop): hands off.
    let tool = FileLock::try_take(&s.accounts().join(IMPORT_LOCK), Mode::Exclusive).unwrap().unwrap();
    s.start(&hub.url, &[("AISCOUTER_WEB_LOGIN", "off")]);
    std::thread::sleep(Duration::from_secs(3));
    assert!(hub.state.lock().unwrap().undone.is_empty());
    drop(tool);
    until("the hub is told", 8, || hub.state.lock().unwrap().undone.contains(&json!("beef")));
}

#[test]
fn an_interrupted_import_is_repaired_before_anything_is_collected() {
    use aiscouter_core::volume::{account_dir, pending_imports, Exchange};
    for committed in [false, true] {
        let hub = Hub::start();
        let mut s = Site::new(if committed { "imp-done" } else { "imp-undo" });
        let base = s.accounts();
        std::fs::write(account_dir(&base, "mock-a", true).unwrap().join("f"), "old").unwrap();
        let x = Exchange::create(&base, "cafe").unwrap();
        std::fs::write(account_dir(&x.new_dir(), "mock-a", true).unwrap().join("f"), "new").unwrap();
        x.swap(vec!["mock-a".into()], vec!["mock-a".into()], &mut |_| {}).unwrap();

        // Without the hub nobody knows how it ended: nothing may run.
        std::fs::write(base.join(".desired.json"), r#"{"revision":1,"accounts":[{"account_id":"mock-a","provider":"mock","enabled":true}]}"#).unwrap();
        hub.list(1, &["mock-a"], &[]);
        hub.state.lock().unwrap().list["import_id"] = if committed { json!("cafe") } else { json!("an earlier one") };
        hub.state.lock().unwrap().broken = true;
        s.start(&hub.url, &[("AISCOUTER_WEB_LOGIN", "off")]);
        std::thread::sleep(Duration::from_millis(2500));
        assert_eq!((pending_imports(&base).unwrap().len(), hub.posts("mock-a")), (1, 0));

        hub.state.lock().unwrap().broken = false;
        until("repaired", 10, || pending_imports(&base).unwrap().is_empty());
        assert_eq!(std::fs::read_to_string(base.join("mock-a/f")).unwrap(), if committed { "new" } else { "old" });
        until("collecting", 10, || hub.posts("mock-a") == 1);
        if !committed {
            until("the hub is told", 5, || hub.state.lock().unwrap().undone.contains(&json!("cafe")));
        }
    }
}
