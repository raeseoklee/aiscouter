//! Unlock tokens for the browser-side login endpoints. The owner types the
//! login password once (`POST /login/unlock`) and gets a short-lived random
//! token; the page keeps only that token. Tokens live in memory, stored as
//! SHA-256 hashes, are bounded in number and expire (sliding lifetime with an
//! absolute cap). Tokens are never logged.

use aiscouter_hub::sha256;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Live tokens kept at most; the oldest one is evicted beyond this.
pub const MAX_TOKENS: usize = 32;
/// A token never outlives this, however often it is used.
pub const ABSOLUTE_CAP: Duration = Duration::from_secs(8 * 3600);
pub const DEFAULT_SECS: u64 = 600;

/// `AISCOUTER_LOGIN_UNLOCK_SECS`, clamped to 60..=3600.
pub fn clamp_secs(v: Option<u64>) -> u64 {
    v.unwrap_or(DEFAULT_SECS).clamp(60, 3600)
}

struct Entry {
    issued: Instant,
    expires: Instant,
}

pub struct Unlocks {
    lifetime: Duration,
    map: Mutex<HashMap<[u8; 32], Entry>>,
}

/// A well-formed token: 64 lowercase/uppercase hex characters.
pub fn well_formed(t: &str) -> bool {
    t.len() == 64 && t.bytes().all(|b| b.is_ascii_hexdigit())
}

fn random_hex32() -> Result<String, ()> {
    use std::io::Read;
    let mut b = [0u8; 32];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).map_err(|_| ())?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

impl Unlocks {
    pub fn new(lifetime_secs: u64) -> Self {
        Unlocks { lifetime: Duration::from_secs(lifetime_secs), map: Mutex::new(HashMap::new()) }
    }

    pub fn lifetime_secs(&self) -> u64 {
        self.lifetime.as_secs()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<[u8; 32], Entry>> {
        self.map.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Issue a new token (32 random bytes from the OS, hex). Err if the OS RNG
    /// is unavailable (no fallback).
    pub fn issue(&self, now: Instant) -> Result<(String, u64), ()> {
        let token = random_hex32()?;
        let mut g = self.lock();
        g.retain(|_, e| live(e, now));
        while g.len() >= MAX_TOKENS {
            let Some(oldest) = g.iter().min_by_key(|(_, e)| e.issued).map(|(k, _)| *k) else { break };
            g.remove(&oldest);
        }
        g.insert(sha256(token.to_ascii_lowercase().as_bytes()), Entry { issued: now, expires: now + self.lifetime });
        Ok((token, self.lifetime.as_secs()))
    }

    /// Seconds left if `token` is valid at `now`. With `extend`, a valid token's
    /// expiry slides to `now + lifetime` (never past the absolute cap).
    pub fn check(&self, token: &str, now: Instant, extend: bool) -> Option<u64> {
        if !well_formed(token) {
            return None;
        }
        let key = sha256(token.to_ascii_lowercase().as_bytes());
        let mut g = self.lock();
        let e = g.get_mut(&key)?;
        if !live(e, now) {
            g.remove(&key);
            return None;
        }
        if extend {
            e.expires = (now + self.lifetime).min(e.issued + ABSOLUTE_CAP);
        }
        // Rounded up: a fresh token reports its full lifetime.
        Some((e.expires.saturating_duration_since(now).as_millis().div_ceil(1000) as u64).max(1))
    }

    /// Revoke `token`. Returns true if it was live.
    pub fn revoke(&self, token: &str, now: Instant) -> bool {
        if !well_formed(token) {
            return false;
        }
        let key = sha256(token.to_ascii_lowercase().as_bytes());
        self.lock().remove(&key).is_some_and(|e| live(&e, now))
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.lock().len()
    }
}

fn live(e: &Entry, now: Instant) -> bool {
    now < e.expires && now < e.issued + ABSOLUTE_CAP
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiscouter_hub::hex;

    #[test]
    fn sha256_vectors() {
        assert_eq!(hex(&sha256(b"")), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(hex(&sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(
            hex(&sha256(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        assert_eq!(hex(&sha256(&[b'a'; 1000])), "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3");
    }

    #[test]
    fn issue_use_slide_expire() {
        let u = Unlocks::new(600);
        let t0 = Instant::now();
        let (tok, secs) = u.issue(t0).unwrap();
        assert_eq!(secs, 600);
        assert!(well_formed(&tok));
        assert_eq!(u.check(&tok, t0, false), Some(600));
        assert_eq!(u.check(&tok.to_ascii_uppercase(), t0, false), Some(600), "hex case does not matter");
        assert!(u.check("00".repeat(32).as_str(), t0, false).is_none(), "unknown token");
        assert!(u.check("garbage", t0, false).is_none());
        // Without use it expires after the lifetime.
        assert!(u.check(&tok, t0 + Duration::from_secs(599), false).is_some());
        // A use at 500 s slides the expiry to 1100 s.
        assert_eq!(u.check(&tok, t0 + Duration::from_secs(500), true), Some(600));
        assert!(u.check(&tok, t0 + Duration::from_secs(1000), false).is_some());
        assert!(u.check(&tok, t0 + Duration::from_secs(1100), false).is_none(), "expired");
        assert_eq!(u.len(), 0, "expired entries are removed");
    }

    #[test]
    fn absolute_cap_and_revoke() {
        let u = Unlocks::new(3600);
        let t0 = Instant::now();
        let (tok, _) = u.issue(t0).unwrap();
        let mut t = t0;
        for _ in 0..7 {
            t += Duration::from_secs(3500);
            assert!(u.check(&tok, t, true).is_some());
        }
        // At 24500 s the token is good for another hour; a use at 28000 s
        // would slide it to 31600 s but the absolute cap (28800 s) wins.
        assert_eq!(u.check(&tok, t, false), Some(3600));
        assert_eq!(u.check(&tok, t0 + Duration::from_secs(28000), true), Some(800));
        assert!(u.check(&tok, t0 + ABSOLUTE_CAP, true).is_none(), "absolute cap");

        let (tok, _) = u.issue(t0).unwrap();
        assert!(u.revoke(&tok, t0));
        assert!(u.check(&tok, t0, false).is_none());
        assert!(!u.revoke(&tok, t0));
    }

    #[test]
    fn bounded_with_oldest_evicted() {
        let u = Unlocks::new(600);
        let t0 = Instant::now();
        let first = u.issue(t0).unwrap().0;
        let mut last = String::new();
        for i in 1..=MAX_TOKENS {
            last = u.issue(t0 + Duration::from_millis(i as u64)).unwrap().0;
        }
        assert_eq!(u.len(), MAX_TOKENS);
        assert!(u.check(&first, t0, false).is_none(), "oldest evicted");
        assert!(u.check(&last, t0, false).is_some());
    }

    #[test]
    fn lifetime_clamp() {
        assert_eq!(clamp_secs(None), 600);
        assert_eq!(clamp_secs(Some(5)), 60);
        assert_eq!(clamp_secs(Some(99999)), 3600);
        assert_eq!(clamp_secs(Some(900)), 900);
    }
}
