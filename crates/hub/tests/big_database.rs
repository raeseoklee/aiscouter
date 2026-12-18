//! Export, download and import of a database much larger than SQLite's cache,
//! when the data directory is the only place that can be written to, as in the
//! containers (read-only root, no /tmp). On macOS a sandbox takes the other
//! temporary directories away; in a container the test relies on its setup.
#![cfg(unix)]

use rusqlite::Connection;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

const PW: &str = "a long passphrase";

/// A command that can write only below `root`.
fn confined(program: &str, root: &Path) -> Command {
    let mut c;
    if cfg!(target_os = "macos") {
        let root = root.canonicalize().unwrap();
        let rule = format!("(version 1)(allow default)(deny file-write*)(allow file-write* (subpath \"{}\") (literal \"/dev/null\"))", root.display());
        c = Command::new("/usr/bin/sandbox-exec");
        c.args(["-p", &rule, program]);
    } else {
        c = Command::new(program);
    }
    c.env_clear()
        .current_dir("/")
        .env("AISCOUTER_DATA_DIR", root.join("data"))
        .env("AISCOUTER_ACCOUNTS_DIR", root.join("accounts"))
        .env("AISCOUTER_BACKUP_DIR", root.join("backup"));
    c
}

fn tools(root: &Path, args: &[&str]) -> Output {
    confined(env!("CARGO_BIN_EXE_aiscouter-tools"), root).args(args).env("AISCOUTER_BACKUP_PASSPHRASE", PW).stdin(Stdio::null()).output().unwrap()
}

fn ok(o: &Output) {
    assert!(o.status.success(), "{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
}

fn site(name: &str) -> PathBuf {
    // AISCOUTER_TEST_DIR: where to work when the temp dir is read-only.
    let base = std::env::var_os("AISCOUTER_TEST_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
    let root = base.join(format!("sw-big-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for d in ["data", "accounts/claude-a", "backup"] {
        std::fs::create_dir_all(root.join(d)).unwrap();
    }
    root
}

fn samples(root: &Path) -> i64 {
    Connection::open(root.join("data/aiscouter.db")).unwrap().query_row("SELECT COUNT(*) FROM samples", [], |r| r.get(0)).unwrap()
}

#[test]
fn a_large_database_needs_no_room_outside_the_data_directory() {
    let a = site("a");
    ok(&tools(&a, &["export", "--no-credentials"])); // creates the database
    let db = a.join("data/aiscouter.db");
    let c = Connection::open(&db).unwrap();
    c.execute_batch(
        "INSERT INTO managed (account_id, provider, label, created_at) VALUES ('claude-a', 'claude', 'A', 1);
         PRAGMA synchronous = OFF;
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 2000000)
         INSERT INTO samples SELECT 'claude-' || (i % 23), 'weekly', unixepoch() - i, i % 100, unixepoch() FROM n;
         PRAGMA wal_checkpoint(TRUNCATE);",
    )
    .unwrap();
    drop(c);
    let size = std::fs::metadata(&db).unwrap().len();
    assert!(size >= 100 << 20, "{size}");
    std::fs::write(a.join("accounts/claude-a/.credentials.json"), "SECRET").unwrap();

    // What a crashed run left behind is removed at the next start.
    let work = a.join("data/.work");
    for f in [work.join("etilqs_0123"), work.join("tmp-abc"), a.join("data/.aiscouter-tmp-old")] {
        std::fs::write(f, "x").unwrap();
    }
    ok(&tools(&a, &["export", "--no-credentials", "--out", "h.aisb"]));
    let left: Vec<_> = std::fs::read_dir(&work).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(left, [".lock"]);
    assert!(!a.join("data/.aiscouter-tmp-old").exists());
    assert_eq!(std::fs::metadata(&work).unwrap().permissions().mode() & 0o777, 0o700);

    // Also while another process (the hub) uses the directory; a file in use stays.
    use aiscouter_core::volume::{FileLock, Mode};
    let shared = FileLock::try_take(&work.join(".lock"), Mode::Shared).unwrap().unwrap();
    for f in ["tmp-dead", "tmp-live"] {
        std::fs::create_dir(work.join(f)).unwrap();
        std::fs::write(work.join(f).join("file"), "x").unwrap();
    }
    let live = FileLock::try_take(&work.join("tmp-live/.lock"), Mode::Exclusive).unwrap().unwrap();
    std::thread::sleep(Duration::from_millis(2500));
    ok(&tools(&a, &["export", "--no-credentials", "--out", "h2.aisb"]));
    assert!(!work.join("tmp-dead").exists() && work.join("tmp-live").exists());
    drop((live, shared));
    std::fs::remove_file(a.join("backup/h2.aisb")).unwrap();

    // The page's download, from the hub itself.
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut hub = confined(env!("CARGO_BIN_EXE_aiscouter-hub"), &a)
        .env("AISCOUTER_LISTEN", format!("127.0.0.1:{port}"))
        .env("AISCOUTER_TOKEN", "ingest-token-0123456789")
        .env("AISCOUTER_LOGIN_PASSWORD", "l0gin-secret")
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let t = Instant::now();
    let mut s = loop {
        match TcpStream::connect(("127.0.0.1", port)) {
            Ok(s) => break s,
            Err(_) if t.elapsed() < Duration::from_secs(20) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => panic!("{e}"),
        }
    };
    write!(s, "GET /api/v1/manage/backup HTTP/1.1\r\nhost: x\r\nconnection: close\r\nx-aiscouter-request: 1\r\nauthorization: Basic OmwwZ2luLXNlY3JldA==\r\n\r\n").unwrap();
    let mut got = Vec::new();
    s.read_to_end(&mut got).unwrap();
    hub.kill().unwrap();
    hub.wait().unwrap();
    assert!(got.starts_with(b"HTTP/1.1 200"), "{}", String::from_utf8_lossy(&got[..got.len().min(300)]));
    assert!(got.len() as u64 > 90 << 20, "{}", got.len());
    drop(got);

    // Full export, and an import that replaces another large installation.
    ok(&tools(&a, &["export", "--out", "f.aisb"]));
    let b = site("b");
    std::fs::copy(&db, b.join("data/aiscouter.db")).unwrap();
    for f in ["f.aisb", "h.aisb"] {
        std::fs::rename(a.join("backup").join(f), b.join("backup").join(f)).unwrap();
    }
    Connection::open(b.join("data/aiscouter.db")).unwrap().execute("DELETE FROM samples WHERE t > unixepoch() - 500000", []).unwrap();
    ok(&tools(&b, &["import", "f.aisb", "--replace", "--yes"]));
    assert_eq!(samples(&b), 2_000_000);
    assert_eq!(std::fs::read_to_string(b.join("accounts/claude-a/.credentials.json")).unwrap(), "SECRET");
    for d in [a, b] {
        std::fs::remove_dir_all(d).unwrap();
    }
}

#[test]
fn migrate_volumes_fails_when_logins_are_missing() {
    let s = site("expect");
    ok(&tools(&s, &["export", "--no-credentials"]));
    Connection::open(s.join("data/aiscouter.db"))
        .unwrap()
        .execute_batch("INSERT INTO managed (account_id, provider, created_at) VALUES ('claude-a', 'claude', 1), ('claude-b', 'claude', 1), ('codex-c', 'codex', 1);")
        .unwrap();
    let old = s.join("old");
    let login = |id: &str, file: &str| {
        std::fs::create_dir_all(old.join(id)).unwrap();
        std::fs::write(old.join(id).join(file), "SECRET").unwrap();
    };
    login("claude-a", ".credentials.json");
    std::fs::create_dir_all(old.join("claude-b")).unwrap();
    let run = |extra: &[&str]| {
        let o = tools(&s, &[&["migrate-volumes", "--from", old.to_str().unwrap()], extra].concat());
        (o.status.success(), String::from_utf8_lossy(&o.stderr).into_owned())
    };
    let (good, err) = run(&["--expect", "3"]);
    assert!(
        !good && err.contains("only 1 of the expected 3") && err.contains("no volume found: codex-c") && err.contains("no saved login: claude-b"),
        "{err}"
    );
    assert!(!run(&[]).0, "also without a number");
    login("claude-b", ".credentials.json");
    login("codex-c", "auth.json");
    assert!(run(&["--expect", "3"]).0);
    let (good, err) = run(&["--expect", "4"]);
    assert!(!good && err.contains("only 3 of the expected 4"), "{err}");
    assert!(!run(&["--expect", "many"]).0);
    std::fs::remove_dir_all(&s).unwrap();
}
