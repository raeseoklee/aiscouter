//! Shared wire types for aiscouter agents and the hub.

pub mod front;
pub mod provider;
#[cfg(unix)]
pub mod process;
#[cfg(unix)]
pub mod volume;

use serde::{Deserialize, Serialize};

/// Snapshot status values.
pub const STATUS_OK: &str = "ok";
pub const STATUS_AUTH_ERROR: &str = "auth_error";
pub const STATUS_RATE_LIMITED: &str = "rate_limited";
pub const STATUS_ERROR: &str = "error";

/// One quota window of an account (e.g. the 5 hour or weekly window).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Window {
    pub kind: String,
    #[serde(default)]
    pub label: String,
    pub used_percent: f64,
    #[serde(default)]
    pub resets_at: Option<String>,
}

/// Usage-reset credits of an account (read-only information; nothing in this
/// project can use a credit). `expires_at` lists only credits that are
/// available, soonest first, without credits that never expire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResetCredits {
    pub available: u32,
    #[serde(default)]
    pub expires_at: Vec<String>,
}

/// Money an API key has spent, in units of `currency`. Everything but the
/// currency is there only if the service reports it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Spend {
    pub currency: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub week: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub month: Option<f64>,
    /// Since the key exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<f64>,
    /// Spent in the current period of the budget.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining: Option<f64>,
}

impl Spend {
    /// A three-letter currency and amounts that make sense.
    pub fn valid(&self) -> bool {
        let all = [self.day, self.week, self.month, self.total, self.period, self.limit, self.remaining];
        self.currency.len() == 3
            && self.currency.bytes().all(|b| b.is_ascii_uppercase())
            && all.iter().flatten().all(|v| v.is_finite() && v.abs() <= 1e12)
    }
}

/// What an agent POSTs to the hub.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub account_id: String,
    pub provider: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub plan: Option<String>,
    pub status: String,
    #[serde(default)]
    pub error: Option<String>,
    pub collected_at: String,
    #[serde(default)]
    pub agent_version: Option<String>,
    #[serde(default)]
    pub windows: Vec<Window>,
    /// Id of the supervisor this collector belongs to (absent: an agent on its
    /// own). The hub uses it to notice a second user of the same login.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
    /// Absent when the provider does not report usage-reset credits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reset_credits: Option<ResetCredits>,
    /// Accounts with an API key only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spend: Option<Spend>,
    /// The organization uuid (Claude) or ChatGPT account id (Codex) of the
    /// login, for telling which account somebody's own machine uses. The hub
    /// keeps it and never shows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub org: Option<String>,
}

/// Account as returned by `GET /api/v1/accounts`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Account {
    #[serde(flatten)]
    pub snapshot: Snapshot,
    pub last_ok_at: Option<String>,
    pub stale: bool,
    /// Web login state of the account (hub memory only): `running` while a
    /// login session is queued or running, `syncing` after a successful login
    /// until the agent reports again, otherwise null.
    #[serde(default)]
    pub login_state: Option<String>,
    /// False while collection is paused for this account.
    #[serde(default = "yes")]
    pub enabled: bool,
}

fn yes() -> bool {
    true
}

/// One account the collector should have a worker for (if `enabled`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesiredAccount {
    pub account_id: String,
    pub provider: String,
    pub enabled: bool,
}

/// Why no worker may run at all.
pub const PAUSED_EXPORTED: &str = "exported";
pub const PAUSED_OPEN_INGEST: &str = "open_ingest";

/// `GET /api/v1/collector/desired`: what the collector should be doing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Desired {
    pub revision: i64,
    /// Set while nothing may be collected ([`PAUSED_EXPORTED`], ...).
    #[serde(default)]
    pub paused: Option<String>,
    pub accounts: Vec<DesiredAccount>,
    /// Accounts whose worker must be stopped and directory removed, then
    /// reported in [`CollectorReport::deleted`].
    #[serde(default)]
    pub delete: Vec<String>,
    /// The last import that was committed to the hub's database. Tells the
    /// worker whether an interrupted import has to be completed or undone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub import_id: Option<String>,
    /// The import that caused the current pause, if one did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub import_pause: Option<String>,
}

/// State of one worker process as the collector sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkerReport {
    pub account_id: String,
    /// `running`, `backoff` (crashed, waiting to restart), `stopping` or `error`.
    pub state: String,
    #[serde(default)]
    pub restarts: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// `POST /api/v1/collector/report`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectorReport {
    pub revision: i64,
    pub workers: Vec<WorkerReport>,
    #[serde(default)]
    pub deleted: Vec<String>,
    /// Random id of this supervisor process.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
    /// An interrupted import whose changes were undone; a pause it had caused ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undone_import: Option<String>,
    /// A long report comes in several requests: number of this one, from 0,
    /// and how many there are. Absent (0 of 0): it is complete.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub part: u32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub parts: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// Workers, and deletions, in one part of a report.
pub const REPORT_PART: usize = 200;

impl CollectorReport {
    /// This report in requests of a bounded size.
    pub fn split(&self) -> Vec<CollectorReport> {
        let n = self.workers.len().max(self.deleted.len()).div_ceil(REPORT_PART).max(1);
        if n == 1 {
            return vec![self.clone()];
        }
        let part = |i: usize| CollectorReport {
            revision: self.revision,
            workers: self.workers.iter().skip(i * REPORT_PART).take(REPORT_PART).cloned().collect(),
            deleted: self.deleted.iter().skip(i * REPORT_PART).take(REPORT_PART).cloned().collect(),
            instance: self.instance.clone(),
            undone_import: self.undone_import.clone().filter(|_| i == 0),
            part: i as u32,
            parts: n as u32,
        };
        (0..n).map(part).collect()
    }
}

/// Valid account ids: `^[a-z0-9][a-z0-9._-]{0,63}$` (no leading `.`, `-` or `_`,
/// so `.` and `..` are never valid and an id is always a plain directory name).
pub fn valid_account_id(id: &str) -> bool {
    let b = id.as_bytes();
    !b.is_empty()
        && b.len() <= 64
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'.' | b'_' | b'-'))
}

/// Environment lookup with the pre-rename names as a fallback.
///
/// Programs ask for the canonical `AISCOUTER_*` name; when it is unset or
/// empty the old `SUBWATCH_*` name is used, so an existing `.env` keeps working.
pub mod env {
    const NEW: &str = "AISCOUTER_";
    const OLD: &str = "SUBWATCH_";

    /// The pre-rename name of a canonical `AISCOUTER_*` name.
    pub fn legacy_name(name: &str) -> Option<String> {
        name.strip_prefix(NEW).map(|rest| format!("{OLD}{rest}"))
    }

    /// Look `name` up through `get` (trimmed, empty = unset), then its legacy name.
    pub fn lookup(name: &str, get: impl Fn(&str) -> Option<String>) -> Option<String> {
        let clean = |v: Option<String>| v.map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        clean(get(name)).or_else(|| legacy_name(name).and_then(|old| clean(get(&old))))
    }

    /// `lookup` on the process environment.
    pub fn var(name: &str) -> Option<String> {
        lookup(name, |n| std::env::var(n).ok())
    }
}

/// Login lock: a file in an account's data volume that marks a login in
/// progress. The agent skips vendor calls while a fresh lock exists, so it never
/// refreshes or rewrites a credential the vendor CLI is writing at that moment.
pub mod login_lock {
    use std::path::Path;
    use std::time::{SystemTime, UNIX_EPOCH};

    /// Deliberately still the pre-rename name: agents and the login gateway are
    /// upgraded together but not atomically, and both must agree on this file.
    pub const FILE: &str = ".subwatch-login.lock";
    /// Locks older than this are stale (a crashed login) and ignored.
    pub const MAX_AGE_SECS: i64 = 20 * 60;
    /// Tolerated clock skew for a lock that claims to start in the future.
    const SKEW_SECS: i64 = 60;

    /// File contents: `<unix start> <owner>`.
    pub fn contents(start: i64, owner: &str) -> String {
        format!("{start} {owner}\n")
    }

    /// Parse `<unix start> [owner]`.
    pub fn parse(s: &str) -> Option<(i64, String)> {
        let mut it = s.split_whitespace();
        let start = it.next()?.parse().ok()?;
        Some((start, it.next().unwrap_or("").to_string()))
    }

    /// Start time and owner of the lock in `dir`, if there is one. Unparsable
    /// contents fall back to the file's modification time.
    pub fn read(dir: &Path) -> Option<(i64, String)> {
        let p = dir.join(FILE);
        let meta = std::fs::metadata(&p).ok()?;
        if let Some(v) = std::fs::read_to_string(&p).ok().as_deref().and_then(parse) {
            return Some(v);
        }
        let m = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
        Some((m, String::new()))
    }

    /// True if `dir` holds a lock younger than [`MAX_AGE_SECS`] at `now` (unix seconds).
    pub fn active(dir: &Path, now: i64) -> bool {
        read(dir).is_some_and(|(start, _)| (-SKEW_SECS..MAX_AGE_SECS).contains(&(now - start)))
    }

    pub fn now_unix() -> i64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_lock_age() {
        let d = std::env::temp_dir().join(format!("sw-core-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let now = 1_000_000;
        assert!(!login_lock::active(&d, now));
        std::fs::write(d.join(login_lock::FILE), login_lock::contents(now - 60, "gateway")).unwrap();
        assert!(login_lock::active(&d, now));
        assert_eq!(login_lock::read(&d).unwrap().1, "gateway");
        assert!(!login_lock::active(&d, now + 20 * 60), "stale after 20 minutes");
        assert!(!login_lock::active(&d, now - 3600), "far-future lock is ignored");
        // Unparsable contents fall back to mtime (fresh now).
        std::fs::write(d.join(login_lock::FILE), "garbage").unwrap();
        assert!(login_lock::active(&d, login_lock::now_unix()));
        std::fs::remove_dir_all(&d).ok();
    }

    fn fake<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |n| pairs.iter().find(|(k, _)| *k == n).map(|(_, v)| v.to_string())
    }

    #[test]
    fn env_fallback_order() {
        assert_eq!(env::lookup("AISCOUTER_TOKEN", fake(&[])), None);
        assert_eq!(env::lookup("AISCOUTER_TOKEN", fake(&[("SUBWATCH_TOKEN", "old")])).as_deref(), Some("old"));
        assert_eq!(env::lookup("AISCOUTER_TOKEN", fake(&[("AISCOUTER_TOKEN", "new")])).as_deref(), Some("new"));
        let both = [("SUBWATCH_TOKEN", "old"), ("AISCOUTER_TOKEN", "new")];
        assert_eq!(env::lookup("AISCOUTER_TOKEN", fake(&both)).as_deref(), Some("new"));
        // Names outside the prefix have no legacy fallback.
        assert_eq!(env::lookup("PATH", fake(&[("PATH", " /bin ")])).as_deref(), Some("/bin"));
        assert_eq!(env::legacy_name("PATH"), None);
    }

    #[test]
    fn env_empty_new_falls_back() {
        for empty in ["", "   ", "\n"] {
            let p = [("AISCOUTER_TOKEN", empty), ("SUBWATCH_TOKEN", " old ")];
            assert_eq!(env::lookup("AISCOUTER_TOKEN", fake(&p)).as_deref(), Some("old"), "{empty:?}");
        }
        let p = [("AISCOUTER_TOKEN", ""), ("SUBWATCH_TOKEN", "")];
        assert_eq!(env::lookup("AISCOUTER_TOKEN", fake(&p)), None);
    }

    #[test]
    fn reset_credits_wire_is_additive() {
        let old = r#"{"account_id":"a","provider":"codex","status":"ok","collected_at":"x"}"#;
        let s: Snapshot = serde_json::from_str(old).unwrap();
        assert_eq!(s.reset_credits, None);
        assert!(!serde_json::to_string(&s).unwrap().contains("reset_credits"));
        let new = r#"{"account_id":"a","provider":"codex","status":"ok","collected_at":"x","reset_credits":{"available":2}}"#;
        let s: Snapshot = serde_json::from_str(new).unwrap();
        assert_eq!(s.reset_credits, Some(ResetCredits { available: 2, expires_at: vec![] }));
    }

    #[test]
    fn long_reports_are_split() {
        let small = CollectorReport { revision: 1, deleted: vec!["a".into()], ..CollectorReport::default() };
        assert_eq!(small.split(), std::slice::from_ref(&small));
        assert!(!serde_json::to_string(&small).unwrap().contains("part"));
        let w = |i| WorkerReport { account_id: format!("w{i}"), state: "running".into(), restarts: 0, error: None };
        let big = CollectorReport { undone_import: Some("i".into()), workers: (0..450).map(w).collect(), deleted: (0..250).map(|i| format!("d{i}")).collect(), ..CollectorReport::default() };
        let p = big.split();
        assert_eq!(p.iter().map(|p| (p.part, p.parts, p.workers.len(), p.deleted.len(), p.undone_import.is_some())).collect::<Vec<_>>(), [(0, 3, 200, 200, true), (1, 3, 200, 50, false), (2, 3, 50, 0, false)]);
        assert_eq!(p.iter().flat_map(|p| p.workers.clone()).collect::<Vec<_>>(), big.workers);
    }

    #[test]
    fn account_ids() {
        assert!(valid_account_id("claude-01"));
        assert!(!valid_account_id(""));
        assert!(!valid_account_id("Bad"));
        assert!(!valid_account_id(&"a".repeat(65)));
        assert!(valid_account_id(&"a".repeat(64)));
        assert!(valid_account_id("a.b_c-d"));
        for bad in [".", "..", ".hidden", "-x", "_x", "a/b", "a b", "../x", "a\n"] {
            assert!(!valid_account_id(bad), "{bad:?}");
        }
    }
}
