//! Shutdown of a collector. SIGTERM ends it at once, except while a token is
//! being refreshed: refresh tokens rotate, so between the vendor's answer and
//! the write to disk the only valid login exists in memory. Then the process
//! ends right after that step (its requests time out after 20 s).

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

static INSIDE: AtomicUsize = AtomicUsize::new(0);
static STOP: AtomicBool = AtomicBool::new(false);

pub struct Section(());

pub fn enter() -> Section {
    INSIDE.fetch_add(1, SeqCst);
    Section(())
}

impl Drop for Section {
    fn drop(&mut self) {
        if INSIDE.fetch_sub(1, SeqCst) == 1 && STOP.load(SeqCst) {
            std::process::exit(0);
        }
    }
}

#[cfg(unix)]
pub fn install_signal_handlers() {
    extern "C" fn on_signal(_: libc::c_int) {
        STOP.store(true, SeqCst);
        if INSIDE.load(SeqCst) == 0 {
            // SAFETY: _exit is async-signal-safe.
            unsafe { libc::_exit(0) }
        }
    }
    let h = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
    // SAFETY: the handler only touches atomics and calls _exit.
    unsafe {
        libc::signal(libc::SIGTERM, h);
        libc::signal(libc::SIGINT, h);
    }
}

#[cfg(not(unix))]
pub fn install_signal_handlers() {}
