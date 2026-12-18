//! Small in-memory limiter for failed attempts. The main brake is per account
//! (or per known browser). Addresses have a much higher limit, because many
//! people may share one: behind NAT, behind a proxy that is not configured, and
//! always with Docker Desktop. Beyond the free attempts every further failure
//! doubles the wait, up to a maximum; nobody is blocked for longer than that.
//! The map is bounded.

use std::collections::HashMap;
use std::hash::Hash;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const MAX_ENTRIES: usize = 4096;

#[derive(Debug, Clone, Copy)]
pub struct Policy {
    /// The failure with this number is the first one that blocks.
    pub free: u32,
    /// Failures are forgotten after this long.
    pub window: Duration,
    pub first: Duration,
    pub longest: Duration,
}

pub const ACCOUNT: Policy = Policy { free: 10, window: Duration::from_secs(300), first: Duration::from_secs(30), longest: Duration::from_secs(300) };
pub const ADDRESS: Policy = Policy { free: 100, window: Duration::from_secs(600), first: Duration::from_secs(1), longest: Duration::from_secs(60) };

struct Entry {
    fails: u32,
    first: Instant,
    last: Instant,
    blocked_until: Option<Instant>,
}

impl Entry {
    fn live(&self, now: Instant, p: &Policy) -> bool {
        // Below the limit the window starts with the first failure, so that a
        // few slips over a day do not add up; beyond it, it is quiet time.
        let from = if self.fails < p.free { self.first } else { self.blocked_until.unwrap_or(self.last) };
        now.saturating_duration_since(from) < p.window
    }
}

pub struct Limiter<K> {
    policy: Policy,
    map: Mutex<HashMap<K, Entry>>,
}

/// IPv6 clients are tracked per /64 so rotating the interface id does not help.
pub fn key(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => {
            let mut o = v6.octets();
            o[8..].fill(0);
            IpAddr::V6(o.into())
        }
        v4 => v4,
    }
}

impl<K: Hash + Eq + Clone> Limiter<K> {
    pub fn new(policy: Policy) -> Self {
        Limiter { policy, map: Mutex::default() }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<K, Entry>> {
        self.map.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Seconds left of a block, if `k` is blocked.
    pub fn blocked(&self, k: &K, now: Instant) -> Option<u64> {
        let g = self.lock();
        let t = g.get(k)?.blocked_until?;
        (t > now).then(|| (t.duration_since(now).as_millis().div_ceil(1000) as u64).max(1))
    }

    pub fn fail(&self, k: K, now: Instant) {
        let p = self.policy;
        let mut g = self.lock();
        if !g.contains_key(&k) && g.len() >= MAX_ENTRIES {
            g.retain(|_, e| e.live(now, &p));
            if g.len() >= MAX_ENTRIES {
                if let Some(oldest) = g.iter().min_by_key(|(_, e)| e.last).map(|(a, _)| a.clone()) {
                    g.remove(&oldest);
                }
            }
        }
        let new = || Entry { fails: 0, first: now, last: now, blocked_until: None };
        let e = g.entry(k).or_insert_with(new);
        if !e.live(now, &p) {
            *e = new();
        }
        e.fails = e.fails.saturating_add(1);
        e.last = now;
        if e.fails >= p.free {
            let wait = p.first.saturating_mul(1u32 << (e.fails - p.free).min(16)).min(p.longest);
            e.blocked_until = Some(now + wait);
        }
    }

    /// Take one recorded failure back: attempts are counted before they are
    /// checked, so that many at the same moment do not slip through.
    pub fn undo(&self, k: &K) {
        if let Some(e) = self.lock().get_mut(k) {
            e.fails = e.fails.saturating_sub(1);
            if e.fails < self.policy.free {
                e.blocked_until = None;
            }
        }
    }

    pub fn ok(&self, k: &K) {
        self.lock().remove(k);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    #[test]
    fn the_wait_grows_and_never_passes_its_maximum() {
        let l = Limiter::new(ACCOUNT);
        let mut t = Instant::now();
        for _ in 0..9 {
            l.fail("a", t);
            assert_eq!(l.blocked(&"a", t), None);
        }
        for want in [30, 60, 120, 240, 300, 300, 300] {
            l.fail("a", t);
            assert_eq!(l.blocked(&"a", t), Some(want));
            assert_eq!(l.blocked(&"b", t), None, "others are unaffected");
            t += secs(want);
            assert_eq!(l.blocked(&"a", t), None, "the block ends");
        }
        // Quiet for a while: everything is forgotten.
        t += ACCOUNT.window;
        l.fail("a", t);
        assert_eq!(l.blocked(&"a", t), None);
    }

    #[test]
    fn an_address_has_a_high_limit() {
        let l = Limiter::new(ADDRESS);
        let t = Instant::now();
        (0..99).for_each(|_| l.fail(1, t));
        assert_eq!(l.blocked(&1, t), None);
        l.fail(1, t);
        assert_eq!(l.blocked(&1, t), Some(1));
        (0..20).for_each(|_| l.fail(1, t));
        assert_eq!(l.blocked(&1, t), Some(60));
    }

    #[test]
    fn slips_over_a_day_do_not_add_up_and_a_success_can_be_taken_back() {
        let l = Limiter::new(ACCOUNT);
        let t = Instant::now();
        (0..9).for_each(|i| l.fail("a", t + secs(i)));
        l.fail("a", t + ACCOUNT.window + secs(1));
        assert_eq!(l.blocked(&"a", t + ACCOUNT.window + secs(2)), None);
        let l = Limiter::new(ACCOUNT);
        (0..10).for_each(|_| l.fail("a", t));
        l.undo(&"a");
        assert_eq!(l.blocked(&"a", t), None);
        l.fail("a", t);
        l.fail("a", t);
        l.undo(&"a");
        assert!(l.blocked(&"a", t).is_some(), "one success does not lift a block that others earned");
        l.ok(&"a");
        assert_eq!(l.blocked(&"a", t), None);
    }

    #[test]
    fn ipv6_counts_per_64_and_the_map_is_bounded() {
        let ip = |s: &str| key(s.parse().unwrap());
        assert_eq!(ip("2001:db8::1"), ip("2001:db8::ffff:2"));
        assert_ne!(ip("2001:db8::1"), ip("2001:db8:0:1::1"));
        let l = Limiter::new(ADDRESS);
        let t = Instant::now();
        (0..MAX_ENTRIES as u32 + 500).for_each(|i| l.fail(i, t + Duration::from_millis(i as u64)));
        assert!(l.lock().len() <= MAX_ENTRIES);
    }
}
