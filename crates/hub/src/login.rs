//! Web login sessions (in memory only). The dashboard starts a session, the
//! login gateway picks it up and runs the vendor CLI, CLI output flows back
//! here and typed lines flow to the gateway. Text, input lines and codes are
//! never logged.

use serde::Serialize;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::sync::watch;

pub const MAX_LINE_CHARS: usize = 4096;
const MAX_QUEUED_INPUT: usize = 32;
const MAX_MESSAGE: usize = 300;
/// A cancelled running session is closed even if the gateway never confirms.
const CANCEL_GRACE: Duration = Duration::from_secs(30);
/// The gateway counts as online if it polled within this window.
pub const GATEWAY_ONLINE: Duration = Duration::from_secs(60);
pub const DROPPED_MARKER: &str = "[earlier output dropped]\n";
/// A running session the gateway no longer reports is failed only after it
/// has been running this long (the job may still be on its way to a worker).
pub const RUN_GRACE: Duration = Duration::from_secs(15);
/// Running sessions are failed when the gateway has not polled `next` this long.
pub const GATEWAY_OFFLINE: Duration = Duration::from_secs(60);
/// After a successful login the account shows `syncing` at most this long.
pub const SYNC_TIMEOUT: Duration = Duration::from_secs(120);
/// Non-ok snapshots received this soon after the login finished are taken to be
/// stale (collected before the new credential) and do not end `syncing`.
pub const SYNC_MIN: Duration = Duration::from_secs(5);
pub const DEFAULT_MAX_SESSIONS: usize = 4;

/// `AISCOUTER_LOGIN_MAX_SESSIONS`, clamped to 1..=8.
pub fn clamp_max_sessions(v: Option<usize>) -> usize {
    v.unwrap_or(DEFAULT_MAX_SESSIONS).clamp(1, 8)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LState {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
    Expired,
}

impl LState {
    pub fn as_str(self) -> &'static str {
        match self {
            LState::Queued => "queued",
            LState::Running => "running",
            LState::Succeeded => "succeeded",
            LState::Failed => "failed",
            LState::Cancelled => "cancelled",
            LState::Expired => "expired",
        }
    }
    pub fn active(self) -> bool {
        matches!(self, LState::Queued | LState::Running)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Sessions expire this long after start.
    pub ttl: Duration,
    /// Finished sessions are kept this long, then dropped.
    pub keep: Duration,
    /// Output buffered per session (older chunks are dropped beyond this).
    pub max_output: usize,
    /// Active (queued or running) sessions at most.
    pub max_sessions: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            ttl: Duration::from_secs(20 * 60),
            keep: Duration::from_secs(10 * 60),
            max_output: 256 * 1024,
            max_sessions: DEFAULT_MAX_SESSIONS,
        }
    }
}

/// Who starts a login.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Starter {
    /// An admin (or the login password before there is one).
    Admin,
    /// A user: one login at a time, and never the last free slot.
    User(String),
}

struct Session {
    starter: Starter,
    account_id: String,
    provider: String,
    base_url: Option<String>,
    started_at: String,
    created: Instant,
    running_since: Option<Instant>,
    state: LState,
    chunks: VecDeque<(u64, String)>,
    bytes: usize,
    next_seq: u64,
    /// Highest browser-side seq dropped by the output cap (0 = none).
    dropped_upto: u64,
    /// Highest gateway seq accepted (duplicate posts are ignored).
    gw_seq: u64,
    input: VecDeque<String>,
    cancel_at: Option<Instant>,
    message: Option<String>,
    ended: Option<Instant>,
}

impl Session {
    fn end(&mut self, state: LState, message: Option<String>, now: Instant) {
        self.state = state;
        if message.is_some() {
            self.message = message;
        }
        self.ended = Some(now);
        self.input.clear();
    }
}

#[derive(Default)]
struct Inner {
    sessions: HashMap<String, Session>,
    /// Last request of any kind from the gateway.
    gateway_seen: Option<Instant>,
    /// Last `next` poll that carried the gateway's live-session set.
    gateway_polled: Option<Instant>,
    /// Accounts whose login succeeded, waiting for the agent's next snapshot
    /// (value: when the login finished).
    syncing: HashMap<String, Instant>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Chunk {
    pub seq: u64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct View {
    pub state: LState,
    pub account_id: String,
    pub provider: String,
    pub started_at: String,
    pub chunks: Vec<Chunk>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// One entry of the session list (no output text).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Listed {
    pub session_id: String,
    pub account_id: String,
    pub provider: String,
    pub state: LState,
    pub started_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Job {
    pub session_id: String,
    pub account_id: String,
    pub provider: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum StartError {
    /// This account already has an active session (its id).
    AccountBusy(String),
    /// This user has a login in progress already: its session and account.
    OneAtATime(String, String),
    /// The cap of active sessions is reached (the cap).
    TooMany(usize),
    GatewayOffline,
    /// The OS random source failed.
    NoRandom,
}

#[derive(Debug, PartialEq, Eq)]
pub enum InputError {
    NotFound,
    /// Not `running` (still queued, finished, or being cancelled).
    NotActive,
    TooMany,
}

pub struct Logins {
    inner: Mutex<Inner>,
    tx: watch::Sender<u64>,
    limits: Limits,
}

/// 128 random bits as hex from the OS. There is no fallback: if the OS RNG is
/// unavailable the session is not created (a guessable id would expose a login).
fn new_id() -> Result<String, ()> {
    use std::io::Read;
    let mut b = [0u8; 16];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).map_err(|_| ())?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

impl Logins {
    pub fn new(limits: Limits) -> Self {
        Logins { inner: Mutex::new(Inner::default()), tx: watch::channel(0).0, limits }
    }

    pub fn max_sessions(&self) -> usize {
        self.limits.max_sessions
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn bump(&self) {
        self.tx.send_modify(|v| *v = v.wrapping_add(1));
    }

    /// Change notifications for long-polls (subscribe before checking state).
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.tx.subscribe()
    }

    /// Expire old sessions, close unconfirmed cancels, drop old finished ones.
    pub fn sweep(&self, now: Instant) {
        let mut changed = false;
        {
            let mut g = self.lock();
            let lim = self.limits;
            let offline = g.gateway_polled.is_some_and(|t| now.duration_since(t) >= GATEWAY_OFFLINE);
            for s in g.sessions.values_mut() {
                if s.state == LState::Running && offline {
                    s.end(LState::Failed, Some("the login gateway is offline (it stopped polling)".into()), now);
                    changed = true;
                } else if s.state.active() && now.duration_since(s.created) >= lim.ttl {
                    s.cancel_at.get_or_insert(now);
                    s.end(LState::Expired, Some("the login session expired".into()), now);
                    changed = true;
                } else if s.state == LState::Running && s.cancel_at.is_some_and(|t| now.duration_since(t) >= CANCEL_GRACE) {
                    s.end(LState::Cancelled, Some("cancelled (the gateway did not confirm)".into()), now);
                    changed = true;
                }
            }
            let before = g.sessions.len();
            g.sessions.retain(|_, s| s.ended.is_none_or(|e| now.duration_since(e) < lim.keep));
            changed |= g.sessions.len() != before;
            g.syncing.retain(|_, t| now.duration_since(*t) < SYNC_TIMEOUT);
        }
        if changed {
            self.bump();
        }
    }

    #[cfg(test)]
    pub fn touch_gateway(&self, now: Instant) {
        self.lock().gateway_seen = Some(now);
    }

    /// A long `next` poll ended without a job: the gateway is still polling.
    pub fn touch_polled(&self, now: Instant) {
        let mut g = self.lock();
        g.gateway_seen = Some(now);
        if g.gateway_polled.is_some() {
            g.gateway_polled = Some(now);
        }
    }

    pub fn gateway_online(&self, now: Instant) -> bool {
        self.lock().gateway_seen.is_some_and(|t| now.duration_since(t) < GATEWAY_ONLINE)
    }

    // ---- browser side ---------------------------------------------------

    #[cfg(test)]
    pub fn start(&self, account_id: &str, provider: &str, started_at: String, now: Instant) -> Result<String, StartError> {
        self.start_as(Starter::Admin, account_id, provider, None, started_at, now)
    }

    pub fn start_as(&self, starter: Starter, account_id: &str, provider: &str, base_url: Option<String>, started_at: String, now: Instant) -> Result<String, StartError> {
        let id = {
            let mut g = self.lock();
            if let Some((sid, _)) = g.sessions.iter().find(|(_, s)| s.state.active() && s.account_id == account_id) {
                return Err(StartError::AccountBusy(sid.clone()));
            }
            let user = matches!(starter, Starter::User(_));
            if let Some((sid, s)) = g.sessions.iter().find(|(_, s)| user && s.state.active() && s.starter == starter) {
                return Err(StartError::OneAtATime(sid.clone(), s.account_id.clone()));
            }
            // With a single slot there is none to keep for admins.
            let max = self.limits.max_sessions;
            let cap = if user && max > 1 { max - 1 } else { max };
            if g.sessions.values().filter(|s| s.state.active()).count() >= cap {
                return Err(StartError::TooMany(max));
            }
            if !g.gateway_seen.is_some_and(|t| now.duration_since(t) < GATEWAY_ONLINE) {
                return Err(StartError::GatewayOffline);
            }
            let id = new_id().map_err(|()| StartError::NoRandom)?;
            g.sessions.insert(
                id.clone(),
                Session {
                    starter,
                    account_id: account_id.to_string(),
                    provider: provider.to_string(),
                    base_url,
                    started_at,
                    created: now,
                    running_since: None,
                    state: LState::Queued,
                    chunks: VecDeque::new(),
                    bytes: 0,
                    next_seq: 1,
                    dropped_upto: 0,
                    gw_seq: 0,
                    input: VecDeque::new(),
                    cancel_at: None,
                    message: None,
                    ended: None,
                },
            );
            id
        };
        self.bump();
        Ok(id)
    }

    /// Session state with the chunks after `after`.
    pub fn view(&self, sid: &str, after: u64) -> Option<View> {
        let g = self.lock();
        let s = g.sessions.get(sid)?;
        let mut chunks = Vec::new();
        if s.dropped_upto > after {
            chunks.push(Chunk { seq: s.dropped_upto, text: DROPPED_MARKER.into() });
        }
        chunks.extend(s.chunks.iter().filter(|(q, _)| *q > after).map(|(q, t)| Chunk { seq: *q, text: t.clone() }));
        Some(View {
            state: s.state,
            account_id: s.account_id.clone(),
            provider: s.provider.clone(),
            started_at: s.started_at.clone(),
            chunks,
            message: s.message.clone(),
        })
    }

    pub fn input(&self, sid: &str, line: String) -> Result<(), InputError> {
        {
            let mut g = self.lock();
            let s = g.sessions.get_mut(sid).ok_or(InputError::NotFound)?;
            if s.state != LState::Running || s.cancel_at.is_some() {
                return Err(InputError::NotActive);
            }
            if s.input.len() >= MAX_QUEUED_INPUT {
                return Err(InputError::TooMany);
            }
            s.input.push_back(line);
        }
        self.bump();
        Ok(())
    }

    /// Returns false if the session does not exist.
    pub fn cancel(&self, sid: &str, now: Instant) -> bool {
        {
            let mut g = self.lock();
            let Some(s) = g.sessions.get_mut(sid) else { return false };
            match s.state {
                LState::Queued => {
                    s.cancel_at = Some(now);
                    s.end(LState::Cancelled, Some("cancelled".into()), now);
                }
                LState::Running => {
                    s.cancel_at.get_or_insert(now);
                }
                _ => return true,
            }
        }
        self.bump();
        true
    }

    /// Whether a login for `account` is queued or running. A cancelled one
    /// counts until the gateway confirmed that it ended.
    pub fn is_active(&self, account: &str) -> bool {
        self.lock().sessions.values().any(|s| s.state.active() && s.account_id == account)
    }

    /// The account is somebody else's now: what its earlier logins printed is
    /// not for them, and the last one says nothing about its state any more.
    pub fn forget_finished(&self, account: &str) {
        self.lock().sessions.retain(|_, s| s.account_id != account || s.state.active());
    }

    /// Cancel whatever login `account` has and forget its sync state.
    pub fn cancel_account(&self, account: &str, now: Instant) {
        let sids: Vec<String> = {
            let mut g = self.lock();
            g.syncing.remove(account);
            g.sessions.iter().filter(|(_, s)| s.state.active() && s.account_id == account).map(|(id, _)| id.clone()).collect()
        };
        for sid in sids {
            self.cancel(&sid, now);
        }
    }

    // ---- gateway side ---------------------------------------------------

    /// The gateway polls for work. `live` is the set of sessions it is still
    /// running: a `running` session missing from it (after [`RUN_GRACE`]) was
    /// lost (gateway restarted or the worker ended without reporting) and is
    /// failed. `None` is an older gateway that runs one session at a time and
    /// sends no set: every running session is orphaned then. A job is handed
    /// out only if `free > 0`.
    pub fn take_job(&self, now: Instant, live: Option<&HashSet<String>>, free: usize) -> Option<Job> {
        let (job, changed) = {
            let mut g = self.lock();
            g.gateway_seen = Some(now);
            g.gateway_polled = if live.is_some() { Some(now) } else { None };
            let mut changed = false;
            for (id, s) in g.sessions.iter_mut().filter(|(_, s)| s.state == LState::Running) {
                let lost = match live {
                    None => true,
                    Some(set) => !set.contains(id) && s.running_since.is_none_or(|t| now.duration_since(t) >= RUN_GRACE),
                };
                if lost {
                    s.end(LState::Failed, Some("the login gateway lost the session (restarted or stopped)".into()), now);
                    changed = true;
                }
            }
            let job = if free == 0 {
                None
            } else {
                g.sessions.iter_mut().filter(|(_, s)| s.state == LState::Queued).min_by_key(|(_, s)| s.created).map(|(id, s)| {
                    s.state = LState::Running;
                    s.running_since = Some(now);
                    Job { session_id: id.clone(), account_id: s.account_id.clone(), provider: s.provider.clone(), base_url: s.base_url.clone() }
                })
            };
            (job, changed)
        };
        if job.is_some() || changed {
            self.bump();
        }
        job
    }

    /// Append gateway output. Err(true) = no such session, Err(false) = not running.
    pub fn gw_output(&self, sid: &str, seq: u64, text: String, now: Instant) -> Result<(), bool> {
        {
            let mut g = self.lock();
            g.gateway_seen = Some(now);
            let max = self.limits.max_output;
            let s = g.sessions.get_mut(sid).ok_or(true)?;
            if s.state != LState::Running {
                return Err(false);
            }
            if seq <= s.gw_seq || text.is_empty() {
                return Ok(());
            }
            s.gw_seq = seq;
            let text = if text.len() > max {
                let mut cut = text.len() - max;
                while !text.is_char_boundary(cut) {
                    cut += 1;
                }
                text[cut..].to_string()
            } else {
                text
            };
            s.bytes += text.len();
            s.chunks.push_back((s.next_seq, text));
            s.next_seq += 1;
            while s.bytes > max {
                match s.chunks.pop_front() {
                    Some((q, t)) => {
                        s.bytes -= t.len();
                        s.dropped_upto = q;
                    }
                    None => break,
                }
            }
        }
        self.bump();
        Ok(())
    }

    /// Lines for the gateway and whether to cancel. `None` = no such session.
    pub fn gw_input(&self, sid: &str, now: Instant) -> Option<(Vec<String>, bool)> {
        let mut g = self.lock();
        g.gateway_seen = Some(now);
        let s = g.sessions.get_mut(sid)?;
        let cancel = s.state != LState::Running || s.cancel_at.is_some();
        Some((s.input.drain(..).collect(), cancel))
    }

    /// The gateway reports the end of a session. Returns false if unknown.
    pub fn gw_finish(&self, sid: &str, ok: bool, message: Option<String>, now: Instant) -> bool {
        let found = {
            let mut g = self.lock();
            g.gateway_seen = Some(now);
            let Some(s) = g.sessions.get_mut(sid) else { return false };
            let message = message.map(|m| m.chars().take(MAX_MESSAGE).collect::<String>());
            if s.state == LState::Running {
                let st = if ok {
                    LState::Succeeded
                } else if s.cancel_at.is_some() {
                    LState::Cancelled
                } else {
                    LState::Failed
                };
                s.end(st, message, now);
                if st == LState::Succeeded {
                    let a = s.account_id.clone();
                    g.syncing.insert(a, now);
                }
            } else if s.message.is_none() {
                s.message = message;
            }
            true
        };
        self.bump();
        found
    }

    /// All sessions (active and recently finished), oldest first, without text.
    pub fn list(&self) -> Vec<Listed> {
        let g = self.lock();
        let mut v: Vec<(Instant, Listed)> = g
            .sessions
            .iter()
            .map(|(id, s)| {
                (
                    s.created,
                    Listed {
                        session_id: id.clone(),
                        account_id: s.account_id.clone(),
                        provider: s.provider.clone(),
                        state: s.state,
                        started_at: s.started_at.clone(),
                    },
                )
            })
            .collect();
        v.sort_by_key(|(c, _)| *c);
        v.into_iter().map(|(_, l)| l).collect()
    }

    /// A snapshot for `account` arrived (hub receive time `now`). `ok` always
    /// ends `syncing`; any other status ends it only if it was received at
    /// least [`SYNC_MIN`] after the login finished (earlier ones were collected
    /// with the old credential).
    pub fn on_snapshot(&self, account: &str, status: &str, now: Instant) {
        let mut g = self.lock();
        if let Some(t) = g.syncing.get(account).copied() {
            if status == "ok" || now.duration_since(t) >= SYNC_MIN {
                g.syncing.remove(account);
            }
        }
    }

    /// `running` / `syncing` per account (accounts without either are absent).
    pub fn login_states(&self, now: Instant) -> HashMap<String, &'static str> {
        let g = self.lock();
        let mut m: HashMap<String, &'static str> = g
            .syncing
            .iter()
            .filter(|(_, t)| now.duration_since(**t) < SYNC_TIMEOUT)
            .map(|(a, _)| (a.clone(), "syncing"))
            .collect();
        for s in g.sessions.values().filter(|s| s.state.active()) {
            m.insert(s.account_id.clone(), "running");
        }
        m
    }

    /// Account id and final state of a session (for the hub's own log line).
    pub fn summary(&self, sid: &str) -> Option<(String, LState)> {
        self.lock().sessions.get(sid).map(|s| (s.account_id.clone(), s.state))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn logins() -> Logins {
        Logins::new(Limits { ttl: Duration::from_secs(100), keep: Duration::from_secs(50), max_output: 64, max_sessions: 2 })
    }

    #[test]
    fn one_user_cannot_hold_all_slots() {
        let l = Logins::new(Limits { max_sessions: 4, ..Limits::default() });
        let t = Instant::now();
        l.touch_gateway(t);
        let go = |who: &str, a: &str| l.start_as(Starter::User(who.into()), a, "claude", None, "x".into(), t);
        let first = go("u1", "a1").unwrap();
        assert_eq!(go("u1", "a2"), Err(StartError::OneAtATime(first.clone(), "a1".into())));
        go("u2", "b").unwrap();
        go("u3", "c").unwrap();
        assert_eq!(go("u4", "d"), Err(StartError::TooMany(4)), "the last slot is kept for admins");
        l.start("e", "claude", "x".into(), t).unwrap();
        assert_eq!(l.start("f", "claude", "x".into(), t), Err(StartError::TooMany(4)));
        l.cancel(&first, t);
        assert!(go("u1", "a2").is_err(), "full: an admin has the fourth");
        let one = Logins::new(Limits { max_sessions: 1, ..Limits::default() });
        one.touch_gateway(t);
        assert!(one.start_as(Starter::User("u".into()), "a", "claude", None, "x".into(), t).is_ok());
    }

    #[test]
    fn one_active_session_and_gateway_required() {
        let l = logins();
        let t = Instant::now();
        assert_eq!(l.start("a", "claude", "x".into(), t), Err(StartError::GatewayOffline));
        l.touch_gateway(t);
        let sid = l.start("a", "claude", "x".into(), t).unwrap();
        assert_eq!(sid.len(), 32);
        assert_eq!(l.start("a", "claude", "x".into(), t), Err(StartError::AccountBusy(sid.clone())));
        let sb = l.start("b", "codex", "x".into(), t).unwrap();
        assert_eq!(l.start("c", "codex", "x".into(), t), Err(StartError::TooMany(2)), "cap of 2");
        assert!(l.cancel(&sid, t));
        assert_eq!(l.view(&sid, 0).unwrap().state, LState::Cancelled);
        assert!(l.start("c", "codex", "x".into(), t).is_ok(), "a finished session frees its slot");
        assert!(l.start("a", "claude", "x".into(), t).is_err(), "cap reached again");
        assert!(l.cancel(&sb, t));
        assert!(l.start("a", "claude", "x".into(), t).is_ok(), "same account again once finished");
        // Gateway offline after 60 s without a poll.
        let l2 = logins();
        l2.touch_gateway(t);
        assert!(!l2.gateway_online(t + GATEWAY_ONLINE));
        assert_eq!(l2.start("a", "claude", "x".into(), t + GATEWAY_ONLINE), Err(StartError::GatewayOffline));
    }

    #[test]
    fn full_flow_with_input_and_finish() {
        let l = logins();
        let t = Instant::now();
        l.touch_gateway(t);
        let sid = l.start("a", "claude", "x".into(), t).unwrap();
        assert_eq!(l.view(&sid, 0).unwrap().state, LState::Queued);
        assert_eq!(l.input(&sid, "typed while queued".into()), Err(InputError::NotActive), "no input before running");
        let job = l.take_job(t, None, 1).unwrap();
        assert_eq!((job.session_id.as_str(), job.account_id.as_str(), job.provider.as_str()), (sid.as_str(), "a", "claude"));
        assert_eq!(l.view(&sid, 0).unwrap().state, LState::Running);
        assert!(l.gw_input(&sid, t).unwrap().0.is_empty());
        l.gw_output(&sid, 1, "hello\n".into(), t).unwrap();
        l.gw_output(&sid, 1, "dup\n".into(), t).unwrap(); // retried post: ignored
        l.gw_output(&sid, 2, "world\n".into(), t).unwrap();
        let v = l.view(&sid, 0).unwrap();
        assert_eq!(v.chunks.iter().map(|c| c.text.as_str()).collect::<String>(), "hello\nworld\n");
        assert_eq!(l.view(&sid, 1).unwrap().chunks.len(), 1);
        l.input(&sid, "code".into()).unwrap();
        assert_eq!(l.gw_input(&sid, t).unwrap(), (vec!["code".to_string()], false));
        assert_eq!(l.gw_input(&sid, t).unwrap(), (vec![], false));
        assert!(l.gw_finish(&sid, true, Some("ok".into()), t));
        let v = l.view(&sid, 0).unwrap();
        assert_eq!(v.state, LState::Succeeded);
        assert_eq!(v.message.as_deref(), Some("ok"));
        assert_eq!(l.input(&sid, "late".into()), Err(InputError::NotActive));
        assert_eq!(l.gw_output(&sid, 3, "late".into(), t), Err(false));
    }

    #[test]
    fn session_ids_are_random_hex() {
        let a = new_id().unwrap();
        let b = new_id().unwrap();
        assert_eq!(a.len(), 32);
        assert!(a.bytes().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn cancel_running_is_confirmed_by_gateway() {
        let l = logins();
        let t = Instant::now();
        l.touch_gateway(t);
        let sid = l.start("a", "claude", "x".into(), t).unwrap();
        l.take_job(t, None, 1).unwrap();
        l.cancel(&sid, t);
        assert!(l.gw_input(&sid, t).unwrap().1, "gateway sees cancel");
        l.gw_finish(&sid, false, Some("cancelled".into()), t);
        assert_eq!(l.view(&sid, 0).unwrap().state, LState::Cancelled);
        // Without confirmation it is closed after the grace period.
        let sid = l.start("b", "codex", "x".into(), t).unwrap();
        l.take_job(t, Some(&HashSet::new()), 0); // no slot: nothing handed out
        assert_eq!(l.view(&sid, 0).unwrap().state, LState::Queued);
        l.take_job(t, None, 1).unwrap();
        l.cancel(&sid, t);
        l.sweep(t + CANCEL_GRACE);
        assert_eq!(l.view(&sid, 0).unwrap().state, LState::Cancelled);
    }

    #[test]
    fn expiry_and_cleanup() {
        let l = logins();
        let t = Instant::now();
        l.touch_gateway(t);
        let sid = l.start("a", "claude", "x".into(), t).unwrap();
        l.take_job(t, None, 1).unwrap();
        l.sweep(t + Duration::from_secs(99));
        assert_eq!(l.view(&sid, 0).unwrap().state, LState::Running);
        l.sweep(t + Duration::from_secs(100));
        assert_eq!(l.view(&sid, 0).unwrap().state, LState::Expired);
        assert!(l.gw_input(&sid, t).unwrap().1, "gateway is told to stop");
        l.sweep(t + Duration::from_secs(149));
        assert!(l.view(&sid, 0).is_some());
        l.sweep(t + Duration::from_secs(150));
        assert!(l.view(&sid, 0).is_none(), "finished sessions are dropped after keep");
    }

    #[test]
    fn orphaned_running_session_fails_on_next_poll() {
        let l = logins();
        let t = Instant::now();
        l.touch_gateway(t);
        let sid = l.start("a", "claude", "x".into(), t).unwrap();
        l.take_job(t, None, 1).unwrap();
        assert!(l.take_job(t, None, 1).is_none());
        assert_eq!(l.view(&sid, 0).unwrap().state, LState::Failed);
    }

    #[test]
    fn output_cap_drops_old_chunks_with_marker() {
        let l = logins(); // max_output 64
        let t = Instant::now();
        l.touch_gateway(t);
        let sid = l.start("a", "claude", "x".into(), t).unwrap();
        l.take_job(t, None, 1).unwrap();
        for i in 1..=20u64 {
            l.gw_output(&sid, i, format!("line {i:04}\n"), t).unwrap(); // 10 bytes each
        }
        let v = l.view(&sid, 0).unwrap();
        assert_eq!(v.chunks[0].text, DROPPED_MARKER);
        let kept: usize = v.chunks[1..].iter().map(|c| c.text.len()).sum();
        assert!(kept <= 64);
        assert_eq!(v.chunks.last().unwrap().text, "line 0020\n");
        // A client that already saw everything gets no marker.
        assert!(l.view(&sid, 20).unwrap().chunks.is_empty());
        // One oversized chunk keeps its tail.
        l.gw_output(&sid, 21, "x".repeat(100), t).unwrap();
        assert!(l.view(&sid, 20).unwrap().chunks.iter().all(|c| c.text.len() <= 64));
    }

    fn set(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn concurrent_jobs_and_live_set_reconciliation() {
        let l = Logins::new(Limits { max_sessions: 4, ..Limits::default() });
        let t = Instant::now();
        l.touch_gateway(t);
        let a = l.start("a", "claude", "x".into(), t).unwrap();
        let b = l.start("b", "codex", "x".into(), t + Duration::from_millis(1)).unwrap();
        let ja = l.take_job(t, Some(&set(&[])), 4).unwrap();
        assert_eq!(ja.session_id, a, "oldest first");
        // The gateway polls again while `a` runs: `a` is in its live set.
        let jb = l.take_job(t + Duration::from_secs(1), Some(&set(&[&a])), 3).unwrap();
        assert_eq!(jb.session_id, b);
        assert!(l.take_job(t + Duration::from_secs(2), Some(&set(&[&a, &b])), 2).is_none());
        assert_eq!(l.view(&a, 0).unwrap().state, LState::Running);
        assert_eq!(l.view(&b, 0).unwrap().state, LState::Running);
        // `b` is no longer reported, but it started running only 9 s ago: grace.
        l.take_job(t + Duration::from_secs(10), Some(&set(&[&a])), 3);
        assert_eq!(l.view(&b, 0).unwrap().state, LState::Running, "within the grace period");
        // 15 s after `b` started running it is failed; `a` (still live) is not.
        l.take_job(t + Duration::from_secs(1) + RUN_GRACE, Some(&set(&[&a])), 3);
        assert_eq!(l.view(&b, 0).unwrap().state, LState::Failed);
        assert_eq!(l.view(&a, 0).unwrap().state, LState::Running);
        // Unknown ids in the live set are harmless.
        l.take_job(t + Duration::from_secs(30), Some(&set(&[&a, "zzz"])), 3);
        assert_eq!(l.view(&a, 0).unwrap().state, LState::Running);
    }

    #[test]
    fn offline_gateway_fails_running_sessions() {
        let l = logins();
        let t = Instant::now();
        l.touch_gateway(t);
        let a = l.start("a", "claude", "x".into(), t).unwrap();
        let q = l.start("q", "claude", "x".into(), t + Duration::from_millis(1)).unwrap();
        l.take_job(t, Some(&set(&[])), 1).unwrap();
        // Output and input polls do not count as `next` polls.
        l.gw_output(&a, 1, "x".into(), t + Duration::from_secs(50)).unwrap();
        l.sweep(t + Duration::from_secs(59));
        assert_eq!(l.view(&a, 0).unwrap().state, LState::Running);
        l.sweep(t + GATEWAY_OFFLINE);
        let v = l.view(&a, 0).unwrap();
        assert_eq!(v.state, LState::Failed);
        assert!(v.message.unwrap().contains("offline"));
        assert_eq!(l.view(&q, 0).unwrap().state, LState::Queued, "queued ones wait (they expire by ttl)");
    }

    #[test]
    fn listing_has_no_text() {
        let l = logins();
        let t = Instant::now();
        l.touch_gateway(t);
        let a = l.start("a", "claude", "2026-01-01T00:00:00Z".into(), t).unwrap();
        let b = l.start("b", "codex", "x".into(), t + Duration::from_millis(5)).unwrap();
        l.take_job(t, Some(&set(&[])), 2);
        l.gw_output(&a, 1, "secret-ish text".into(), t).unwrap();
        l.cancel(&b, t);
        let v = l.list();
        assert_eq!(v.len(), 2);
        assert_eq!((v[0].session_id.as_str(), v[0].state, v[0].started_at.as_str()), (a.as_str(), LState::Running, "2026-01-01T00:00:00Z"));
        assert_eq!((v[1].account_id.as_str(), v[1].state), ("b", LState::Cancelled));
        assert!(!serde_json::to_string(&v).unwrap().contains("secret-ish"));
    }

    #[test]
    fn syncing_set_and_clear_rules() {
        let l = logins();
        let t = Instant::now();
        l.touch_gateway(t);
        let a = l.start("a", "claude", "x".into(), t).unwrap();
        assert_eq!(l.login_states(t).get("a"), Some(&"running"), "queued counts as running");
        l.take_job(t, Some(&set(&[])), 1);
        assert_eq!(l.login_states(t).get("a"), Some(&"running"));
        let fin = t + Duration::from_secs(10);
        l.gw_finish(&a, true, None, fin);
        assert_eq!(l.login_states(fin).get("a"), Some(&"syncing"));
        // A stale auth_error (collected before the new credential) does not clear it.
        l.on_snapshot("a", "auth_error", fin + Duration::from_secs(4));
        assert_eq!(l.login_states(fin + Duration::from_secs(4)).get("a"), Some(&"syncing"));
        // Snapshots for other accounts do not matter.
        l.on_snapshot("b", "ok", fin);
        // ok clears at once.
        l.on_snapshot("a", "ok", fin + Duration::from_secs(1));
        assert_eq!(l.login_states(fin + Duration::from_secs(1)).get("a"), None);

        // error / rate_limited / auth_error clear only >= 5 s after the finish.
        for status in ["error", "rate_limited", "auth_error"] {
            let l = logins();
            l.touch_gateway(t);
            let s = l.start("a", "claude", "x".into(), t).unwrap();
            l.take_job(t, Some(&set(&[])), 1);
            l.gw_finish(&s, true, None, t);
            l.on_snapshot("a", status, t + Duration::from_secs(2));
            assert_eq!(l.login_states(t + Duration::from_secs(2)).get("a"), Some(&"syncing"), "{status}");
            l.on_snapshot("a", status, t + SYNC_MIN);
            assert_eq!(l.login_states(t + SYNC_MIN).get("a"), None, "{status}");
        }

        // A failed login does not sync; the timeout ends syncing.
        let l = logins();
        l.touch_gateway(t);
        let s = l.start("a", "claude", "x".into(), t).unwrap();
        l.take_job(t, Some(&set(&[])), 1);
        l.gw_finish(&s, false, None, t);
        assert_eq!(l.login_states(t).get("a"), None);
        let s = l.start("a", "claude", "x".into(), t).unwrap();
        l.take_job(t, Some(&set(&[])), 1);
        l.gw_finish(&s, true, None, t);
        assert_eq!(l.login_states(t + SYNC_TIMEOUT - Duration::from_secs(1)).get("a"), Some(&"syncing"));
        assert_eq!(l.login_states(t + SYNC_TIMEOUT).get("a"), None);
        l.sweep(t + SYNC_TIMEOUT);
        assert!(l.lock().syncing.is_empty(), "swept");
    }

    #[test]
    fn max_sessions_clamp() {
        assert_eq!(clamp_max_sessions(None), 4);
        assert_eq!(clamp_max_sessions(Some(0)), 1);
        assert_eq!(clamp_max_sessions(Some(20)), 8);
    }
}
