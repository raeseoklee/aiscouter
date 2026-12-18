//! The gateway's main loop: long-poll the hub for login jobs and run each one
//! on its own worker thread, up to `max_sessions` at a time.
//!
//! Shared state is only: the hub client and the configuration (both
//! read-only), the stop flag and active counter (atomics), and the map of live
//! sessions (behind a mutex). Everything a session touches on disk (lock file,
//! private config dir, private HOME, pty) belongs to that session alone. A
//! worker never panics on purpose: `session::run` reports every failure as an
//! `Outcome`, and thread creation errors are handled, not unwrapped (release
//! builds abort on panic, which would take every session down).

use crate::hub::{Hub, Job};
use crate::session::{self, Config};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// Live sessions: session id -> account id.
#[derive(Default)]
struct Live {
    map: Mutex<HashMap<String, String>>,
    changed: Condvar,
}

impl Live {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
        self.map.lock().unwrap_or_else(|e| e.into_inner())
    }
}

pub struct Runner {
    hub: Arc<dyn Hub>,
    cfg: Arc<Config>,
    /// Set by SIGTERM/SIGINT: take no new job, stop running sessions.
    stop: &'static AtomicBool,
    /// Sessions that have not finished cleaning up (read by the signal handler).
    active: &'static AtomicUsize,
    live: Arc<Live>,
    log: fn(&str),
    /// Long-poll wait for `next` (seconds).
    pub poll_wait_secs: u64,
    /// Pause after a failed hub request.
    pub retry_pause: Duration,
    /// Called by the last worker to finish after a stop was requested, so the
    /// process can exit without waiting for the main loop's long poll.
    pub on_stopped_idle: Option<fn()>,
}

impl Runner {
    pub fn new(hub: Arc<dyn Hub>, cfg: Arc<Config>, stop: &'static AtomicBool, active: &'static AtomicUsize, log: fn(&str)) -> Self {
        Runner { hub, cfg, stop, active, live: Arc::new(Live::default()), log, poll_wait_secs: 25, retry_pause: Duration::from_secs(5), on_stopped_idle: None }
    }

    /// Ids of the sessions running now.
    pub fn live_ids(&self) -> Vec<String> {
        self.live.lock().keys().cloned().collect()
    }

    /// Sleep up to `d`, waking early on stop or when a worker finishes.
    fn pause(&self, d: Duration) {
        let end = Instant::now() + d;
        let mut g = self.live.lock();
        let start_len = g.len();
        while !self.stop.load(Ordering::SeqCst) && g.len() == start_len {
            let now = Instant::now();
            if now >= end {
                break;
            }
            let step = (end - now).min(Duration::from_millis(250));
            g = self.live.changed.wait_timeout(g, step).map(|r| r.0).unwrap_or_else(|e| e.into_inner().0);
        }
    }

    /// Run until the stop flag is set, then wait for every worker to clean up.
    pub fn run(&self) {
        let max = self.cfg.max_sessions.max(1);
        let mut last_err: Option<String> = None;
        while !self.stop.load(Ordering::SeqCst) {
            let (ids, free) = {
                let g = self.live.lock();
                (g.keys().cloned().collect::<Vec<_>>(), max.saturating_sub(g.len()))
            };
            // At capacity: still poll (without taking a job) so the hub knows
            // which sessions are alive, then wait for a free slot.
            let wait = if free == 0 { 0 } else { self.poll_wait_secs };
            match self.hub.next_job(wait, &ids, free) {
                Ok(job) => {
                    if last_err.take().is_some() {
                        (self.log)("hub reachable again");
                    }
                    match job {
                        Some(job) => self.dispatch(job),
                        None if free == 0 => self.pause(Duration::from_secs(10)),
                        None => {}
                    }
                }
                Err(e) => {
                    if last_err.as_deref() != Some(e.as_str()) {
                        (self.log)(&e);
                        last_err = Some(e);
                    }
                    self.pause(self.retry_pause);
                }
            }
        }
        self.wait_idle();
    }

    /// Block until no session is live.
    pub fn wait_idle(&self) {
        let mut g = self.live.lock();
        while !g.is_empty() {
            g = self.live.changed.wait_timeout(g, Duration::from_millis(200)).map(|r| r.0).unwrap_or_else(|e| e.into_inner().0);
        }
    }

    fn refuse(&self, job: &Job, msg: &str) {
        let _ = self.hub.finish(&job.session_id, false, None, msg);
    }

    /// Start a worker for `job` (or refuse it).
    fn dispatch(&self, job: Job) {
        self.active.fetch_add(1, Ordering::SeqCst);
        if self.stop.load(Ordering::SeqCst) {
            self.refuse(&job, "the login gateway is shutting down");
            self.active.fetch_sub(1, Ordering::SeqCst);
            return;
        }
        {
            let mut g = self.live.lock();
            if g.values().any(|a| a == &job.account_id) {
                drop(g);
                self.refuse(&job, "a login for this account is still running in the gateway");
                self.active.fetch_sub(1, Ordering::SeqCst);
                return;
            }
            g.insert(job.session_id.clone(), job.account_id.clone());
        }
        // Logs never carry CLI output, typed input or codes.
        (self.log)(&format!("login started: account {} ({})", job.account_id, job.provider));
        let (hub, cfg, live, stop, active, log, idle) = (self.hub.clone(), self.cfg.clone(), self.live.clone(), self.stop, self.active, self.log, self.on_stopped_idle);
        let sid = job.session_id.clone();
        let spawned = std::thread::Builder::new().name(format!("login-{}", job.account_id)).spawn(move || {
            let out = session::run(&*hub, &cfg, &job, stop);
            log(&format!("login finished: account {}: {}", job.account_id, out.message));
            live.lock().remove(&job.session_id);
            live.changed.notify_all();
            if active.fetch_sub(1, Ordering::SeqCst) == 1 && stop.load(Ordering::SeqCst) {
                if let Some(f) = idle {
                    f();
                }
            }
        });
        if spawned.is_err() {
            self.live.lock().remove(&sid);
            self.live.changed.notify_all();
            let _ = self.hub.finish(&sid, false, None, "the login gateway could not start a worker thread");
            self.active.fetch_sub(1, Ordering::SeqCst);
        }
    }
}
