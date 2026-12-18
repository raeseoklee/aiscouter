//! aiscouter-front: passes connections on to a hub in a container and tells it
//! who the client is. With Docker Desktop (macOS, Windows) all clients reach a
//! container from one address; this program runs on the host itself, where the
//! real addresses are known. See docs/front.md.
//!
//! It does not look into what it passes on: pages, long-polls and HTTPS go
//! through byte by byte, and nothing a client writes can change what the hub is
//! told, which comes before the client's first byte.

use aiscouter_core::{env::var, front};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{TcpListener, TcpStream};

const HELP: &str = "aiscouter-front: passes connections on to an aiscouter hub, with the real client address

  --listen ADDRESS     where clients connect; may be given several times (default 0.0.0.0:8080)
  --hub ADDRESS        the hub's port, published on this machine only (default 127.0.0.1:18080)
  --secret-file FILE   file with the secret that the hub has as AISCOUTER_FRONT_SECRET
  --check              ask the hub whether it accepts the secret, and end
  --help, --version

Instead of the options: AISCOUTER_FRONT_LISTEN (several with commas), AISCOUTER_FRONT_HUB,
AISCOUTER_FRONT_SECRET_FILE or AISCOUTER_FRONT_SECRET.";

const MAX_CONNECTIONS: usize = 1024;
/// A browser opens up to six; a whole office may come through one address.
const MAX_PER_ADDRESS: usize = 64;
const BIND: Duration = Duration::from_secs(15);
/// For the client's first byte. The hub hears of nobody who says nothing.
const SILENT: Duration = Duration::from_secs(10);
const CONNECT: Duration = Duration::from_secs(5);
/// Nothing in either direction for this long. Long-polls answer much sooner.
const IDLE: Duration = Duration::from_secs(600);
/// For open connections when the program ends.
const GRACE: Duration = Duration::from_secs(5);
const SAY_AGAIN: Duration = Duration::from_secs(60);

fn say(m: &str) {
    eprintln!("aiscouter-front: {m}");
}

struct Options {
    listen: Vec<SocketAddr>,
    hub: SocketAddr,
    secret: String,
    check: bool,
}

/// A secret that others on this machine can read is not one.
#[cfg(unix)]
fn private(f: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(f).is_ok_and(|m| m.permissions().mode() & 0o077 == 0)
}
#[cfg(not(unix))]
fn private(_: &str) -> bool {
    true
}

fn options(args: &[String], env: impl Fn(&str) -> Option<String>) -> Result<Options, String> {
    let (mut listen, mut hub, mut file, mut check) = (vec![], env("AISCOUTER_FRONT_HUB"), env("AISCOUTER_FRONT_SECRET_FILE"), false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let (name, inline) = a.split_once('=').map_or((a.as_str(), None), |(n, v)| (n, Some(v.to_string())));
        if name == "--check" {
            check = true;
            continue;
        }
        if !["--listen", "--hub", "--secret-file"].contains(&name) {
            // Not echoed: somebody may have put the secret here.
            return Err("unknown argument (the secret is never given on the command line); see --help".into());
        }
        let v = inline.or_else(|| it.next().cloned()).ok_or_else(|| format!("{name} needs a value"))?;
        match name {
            "--listen" => listen.push(v),
            "--hub" => hub = Some(v),
            _ => file = Some(v),
        }
    }
    if listen.is_empty() {
        listen = env("AISCOUTER_FRONT_LISTEN").unwrap_or_else(|| "0.0.0.0:8080".into()).split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    }
    let addr = |s: &str| s.parse::<SocketAddr>().map_err(|_| format!("{s:?} is not an address with a port, such as 127.0.0.1:18080"));
    let hub = addr(hub.as_deref().unwrap_or("127.0.0.1:18080"))?;
    let listen = listen.iter().map(|l| addr(l)).collect::<Result<Vec<_>, _>>()?;
    if listen.contains(&hub) {
        return Err("--listen and --hub are the same address".into());
    }
    let secret = match &file {
        Some(f) => {
            let s = std::fs::read_to_string(f).map_err(|e| format!("cannot read the secret file: {e}"))?;
            if !private(f) {
                say("warning: other users of this machine can read the secret file; chmod 600 it");
            }
            s.trim().to_string()
        }
        None => env("AISCOUTER_FRONT_SECRET").ok_or("the secret is missing; use --secret-file (see --help)")?,
    };
    if !(16..=front::MAX_SECRET).contains(&secret.len()) {
        return Err("the secret must have at least 16 characters (try: openssl rand -hex 24)".into());
    }
    Ok(Options { listen, hub, secret, check })
}

/// Says the same thing at most once a minute.
#[derive(Default)]
struct Once(Mutex<Option<Instant>>);

impl Once {
    fn say(&self, m: &str) {
        let mut g = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if g.is_none_or(|t| t.elapsed() >= SAY_AGAIN) {
            *g = Some(Instant::now());
            say(m);
        }
    }
}

struct Front {
    hub: SocketAddr,
    secret: String,
    open: Mutex<HashMap<IpAddr, usize>>,
    absent: Once,
    refused: Once,
    full: Once,
}

/// One connection's place in the count.
struct Place(Arc<Front>, IpAddr);

impl Drop for Place {
    fn drop(&mut self) {
        let mut g = self.0.open.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(n) = g.get_mut(&self.1) {
            *n -= 1;
            if *n == 0 {
                g.remove(&self.1);
            }
        }
    }
}

impl Front {
    fn new(hub: SocketAddr, secret: String) -> Arc<Front> {
        Arc::new(Front { hub, secret, open: Mutex::default(), absent: Once::default(), refused: Once::default(), full: Once::default() })
    }

    fn place(self: &Arc<Front>, ip: IpAddr) -> Option<Place> {
        let mut g = self.open.lock().unwrap_or_else(|e| e.into_inner());
        let all: usize = g.values().sum();
        if all >= MAX_CONNECTIONS || g.get(&ip).is_some_and(|n| *n >= MAX_PER_ADDRESS) {
            drop(g);
            self.full.say("too many open connections; new ones are closed");
            return None;
        }
        *g.entry(ip).or_default() += 1;
        Some(Place(self.clone(), ip))
    }

    async fn reach(&self, client: SocketAddr, to: SocketAddr) -> std::io::Result<TcpStream> {
        let mut s = tokio::time::timeout(CONNECT, TcpStream::connect(self.hub)).await.map_err(|_| std::io::ErrorKind::TimedOut)??;
        let _ = s.set_nodelay(true);
        s.write_all(&front::header(client, to, &self.secret)).await?;
        Ok(s)
    }

    async fn serve(self: Arc<Front>, mut c: TcpStream, client: SocketAddr) {
        let Some(_place) = self.place(front::plain(client.ip())) else { return };
        let _ = c.set_nodelay(true);
        let Ok(to) = c.local_addr() else { return };
        if !matches!(tokio::time::timeout(SILENT, c.peek(&mut [0u8; 1])).await, Ok(Ok(1))) {
            return;
        }
        match self.reach(client, to).await {
            Ok(h) => {
                // Soon: a request that is never finished is closed as well, later.
                let at = Instant::now();
                if relay(c, h).await && at.elapsed() < CONNECT {
                    self.refused.say("the hub closed a connection without an answer; does it have the same secret (AISCOUTER_FRONT_SECRET)?");
                }
            }
            Err(e) => {
                self.absent.say(&format!("the hub does not answer on {}: {e}", self.hub));
                sorry(&mut c).await;
            }
        }
    }
}

/// The hub is away, starting perhaps. Over HTTPS there is nothing to say.
async fn sorry(c: &mut TcpStream) {
    let mut b = [0u8; 8192];
    let Ok(Ok(n)) = tokio::time::timeout(Duration::from_secs(2), c.read(&mut b)).await else { return };
    if n == 0 || b[0] == 0x16 {
        return;
    }
    let text = "The server is not ready. Try again in a moment.\n";
    let _ = c.write_all(format!("HTTP/1.1 503 Service Unavailable\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nRetry-After: 5\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{text}", text.len()).as_bytes()).await;
    let _ = c.shutdown().await;
}

/// When something went through last.
struct Flow {
    start: Instant,
    last: AtomicU64,
}

impl Flow {
    fn touch(&self) {
        self.last.store(self.start.elapsed().as_millis() as u64, Ordering::Relaxed);
    }
    async fn idle(&self, limit: Duration) {
        loop {
            let quiet = self.start.elapsed().saturating_sub(Duration::from_millis(self.last.load(Ordering::Relaxed)));
            if quiet >= limit {
                return;
            }
            tokio::time::sleep(limit - quiet).await;
        }
    }
}

/// `n`: bytes so far; [`ENDED`] once the sender has nothing more to say.
async fn pump(mut from: OwnedReadHalf, mut to: OwnedWriteHalf, f: &Flow, n: &AtomicU64) -> std::io::Result<()> {
    let mut b = vec![0u8; 16 * 1024];
    loop {
        let got = from.read(&mut b).await?;
        if got == 0 {
            n.fetch_or(ENDED, Ordering::Relaxed);
            return to.shutdown().await;
        }
        f.touch();
        to.write_all(&b[..got]).await?;
        n.fetch_add(got as u64, Ordering::Relaxed);
        f.touch();
    }
}

const ENDED: u64 = 1 << 63;

/// Both directions until both have ended, one failed, or nothing moved for
/// [`IDLE`]. True if the hub hung up on a client that was waiting for a first
/// answer.
async fn relay(c: TcpStream, h: TcpStream) -> bool {
    let f = Flow { start: Instant::now(), last: AtomicU64::new(0) };
    let (up, down, hung_up) = (AtomicU64::new(0), AtomicU64::new(0), AtomicBool::new(false));
    let ((cr, cw), (hr, hw)) = (c.into_split(), h.into_split());
    tokio::select! {
        _ = async { tokio::try_join!(pump(cr, hw, &f, &up), async {
            let r = pump(hr, cw, &f, &down).await;
            let asked = up.load(Ordering::Relaxed);
            hung_up.store(down.load(Ordering::Relaxed) & !ENDED == 0 && asked > 0 && asked & ENDED == 0, Ordering::Relaxed);
            r
        }) } => {}
        _ = f.idle(IDLE) => {}
    }
    hung_up.into_inner()
}

/// `Ok` = the hub answers and believes this program.
async fn check(f: &Front) -> Result<(), String> {
    let here: SocketAddr = ([127, 0, 0, 1], 1).into();
    let ask = async {
        let mut s = f.reach(here, here).await.map_err(|e| format!("the hub does not answer on {}: {e}", f.hub))?;
        let _ = s.write_all(b"GET /healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").await;
        let mut out = Vec::new();
        let _ = s.take(4096).read_to_end(&mut out).await;
        Ok::<_, String>(String::from_utf8_lossy(&out).split(' ').nth(1).unwrap_or("").to_string())
    };
    match tokio::time::timeout(Duration::from_secs(15), ask).await.unwrap_or_else(|_| Err("the hub does not answer in time".into()))?.as_str() {
        // 403: not from this address, so it was read.
        "200" | "403" => Ok(()),
        "400" => Err("the hub does not expect this program: AISCOUTER_FRONT_SECRET is not set there (or it is older)".into()),
        _ => Err("the hub does not accept the secret: AISCOUTER_FRONT_SECRET is another one there".into()),
    }
}

/// This machine's own address towards the network. Nothing is sent.
fn outside() -> Option<IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    s.local_addr().ok().map(|a| a.ip()).filter(|ip| !ip.is_loopback() && !ip.is_unspecified())
}

/// Whether the hub's port, meant for this program alone, is open to the network.
async fn exposed(hub: SocketAddr) -> Option<SocketAddr> {
    let a = SocketAddr::new(outside().filter(|_| hub.ip().is_loopback())?, hub.port());
    tokio::time::timeout(Duration::from_secs(2), TcpStream::connect(a)).await.ok()?.ok().map(|_| a)
}

async fn warn_if_exposed(hub: SocketAddr) {
    if let Some(a) = exposed(hub).await {
        say(&format!("warning: the hub can also be reached directly, on {a}; publish its port on 127.0.0.1 only"));
    }
}

/// The port may still be held for a moment by what served it before.
async fn bind(a: SocketAddr) -> Result<TcpListener, String> {
    let until = Instant::now() + BIND;
    loop {
        match TcpListener::bind(a).await {
            Ok(l) => return Ok(l),
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse && Instant::now() < until => tokio::time::sleep(Duration::from_millis(200)).await,
            Err(e) => return Err(format!("cannot listen on {a}: {e}")),
        }
    }
}

async fn stop() {
    #[cfg(unix)]
    if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
        tokio::select! { _ = s.recv() => {}, _ = tokio::signal::ctrl_c() => {} }
        return;
    }
    let _ = tokio::signal::ctrl_c().await;
}

async fn accept(f: Arc<Front>, l: TcpListener) {
    loop {
        match l.accept().await {
            Ok((c, from)) => drop(tokio::spawn(f.clone().serve(c, from))),
            // Out of file descriptors, for example: let some end first.
            Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
        }
    }
}

async fn run(o: Options) -> Result<(), String> {
    let f = Front::new(o.hub, o.secret);
    if o.check {
        check(&f).await?;
        say("the hub answers and accepts the secret");
        warn_if_exposed(o.hub).await;
        return Ok(());
    }
    if !o.hub.ip().is_loopback() {
        say("warning: the hub is not on this machine; the secret and all traffic go over the network");
    }
    let mut tasks = Vec::new();
    for a in &o.listen {
        let l = bind(*a).await?;
        tasks.push(tokio::spawn(accept(f.clone(), l)));
        say(&format!("{a} -> {}", o.hub));
    }
    if let Err(e) = check(&f).await {
        say(&e);
    }
    warn_if_exposed(o.hub).await;
    stop().await;
    for t in &tasks {
        t.abort();
    }
    let until = Instant::now() + GRACE;
    while Instant::now() < until && !f.open.lock().unwrap_or_else(|e| e.into_inner()).is_empty() {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    say("stopped");
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--help" | "-h" | "help") => return println!("{HELP}"),
        Some("--version" | "version") => return println!("aiscouter-front {}", env!("CARGO_PKG_VERSION")),
        _ => {}
    }
    let r = options(&args, var).and_then(|o| {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
        let r = rt.block_on(run(o));
        rt.shutdown_background();
        r
    });
    if let Err(e) = r {
        say(&e);
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "0123456789abcdef";

    fn opts(args: &[&str], env: &[(&str, &str)]) -> Result<Options, String> {
        options(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>(), |n| env.iter().find(|e| e.0 == n).map(|e| e.1.to_string()))
    }

    #[test]
    fn options_from_arguments_and_environment() {
        let o = opts(&[], &[("AISCOUTER_FRONT_SECRET", KEY)]).unwrap();
        assert_eq!((o.listen[0].to_string(), o.hub.to_string(), o.check), ("0.0.0.0:8080".into(), "127.0.0.1:18080".into(), false));
        let o = opts(&["--listen", "0.0.0.0:80", "--listen=[::]:81", "--hub", "127.0.0.1:9"], &[("AISCOUTER_FRONT_SECRET", KEY), ("AISCOUTER_FRONT_LISTEN", "1.1.1.1:1")]).unwrap();
        assert_eq!((o.listen.len(), o.hub.port()), (2, 9));
        let o = opts(&[], &[("AISCOUTER_FRONT_SECRET", KEY), ("AISCOUTER_FRONT_LISTEN", "127.0.0.1:1, 127.0.0.1:2")]).unwrap();
        assert_eq!(o.listen.len(), 2);
        for (args, env) in [(vec![], vec![]), (vec![], vec![("AISCOUTER_FRONT_SECRET", "short")]), (vec!["--hub"], vec![("AISCOUTER_FRONT_SECRET", KEY)]), (vec!["--hub", "hub"], vec![("AISCOUTER_FRONT_SECRET", KEY)]), (vec!["--hub", "0.0.0.0:8080"], vec![("AISCOUTER_FRONT_SECRET", KEY)]), (vec!["--secret", KEY], vec![])] {
            let e = opts(&args, &env).err().unwrap();
            assert!(!e.contains(KEY), "{e}");
        }
    }

    async fn pair() -> (TcpListener, SocketAddr) {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a = l.local_addr().unwrap();
        (l, a)
    }

    async fn start(hub: SocketAddr) -> (Arc<Front>, SocketAddr) {
        let (l, a) = pair().await;
        let f = Front::new(hub, KEY.into());
        tokio::spawn(accept(f.clone(), l));
        (f, a)
    }

    /// Accept one connection as the hub does and say who it is from.
    async fn hub(l: &TcpListener) -> (TcpStream, SocketAddr) {
        let (mut s, _) = l.accept().await.unwrap();
        let mut head = [0u8; front::HEAD];
        s.read_exact(&mut head).await.unwrap();
        let mut rest = vec![0u8; front::rest_len(&head).unwrap()];
        s.read_exact(&mut rest).await.unwrap();
        (s, front::client(&head, &rest, KEY).unwrap())
    }

    #[tokio::test]
    async fn passes_everything_on_as_it_comes() {
        let (l, at) = pair().await;
        let (f, front) = start(at).await;
        let mut c = TcpStream::connect(front).await.unwrap();
        // What a client writes about itself arrives as it is, after the truth.
        let fake = front::header("1.1.1.1:1".parse().unwrap(), "2.2.2.2:2".parse().unwrap(), "guessed-guessed!");
        c.write_all(&fake).await.unwrap();
        let (mut h, who) = hub(&l).await;
        assert_eq!(who, c.local_addr().unwrap());
        let mut got = vec![0u8; fake.len()];
        h.read_exact(&mut got).await.unwrap();
        assert_eq!(got, fake);
        // Single bytes, without waiting for more.
        for i in 0..5u8 {
            h.write_all(&[i]).await.unwrap();
            assert_eq!(c.read_u8().await.unwrap(), i);
        }
        // Large, in both directions at once.
        let big: Vec<u8> = (0..3_000_000u32).map(|i| i as u8).collect();
        let ((cr, mut cw), (hr, mut hw)) = (c.into_split(), h.into_split());
        let (a, b) = (big.clone(), big.clone());
        let w1 = tokio::spawn(async move { cw.write_all(&a).await.unwrap(); cw.shutdown().await.unwrap(); });
        let w2 = tokio::spawn(async move { hw.write_all(&b).await.unwrap(); hw.shutdown().await.unwrap(); });
        let read = |mut r: OwnedReadHalf| tokio::spawn(async move { let mut v = vec![]; r.read_to_end(&mut v).await.unwrap(); v });
        let (x, y) = (read(cr), read(hr));
        assert!(x.await.unwrap() == big && y.await.unwrap() == big);
        w1.await.unwrap();
        w2.await.unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(f.open.lock().unwrap().is_empty(), "the place is free again");
    }

    #[tokio::test]
    async fn says_so_when_the_hub_is_away_and_goes_on_when_it_is_back() {
        let (l, at) = pair().await;
        drop(l);
        let (_, front) = start(at).await;
        let ask = || async {
            let mut c = TcpStream::connect(front).await.unwrap();
            c.write_all(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n").await.unwrap();
            let mut s = String::new();
            c.read_to_string(&mut s).await.unwrap();
            s
        };
        assert!(ask().await.starts_with("HTTP/1.1 503 "));
        let l = TcpListener::bind(at).await.unwrap();
        tokio::spawn(async move {
            let (mut h, _) = hub(&l).await;
            h.write_all(b"here").await.unwrap();
        });
        assert_eq!(ask().await, "here");
    }

    #[tokio::test]
    async fn waits_for_the_port_and_notices_a_hub_that_is_open_to_all() {
        let (l, at) = pair().await;
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(500)).await;
            drop(l);
        });
        assert!(bind(at).await.is_ok());
        let (l, at) = pair().await;
        assert_eq!(exposed(at).await, None, "on 127.0.0.1 only");
        drop(l);
        let open = TcpListener::bind("0.0.0.0:0").await.unwrap();
        let at = SocketAddr::from(([127, 0, 0, 1], open.local_addr().unwrap().port()));
        // A machine without a network has no address to be reached on.
        assert_eq!(exposed(at).await, outside().map(|ip| SocketAddr::new(ip, at.port())));
    }

    #[tokio::test]
    async fn the_hub_hears_of_a_client_only_when_it_speaks() {
        let (l, at) = pair().await;
        let (_, front) = start(at).await;
        let mut held = vec![];
        for _ in 0..MAX_PER_ADDRESS - 1 {
            held.push(TcpStream::connect(front).await.unwrap());
        }
        assert!(tokio::time::timeout(Duration::from_millis(300), l.accept()).await.is_err(), "nobody has said anything");
        let mut c = TcpStream::connect(front).await.unwrap();
        c.write_all(b"x").await.unwrap();
        let (mut h, who) = tokio::time::timeout(Duration::from_millis(500), hub(&l)).await.unwrap();
        assert_eq!((h.read_u8().await.unwrap(), who), (b'x', c.local_addr().unwrap()));
    }

    #[tokio::test]
    async fn one_address_cannot_take_all_places() {
        let f = Front::new(([127, 0, 0, 1], 1).into(), KEY.into());
        let (a, b): (IpAddr, IpAddr) = ("192.0.2.1".parse().unwrap(), "192.0.2.2".parse().unwrap());
        let held: Vec<_> = (0..MAX_PER_ADDRESS).map(|_| f.place(a).unwrap()).collect();
        assert!(f.place(a).is_none() && f.place(b).is_some());
        drop(held);
        assert!(f.place(a).is_some());
    }
}
