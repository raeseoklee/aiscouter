//! Provider abstraction. Adapters implement [`Provider`] in their own module
//! and are wired into [`make`]; more can be added behind the trait.

mod apikey;
mod claude;
mod codex;
mod mock;
mod util;
pub use util::file_fingerprint;
#[cfg(test)]
use util::testsrv;

use std::path::Path;
use aiscouter_core::{ResetCredits, Spend, Window};

/// Result of one successful poll.
#[derive(Debug, Default)]
pub struct Collected {
    pub email: Option<String>,
    /// What tells this login apart besides the address: the organization uuid
    /// (Claude) or the ChatGPT account id (Codex). Not a secret.
    pub org: Option<String>,
    pub plan: Option<String>,
    pub windows: Vec<Window>,
    /// `None` = the provider does not report usage-reset credits.
    pub reset_credits: Option<ResetCredits>,
    pub spend: Option<Spend>,
}

/// Failure of one poll; maps onto the snapshot `status`.
#[derive(Debug)]
pub enum ProviderError {
    /// Credentials missing/expired; the account needs `aiscouter-agent login`.
    Auth(String),
    /// The provider throttled us (optional `retry-after` seconds); the agent backs off.
    RateLimited(Option<u64>),
    /// Anything else (network, unexpected response, ...).
    Other(String),
}

pub trait Provider {
    /// Poll the provider once and return the current quota windows.
    fn collect(&mut self) -> Result<Collected, ProviderError>;

    /// Interactive login (prints to stdout, reads stdin). Credentials should
    /// be stored under the data dir the provider was created with.
    fn login(&mut self) -> Result<(), ProviderError> {
        Err(ProviderError::Other("login is not supported by this provider".into()))
    }

    /// The credential file a login writes, if this provider has one. While the
    /// account is not logged in the agent watches it to pick up a login quickly.
    fn credential_file(&self) -> Option<std::path::PathBuf> {
        None
    }
}

/// Create a provider by name. `data_dir` is where credentials live.
pub fn make(provider: &str, data_dir: &Path) -> Result<Box<dyn Provider>, String> {
    match provider {
        "mock" => Ok(Box::new(mock::Mock::new())),
        "claude" => Ok(Box::new(claude::Claude::new(data_dir))),
        "codex" => Ok(Box::new(codex::Codex::new(data_dir))),
        "openrouter" => Ok(Box::new(apikey::ApiKey::openrouter(data_dir))),
        "litellm" => Ok(Box::new(apikey::ApiKey::litellm(data_dir))),
        other => Err(format!("unknown provider '{other}'")),
    }
}

/// Stable 64-bit string hash (FNV-1a followed by a splitmix64 finaliser).
pub fn hash64(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    mix64(h)
}

pub fn mix64(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}
