//! The services an account can belong to, with everything the hub, the gateway
//! and the collector need to know about each: one table instead of names spread
//! over the code. (The page keeps its own: `PROV` in `model.js`.)

/// How an account gets its credential.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Login {
    /// The vendor's own command-line tool, run by the login gateway.
    Cli,
    /// An API key that somebody types on the page.
    Key,
    /// None needed.
    Nothing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Provider {
    pub id: &'static str,
    pub name: &'static str,
    /// File below the account's directory that holds the credential.
    pub credential: Option<&'static str>,
    pub login: Login,
    /// Paid by use (an API key with money spent and perhaps a budget) instead
    /// of a subscription with 5-hour and weekly limits.
    pub metered: bool,
    /// Lives at an address that an admin sets.
    pub needs_url: bool,
}

/// Credential file of the accounts with an API key.
pub const KEY_FILE: &str = "api-key.json";
/// Kind of the window that says how much of a key's budget is used.
pub const BUDGET: &str = "budget";

const fn cli(id: &'static str, name: &'static str, credential: &'static str) -> Provider {
    Provider { id, name, credential: Some(credential), login: Login::Cli, metered: false, needs_url: false }
}

const fn key(id: &'static str, name: &'static str, needs_url: bool) -> Provider {
    Provider { id, name, credential: Some(KEY_FILE), login: Login::Key, metered: true, needs_url }
}

pub const ALL: [Provider; 5] = [
    cli("claude", "Claude", ".credentials.json"),
    cli("codex", "Codex", "auth.json"),
    key("openrouter", "OpenRouter", false),
    key("litellm", "LiteLLM", true),
    Provider { id: "mock", name: "Mock", credential: None, login: Login::Nothing, metered: false, needs_url: false },
];

pub fn find(id: &str) -> Option<&'static Provider> {
    ALL.iter().find(|p| p.id == id)
}

pub fn known(id: &str) -> bool {
    find(id).is_some()
}

pub fn metered(id: &str) -> bool {
    find(id).is_some_and(|p| p.metered)
}

/// Every credential file name, each once.
pub fn credential_files() -> Vec<&'static str> {
    let mut v: Vec<_> = ALL.iter().filter_map(|p| p.credential).collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// An API key as somebody typed it: printable ASCII without spaces.
pub fn clean_key(raw: &str) -> Option<&str> {
    let k = raw.trim();
    ((8..=512).contains(&k.len()) && k.bytes().all(|b| b.is_ascii_graphic())).then_some(k)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table() {
        for (i, p) in ALL.iter().enumerate() {
            assert!(ALL[..i].iter().all(|q| q.id != p.id), "{} is there twice", p.id);
            assert_eq!(p.credential.is_none(), p.login == Login::Nothing);
            assert_eq!(p.metered, p.login == Login::Key);
        }
        assert!(known("litellm") && !known("LiteLLM") && !known(""));
        assert!(metered("openrouter") && !metered("claude") && !metered("nope"));
        assert_eq!(credential_files(), vec![".credentials.json", "api-key.json", "auth.json"]);
    }

    #[test]
    fn keys() {
        assert_eq!(clean_key("  sk-test-0123  "), Some("sk-test-0123"));
        for bad in ["", "short", "sk-with space", "sk-line\nbreak", "sk-한글한글한글"] {
            assert_eq!(clean_key(bad), None, "{bad:?}");
        }
        assert_eq!(clean_key(&"k".repeat(513)), None);
    }
}
