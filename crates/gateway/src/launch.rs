//! Starting a vendor CLI so that it cannot hurt the rest of the container.
//!
//! The gateway starts `aiscouter-gateway exec-cli -- <cli> <args>`, and that
//! short-lived step limits itself and then becomes the CLI. It is a program of
//! its own (not code between fork and exec) because the gateway is
//! non-dumpable, and a fork of it can neither use `/proc/self` nor be made
//! dumpable without exposing the gateway's token for a moment.

use aiscouter_core::process;
use std::os::unix::process::CommandExt;

pub const COMMAND: &str = "exec-cli";

/// Processes and threads the uid may have before a CLI cannot create more.
/// Well below the container's pid limit, so a runaway CLI cannot keep the
/// supervisor from starting collectors.
#[cfg(target_os = "linux")]
const MAX_PROCS: libc::rlim_t = 640;

/// Limit this process and replace it by `argv`. Returns only on failure.
pub fn exec_cli(argv: &[String]) -> std::io::Error {
    process::first_oom_victim();
    #[cfg(target_os = "linux")]
    // SAFETY: plain calls with valid arguments; failures only mean less limits.
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 10);
        let r = libc::rlimit { rlim_cur: MAX_PROCS, rlim_max: MAX_PROCS };
        libc::setrlimit(libc::RLIMIT_NPROC, &r);
        // Do not outlive the gateway.
        libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
    }
    match argv.split_first() {
        Some((prog, args)) => std::process::Command::new(prog).args(args).exec(),
        None => std::io::Error::new(std::io::ErrorKind::InvalidInput, "empty command"),
    }
}
