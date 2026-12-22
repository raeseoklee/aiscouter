//! Settings an admin changes on the page (stored in the database, unlike the
//! environment variables).

use crate::{people, Did};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Deserialize, Serialize};

pub fn init(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);")
}

/// Keys that hold a secret: never in an answer, nor in a backup without logins.
pub const SMTP_PASSWORD: &str = "smtp_password";
pub const SMTP_LAST: &str = "smtp_last";

pub fn raw(conn: &Connection, key: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional()
}

pub fn set_raw(conn: &Connection, key: &str, v: Option<&str>) -> rusqlite::Result<()> {
    match v {
        Some(v) => conn.execute("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value", params![key, v]),
        None => conn.execute("DELETE FROM settings WHERE key = ?1", [key]),
    }
    .map(|_| ())
}

fn get<T: DeserializeOwned>(conn: &Connection, key: &str, default: T) -> rusqlite::Result<T> {
    Ok(raw(conn, key)?.and_then(|v| serde_json::from_str(&v).ok()).unwrap_or(default))
}

pub fn set(conn: &Connection, key: &str, v: &impl Serialize) -> rusqlite::Result<()> {
    set_raw(conn, key, Some(&serde_json::to_string(v).unwrap_or_default()))
}

/// Times of the "in use" mark, in minutes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Times {
    pub auto_off_min: i64,
    pub extend_min: i64,
    /// From switching on, with extensions; `None` = no limit.
    pub max_min: Option<i64>,
}

impl Default for Times {
    fn default() -> Self {
        Times { auto_off_min: 180, extend_min: 180, max_min: Some(720) }
    }
}

impl Times {
    /// `Err((code, field))`.
    pub fn check(&self) -> Result<(), (&'static str, &'static str)> {
        let all = [("auto_off_min", Some(self.auto_off_min)), ("extend_min", Some(self.extend_min)), ("max_min", self.max_min)];
        if let Some((f, _)) = all.iter().find(|(_, v)| v.is_some_and(|v| !(10..=1440).contains(&v))) {
            return Err(("time_out_of_range", f));
        }
        let max = self.max_min.unwrap_or(i64::MAX);
        match all[..2].iter().find(|(_, v)| v.is_some_and(|v| v > max)) {
            Some((f, _)) => Err(("time_over_max", f)),
            None => Ok(()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    Ko,
    En,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Security {
    Starttls,
    Tls,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Smtp {
    pub host: String,
    pub port: u16,
    pub security: Security,
    /// Needed for `security: none`, which sends everything readable.
    #[serde(default)]
    pub allow_plain: bool,
    /// Absent: an internal relay without sign-in.
    #[serde(default)]
    pub user: Option<String>,
    pub from: String,
    #[serde(default)]
    pub from_name: String,
}

impl Smtp {
    /// Trim and check; the error is a code.
    pub fn clean(mut self) -> Did<Smtp> {
        self.host = self.host.trim().trim_matches(['[', ']']).to_ascii_lowercase();
        let host_ok = !self.host.is_empty() && self.host.len() <= 253 && self.host.chars().all(|c| c.is_ascii_alphanumeric() || ".-_:".contains(c));
        if !host_ok || self.port == 0 {
            return Err("invalid_smtp_host".into());
        }
        if self.security == Security::None && !self.allow_plain {
            return Err("plain_smtp_not_allowed".into());
        }
        self.user = self.user.map(|u| u.trim().to_string()).filter(|u| !u.is_empty());
        if self.user.as_ref().is_some_and(|u| u.len() > 254 || u.chars().any(char::is_control)) {
            return Err("invalid_smtp_user".into());
        }
        self.from = people::clean_email(&self.from).map_err(|_| "invalid_smtp_from")?;
        self.from_name = match self.from_name.trim() {
            "" => String::new(),
            n => people::clean_name(n).map_err(|_| "invalid_smtp_from")?,
        };
        Ok(self)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub use_times: Times,
    /// Accounts a person may register.
    pub own_limit: i64,
    /// Team accounts one group may have of its own.
    pub group_limit: i64,
    /// How long an automatic "in use" mark lasts after the last report of the
    /// person's own machine, in minutes (5 to 240).
    pub auto_inuse_minutes: i64,
    /// The longest one automatic mark runs without anything done by hand, in hours.
    pub auto_inuse_max_hours: i64,
    /// The view password from the environment still opens the page, read-only.
    /// (The login password has no rights once there is an admin.)
    pub shared_passwords: bool,
    /// People may share their own accounts with everybody, not only with groups.
    pub share_with_all: bool,
    pub audit_days: i64,
    pub public_url: Option<String>,
    /// Language of notices and mails.
    pub lang: Lang,
    pub smtp: Option<Smtp>,
    /// Where Google Chat finds the icons; `None`: [`ICONS`], empty: no icons.
    pub icon_base: Option<String>,
    /// Tiles in a row of the monitor wall in its "auto" size, at most: fewer
    /// where the screen is too narrow to read them. 0: as many as fit.
    pub board_columns: i64,
    /// Where this installation's LiteLLM runs; without it nobody can add a
    /// LiteLLM key. Only an admin sets it, so that nobody else can point the
    /// collector at an address inside the network.
    pub litellm_url: Option<String>,
    /// Show when a limit is expected to run out.
    pub forecast: bool,
}

/// Public pictures with a fixed version. Chat fetches `claude-color.png` and
/// `codex-color.png` from there; nothing about an account is in the address.
pub const ICONS: &str = "https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/";

impl Settings {
    pub fn icons(&self) -> Option<String> {
        Some(self.icon_base.clone().unwrap_or_else(|| ICONS.into())).filter(|b| !b.is_empty())
    }
}

/// A folder on an HTTPS server, with a slash at the end. Empty stays empty.
pub fn clean_icon_base(raw: &str) -> Did<String> {
    let u = raw.trim();
    if u.is_empty() {
        return Ok(String::new());
    }
    let (host, path) = u.strip_prefix("https://").map(|r| r.split_once('/').unwrap_or((r, ""))).ok_or("invalid_icon_base")?;
    let path_ok = path.split('/').all(|p| p != "..") && path.chars().all(|c| c.is_ascii_alphanumeric() || "/-_.~@".contains(c));
    if !host_ok(host) || !host.is_ascii() || !path_ok || u.len() > 300 {
        return Err("invalid_icon_base".into());
    }
    Ok(format!("{}/", u.trim_end_matches('/')))
}

pub fn load(conn: &Connection) -> rusqlite::Result<Settings> {
    Ok(Settings {
        use_times: get(conn, "use", Times::default())?,
        own_limit: get(conn, "own_limit", 10)?,
        group_limit: get(conn, "group_limit", 50)?,
        auto_inuse_minutes: get(conn, "auto_inuse_minutes", 30)?,
        auto_inuse_max_hours: get(conn, "auto_inuse_max_hours", 12)?,
        shared_passwords: get(conn, "shared_passwords", true)?,
        share_with_all: get(conn, "share_with_all", true)?,
        audit_days: get(conn, "audit_days", 365)?,
        public_url: get(conn, "public_url", None)?,
        lang: get(conn, "lang", Lang::Ko)?,
        smtp: get(conn, "smtp", None)?,
        icon_base: get(conn, "icon_base", None)?,
        board_columns: get(conn, "board_columns", 10)?,
        litellm_url: get(conn, "litellm_url", None)?,
        forecast: get(conn, "forecast", true)?,
    })
}

/// The address of a LiteLLM proxy: `http(s)://host[:port][/path]`, without a
/// user, a query or a fragment.
pub fn clean_service_url(raw: &str) -> Did<String> {
    let u = raw.trim().trim_end_matches('/');
    let rest = u.strip_prefix("https://").or_else(|| u.strip_prefix("http://")).ok_or("invalid_service_url")?;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let path_ok = path.split('/').all(|p| p != ".." && p != ".") && path.chars().all(|c| c.is_ascii_alphanumeric() || "/-_.~".contains(c));
    if host_ok(host) && host.is_ascii() && path_ok && u.len() <= 300 { Ok(u.to_string()) } else { Err("invalid_service_url".into()) }
}

/// `http(s)://host[:port]`, without anything after it: the page and the API
/// live at the root.
pub fn clean_url(raw: &str) -> Did<String> {
    let u = raw.trim().trim_end_matches('/');
    let rest = u.strip_prefix("https://").or_else(|| u.strip_prefix("http://")).ok_or("invalid_url")?;
    if host_ok(rest) && u.len() <= 300 { Ok(u.to_string()) } else { Err("invalid_url".into()) }
}

/// A plain `host[:port]`, as in a Host header.
pub fn host_ok(h: &str) -> bool {
    let (name, port) = match h.strip_prefix('[') {
        Some(v6) => match v6.split_once(']') {
            Some((a, p)) if a.parse::<std::net::Ipv6Addr>().is_ok() => (a, p.strip_prefix(':').map_or(if p.is_empty() { None } else { Some("x") }, Some)),
            _ => return false,
        },
        None => h.split_once(':').map_or((h, None), |(a, p)| (a, Some(p))),
    };
    !name.is_empty()
        && (h.starts_with('[') || name.chars().all(|c| c.is_alphanumeric() || ".-_".contains(c)))
        && port.is_none_or(|p| p.parse::<u16>().is_ok_and(|n| n > 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_checked_against_each_other() {
        let t = |a, e, m| Times { auto_off_min: a, extend_min: e, max_min: m }.check();
        assert_eq!(t(10, 1440, None), Ok(()));
        assert_eq!(t(180, 180, Some(180)), Ok(()));
        assert_eq!(t(9, 180, None), Err(("time_out_of_range", "auto_off_min")));
        assert_eq!(t(10, 1441, None), Err(("time_out_of_range", "extend_min")));
        assert_eq!(t(10, 10, Some(5)), Err(("time_out_of_range", "max_min")));
        assert_eq!(t(60, 10, Some(59)), Err(("time_over_max", "auto_off_min")));
        assert_eq!(t(10, 60, Some(59)), Err(("time_over_max", "extend_min")));
    }

    #[test]
    fn places_for_icons() {
        assert_eq!(clean_icon_base(ICONS).unwrap(), ICONS);
        assert_eq!(clean_icon_base(" https://img.example.com/a ").unwrap(), "https://img.example.com/a/");
        assert_eq!(clean_icon_base("https://img.example.com").unwrap(), "https://img.example.com/");
        assert_eq!(clean_icon_base(" ").unwrap(), "");
        for bad in ["http://x.test/", "https://", "https://x.test/a?b=1", "https://x.test/#a", "https://x.test/../a", "https://u@x.test/", "https://x.test/a b", "icons/"] {
            assert_eq!(clean_icon_base(bad).unwrap_err().code(), "invalid_icon_base", "{bad}");
        }
    }

    #[test]
    fn urls() {
        for ok in ["http://10.0.0.5:8080/", "https://scouter.example.com", "http://scouter", "http://[::1]:8080"] {
            assert_eq!(clean_url(ok).unwrap(), ok.trim_end_matches('/'));
        }
        for bad in ["", "scouter.example.com", "ftp://x", "http://", "http://a/b", "http://u:p@h", "http://h?x", "http://h:0", "http://h:99999", "http://a b", "http://[zz]", "http://[::1]x"] {
            assert_eq!(clean_url(bad).unwrap_err().code(), "invalid_url", "{bad}");
        }
    }

    #[test]
    fn smtp_rules() {
        let s = |sec, allow| Smtp { host: " Mail.Example.COM ".into(), port: 25, security: sec, allow_plain: allow, user: Some(" ".into()), from: "Hub@Example.com".into(), from_name: " 스카우터 ".into() };
        let c = s(Security::Starttls, false).clean().unwrap();
        assert_eq!((c.host.as_str(), c.user, c.from.as_str(), c.from_name.as_str()), ("mail.example.com", None, "hub@example.com", "스카우터"));
        assert_eq!(s(Security::None, false).clean().unwrap_err().code(), "plain_smtp_not_allowed");
        assert!(s(Security::None, true).clean().is_ok());
        for bad in [Smtp { host: "a b".into(), ..s(Security::Tls, false) }, Smtp { port: 0, ..s(Security::Tls, false) }, Smtp { from: "x".into(), ..s(Security::Tls, false) }, Smtp { from_name: "a\r\nBcc: x".into(), ..s(Security::Tls, false) }] {
            assert!(bad.clean().is_err());
        }
    }
}
