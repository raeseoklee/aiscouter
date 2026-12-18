//! Accepting connections. With a certificate the same port speaks HTTPS and
//! plain HTTP (a TLS connection is recognised by its first byte): browsers use
//! HTTPS while the worker keeps its plain connection inside the container
//! network, and nothing has to be published twice. A connection from
//! `aiscouter-front` begins with the real client's address and the secret that
//! both know ([`aiscouter_core::front`]); it may go on with either of the two.

use aiscouter_core::front;
use aiscouter_hub::sha256;
use crate::places::{Kind, Place, Places};
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::Router;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::server::graceful::GracefulShutdown;
use rustls::pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer};
use rustls::ServerConfig;
use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio::time::{timeout_at, Sleep};
use tokio_rustls::{server::TlsStream, TlsAcceptor};
use tower_service::Service;

/// The other end of a connection.
#[derive(Debug, Clone, Copy)]
pub struct Peer {
    pub addr: SocketAddr,
    pub tls: bool,
    /// The address is what `aiscouter-front` said.
    pub front: bool,
}

const HANDSHAKE: Duration = Duration::from_secs(10);
/// For an address that gets no more than a refusal.
const HANDSHAKE_REFUSED: Duration = Duration::from_secs(3);

/// How long a client may keep an open connection waiting. How long an answer
/// takes to come is not limited: long-polls wait.
#[derive(Clone, Copy)]
pub struct Limits {
    /// The head of a request, also the rest between two requests.
    headers: Duration,
    /// The whole body; the largest ones have some hundred KB.
    body: Duration,
    /// Nothing of the answer is taken.
    stuck: Duration,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits { headers: Duration::from_secs(15), body: Duration::from_secs(60), stuck: Duration::from_secs(60) }
    }
}
pub const RELOAD_EVERY: Duration = Duration::from_secs(30);

/// Certificate and key, read again when the files change.
pub struct Certs {
    cert: PathBuf,
    key: PathBuf,
    now: Mutex<([u8; 32], Arc<ServerConfig>)>,
}

fn load(cert: &PathBuf, key: &PathBuf) -> Result<([u8; 32], Arc<ServerConfig>), String> {
    let read = |p: &PathBuf| std::fs::read(p).map_err(|e| format!("cannot read {}: {e}", p.display()));
    let (c, k) = (read(cert)?, read(key)?);
    let chain: Vec<_> = CertificateDer::pem_slice_iter(&c).collect::<Result<_, _>>().map_err(|_| format!("{} is not a PEM certificate", cert.display()))?;
    if chain.is_empty() {
        return Err(format!("there is no certificate in {}", cert.display()));
    }
    let pk = PrivateKeyDer::from_pem_slice(&k).map_err(|_| format!("there is no usable private key in {}", key.display()))?;
    let mut cfg = ServerConfig::builder_with_provider(crate::wire::crypto())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_no_client_auth()
        .with_single_cert(chain, pk)
        .map_err(|e| format!("certificate and key do not fit together: {e}"))?;
    cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok((sha256(&[c, k].concat()), Arc::new(cfg)))
}

impl Certs {
    pub fn new(cert: PathBuf, key: PathBuf) -> Result<Certs, String> {
        let now = Mutex::new(load(&cert, &key)?);
        Ok(Certs { cert, key, now })
    }

    fn current(&self) -> Arc<ServerConfig> {
        self.now.lock().unwrap_or_else(|e| e.into_inner()).1.clone()
    }

    /// Take over renewed files. Files that do not work (half written, or the
    /// key does not fit yet) change nothing.
    pub fn reload(&self) -> Result<bool, String> {
        let new = load(&self.cert, &self.key)?;
        let mut g = self.now.lock().unwrap_or_else(|e| e.into_inner());
        let changed = g.0 != new.0;
        if changed {
            *g = new;
        }
        Ok(changed)
    }
}

enum Way {
    Plain(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
}

pub struct Io {
    way: Way,
    /// Runs while a client takes nothing of its answer.
    stuck: Option<Pin<Box<Sleep>>>,
    limit: Duration,
}

macro_rules! either {
    ($s:expr, $x:ident => $e:expr) => {
        match &mut $s.way {
            Way::Plain($x) => {
                let $x = Pin::new($x);
                $e
            }
            Way::Tls($x) => {
                let $x = Pin::new($x.as_mut());
                $e
            }
        }
    };
}

impl Io {
    fn new(way: Way, l: &Limits) -> Io {
        Io { way, stuck: None, limit: l.stuck }
    }

    fn limit<T>(&mut self, cx: &mut Context<'_>, r: Poll<io::Result<T>>) -> Poll<io::Result<T>> {
        if r.is_ready() {
            self.stuck = None;
            return r;
        }
        let limit = self.limit;
        match self.stuck.get_or_insert_with(|| Box::pin(tokio::time::sleep(limit))).as_mut().poll(cx) {
            Poll::Ready(()) => Poll::Ready(Err(io::ErrorKind::TimedOut.into())),
            Poll::Pending => Poll::Pending,
        }
    }
}

impl AsyncRead for Io {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        either!(self, x => x.poll_read(cx, buf))
    }
}

impl AsyncWrite for Io {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        let r = either!(self, x => x.poll_write(cx, buf));
        self.limit(cx, r)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let r = either!(self, x => x.poll_flush(cx));
        self.limit(cx, r)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let r = either!(self, x => x.poll_shutdown(cx));
        self.limit(cx, r)
    }
}

/// What the port understands besides plain HTTP.
#[derive(Clone, Default)]
pub struct Speaks {
    pub certs: Option<Arc<Certs>>,
    /// Secret of `aiscouter-front`.
    pub front: Option<Arc<str>>,
    pub limits: Limits,
}

async fn first(s: &TcpStream) -> Option<u8> {
    let mut b = [0u8; 1];
    (s.peek(&mut b).await.ok()? == 1).then_some(b[0])
}

/// Read who the client is. Whoever begins like `aiscouter-front` without
/// knowing the secret gets no further.
async fn told(s: &mut TcpStream, secret: &str) -> Option<SocketAddr> {
    let mut head = [0u8; front::HEAD];
    s.read_exact(&mut head).await.ok()?;
    let mut rest = vec![0u8; front::rest_len(&head)?];
    s.read_exact(&mut rest).await.ok()?;
    let who = front::client(&head, &rest, secret);
    if who.is_none() {
        static SAID: Mutex<Option<Instant>> = Mutex::new(None);
        let mut g = SAID.lock().unwrap_or_else(|e| e.into_inner());
        if g.is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
            *g = Some(Instant::now());
            eprintln!("aiscouter-hub: a connection from aiscouter-front was refused: its secret is not AISCOUTER_FRONT_SECRET");
        }
    }
    who
}

type KindOf = dyn Fn(Peer) -> Kind + Send + Sync;

/// Find out who it is and how the connection goes on. Waits for the first
/// byte: 0x16 starts a TLS handshake and no HTTP request.
async fn open(mut s: TcpStream, mut p: Peer, how: &Speaks, place: &Place, kind: &KindOf) -> Option<(Io, Peer)> {
    if how.certs.is_none() && how.front.is_none() {
        return Some((Io::new(Way::Plain(s), &how.limits), p));
    }
    let patience = |p: Peer| if kind(p) == Kind::Refused { HANDSHAKE_REFUSED } else { HANDSHAKE };
    let from = tokio::time::Instant::now();
    let mut b = timeout_at(from + patience(p), first(&s)).await.ok()??;
    if let (front::FIRST_BYTE, Some(secret)) = (b, &how.front) {
        p = Peer { addr: timeout_at(from + patience(p), told(&mut s, secret)).await.ok()??, front: true, ..p };
        // From here on it counts for the real address.
        place.wait(kind(p), p.addr.ip());
        b = timeout_at(from + patience(p), first(&s)).await.ok()??;
    }
    match &how.certs {
        Some(c) if b == 0x16 => {
            let t = timeout_at(from + patience(p), TlsAcceptor::from(c.current()).accept(s)).await.ok()?.ok()?;
            Some((Io::new(Way::Tls(Box::new(t)), &how.limits), Peer { tls: true, ..p }))
        }
        _ => Some((Io::new(Way::Plain(s), &how.limits), p)),
    }
}

/// The body of a request: it has to be complete within [`Limits::body`].
struct Incoming {
    body: hyper::body::Incoming,
    until: Pin<Box<Sleep>>,
    place: Arc<Place>,
}

impl http_body::Body for Incoming {
    type Data = axum::body::Bytes;
    type Error = io::Error;

    fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Result<http_body::Frame<Self::Data>, io::Error>>> {
        match Pin::new(&mut self.body).poll_frame(cx) {
            Poll::Ready(x) => {
                if x.is_none() || self.body.is_end_stream() {
                    self.place.busy();
                }
                Poll::Ready(x.map(|r| r.map_err(io::Error::other)))
            }
            Poll::Pending if self.until.as_mut().poll(cx).is_ready() => Poll::Ready(Some(Err(io::ErrorKind::TimedOut.into()))),
            Poll::Pending => Poll::Pending,
        }
    }
    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }
    fn size_hint(&self) -> http_body::SizeHint {
        self.body.size_hint()
    }
}

/// Serve `app` until `stop`, then let the open requests finish. `kind` says
/// whose places a connection takes.
pub async fn serve(l: TcpListener, how: Speaks, app: Router, kind: Arc<KindOf>, stop: impl Future<Output = ()>) {
    let (places, graceful, (ending, ended)) = (Arc::new(Places::default()), GracefulShutdown::new(), watch::channel(false));
    tokio::pin!(stop);
    loop {
        let (s, addr) = match tokio::select! { x = l.accept() => x, _ = &mut stop => break } {
            Ok(x) => x,
            Err(e) => {
                if !matches!(e.kind(), io::ErrorKind::ConnectionAborted | io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionRefused) {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
                continue;
            }
        };
        // Every connection has its task at once; none waits for another.
        let p = Peer { addr, tls: false, front: false };
        let place = Arc::new(places.take(kind(p), addr.ip()));
        let (how, app, kind, watcher, mut ended) = (how.clone(), app.clone(), kind.clone(), graceful.watcher(), ended.clone());
        tokio::spawn(async move {
            let _ = s.set_nodelay(true);
            let (io, peer) = tokio::select! {
                x = open(s, p, &how, &place, &*kind) => match x { Some(x) => x, None => return },
                _ = place.taken() => return,
                _ = ended.changed() => return,
            };
            let (at, limits) = (place.clone(), how.limits);
            let answer = service_fn(move |req: hyper::Request<hyper::body::Incoming>| {
                let (mut app, place, kind) = (app.clone(), at.clone(), kind.clone());
                async move {
                    if http_body::Body::is_end_stream(req.body()) {
                        place.busy();
                    }
                    let mut req = req.map(|body| Body::new(Incoming { body, until: Box::pin(tokio::time::sleep(limits.body)), place: place.clone() }));
                    req.extensions_mut().insert(ConnectInfo(peer));
                    let res = app.call(req).await;
                    place.wait(kind(peer), peer.addr.ip());
                    res
                }
            });
            let conn = http1::Builder::new().timer(TokioTimer::new()).header_read_timeout(limits.headers).serve_connection(TokioIo::new(io), answer);
            tokio::select! {
                _ = watcher.watch(conn) => {}
                _ = place.taken() => {}
            }
        });
    }
    drop(l);
    let _ = ending.send(true);
    graceful.shutdown().await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::{self, Net, Reach};
    use std::io::{Read, Write};

    const KEY: &str = "0123456789abcdef";

    fn write(dir: &std::path::Path, name: &str) -> String {
        let c = rcgen::generate_simple_self_signed(vec![name.to_string()]).unwrap();
        std::fs::write(dir.join("cert"), c.cert.pem()).unwrap();
        std::fs::write(dir.join("key"), c.signing_key.serialize_pem()).unwrap();
        c.cert.pem()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn one_port_speaks_both_and_takes_a_renewed_certificate() {
        let dir = std::env::temp_dir().join(format!("sw-hub-tls-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(Certs::new(dir.join("none"), dir.join("none")).is_err());
        let ca = write(&dir, "localhost");
        let certs = Arc::new(Certs::new(dir.join("cert"), dir.join("key")).unwrap());
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let app = axum::Router::new().route("/", axum::routing::get(|axum::extract::ConnectInfo(p): axum::extract::ConnectInfo<Peer>| async move { if p.front { format!("front={} tls={}", p.addr.ip(), p.tls) } else { format!("tls={}", p.tls) } }));
        tokio::spawn(serve(l, Speaks { certs: Some(certs.clone()), front: Some(KEY.into()), ..Speaks::default() }, app, Arc::new(|_| Kind::Client), std::future::pending()));
        // Somebody who connects and says nothing does not stop the others.
        let _idle = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();

        let get = move |ca: Option<String>, before: Vec<u8>| {
            let mut t = wire::connect("127.0.0.1", port, Reach::Private, Duration::from_secs(5)).map_err(|e| e.text())?;
            t.write_all(&before).unwrap();
            let req = b"GET / HTTP/1.1\r\nhost: x\r\nconnection: close\r\n\r\n";
            let mut out = String::new();
            match ca {
                Some(ca) => {
                    let net = Net::new(Some(ca.as_bytes())).unwrap();
                    let mut s = wire::secure(&net, "localhost", t).map_err(|e| e.text())?;
                    s.write_all(req).unwrap();
                    let _ = s.read_to_string(&mut out);
                }
                None => {
                    let mut s = t;
                    s.write_all(req).unwrap();
                    let _ = s.read_to_string(&mut out);
                }
            }
            Ok::<String, String>(out)
        };
        let go = |ca: Option<String>| async move { tokio::task::spawn_blocking(move || get(ca, vec![])).await.unwrap() };
        assert!(go(None).await.unwrap().ends_with("tls=false"));
        assert!(go(Some(ca.clone())).await.unwrap().ends_with("tls=true"));

        // Through aiscouter-front: plain and HTTPS, with the address it tells.
        let via = |ca: Option<String>, secret: &str| {
            let b = front::header("203.0.113.9:7".parse().unwrap(), "127.0.0.1:1".parse().unwrap(), secret);
            async move { tokio::task::spawn_blocking(move || get(ca, b)).await.unwrap() }
        };
        assert!(via(None, KEY).await.unwrap().ends_with("front=203.0.113.9 tls=false"));
        assert!(via(Some(ca.clone()), KEY).await.unwrap().ends_with("front=203.0.113.9 tls=true"));
        assert_eq!(via(None, "another-secret-x").await.unwrap(), "", "hung up, without an answer");

        assert!(!certs.reload().unwrap(), "nothing new");
        std::fs::write(dir.join("cert"), "half a fi").unwrap();
        assert!(certs.reload().is_err());
        assert!(go(Some(ca.clone())).await.unwrap().ends_with("tls=true"), "the old one goes on");
        let new = write(&dir, "localhost");
        assert!(certs.reload().unwrap());
        assert!(go(Some(new)).await.unwrap().ends_with("tls=true"));
        assert_eq!(go(Some(ca)).await.unwrap_err(), "tls_failed");
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn slow() -> Router {
        use axum::routing::{get, post};
        Router::new()
            .route("/", get(|| async { "here" }))
            .route("/poll", get(|| async { tokio::time::sleep(Duration::from_millis(1500)).await; "at last" }))
            .route("/big", get(|| async { vec![0u8; 64 << 20] }))
            .route("/body", post(|b: axum::body::Bytes| async move { b.len().to_string() }))
    }

    async fn start(how: Speaks) -> SocketAddr {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = l.local_addr().unwrap();
        let kind = |p: Peer| match p.addr.ip().to_string().as_str() {
            "127.0.0.1" => Kind::Inside,
            "198.51.100.9" => Kind::Refused,
            _ => Kind::Client,
        };
        tokio::spawn(serve(l, how, slow(), Arc::new(kind), std::future::pending()));
        at
    }

    async fn talk(at: SocketAddr, send: &[u8]) -> (String, Duration) {
        use tokio::io::AsyncWriteExt;
        let t = Instant::now();
        let mut s = TcpStream::connect(at).await.unwrap();
        s.write_all(send).await.unwrap();
        let mut out = vec![];
        let _ = s.read_to_end(&mut out).await;
        (String::from_utf8_lossy(&out).into_owned(), t.elapsed())
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn silence_of_some_is_no_delay_for_others() {
        use tokio::io::AsyncWriteExt;
        const GET: &[u8] = b"GET / HTTP/1.1\r\nhost: x\r\nconnection: close\r\n\r\n";
        let dir = std::env::temp_dir().join(format!("sw-hub-silent-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ca = write(&dir, "localhost");
        let certs = Arc::new(Certs::new(dir.join("cert"), dir.join("key")).unwrap());
        let by = |ip: &str| front::header(format!("{ip}:7").parse().unwrap(), "192.0.2.1:1".parse().unwrap(), KEY);
        for (tls, fronted) in [(false, false), (false, true), (true, false), (true, true)] {
            let at = start(Speaks { certs: tls.then(|| certs.clone()), front: fronted.then(|| KEY.into()), ..Speaks::default() }).await;
            // Nothing at all, the first byte of a handshake, half a request.
            let mut held = vec![];
            for i in 0..600 {
                let mut s = TcpStream::connect(at).await.unwrap();
                if fronted {
                    s.write_all(&by(if i % 2 == 0 { "203.0.113.9" } else { "198.51.100.9" })).await.unwrap();
                }
                let some: &[u8] = [&b""[..], &[0x16], b"GET / HT"][i % 3];
                s.write_all(some).await.unwrap();
                held.push(s);
            }
            for who in if fronted { vec![Some("192.0.2.7"), None] } else { vec![None] } {
                let before = who.map(by).unwrap_or_default();
                let (out, t) = talk(at, &[&before[..], GET].concat()).await;
                assert!(out.ends_with("here") && t < Duration::from_millis(500), "{tls} {fronted} {who:?}: {t:?} {out}");
                if tls {
                    let (ca, t) = (ca.clone(), Instant::now());
                    let out = tokio::task::spawn_blocking(move || {
                        let mut t = wire::connect("127.0.0.1", at.port(), Reach::Private, Duration::from_secs(5)).map_err(|e| e.text()).unwrap();
                        t.write_all(&before).unwrap();
                        let mut s = wire::secure(&Net::new(Some(ca.as_bytes())).unwrap(), "localhost", t).map_err(|e| e.text()).unwrap();
                        s.write_all(GET).unwrap();
                        let mut out = String::new();
                        let _ = s.read_to_string(&mut out);
                        out
                    });
                    assert!(out.await.unwrap().ends_with("here") && t.elapsed() < Duration::from_millis(800), "https {fronted} {who:?}: {:?}", t.elapsed());
                }
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn unfinished_requests_end_and_long_polls_do_not() {
        let ms = Duration::from_millis;
        let at = start(Speaks { limits: Limits { headers: ms(300), body: ms(500), stuck: ms(700) }, ..Speaks::default() }).await;
        let poll = tokio::spawn(talk(at, b"GET /poll HTTP/1.1\r\nhost: x\r\nconnection: close\r\n\r\n"));
        let soon = |t: Duration, min: u64, max: u64| assert!(t >= ms(min) && t < ms(max), "{t:?}");
        for head in [&b""[..], b"G", b"GET / HTTP/1.1\r\nhost: x\r\nx-more: "] {
            soon(talk(at, head).await.1, 250, 900);
        }
        // Answered, and then the rest between two requests.
        let (out, t) = talk(at, b"GET / HTTP/1.1\r\nhost: x\r\n\r\n").await;
        assert!(out.ends_with("here"));
        soon(t, 250, 900);
        let (out, t) = talk(at, b"POST /body HTTP/1.1\r\nhost: x\r\ncontent-length: 9\r\n\r\nabc").await;
        assert!(!out.contains(" 200 "), "{out}");
        soon(t, 450, 1400);
        assert!(talk(at, b"POST /body HTTP/1.1\r\nhost: x\r\nconnection: close\r\ncontent-length: 3\r\n\r\nabc").await.0.ends_with('3'));
        // Takes nothing of a large answer: cut off. Whoever goes on reading gets it all.
        use tokio::io::AsyncWriteExt;
        const BIG: &[u8] = b"GET /big HTTP/1.1\r\nhost: x\r\nconnection: close\r\n\r\n";
        let mut s = TcpStream::connect(at).await.unwrap();
        s.write_all(BIG).await.unwrap();
        tokio::time::sleep(ms(1500)).await;
        let mut got = vec![];
        let _ = s.read_to_end(&mut got).await;
        assert!(got.len() < 64 << 20, "{}", got.len());
        assert!(talk(at, BIG).await.0.len() > 64 << 20);
        let (out, t) = poll.await.unwrap();
        assert!(out.ends_with("at last") && t >= ms(1500), "{out}");
    }
}
