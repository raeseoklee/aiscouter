//! From which addresses the page and the API can be reached. Nothing set:
//! from everywhere. The list belongs to this installation and its network, so
//! importing a backup neither brings nor removes one.

use crate::settings;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::net::IpAddr;

/// Key in the settings.
pub const KEY: &str = "allowed_ranges";
const MAX: usize = 100;
const MAX_NOTE: usize = 60;

/// An address or a network in CIDR form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Net4or6 {
    pub ip: IpAddr,
    pub bits: u8,
}

impl Net4or6 {
    pub fn parse(s: &str) -> Option<Net4or6> {
        let (a, b) = s.trim().split_once('/').map_or((s.trim(), None), |(a, b)| (a, Some(b)));
        let ip: IpAddr = a.parse().ok()?;
        let max = if ip.is_ipv4() { 32 } else { 128 };
        let bits = b.map_or(Some(max), |b| b.parse().ok())?;
        (bits <= max).then_some(Net4or6 { ip, bits })
    }

    /// One address, not a network.
    pub fn is_single(&self) -> bool {
        self.bits == if self.ip.is_ipv4() { 32 } else { 128 }
    }

    pub fn contains(&self, ip: IpAddr) -> bool {
        let same = |a: &[u8], b: &[u8]| (0..self.bits as usize).all(|i| (a[i / 8] ^ b[i / 8]) & (0x80 >> (i % 8)) == 0);
        match (self.ip, aiscouter_core::front::plain(ip)) {
            (IpAddr::V4(a), IpAddr::V4(b)) => same(&a.octets(), &b.octets()),
            (IpAddr::V6(a), IpAddr::V6(b)) => same(&a.octets(), &b.octets()),
            _ => false,
        }
    }

    /// As it is kept: IPv4 written as IPv6 is IPv4, and a network is named by
    /// its first address.
    fn tidy(mut self) -> Net4or6 {
        if let (IpAddr::V4(a), 96..) = (aiscouter_core::front::plain(self.ip), self.bits) {
            if self.ip.is_ipv6() {
                self = Net4or6 { ip: a.into(), bits: self.bits - 96 };
            }
        }
        let keep = |o: &mut [u8]| {
            for i in self.bits as usize..o.len() * 8 {
                o[i / 8] &= !(0x80 >> (i % 8));
            }
        };
        self.ip = match self.ip {
            IpAddr::V4(a) => {
                let mut o = a.octets();
                keep(&mut o);
                o.into()
            }
            IpAddr::V6(a) => {
                let mut o = a.octets();
                keep(&mut o);
                o.into()
            }
        };
        self
    }

    fn text(&self) -> String {
        if self.is_single() { self.ip.to_string() } else { format!("{}/{}", self.ip, self.bits) }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Range {
    pub range: String,
    #[serde(default)]
    pub note: String,
}

/// `0.0.0.0` alone is how many programs write "everybody".
fn one(s: &str) -> Result<Net4or6, &'static str> {
    let n = Net4or6::parse(s).ok_or_else(|| match s.split_once('/') {
        Some((a, _)) if a.trim().parse::<IpAddr>().is_ok() => "invalid_prefix",
        _ => "invalid_range",
    })?;
    Ok(if n.ip.is_unspecified() && n.is_single() { Net4or6 { bits: 0, ..n } } else { n.tidy() })
}

/// What is wrong, by position: `(index, code)`.
pub type Wrong = Vec<(usize, &'static str)>;

pub fn clean(list: &[Range]) -> Result<Vec<Range>, Wrong> {
    if list.len() > MAX {
        return Err(vec![(MAX, "too_many")]);
    }
    let (mut out, mut wrong): (Vec<Range>, Wrong) = (vec![], vec![]);
    for (i, r) in list.iter().enumerate() {
        let note = r.note.trim();
        match one(r.range.trim()) {
            Err(e) => wrong.push((i, e)),
            Ok(_) if note.chars().count() > MAX_NOTE || note.chars().any(char::is_control) => wrong.push((i, "invalid_note")),
            Ok(n) if out.iter().any(|o| o.range == n.text()) => wrong.push((i, "duplicate")),
            Ok(n) => out.push(Range { range: n.text(), note: note.into() }),
        }
    }
    if wrong.is_empty() { Ok(out) } else { Err(wrong) }
}

/// The list in the form that a request is compared with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Allowed(Vec<Net4or6>);

impl Allowed {
    pub fn of(list: &[Range]) -> Allowed {
        let nets: Vec<Net4or6> = list.iter().filter_map(|r| Net4or6::parse(&r.range)).collect();
        // One of either family with no fixed bit opens it for both.
        Allowed(if nets.iter().any(|n| n.bits == 0) { vec![] } else { nets })
    }
    pub fn everybody(&self) -> bool {
        self.0.is_empty()
    }
    pub fn covers(&self, ip: IpAddr) -> bool {
        self.everybody() || self.0.iter().any(|n| n.contains(ip))
    }
}

/// A list that cannot be read lets only this machine in, not everybody.
pub fn load(conn: &Connection) -> rusqlite::Result<Vec<Range>> {
    let here = || ["127.0.0.0/8", "::1"].map(|r| Range { range: r.into(), note: String::new() }).to_vec();
    Ok(match settings::raw(conn, KEY)? {
        None => vec![],
        Some(v) => serde_json::from_str::<Vec<Range>>(&v).ok().filter(|l| l.iter().all(|r| Net4or6::parse(&r.range).is_some())).unwrap_or_else(here),
    })
}

/// An empty list removes the setting.
pub fn save(conn: &Connection, list: &[Range]) -> rusqlite::Result<()> {
    if list.is_empty() { settings::set_raw(conn, KEY, None) } else { settings::set(conn, KEY, &list) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(s: &str) -> Range {
        Range { range: s.into(), note: String::new() }
    }

    #[test]
    fn lines_are_checked_and_tidied() {
        let l: Vec<Range> = ["192.0.2.7/24", " 198.51.100.5 ", "2001:db8::1/32", "::1", "0.0.0.0", "::/0", "::ffff:203.0.113.0/120"].iter().map(|s| r(s)).collect();
        let got: Vec<String> = clean(&l).unwrap().into_iter().map(|r| r.range).collect();
        assert_eq!(got, ["192.0.2.0/24", "198.51.100.5", "2001:db8::/32", "::1", "0.0.0.0/0", "::/0", "203.0.113.0/24"]);
        let bad = ["198.51.100.1", "198.51.100.0/33", "198.51.100", "office", "198.51.100.1-198.51.100.9", "2001:db8::/129", "", "198.51.100.1/32", "198.51.100.0/x"].map(r);
        assert_eq!(
            clean(&bad).unwrap_err(),
            [(1, "invalid_prefix"), (2, "invalid_range"), (3, "invalid_range"), (4, "invalid_range"), (5, "invalid_prefix"), (6, "invalid_range"), (7, "duplicate"), (8, "invalid_prefix")]
        );
        assert_eq!(clean(&[Range { range: "198.51.100.1".into(), note: "x".repeat(61) }]).unwrap_err(), [(0, "invalid_note")]);
        assert_eq!(clean(&vec![r("198.51.100.1"); 101]).unwrap_err(), [(100, "too_many")]);
    }

    #[test]
    fn who_is_covered() {
        let a = |l: &[&str]| Allowed::of(&clean(&l.iter().map(|s| r(s)).collect::<Vec<_>>()).unwrap());
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        for all in [&[][..], &["0.0.0.0"], &["::"], &["::/0"], &["198.51.100.1", "0.0.0.0/0"]] {
            assert!(a(all).everybody() && a(all).covers(ip("203.0.113.1")) && a(all).covers(ip("2001:db8::1")), "{all:?}");
        }
        let l = a(&["192.0.2.0/24", "198.51.100.5", "2001:db8::/32"]);
        for (i, want) in [("192.0.2.255", true), ("198.51.100.0", false), ("198.51.100.5", true), ("198.51.100.6", false), ("::ffff:198.51.100.5", true), ("::ffff:198.51.100.6", false), ("2001:db8:1::1", true), ("fe80::1", false), ("127.0.0.1", false)] {
            assert_eq!(l.covers(ip(i)), want, "{i}");
        }
    }

    #[test]
    fn a_list_that_cannot_be_read_is_not_an_open_door() {
        let c = Connection::open_in_memory().unwrap();
        crate::db::init(&c).unwrap();
        assert!(Allowed::of(&load(&c).unwrap()).everybody());
        save(&c, &[r("198.51.100.5")]).unwrap();
        assert_eq!(load(&c).unwrap(), [r("198.51.100.5")]);
        for broken in ["", "x", r#"[{"range":"what"}]"#, r#"{"a":1}"#] {
            settings::set_raw(&c, KEY, Some(broken)).unwrap();
            let a = Allowed::of(&load(&c).unwrap());
            assert!(!a.covers("198.51.100.5".parse().unwrap()) && a.covers("127.0.0.1".parse().unwrap()), "{broken}");
        }
        save(&c, &[]).unwrap();
        assert_eq!(settings::raw(&c, KEY).unwrap(), None);
    }
}
