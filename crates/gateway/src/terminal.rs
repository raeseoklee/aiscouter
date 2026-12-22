//! `aiscouter-gateway login <account_id>`: the same login as from the page,
//! run in a terminal (for a setup without web login, or when the page cannot
//! be used). Same lock, private directories and credential handover.

use crate::hub::Job;
use crate::session::{self, Config, LockGuard, PrivateDir, TERMINAL_OWNER};
use aiscouter_core::login_lock;
use std::process::Command;

/// `claude-...` and `codex-...` ids name their provider.
fn provider_of(id: &str) -> Option<&'static str> {
    ["claude", "codex"].into_iter().find(|p| id.strip_prefix(p).is_some_and(|r| r.starts_with('-')))
}

pub fn login(cfg: &Config, id: &str, provider: Option<&str>) -> Result<(), String> {
    let provider = provider.or_else(|| provider_of(id)).ok_or("which provider? usage: aiscouter-gateway login <account_id> <claude|codex>")?;
    // Unlike a web login this does not know the account list: a mistyped id
    // must not create a directory.
    if aiscouter_core::volume::account_dir(&cfg.volumes_dir, id, false).is_err() {
        return Err(format!("there is no account {id} (add it on the page first)"));
    }
    let job = Job { session_id: String::new(), account_id: id.into(), provider: provider.into(), base_url: None };
    let (dir, argv, cred) = session::prepare(cfg, &job)?;
    if login_lock::active(&dir, login_lock::now_unix()) {
        return Err("another login is in progress for this account".into());
    }
    let io = |what: &'static str| move |e: std::io::Error| format!("{what}: {}", e.kind());
    let _lock = LockGuard::create_for(&dir, login_lock::now_unix(), TERMINAL_OWNER).map_err(io("cannot write to the account's directory"))?;
    let work = PrivateDir::create_named(&cfg.tmp_dir, "aiscouter-terminal").map_err(io("cannot create a private directory"))?;
    let home = PrivateDir::create_named(&cfg.home, "aiscouter-terminal-home").map_err(io("cannot create a private directory"))?;
    // Ctrl-C ends the CLI (same terminal); this process stays to clean up. A
    // handler, unlike SIG_IGN, is not inherited by the CLI.
    extern "C" fn nothing(_: libc::c_int) {}
    let h = nothing as extern "C" fn(libc::c_int) as libc::sighandler_t;
    for sig in [libc::SIGINT, libc::SIGQUIT, libc::SIGHUP] {
        // SAFETY: installs a handler that does nothing.
        unsafe { libc::signal(sig, h) };
    }
    let mut full = cfg.launcher.iter().chain(argv);
    let prog = full.next().ok_or("empty login command")?;
    let status = Command::new(prog)
        .args(full)
        .env_clear()
        .envs(session::child_env(cfg, &home.path().to_string_lossy(), &work.path().to_string_lossy()))
        .current_dir(home.path())
        .status()
        .map_err(io("cannot start the login command"))?;
    if !status.success() {
        return Err(format!("the login command did not succeed ({status})"));
    }
    let made = work.path().join(cred);
    if !session::credential_present(&made) {
        return Err("the login command finished but did not write a credential file".into());
    }
    session::install_credential(&made, &dir, cred).map_err(io("cannot store the login"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_login_stores_the_credential_and_cleans_up() {
        let d = std::env::temp_dir().join(format!("sw-gw-term-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for s in ["vol/claude-01", "vol/other", "home", "work"] {
            std::fs::create_dir_all(d.join(s)).unwrap();
        }
        let sh = |script: &str| vec!["/bin/sh".to_string(), "-c".into(), script.into()];
        let mut cfg = Config::new(d.join("vol"), sh("printf cred > $CLAUDE_CONFIG_DIR/.credentials.json"), sh("exit 3"));
        cfg.home = d.join("home");
        cfg.tmp_dir = d.join("work");
        login(&cfg, "claude-01", None).unwrap();
        assert_eq!(std::fs::read_to_string(d.join("vol/claude-01/.credentials.json")).unwrap(), "cred");
        assert!(login(&cfg, "other", None).unwrap_err().contains("which provider"));
        assert!(login(&cfg, "other", Some("codex")).unwrap_err().contains("did not succeed"));
        assert!(login(&cfg, "claude-99", None).unwrap_err().contains("no account"));
        assert!(!d.join("vol/claude-99").exists());
        assert!(login(&cfg, "../x", Some("claude")).is_err());
        for left in ["home", "work", "vol/other"] {
            assert_eq!(std::fs::read_dir(d.join(left)).unwrap().count(), 0, "{left}");
        }
        std::fs::write(d.join("vol/claude-01").join(login_lock::FILE), login_lock::contents(login_lock::now_unix(), "gateway")).unwrap();
        assert!(login(&cfg, "claude-01", None).unwrap_err().contains("in progress"));
        std::fs::remove_dir_all(&d).ok();
    }
}
