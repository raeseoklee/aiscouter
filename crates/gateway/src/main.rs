//! aiscouter-gateway: takes login jobs from the hub and runs the vendor's
//! official login CLI for them (see the crate docs and README "Web login").

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use aiscouter_gateway::hub::HttpHub;
use aiscouter_gateway::runner::Runner;
use aiscouter_gateway::{launch, session, terminal};
use aiscouter_core::process;

const VERSION: &str = env!("CARGO_PKG_VERSION");

static STOP: AtomicBool = AtomicBool::new(false);
/// Sessions that have not finished cleaning up.
static ACTIVE: AtomicUsize = AtomicUsize::new(0);

fn log(msg: &str) {
    eprintln!("aiscouter-gateway: {msg}");
}

fn env(name: &str) -> Option<String> {
    aiscouter_core::env::var(name)
}

fn die(msg: &str) -> ! {
    log(msg);
    std::process::exit(2);
}

/// SIGTERM/SIGINT: exit at once when idle; with sessions running ask every one
/// of them to stop (children killed, private dirs and locks removed, results
/// reported) and exit once all are done.
fn install_signal_handlers() {
    extern "C" fn on_signal(_: libc::c_int) {
        if ACTIVE.load(Ordering::SeqCst) == 0 {
            // SAFETY: _exit is async-signal-safe.
            unsafe { libc::_exit(0) }
        }
        STOP.store(true, Ordering::SeqCst);
    }
    // SAFETY: the handler only touches atomics and calls _exit.
    unsafe {
        libc::signal(libc::SIGTERM, on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t);
        libc::signal(libc::SIGINT, on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t);
    }
}

/// Start CLIs through [`launch`], where the limits exist.
fn with_launcher(mut cfg: session::Config, exe: Option<std::path::PathBuf>) -> session::Config {
    if cfg!(target_os = "linux") {
        let exe = exe.unwrap_or_else(|| die("cannot find the own program file"));
        cfg.launcher = vec![exe.to_string_lossy().into_owned(), launch::COMMAND.into(), "--".into()];
    }
    cfg
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => {}
        Some("version" | "--version") => {
            println!("aiscouter-gateway {VERSION}");
            return;
        }
        Some(launch::COMMAND) if args.get(1).is_some_and(|a| a == "--") => {
            let e = launch::exec_cli(&args[2..]);
            eprintln!("cannot start the login command: {e}");
            std::process::exit(127);
        }
        Some("login") if (2..=3).contains(&args.len()) => {
            let exe = std::env::current_exe().ok();
            process::harden().unwrap_or_else(|e| die(&e));
            let mut cfg = with_launcher(session::config_from_env(env).unwrap_or_else(|e| die(&e)), exe);
            // In the worker container the accounts are not at the old /vol.
            if env("AISCOUTER_VOLUMES_DIR").is_none() {
                if let Some(d) = env("AISCOUTER_ACCOUNTS_DIR") {
                    cfg.volumes_dir = d.into();
                }
            }
            match terminal::login(&cfg, &args[1], args.get(2).map(String::as_str)) {
                Ok(()) => println!("Logged in: {} will be collected within a few seconds.", args[1]),
                Err(e) => die(&e),
            }
            return;
        }
        Some(_) => die("usage: aiscouter-gateway [login <account_id> [claude|codex] | version]"),
    }
    let exe = std::env::current_exe().ok();
    process::harden().unwrap_or_else(|e| die(&e));
    // Read only now that no other process can look into this one.
    let secret = process::supervisor_secret();
    let hub_url = env("AISCOUTER_HUB_URL").unwrap_or_else(|| die("AISCOUTER_HUB_URL is required"));
    let token = secret.or_else(|| env("AISCOUTER_GATEWAY_TOKEN")).unwrap_or_else(|| die("AISCOUTER_GATEWAY_TOKEN is required"));
    let cfg = with_launcher(session::config_from_env(env).unwrap_or_else(|e| die(&e)), exe);
    if !cfg.tmp_dir.is_dir() {
        die(&format!("AISCOUTER_WORK_DIR {} is not a directory", cfg.tmp_dir.display()));
    }

    install_signal_handlers();
    process::follow_supervisor();
    let removed = session::remove_own_stale_locks(&cfg.volumes_dir);
    session::remove_stale_private_dirs(&cfg);
    log(&format!(
        "{VERSION} starting: accounts in {}, up to {} concurrent login(s), timeout {}s, work dir {}{}",
        cfg.volumes_dir.display(),
        cfg.max_sessions,
        cfg.timeout.as_secs(),
        cfg.tmp_dir.display(),
        if removed > 0 { format!(", removed {removed} stale lock(s)") } else { String::new() }
    ));

    let hub = Arc::new(HttpHub::new(&hub_url, &token));
    let mut runner = Runner::new(hub, Arc::new(cfg), &STOP, &ACTIVE, log);
    // After a SIGTERM, exit as soon as the last session has cleaned up instead
    // of waiting for the long poll in flight.
    runner.on_stopped_idle = Some(|| {
        log("stopped");
        std::process::exit(0);
    });
    runner.run();
    log("stopped");
}
