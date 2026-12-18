//! Run a command under a pseudo-terminal (openpty + setsid + controlling tty).
//! No shell is involved: argv is passed to execve as is.

use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};

pub struct PtyChild {
    pub child: Child,
    /// Master side: read the child's output, write its input.
    pub master: File,
}

fn cloexec(fd: i32) -> io::Result<()> {
    // SAFETY: plain fcntl on a descriptor we own.
    if unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Spawn `argv` with exactly the environment `env` in `cwd`, attached to a new
/// pty of `cols` x `rows`. The child leads its own session and process group
/// (so the whole group can be signalled with `kill(-pid, ...)`).
pub fn spawn(argv: &[String], env: &[(String, String)], cwd: &Path, cols: u16, rows: u16) -> io::Result<PtyChild> {
    let (prog, args) = argv.split_first().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "empty command"))?;
    let mut master: libc::c_int = -1;
    let mut slave: libc::c_int = -1;
    let mut ws = libc::winsize { ws_row: rows, ws_col: cols, ws_xpixel: 0, ws_ypixel: 0 };
    // SAFETY: out-pointers are valid; name and termios are null (allowed).
    let r = unsafe { libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null_mut(), &raw mut ws as _) };
    if r != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: openpty returned two fresh descriptors that we now own.
    let master = unsafe { OwnedFd::from_raw_fd(master) };
    let slave = unsafe { OwnedFd::from_raw_fd(slave) };
    cloexec(master.as_raw_fd())?;
    cloexec(slave.as_raw_fd())?;

    let child = {
        let mut cmd = Command::new(prog);
        cmd.args(args)
            .env_clear()
            .envs(env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .current_dir(cwd)
            .stdin(Stdio::from(slave.try_clone()?))
            .stdout(Stdio::from(slave.try_clone()?))
            .stderr(Stdio::from(slave));
        // SAFETY: only async-signal-safe calls between fork and exec.
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(io::Error::last_os_error());
                }
                #[allow(clippy::useless_conversion)]
                if libc::ioctl(0, libc::TIOCSCTTY.into(), 0) == -1 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        cmd.spawn()?
        // `cmd` (and with it our copies of the slave side) is dropped here, so
        // reads on the master see EOF/EIO once the child side is closed.
    };
    Ok(PtyChild { child, master: File::from(master) })
}

/// Signal the child's whole process group.
pub fn kill_group(pid: u32, sig: i32) {
    // SAFETY: kill with a negative pid signals the process group led by `pid`.
    unsafe {
        libc::kill(-(pid as libc::pid_t), sig);
    }
}

/// Wait until `fd` is readable or `timeout_ms` passes. Returns true if readable
/// (or hung up / errored, which a read will then report).
pub fn wait_readable(fd: i32, timeout_ms: i32) -> bool {
    let mut p = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
    // SAFETY: one valid pollfd.
    let r = unsafe { libc::poll(&mut p, 1, timeout_ms) };
    r > 0
}
