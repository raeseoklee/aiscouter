//! Small process helpers for the programs of the worker container, where the
//! supervisor, the per-account collectors, the login gateway and the vendor
//! CLIs all run under one uid.

/// Set by the supervisor for its children: their stdin is a pipe that closes
/// when the supervisor is gone. Its first line is the child's token.
pub const SUPERVISED: &str = "AISCOUTER_SUPERVISED";

/// Make this process, and what it becomes by `exec`, the first victim when the
/// container runs out of memory (raising the own value needs no privilege). Only
/// for a step without any secret: a non-dumpable process cannot write its own
/// `/proc/self` files, so it is made dumpable. No-op off Linux.
pub fn first_oom_victim() {
    #[cfg(target_os = "linux")]
    {
        // SAFETY: plain prctl call with integer arguments.
        unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 1, 0, 0, 0) };
        let _ = std::fs::write("/proc/self/oom_score_adj", "1000");
    }
}

/// Make the process non-dumpable, so a vendor CLI (same uid) cannot read its
/// environment or memory through `/proc` or trace it. No-op off Linux.
///
/// That alone leaves a gap between `exec` and this call. In the worker image it
/// does not exist: the programs are execute-only (mode 0711, owned by root),
/// and the kernel starts a program its user cannot read as non-dumpable. See
/// [`starts_protected`].
pub fn harden() -> Result<(), String> {
    #[cfg(target_os = "linux")]
    // SAFETY: plain prctl call with integer arguments.
    unsafe {
        if libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) != 0 {
            return Err("cannot make the process non-dumpable (prctl PR_SET_DUMPABLE)".into());
        }
    }
    Ok(())
}

/// Whether the kernel starts `program` non-dumpable: this user must not be able
/// to read the file. Always true off Linux, where nothing of this applies.
pub fn starts_protected(program: &std::path::Path) -> bool {
    !cfg!(target_os = "linux") || std::fs::File::open(program).is_err()
}

/// The secret the supervisor writes as the first line into a child's stdin.
/// Not passed in the environment, which `/proc/<pid>/environ` would show for as
/// long as the process lives if it ever became readable. Call [`harden`] first. `None` when not started by the supervisor.
pub fn supervisor_secret() -> Option<String> {
    std::env::var_os(SUPERVISED)?;
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).ok()?;
    let s = line.trim().to_string();
    (!s.is_empty()).then_some(s)
}

/// In a child of the supervisor: end (as if by SIGTERM, so running work is
/// finished or cleaned up) when the supervisor dies, however it dies.
pub fn follow_supervisor() {
    if std::env::var_os(SUPERVISED).is_none() {
        return;
    }
    let watch = || {
        use std::io::Read;
        let mut b = [0u8; 16];
        // Nothing follows the first line: a return means the pipe was closed.
        while matches!(std::io::stdin().read(&mut b), Ok(n) if n > 0) {}
        // SAFETY: signalling the own process.
        unsafe { libc::kill(libc::getpid(), libc::SIGTERM) };
    };
    let _ = std::thread::Builder::new().name("parent-watch".into()).stack_size(64 * 1024).spawn(watch);
}

#[cfg(test)]
mod tests {
    /// The token-holding programs of the worker image must start non-dumpable,
    /// and no second process may keep the tokens in a readable environment.
    #[test]
    fn the_worker_image_keeps_its_protection() {
        let file = |n: &str| std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(n)).unwrap();
        assert!(file("Dockerfile.worker").contains("--chmod=0711 /out/aiscouter-agent /out/aiscouter-gateway "));
        let compose = file("compose.yaml");
        let worker = &compose[compose.find("\n  worker:\n").unwrap()..compose.find("\n  tools:\n").unwrap()];
        assert!(worker.contains("\n    init: false\n"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_execute_only_program_starts_non_dumpable() {
        use std::os::unix::fs::PermissionsExt;
        // SAFETY: plain call. Root can read everything: nothing to see then.
        if unsafe { libc::geteuid() } == 0 {
            return;
        }
        let d = std::env::temp_dir().join(format!("sw-core-proc-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let prog = d.join("prog");
        std::fs::copy("/bin/busybox", d.join("sleep")).or_else(|_| std::fs::copy("/bin/sleep", d.join("sleep"))).unwrap();
        std::fs::rename(d.join("sleep"), &prog).unwrap();
        // busybox picks its applet by argv[0].
        use std::os::unix::process::CommandExt;
        for (mode, protected) in [(0o755, false), (0o111, true)] {
            std::fs::set_permissions(&prog, std::fs::Permissions::from_mode(mode)).unwrap();
            assert_eq!(super::starts_protected(&prog), protected);
            let mut c = std::process::Command::new(&prog).arg0("sleep").arg("5").env("MARK", "secret").spawn().unwrap();
            let readable = std::fs::read(format!("/proc/{}/environ", c.id())).is_ok();
            let _ = c.kill();
            let _ = c.wait();
            assert_eq!(readable, !protected, "mode {mode:o}");
        }
        std::fs::remove_dir_all(&d).ok();
    }
}
