//! Outgoing connections of the hub: webhooks and the mail server. Blocking, so
//! it runs off the async threads. Every connection has one deadline, follows no
//! redirect and uses no proxy, and the address that was checked is the one that
//! is used. Errors are short texts without any part of an address or message.

use rustls::pki_types::{pem::PemObject, CertificateDer, ServerName};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const CHAT_HOST: &str = "chat.googleapis.com";
/// Incoming webhooks of Slack, and of its separate service for the US government.
const SLACK_HOSTS: [&str; 2] = ["hooks.slack.com", "hooks.slack-gov.com"];
/// Under these Microsoft serves the addresses of the Teams app Workflows
/// (Power Automate): the present form, the one before it, and the national clouds.
const TEAMS_HOSTS: [&str; 8] = [
    ".api.powerplatform.com",
    ".logic.azure.com",
    ".api.gov.powerplatform.microsoft.us",
    ".api.high.powerplatform.microsoft.us",
    ".api.appsplatform.us",
    ".logic.azure.us",
    ".api.powerplatform.partner.microsoftonline.cn",
    ".logic.azure.cn",
];

/// The same cryptography as in the collector and the gateway.
#[allow(deprecated)]
pub fn crypto() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

pub struct Net {
    tls: Arc<ClientConfig>,
    /// Tests only: where the chat services really are, without TLS.
    pub fake_chat: Option<SocketAddr>,
}

impl Net {
    /// `extra_ca`: PEM text of further authorities to trust (an internal mail
    /// server or webhook with a certificate of the company's own).
    pub fn new(extra_ca: Option<&[u8]>) -> Result<Net, String> {
        let mut roots = RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
        if let Some(pem) = extra_ca {
            let certs: Vec<_> = CertificateDer::pem_slice_iter(pem).collect::<Result<_, _>>().map_err(|_| "not a PEM file")?;
            if certs.is_empty() {
                return Err("there is no certificate in it".into());
            }
            for c in certs {
                roots.add(c).map_err(|_| "a certificate in it is not usable")?;
            }
        }
        let tls = ClientConfig::builder_with_provider(crypto())
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .with_root_certificates(roots)
            .with_no_client_auth();
        Ok(Net { tls: Arc::new(tls), fake_chat: None })
    }
}

/// Which addresses a connection may go to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    Public,
    Private,
    Any,
}

/// An address inside a company or on this machine.
pub fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => a.is_private() || a.is_loopback() || (a.octets()[0] == 100 && (64..128).contains(&a.octets()[1])),
        IpAddr::V6(a) => match a.to_ipv4_mapped() {
            Some(v4) => is_private(IpAddr::V4(v4)),
            None => a.is_loopback() || (a.segments()[0] & 0xfe00) == 0xfc00,
        },
    }
}

/// Never a destination: link-local (cloud machines keep their credentials
/// there), multicast, unspecified, broadcast.
fn is_forbidden(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => a.is_link_local() || a.is_multicast() || a.is_broadcast() || a.octets()[0] == 0,
        IpAddr::V6(a) => match a.to_ipv4_mapped() {
            Some(v4) => is_forbidden(IpAddr::V4(v4)),
            None => (a.segments()[0] & 0xffc0) == 0xfe80 || a.is_multicast() || a.is_unspecified() || a.to_ipv4().is_some_and(|v| v != Ipv4Addr::new(0, 0, 0, 1)),
        },
    }
}

pub fn reachable(ip: IpAddr, reach: Reach) -> bool {
    !is_forbidden(ip)
        && match reach {
            Reach::Public => !is_private(ip),
            Reach::Private => is_private(ip),
            Reach::Any => true,
        }
}

/// What went wrong, as a stable word, and whether another try may help.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trouble {
    pub what: &'static str,
    /// Status of the other side, if it got that far.
    pub code: Option<u16>,
    pub retry: bool,
}

pub fn trouble(what: &'static str, retry: bool) -> Trouble {
    Trouble { what, code: None, retry }
}

impl Trouble {
    pub fn io(e: &io::Error) -> Trouble {
        match e.kind() {
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => trouble("timeout", true),
            // rustls reports a certificate it does not trust this way.
            io::ErrorKind::InvalidData => trouble("tls_failed", false),
            _ => trouble("connection_lost", true),
        }
    }
    pub fn text(&self) -> String {
        match self.code {
            Some(c) => format!("{} ({c})", self.what),
            None => self.what.to_string(),
        }
    }
}

/// A socket with one deadline for everything that happens on it.
pub struct Timed {
    s: TcpStream,
    until: Instant,
}

impl Timed {
    fn left(&self) -> io::Result<Option<Duration>> {
        let d = self.until.saturating_duration_since(Instant::now());
        if d.is_zero() { Err(io::ErrorKind::TimedOut.into()) } else { Ok(Some(d)) }
    }
    pub fn local_ip(&self) -> Option<IpAddr> {
        self.s.local_addr().ok().map(|a| a.ip())
    }
}

impl Read for Timed {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        self.s.set_read_timeout(self.left()?)?;
        self.s.read(b)
    }
}

impl Write for Timed {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.s.set_write_timeout(self.left()?)?;
        self.s.write(b)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.s.flush()
    }
}

/// Resolve, check every candidate, connect to one that passed.
pub fn connect(host: &str, port: u16, reach: Reach, limit: Duration) -> Result<Timed, Trouble> {
    let until = Instant::now() + limit;
    let bare = host.trim_matches(['[', ']']).to_string();
    let (tx, rx) = std::sync::mpsc::channel();
    // The system's resolver has no time limit of its own.
    std::thread::spawn(move || drop(tx.send((bare.as_str(), port).to_socket_addrs().map(|a| a.collect::<Vec<_>>()))));
    let addrs = match rx.recv_timeout(limit) {
        Ok(Ok(a)) if !a.is_empty() => a,
        Err(_) => return Err(trouble("timeout", true)),
        _ => return Err(trouble("unknown_host", true)),
    };
    let ok: Vec<SocketAddr> = addrs.into_iter().filter(|a| reachable(a.ip(), reach)).collect();
    if ok.is_empty() {
        return Err(trouble("address_not_allowed", false));
    }
    let mut last = trouble("cannot_connect", true);
    for a in ok {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(trouble("timeout", true));
        }
        match TcpStream::connect_timeout(&a, left) {
            Ok(s) => {
                let _ = s.set_nodelay(true);
                return Ok(Timed { s, until });
            }
            Err(e) if e.kind() == io::ErrorKind::TimedOut => last = trouble("timeout", true),
            Err(_) => last = trouble("cannot_connect", true),
        }
    }
    Err(last)
}

pub type Secure = StreamOwned<ClientConnection, Timed>;

pub fn secure(net: &Net, host: &str, t: Timed) -> Result<Secure, Trouble> {
    let name = ServerName::try_from(host.trim_matches(['[', ']']).to_string()).map_err(|_| trouble("tls_failed", false))?;
    let c = ClientConnection::new(net.tls.clone(), name).map_err(|_| trouble("tls_failed", false))?;
    let mut s = StreamOwned::new(c, t);
    while s.conn.is_handshaking() {
        s.conn.complete_io(&mut s.sock).map_err(|e| Trouble::io(&e))?;
    }
    Ok(s)
}

/// The parts of a webhook address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Url {
    pub https: bool,
    /// Lower case, IPv6 in brackets.
    pub host: String,
    pub port: u16,
    /// Path and query.
    pub path: String,
}

impl Url {
    /// No user info, no fragment, nothing that could break a header.
    pub fn parse(raw: &str) -> Option<Url> {
        let raw = raw.trim();
        if raw.len() > 2000 || !raw.bytes().all(|b| b.is_ascii_graphic()) || raw.contains(['#', '\\']) {
            return None;
        }
        let (https, rest) = raw.strip_prefix("https://").map(|r| (true, r)).or_else(|| raw.strip_prefix("http://").map(|r| (false, r)))?;
        let cut = rest.find(['/', '?']).unwrap_or(rest.len());
        let (auth, path) = rest.split_at(cut);
        if auth.contains('@') || !aiscouter_hub::settings::host_ok(auth) {
            return None;
        }
        let (host, port) = match auth.rfind(':').filter(|i| !auth[*i..].contains(']')) {
            Some(i) => (&auth[..i], auth[i + 1..].parse().ok()?),
            None => (auth, if https { 443 } else { 80 }),
        };
        let path = if path.starts_with('/') { path.to_string() } else { format!("/{path}") };
        Some(Url { https, host: host.to_ascii_lowercase(), port, path })
    }

    /// Shown instead of the address.
    pub fn hint(&self) -> String {
        format!("{}://{}/...", if self.https { "https" } else { "http" }, self.host)
    }
}

/// The space of a Google Chat webhook address, or `None` if it is not exactly
/// `https://chat.googleapis.com/v1/spaces/SPACE/messages?key=...&token=...`.
pub fn chat_space(u: &Url) -> Option<String> {
    let (path, query) = u.path.split_once('?')?;
    let space = path.strip_prefix("/v1/spaces/")?.strip_suffix("/messages")?;
    let has = |k: &str| query.split('&').any(|p| p.strip_prefix(k).is_some_and(|v| v.len() > 1 && v.starts_with('=')));
    let ok = u.https && u.host == CHAT_HOST && u.port == 443 && !space.is_empty() && space.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b));
    (ok && has("key") && has("token")).then(|| space.to_string())
}

/// `https://hooks.slack.com/services/T.../B.../SECRET`, nothing else.
pub fn is_slack(u: &Url) -> bool {
    let parts: Vec<&str> = u.path.strip_prefix("/services/").map(|p| p.split('/').collect()).unwrap_or_default();
    u.https && u.port == 443 && SLACK_HOSTS.contains(&u.host.as_str()) && parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric()))
}

fn teams_host(host: &str) -> bool {
    TEAMS_HOSTS.iter().any(|h| host.strip_suffix(h).is_some_and(|sub| !sub.is_empty()))
}

/// The address of a flow that starts with "When a Teams webhook request is
/// received" and that anyone may call: it carries a signature (`sig`).
pub fn is_teams(u: &Url) -> bool {
    let Some((path, query)) = u.path.split_once('?') else { return false };
    let signed = query.split('&').any(|p| p.strip_prefix("sig=").is_some_and(|v| !v.is_empty()));
    u.https && u.port == 443 && teams_host(&u.host) && path.contains("/workflows/") && path.contains("/triggers/") && !path.split('/').any(|s| s == "..") && signed
}

/// POST a JSON body. Success is a 2xx status.
pub fn post_json(net: &Net, u: &Url, reach: Reach, body: &str) -> Result<(), Trouble> {
    const LIMIT: Duration = Duration::from_secs(15);
    let default = u.port == if u.https { 443 } else { 80 };
    let host = if default { u.host.clone() } else { format!("{}:{}", u.host, u.port) };
    let head = format!(
        "POST {} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: aiscouter\r\nContent-Type: application/json; charset=UTF-8\r\nContent-Length: {}\r\nAccept: application/json\r\nConnection: close\r\n\r\n",
        u.path,
        body.len()
    );
    let fake = net.fake_chat.filter(|_| u.host == CHAT_HOST || SLACK_HOSTS.contains(&u.host.as_str()) || teams_host(&u.host));
    let t = match fake {
        Some(a) => connect(&a.ip().to_string(), a.port(), Reach::Any, LIMIT)?,
        None => connect(&u.host, u.port, reach, LIMIT)?,
    };
    if u.https && fake.is_none() {
        exchange(secure(net, &u.host, t)?, &head, body)
    } else {
        exchange(t, &head, body)
    }
}

fn exchange(mut s: impl Read + Write, head: &str, body: &str) -> Result<(), Trouble> {
    let io = |e: io::Error| Trouble::io(&e);
    s.write_all(head.as_bytes()).map_err(io)?;
    s.write_all(body.as_bytes()).map_err(io)?;
    s.flush().map_err(io)?;
    // Only the status matters; the answer is read no further.
    let mut got = Vec::new();
    let mut buf = [0u8; 1024];
    while !got.windows(2).any(|w| w == b"\r\n") && got.len() < 8192 {
        match s.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => got.extend_from_slice(&buf[..n]),
            Err(e) => return Err(io(e)),
        }
    }
    let status = std::str::from_utf8(got.get(..12).unwrap_or_default()).ok().and_then(|l| l.strip_prefix("HTTP/1.")).and_then(|l| l.get(2..5)).and_then(|c| c.parse::<u16>().ok());
    match status {
        Some(200..=299) => Ok(()),
        Some(c) => Err(Trouble { what: "http_error", code: Some(c), retry: c == 408 || c == 429 || c >= 500 }),
        None => Err(trouble("no_http_answer", true)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        let ok = |ip: &str, r| reachable(ip.parse().unwrap(), r);
        for p in ["10.1.2.3", "172.16.0.1", "192.168.1.1", "127.0.0.1", "100.64.0.1", "::1", "fd00::1", "::ffff:10.0.0.1"] {
            assert!(!ok(p, Reach::Public) && ok(p, Reach::Private) && ok(p, Reach::Any), "{p}");
        }
        for p in ["8.8.8.8", "172.32.0.1", "2001:4860::8888"] {
            assert!(ok(p, Reach::Public) && !ok(p, Reach::Private), "{p}");
        }
        for p in ["169.254.169.254", "0.0.0.0", "224.0.0.1", "255.255.255.255", "fe80::1", "::", "ff02::1", "::ffff:169.254.169.254", "::7f00:1"] {
            assert!(!ok(p, Reach::Any), "{p}");
        }
    }

    #[test]
    fn urls() {
        let u = Url::parse("https://Hooks.Example.com/a/b?token=x").unwrap();
        assert_eq!((u.https, u.host.as_str(), u.port, u.path.as_str(), u.hint().as_str()), (true, "hooks.example.com", 443, "/a/b?token=x", "https://hooks.example.com/..."));
        assert_eq!(Url::parse("http://[::1]:99").map(|u| (u.host, u.port, u.path)), Some(("[::1]".into(), 99, "/".into())));
        for bad in ["", "hooks.example.com", "ftp://a/b", "https://u:p@h/x", "https://h/x#y", "https://h/a b", "https://h/a\r\nX: y", "https:///x", "https://h:0/x", "https://h\\@evil/x"] {
            assert!(Url::parse(bad).is_none(), "{bad}");
        }
        let chat = |s: &str| Url::parse(s).and_then(|u| chat_space(&u));
        assert_eq!(chat("https://chat.googleapis.com/v1/spaces/AAAA-b_1/messages?key=K1&token=T1").as_deref(), Some("AAAA-b_1"));
        for bad in [
            "http://chat.googleapis.com/v1/spaces/A/messages?key=K1&token=T1",
            "https://chat.googleapis.com:8443/v1/spaces/A/messages?key=K1&token=T1",
            "https://chat.googleapis.com.evil.test/v1/spaces/A/messages?key=K1&token=T1",
            "https://evil.test/v1/spaces/A/messages?key=K1&token=T1",
            "https://chat.googleapis.com/v1/spaces/A/messages?key=K1",
            "https://chat.googleapis.com/v1/spaces/A/messages",
            "https://chat.googleapis.com/v1/spaces/A/../B/messages?key=K1&token=T1",
            "https://chat.googleapis.com/other?key=K1&token=T1",
        ] {
            assert_eq!(chat(bad), None, "{bad}");
        }
    }

    #[test]
    fn slack_and_teams_urls() {
        let slack = |s: &str| Url::parse(s).is_some_and(|u| is_slack(&u));
        for good in ["https://hooks.slack.com/services/T0/B0/abcXYZ1", "https://hooks.slack-gov.com/services/T0/B0/abcXYZ1"] {
            assert!(slack(good), "{good}");
        }
        for bad in [
            "http://hooks.slack.com/services/T0/B0/x",
            "https://hooks.slack.com:8443/services/T0/B0/x",
            "https://hooks.slack.com.evil.test/services/T0/B0/x",
            "https://evil.test/services/T0/B0/x",
            "https://hooks.slack.com/services/T0/B0",
            "https://hooks.slack.com/services/T0/B0/",
            "https://hooks.slack.com/services/T0/../x",
            "https://hooks.slack.com/services/T0/B0/x?y=1",
            "https://hooks.slack.com/triggers/T0/1/x",
        ] {
            assert!(!slack(bad), "{bad}");
        }
        let teams = |s: &str| Url::parse(s).is_some_and(|u| is_teams(&u));
        let q = "triggers/manual/paths/invoke?api-version=1&sp=%2Ftriggers%2Fmanual%2Frun&sv=1.0&sig=S1";
        for good in [
            format!("https://default0a.1b.environment.api.powerplatform.com:443/powerautomate/automations/direct/workflows/w1/{q}"),
            format!("https://prod-01.region.logic.azure.com:443/workflows/w1/{q}"),
        ] {
            assert!(teams(&good), "{good}");
        }
        for bad in [
            format!("http://prod-01.region.logic.azure.com/workflows/w1/{q}"),
            format!("https://prod-01.region.logic.azure.com:8443/workflows/w1/{q}"),
            format!("https://logic.azure.com/workflows/w1/{q}"),
            format!("https://evillogic.azure.com/workflows/w1/{q}"),
            format!("https://x.logic.azure.com.evil.test/workflows/w1/{q}"),
            format!("https://x.logic.azure.com/workflows/../w1/{q}"),
            "https://x.logic.azure.com/workflows/w1/triggers/manual/paths/invoke?api-version=1".into(),
            "https://x.logic.azure.com/workflows/w1/triggers/manual/paths/invoke?sig=".into(),
            "https://example.webhook.office.com/webhookb2/a/IncomingWebhook/b/c".into(),
        ] {
            assert!(!teams(&bad), "{bad}");
        }
    }
}
