//! Storage side of aiscouter: the database, the account registry and backup
//! bundles. Used by the hub and by `aiscouter-tools` (export, import and
//! migration, which run in the worker image; the hub never sees a credential).

pub mod access;
pub mod alerts;
pub mod audit;
pub mod bundle;
pub mod db;
pub mod forecast;
pub mod inuse;
pub mod owner;
pub mod password;
pub mod people;
pub mod ranges;
pub mod registry;
pub mod report;
pub mod settings;
pub mod share;
pub mod transfer;
pub mod watches;
pub mod workdir;

use time::{format_description::well_known::Rfc3339, OffsetDateTime};

pub fn now_ts() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

pub fn fmt_ts(t: i64) -> String {
    OffsetDateTime::from_unix_timestamp(t).ok().and_then(|d| d.format(&Rfc3339).ok()).unwrap_or_default()
}

/// Settings that go into a backup for information: none of them is a secret.
/// The owner carries them over to the new machine's `.env` by hand.
const SETTINGS: [&str; 9] = [
    "AISCOUTER_BIND",
    "AISCOUTER_PORT",
    "AISCOUTER_UTC_OFFSET_MIN",
    "AISCOUTER_RETENTION_DAYS",
    "AISCOUTER_STALE_SECS",
    "AISCOUTER_INTERVAL_SECS",
    "AISCOUTER_LOGIN_MAX_SESSIONS",
    "AISCOUTER_LOGIN_UNLOCK_SECS",
    "AISCOUTER_LOGIN_TIMEOUT_SECS",
];

pub fn settings() -> std::collections::BTreeMap<String, String> {
    SETTINGS.iter().filter_map(|n| Some((n.to_string(), aiscouter_core::env::var(n)?))).collect()
}

/// A rule of the application refused a change (a stable code, see the API
/// documentation), or the database failed.
#[derive(Debug)]
pub enum Fail {
    Code(&'static str),
    Db(rusqlite::Error),
}

impl From<rusqlite::Error> for Fail {
    fn from(e: rusqlite::Error) -> Self {
        Fail::Db(e)
    }
}

impl From<&'static str> for Fail {
    fn from(c: &'static str) -> Self {
        Fail::Code(c)
    }
}

impl Fail {
    pub fn code(&self) -> &'static str {
        match self {
            Fail::Code(c) => c,
            Fail::Db(_) => "internal",
        }
    }
}

/// Result of a change: committed, or refused with nothing changed.
pub type Did<T> = Result<T, Fail>;

/// Run `f` in one write transaction; an error rolls everything back.
pub fn change<T>(conn: &mut rusqlite::Connection, f: impl FnOnce(&rusqlite::Connection) -> Did<T>) -> Did<T> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let v = f(&tx)?;
    tx.commit()?;
    Ok(v)
}

/// `n` random bytes from the OS as hex. There is no fallback: without the OS
/// source nothing that depends on a secret is created.
pub fn random_hex(n: usize) -> Did<String> {
    use std::io::Read;
    let mut b = vec![0u8; n];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).map_err(|_| "no_random")?;
    Ok(hex(&b))
}

/// A bearer secret (256 bit). Only [`token_hash`] of it is ever stored.
pub fn new_token() -> Did<String> {
    random_hex(32)
}

pub fn token_hash(token: &str) -> String {
    hex(&sha256(token.to_ascii_lowercase().as_bytes()))
}

/// 64 hex digits, the form of every token made by [`new_token`].
pub fn token_shape(t: &str) -> bool {
    t.len() == 64 && t.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn sha256(data: &[u8]) -> [u8; 32] {
    use sha2::Digest;
    sha2::Sha256::digest(data).into()
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
