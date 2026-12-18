//! A small SMTP client: STARTTLS, implicit TLS or (when an admin allows it)
//! no encryption, with or without sign-in, one message at a time: plain text,
//! or the same text with a small HTML form and its pictures beside it.

use crate::wire::{self, trouble, Net, Reach, Timed, Trouble};
use aiscouter_hub::settings::{Security, Smtp};
use aiscouter_hub::{now_ts, random_hex};
use std::io::{self, Read, Write};
use std::net::IpAddr;
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(30);

pub fn b64(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { A[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// A header text: as it is, or as encoded words of at most 75 characters.
fn header(s: &str) -> String {
    if s.bytes().all(|b| b == b' ' || (b.is_ascii_alphanumeric() || b"-_.,:/%()".contains(&b))) && s.len() < 60 {
        return s.to_string();
    }
    let mut words = vec![String::new()];
    for c in s.chars().map(|c| if c.is_control() { ' ' } else { c }) {
        if words.last().is_some_and(|w| w.len() + c.len_utf8() > 42) {
            words.push(String::new());
        }
        if let Some(w) = words.last_mut() {
            w.push(c);
        }
    }
    words.iter().map(|w| format!("=?UTF-8?B?{}?=", b64(w.as_bytes()))).collect::<Vec<_>>().join("\r\n ")
}

/// What a letter says. The text is complete on its own.
#[derive(Debug, Clone, Default)]
pub struct Content {
    pub text: String,
    pub html: Option<String>,
    /// PNG files the HTML shows as `cid:<name>`.
    pub images: Vec<(&'static str, &'static [u8])>,
}

impl From<String> for Content {
    fn from(text: String) -> Content {
        Content { text, ..Content::default() }
    }
}

fn part(head: &str, data: &[u8]) -> String {
    let b = b64(data);
    let lines: Vec<&str> = b.as_bytes().chunks(76).filter_map(|c| std::str::from_utf8(c).ok()).collect();
    format!("{head}\r\nContent-Transfer-Encoding: base64\r\n\r\n{}\r\n", lines.join("\r\n"))
}

fn text_part(kind: &str, s: &str) -> String {
    part(&format!("Content-Type: text/{kind}; charset=utf-8"), s.replace("\r\n", "\n").replace('\n', "\r\n").as_bytes())
}

/// Several parts as one. `mark` is random, and everything in a part is base64.
fn parts(kind: &str, mark: &str, list: &[String]) -> String {
    let all: String = list.iter().map(|p| format!("--{mark}\r\n{p}")).collect();
    format!("Content-Type: multipart/{kind}; boundary=\"{mark}\"\r\n\r\n{all}--{mark}--\r\n")
}

/// The whole message. Addresses were checked when they were stored
/// ([`aiscouter_hub::people::clean_email`]); the text is base64, so no line of
/// it can end the message or reach a header.
fn message(smtp: &Smtp, to: &str, subject: &str, c: &Content) -> Result<String, Trouble> {
    use time::{format_description::well_known::Rfc2822, OffsetDateTime};
    let date = OffsetDateTime::from_unix_timestamp(now_ts()).ok().and_then(|d| d.format(&Rfc2822).ok()).unwrap_or_default();
    let from = if smtp.from_name.is_empty() { smtp.from.clone() } else { format!("{} <{}>", header(&smtp.from_name), smtp.from) };
    let domain = smtp.from.rsplit('@').next().unwrap_or("localhost");
    let id = random_hex(16).map_err(|_| trouble("no_random", true))?;
    let text = text_part("plain", &c.text);
    let body = match &c.html {
        None => text,
        Some(h) => {
            let mut seen = vec![text_part("html", h)];
            seen.extend(c.images.iter().map(|(n, png)| part(&format!("Content-Type: image/png\r\nContent-ID: <{n}>\r\nContent-Disposition: inline"), png)));
            parts("alternative", &format!("a-{id}"), &[text, parts("related; type=\"text/html\"", &format!("r-{id}"), &seen)])
        }
    };
    Ok(format!(
        "Date: {date}\r\nFrom: {from}\r\nTo: {to}\r\nSubject: {}\r\nMessage-ID: <{id}@{domain}>\r\nAuto-Submitted: auto-generated\r\nMIME-Version: 1.0\r\n{body}",
        header(subject)
    ))
}

struct Talk<S: Read + Write> {
    s: S,
    buf: Vec<u8>,
}

impl<S: Read + Write> Talk<S> {
    fn line(&mut self) -> Result<String, Trouble> {
        loop {
            if let Some(i) = self.buf.iter().position(|b| *b == b'\n') {
                let l: Vec<u8> = self.buf.drain(..=i).collect();
                return Ok(String::from_utf8_lossy(&l).trim_end().to_string());
            }
            if self.buf.len() > 8192 {
                return Err(trouble("not_a_mail_server", false));
            }
            let mut b = [0u8; 1024];
            match self.s.read(&mut b) {
                Ok(0) => return Err(trouble("connection_lost", true)),
                Ok(n) => self.buf.extend_from_slice(&b[..n]),
                Err(e) => return Err(Trouble::io(&e)),
            }
        }
    }

    /// One reply: its code and the texts of its lines.
    fn reply(&mut self) -> Result<(u16, Vec<String>), Trouble> {
        let mut texts = vec![];
        for _ in 0..100 {
            let l = self.line()?;
            let code = l.get(..3).and_then(|c| c.parse::<u16>().ok()).ok_or(trouble("not_a_mail_server", false))?;
            texts.push(l.get(4..).unwrap_or("").to_string());
            if l.as_bytes().get(3) != Some(&b'-') {
                return Ok((code, texts));
            }
        }
        Err(trouble("not_a_mail_server", false))
    }

    fn put(&mut self, data: &str) -> Result<(), Trouble> {
        let io = |e: io::Error| Trouble::io(&e);
        self.s.write_all(data.as_bytes()).map_err(io)?;
        self.s.flush().map_err(io)
    }

    /// Send a line (or message) and expect a reply of the class `want`.
    fn ask(&mut self, line: &str, want: u16, what: &'static str) -> Result<Vec<String>, Trouble> {
        self.put(line)?;
        self.expect(want, what)
    }

    fn expect(&mut self, want: u16, what: &'static str) -> Result<Vec<String>, Trouble> {
        let (code, texts) = self.reply()?;
        if code / 100 == want { Ok(texts) } else { Err(Trouble { what, code: Some(code), retry: code / 100 == 4 }) }
    }

    fn hello(&mut self, me: &str) -> Result<Vec<String>, Trouble> {
        let l = self.ask(&format!("EHLO {me}\r\n"), 2, "refused")?;
        Ok(l.iter().skip(1).map(|x| x.to_ascii_uppercase()).collect())
    }

    fn send(&mut self, caps: &[String], smtp: &Smtp, password: Option<&str>, to: &str, msg: &str) -> Result<(), Trouble> {
        if let Some(user) = &smtp.user {
            let pw = password.unwrap_or("");
            let how = caps.iter().find_map(|c| c.strip_prefix("AUTH ")).unwrap_or("");
            let has = |m: &str| how.split_whitespace().any(|x| x == m);
            if has("PLAIN") {
                self.ask(&format!("AUTH PLAIN {}\r\n", b64(format!("\0{user}\0{pw}").as_bytes())), 2, "sign_in_refused")?;
            } else if has("LOGIN") {
                self.ask("AUTH LOGIN\r\n", 3, "sign_in_refused")?;
                self.ask(&format!("{}\r\n", b64(user.as_bytes())), 3, "sign_in_refused")?;
                self.ask(&format!("{}\r\n", b64(pw.as_bytes())), 2, "sign_in_refused")?;
            } else {
                return Err(trouble("no_sign_in_offered", false));
            }
        }
        self.ask(&format!("MAIL FROM:<{}>\r\n", smtp.from), 2, "sender_refused")?;
        self.ask(&format!("RCPT TO:<{to}>\r\n"), 2, "recipient_refused")?;
        self.ask("DATA\r\n", 3, "message_refused")?;
        self.ask(&format!("{msg}.\r\n"), 2, "message_refused")?;
        // It is delivered now, whatever happens to the goodbye.
        let _ = self.put("QUIT\r\n");
        Ok(())
    }
}

/// `[10.0.0.5]`: an address is always a valid name for EHLO.
fn literal(t: &Timed) -> String {
    match t.local_ip() {
        Some(IpAddr::V6(a)) => format!("[IPv6:{a}]"),
        Some(a) => format!("[{a}]"),
        None => "[127.0.0.1]".into(),
    }
}

pub fn send(net: &Net, smtp: &Smtp, password: Option<&str>, to: &str, subject: &str, content: &Content) -> Result<(), Trouble> {
    let msg = message(smtp, to, subject, content)?;
    let t = wire::connect(&smtp.host, smtp.port, Reach::Any, LIMIT)?;
    let me = literal(&t);
    match smtp.security {
        Security::Tls => {
            let mut c = Talk { s: wire::secure(net, &smtp.host, t)?, buf: vec![] };
            c.expect(2, "refused")?;
            let caps = c.hello(&me)?;
            c.send(&caps, smtp, password, to, &msg)
        }
        Security::Starttls => {
            let mut c = Talk { s: t, buf: vec![] };
            c.expect(2, "refused")?;
            if !c.hello(&me)?.iter().any(|x| x == "STARTTLS") {
                return Err(trouble("no_starttls", false));
            }
            c.ask("STARTTLS\r\n", 2, "no_starttls")?;
            // Something sent ahead would be read as if it had come encrypted.
            if !c.buf.is_empty() {
                return Err(trouble("tls_failed", false));
            }
            let mut c = Talk { s: wire::secure(net, &smtp.host, c.s)?, buf: vec![] };
            let caps = c.hello(&me)?;
            c.send(&caps, smtp, password, to, &msg)
        }
        Security::None if !smtp.allow_plain => Err(trouble("plain_not_allowed", false)),
        Security::None => {
            let mut c = Talk { s: t, buf: vec![] };
            c.expect(2, "refused")?;
            let caps = c.hello(&me)?;
            c.send(&caps, smtp, password, to, &msg)
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::{mpsc, Arc, Mutex};

    /// What the fake server does.
    #[derive(Clone, Default)]
    pub struct Fake {
        pub implicit: bool,
        pub starttls: bool,
        /// `AUTH` line to offer, e.g. `PLAIN LOGIN`.
        pub auth: &'static str,
        /// Command prefix -> reply instead of the usual one.
        pub refuse: Option<(&'static str, &'static str)>,
        /// Text sent right behind the answer to STARTTLS.
        pub inject: bool,
    }

    pub struct Running {
        pub port: u16,
        pub ca: String,
        /// Every line received (the message as one entry).
        pub lines: Arc<Mutex<Vec<String>>>,
        pub mails: mpsc::Receiver<String>,
    }

    trait Both: Read + Write + Send {}
    impl<T: Read + Write + Send> Both for T {}

    /// A fake mail server on the loopback interface.
    pub fn serve(f: Fake) -> Running {
        let cert = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
        let key = rustls::pki_types::PrivateKeyDer::try_from(cert.signing_key.serialize_der()).unwrap();
        let cfg = Arc::new(
            rustls::ServerConfig::builder_with_provider(wire::crypto())
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(vec![cert.cert.der().clone()], key)
                .unwrap(),
        );
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let (tx, mails) = mpsc::channel();
        let lines = Arc::new(Mutex::new(vec![]));
        let seen = lines.clone();
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let wrap = |s| rustls::StreamOwned::new(rustls::ServerConnection::new(cfg.clone()).unwrap(), s);
                let mut s: Box<dyn Both> = if f.implicit { Box::new(wrap(s)) } else {
                    let raw = s.try_clone().unwrap();
                    let mut plain: Box<dyn Both> = Box::new(s);
                    match session(&mut plain, &f, true, false, &seen, &tx) {
                        Ok(true) => Box::new(wrap(raw)),
                        _ => continue,
                    }
                };
                let _ = session(&mut s, &f, f.implicit, true, &seen, &tx);
            }
        });
        Running { port, ca: cert.cert.pem(), lines, mails }
    }

    /// True = go on encrypted.
    fn session(s: &mut Box<dyn Both>, f: &Fake, greet: bool, secure: bool, seen: &Mutex<Vec<String>>, tx: &mpsc::Sender<String>) -> io::Result<bool> {
        let mut buf = Vec::new();
        let mut b = [0u8; 512];
        let mut until = |s: &mut Box<dyn Both>, end: &[u8]| -> io::Result<String> {
            loop {
                if let Some(i) = buf.windows(end.len()).position(|w| w == end) {
                    let l: Vec<u8> = buf.drain(..i + end.len()).collect();
                    return Ok(String::from_utf8_lossy(&l[..i]).into_owned());
                }
                match s.read(&mut b)? {
                    0 => return Err(io::ErrorKind::UnexpectedEof.into()),
                    n => buf.extend_from_slice(&b[..n]),
                }
            }
        };
        if greet {
            s.write_all(b"220 fake ready\r\n")?;
        }
        loop {
            s.flush()?;
            let l = until(s, b"\r\n")?;
            seen.lock().unwrap().push(format!("{}{l}", if secure { "tls " } else { "" }));
            if let Some((_, r)) = f.refuse.filter(|(c, _)| l.starts_with(c)) {
                s.write_all(format!("{r}\r\n").as_bytes())?;
                continue;
            }
            match l.split(' ').next().unwrap_or("") {
                "EHLO" => {
                    let tls = if f.starttls && !secure { "250-STARTTLS\r\n" } else { "" };
                    let auth = if f.auth.is_empty() { String::new() } else { format!("250-AUTH {}\r\n", f.auth) };
                    s.write_all(format!("250-fake\r\n{tls}{auth}250 8BITMIME\r\n").as_bytes())?;
                }
                "STARTTLS" => {
                    s.write_all(if f.inject { b"220 go\r\n250 injected\r\n" } else { b"220 go\r\n" })?;
                    s.flush()?;
                    return Ok(true);
                }
                "AUTH" if l == "AUTH LOGIN" => {
                    for q in ["334 VXNlcm5hbWU6\r\n", "334 UGFzc3dvcmQ6\r\n"] {
                        s.write_all(q.as_bytes())?;
                        s.flush()?;
                        let a = until(s, b"\r\n")?;
                        seen.lock().unwrap().push(a);
                    }
                    s.write_all(b"235 ok\r\n")?;
                }
                "AUTH" => s.write_all(b"235 ok\r\n")?,
                "DATA" => {
                    s.write_all(b"354 go\r\n")?;
                    s.flush()?;
                    let m = until(s, b"\r\n.\r\n")?;
                    let _ = tx.send(m);
                    s.write_all(b"250 queued\r\n")?;
                }
                "QUIT" => return Ok(false),
                _ => s.write_all(b"250 ok\r\n")?,
            }
        }
    }

    /// The decoded parts of a letter in their order: the header lines of each
    /// and its content.
    pub fn read_parts(m: &str) -> Vec<(String, Vec<u8>)> {
        let Some((_, rest)) = m.split_once("boundary=\"") else { return vec![] };
        let mark = rest.split('"').next().unwrap();
        let body = rest.split_once(&format!("--{mark}\r\n")).unwrap().1.split(&format!("--{mark}--")).next().unwrap();
        let mut out = vec![];
        for p in body.split(&format!("--{mark}\r\n")) {
            if p.contains("boundary=\"") {
                out.extend(read_parts(p));
            } else {
                let (h, b) = p.split_once("\r\n\r\n").unwrap();
                out.push((h.to_string(), crate::b64_decode(&b.replace("\r\n", "")).unwrap()));
            }
        }
        out
    }

    /// Undo the encoding of a message: subject, sender line, text.
    pub fn read_mail(m: &str) -> (String, String, String) {
        let (head, body) = m.split_once("\r\n\r\n").unwrap();
        let head = head.replace("\r\n ", " ");
        let get = |k: &str| head.lines().find_map(|l| l.strip_prefix(k)).unwrap_or("").to_string();
        let plain = |s: &str| String::from_utf8(crate::b64_decode(s).unwrap()).unwrap();
        let words = |s: String| {
            let mut out = String::new();
            for w in s.split(' ') {
                match w.strip_prefix("=?UTF-8?B?").and_then(|w| w.strip_suffix("?=")) {
                    Some(b) => out += &plain(b),
                    None => out = format!("{out}{}{w}", if out.is_empty() { "" } else { " " }),
                }
            }
            out
        };
        let text = match read_parts(m).into_iter().next() {
            Some(p) => String::from_utf8(p.1).unwrap(),
            None => plain(&body.replace("\r\n", "")),
        };
        (words(get("Subject: ")), words(get("From: ")), text)
    }

    fn smtp(port: u16, security: Security, user: Option<&str>) -> Smtp {
        Smtp { host: "localhost".into(), port, security, allow_plain: security == Security::None, user: user.map(str::to_string), from: "hub@x.test".into(), from_name: "사용량 알림".into() }
    }

    const LONG: &str = "사용량 알림: research 주간 97% 사용, 12/22 (화) 09:59 초기화 - 아주 긴 제목도 나뉘어 들어갑니다";

    #[test]
    fn all_ways_to_connect_and_sign_in() {
        for (f, sec, user) in [
            (Fake { implicit: true, auth: "PLAIN LOGIN", ..Fake::default() }, Security::Tls, Some("me")),
            (Fake { starttls: true, auth: "LOGIN", ..Fake::default() }, Security::Starttls, Some("me")),
            (Fake { starttls: true, ..Fake::default() }, Security::Starttls, None),
            (Fake::default(), Security::None, None),
        ] {
            let auth = f.auth;
            let r = serve(f);
            let net = Net::new(Some(r.ca.as_bytes())).unwrap();
            send(&net, &smtp(r.port, sec, user), Some("pa55"), "kim@y.test", LONG, &"줄 하나\n.\n끝".to_string().into()).unwrap();
            let m = r.mails.recv_timeout(Duration::from_secs(5)).unwrap();
            assert!(m.lines().all(|l| l.len() <= 998 && l.is_ascii()));
            assert!(m.split("\r\n\r\n").next().unwrap().split("\r\n").all(|l| l.len() <= 90), "{m}");
            let (subject, from, text) = read_mail(&m);
            assert_eq!((subject.as_str(), from.as_str(), text.as_str()), (LONG, "사용량 알림 <hub@x.test>", "줄 하나\r\n.\r\n끝"));
            let lines = r.lines.lock().unwrap().join("\n");
            assert!(lines.contains("MAIL FROM:<hub@x.test>") && lines.contains("RCPT TO:<kim@y.test>") && lines.contains("EHLO [127.0.0.1]"), "{lines}");
            match auth {
                "" => assert!(!lines.contains("AUTH")),
                "LOGIN" => assert!(lines.contains(&b64(b"pa55"))),
                _ => assert!(lines.contains(&format!("tls AUTH PLAIN {}", b64(b"\0me\0pa55")))),
            }
        }
    }

    #[test]
    fn errors_say_what_is_wrong_and_nothing_secret() {
        let go = |f: Fake, sec, user: Option<&str>, trusted: bool| {
            let r = serve(f);
            let net = Net::new(trusted.then_some(r.ca.as_bytes())).unwrap();
            let e = send(&net, &smtp(r.port, sec, user), Some("pa55"), "kim@y.test", "s", &"t".to_string().into()).unwrap_err();
            let lines = r.lines.lock().unwrap().join("\n");
            (e.text(), e.retry, lines)
        };
        let tls = || Fake { implicit: true, auth: "PLAIN", ..Fake::default() };
        let refuse = |c, a| Fake { refuse: Some((c, a)), ..tls() };
        assert_eq!(go(refuse("AUTH", "535 5.7.8 no pa55"), Security::Tls, Some("me"), true).0, "sign_in_refused (535)");
        assert_eq!(go(refuse("MAIL", "550 no"), Security::Tls, None, true).0, "sender_refused (550)");
        let (t, retry, _) = go(refuse("RCPT", "451 later"), Security::Tls, None, true);
        assert_eq!((t.as_str(), retry), ("recipient_refused (451)", true));
        assert_eq!(go(tls(), Security::Tls, None, false).0, "tls_failed", "a certificate nobody vouches for");
        // Without STARTTLS nothing is sent in the clear, least of all a password.
        let (t, _, lines) = go(Fake { auth: "PLAIN", ..Fake::default() }, Security::Starttls, Some("me"), true);
        assert_eq!(t, "no_starttls");
        assert!(!lines.contains("AUTH") && !lines.contains("MAIL"), "{lines}");
        assert_eq!(go(Fake { starttls: true, inject: true, ..Fake::default() }, Security::Starttls, None, true).0, "tls_failed");
        assert_eq!(go(Fake::default(), Security::None, Some("me"), true).0, "no_sign_in_offered");
        let net = Net::new(None).unwrap();
        let gone = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        assert_eq!(send(&net, &smtp(gone, Security::Tls, None), None, "a@b.c", "s", &"t".to_string().into()).unwrap_err().what, "cannot_connect");
        let plain = Smtp { allow_plain: false, ..smtp(gone, Security::None, None) };
        assert!(send(&net, &plain, None, "a@b.c", "s", &"t".to_string().into()).is_err());
    }

    #[test]
    fn encoding() {
        for (a, b) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] {
            assert_eq!(b64(a.as_bytes()), b);
        }
        assert_eq!(header("Usage notice"), "Usage notice");
        assert!(!header("a\r\nBcc: x@y.z").contains("Bcc"));
    }
}
