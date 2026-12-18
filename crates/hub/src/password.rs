//! Passwords of people: Argon2id, stored as `argon2id$m$t$p$salt$hash` (hex).

use crate::{hex, Did};
use argon2::{Algorithm, Argon2, Params, Version};

pub const MIN_CHARS: usize = 10;
/// Longer ones would only cost time.
const MAX_BYTES: usize = 1024;
/// 19 MiB, 2 passes, 1 lane (the OWASP minimum for Argon2id).
const COST: (u32, u32, u32) = (19 * 1024, 2, 1);
/// Verified when there is nothing to verify, so that an unknown address takes
/// as long as a wrong password. No password leads to this hash.
const NOBODY: &str = "argon2id$19456$2$1$00000000000000000000000000000000$0000000000000000000000000000000000000000000000000000000000000000";

pub fn check_rules(pw: &str) -> Did<()> {
    match pw.chars().count() {
        n if n < MIN_CHARS => Err("password_too_short".into()),
        _ if pw.len() > MAX_BYTES => Err("password_too_long".into()),
        _ => Ok(()),
    }
}

fn derive(pw: &str, salt: &[u8], (m, t, p): (u32, u32, u32)) -> Option<[u8; 32]> {
    let params = Params::new(m, t, p, Some(32)).ok()?;
    let mut out = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params).hash_password_into(pw.as_bytes(), salt, &mut out).ok()?;
    Some(out)
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) || !s.is_ascii() {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

/// Slow on purpose: call it off the async threads.
pub fn hash(pw: &str) -> Did<String> {
    check_rules(pw)?;
    let salt = crate::random_hex(16)?;
    let raw = unhex(&salt).ok_or("no_random")?;
    let out = derive(pw, &raw, COST).ok_or("internal")?;
    Ok(format!("argon2id${}${}${}${salt}${}", COST.0, COST.1, COST.2, hex(&out)))
}

/// `None` (no such person, or no password set) does the same work and is false.
pub fn verify(pw: &str, stored: Option<&str>) -> bool {
    let check = |s: &str| -> Option<bool> {
        let f: Vec<&str> = s.split('$').collect();
        let [kind, m, t, p, salt, want] = f[..] else { return None };
        let cost = (m.parse().ok()?, t.parse().ok()?, p.parse().ok()?);
        // Bounds: the row may come from an imported file.
        if kind != "argon2id" || cost.0 > 256 * 1024 || cost.1 > 10 || cost.2 > 8 || pw.len() > MAX_BYTES {
            return None;
        }
        let (got, want) = (derive(pw, &unhex(salt)?, cost)?, unhex(want)?);
        // Constant time over equal lengths.
        Some(want.len() == got.len() && got.iter().zip(&want).fold(0u8, |d, (a, b)| d | (a ^ b)) == 0)
    };
    let ok = check(stored.unwrap_or(NOBODY)).unwrap_or(false);
    ok && stored.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_and_verify() {
        let h = hash("correct horse").unwrap();
        assert!(h.starts_with("argon2id$19456$2$1$") && !h.contains("horse"));
        assert_ne!(h, hash("correct horse").unwrap(), "salted");
        assert!(verify("correct horse", Some(&h)));
        assert!(!verify("correct horsf", Some(&h)) && !verify("", Some(&h)));
        assert!(!verify("correct horse", None) && !verify("", None));
        for bad in ["", "x", "argon2id$9999999$2$1$00$00", "argon2id$19456$2$1$zz$00"] {
            assert!(!verify("correct horse", Some(bad)), "{bad}");
        }
        assert_eq!(hash("123456789").unwrap_err().code(), "password_too_short");
        assert!(hash("가나다라마바사아자차").is_ok(), "ten characters, not bytes");
        assert_eq!(hash(&"x".repeat(1025)).unwrap_err().code(), "password_too_long");
    }

    #[test]
    fn nobody_costs_as_much_as_somebody() {
        let h = hash("correct horse").unwrap();
        let time = |s: Option<&str>| {
            let t = std::time::Instant::now();
            (0..5).for_each(|_| assert!(!verify("wrong password", s)));
            t.elapsed().as_secs_f64()
        };
        let (a, b) = (time(Some(&h)), time(None));
        assert!(a / b < 3.0 && b / a < 3.0, "{a} {b}");
    }
}
