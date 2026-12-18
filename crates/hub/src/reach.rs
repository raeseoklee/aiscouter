//! Who may reach the hub at all, by address, and whether addresses say who
//! somebody is. Checked before anything else: before signing in, before the
//! limits on attempts, for pages, fonts and the API alike.

use crate::gate::{self, Caller, Conn};
use crate::people_api::body;
use crate::places::Kind;
use crate::*;
use aiscouter_hub::ranges::{self, Allowed, Range};
use aiscouter_hub::{audit, fmt_ts};
use serde_json::json;
use tokio::sync::watch;

/// The list in the database is looked at again after this long, because
/// `aiscouter-tools reset-ranges` is another program.
const READ_AGAIN: Duration = Duration::from_secs(2);
const MAX_SEEN: usize = 50;
const MAX_REFUSED: usize = 20;
const MAX_BROWSERS: usize = 8;

/// An address that clients came from since the hub started.
struct Seen {
    ip: IpAddr,
    last: i64,
    /// Told by `aiscouter-front`.
    front: bool,
    /// Sessions and monitor links, hashed. A few are enough to know.
    browsers: HashSet<[u8; 8]>,
}

struct Refused {
    since: i64,
    total: u64,
    last: Vec<(IpAddr, u64, i64)>,
}

pub struct Reach {
    allowed: watch::Sender<Allowed>,
    read: Mutex<Instant>,
    seen: Mutex<Vec<Seen>>,
    refused: Mutex<Refused>,
    /// Requests of clients past a configured `aiscouter-front`: how many, when last.
    direct: Mutex<(u64, i64)>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether the address of a request tells one client from another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Told {
    Yes(&'static str),
    No(&'static str),
    Unknown(&'static str),
}

impl Reach {
    pub fn new(conn: &Connection) -> rusqlite::Result<Reach> {
        Ok(Reach {
            allowed: watch::channel(Allowed::of(&ranges::load(conn)?)).0,
            read: Mutex::new(Instant::now()),
            seen: Mutex::default(),
            refused: Mutex::new(Refused { since: now_ts(), total: 0, last: vec![] }),
            direct: Mutex::default(),
        })
    }

    fn set(&self, a: Allowed) {
        self.allowed.send_if_modified(|x| std::mem::replace(x, a.clone()) != a);
    }

    /// Only with the database locked, so that an older list cannot replace a
    /// newer one.
    pub(crate) fn read_again(&self, c: &Connection) -> rusqlite::Result<()> {
        self.set(Allowed::of(&ranges::load(c)?));
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn now(&self) -> Allowed {
        self.allowed.borrow().clone()
    }

    /// Whose places a connection takes while it keeps the hub waiting.
    pub fn kind(&self, cfg: &Config, p: Peer) -> Kind {
        let conn = Conn::of(&HeaderMap::new(), Some(p), &[]);
        if inside(cfg, &conn) {
            Kind::Inside
        } else if self.allowed.borrow().covers(conn.ip) {
            Kind::Client
        } else {
            Kind::Refused
        }
    }

    /// Somebody who was let in. `browser`: what tells one browser from another.
    pub fn note(&self, cfg: &Config, conn: &Conn, browser: Option<&str>) {
        let (ip, now) = (aiscouter_core::front::plain(conn.ip), now_ts());
        if cfg.front_secret.is_some() && !conn.front && !inside(cfg, conn) {
            let mut d = lock(&self.direct);
            *d = (d.0 + 1, now);
        }
        let mut g = lock(&self.seen);
        let mut s = match g.iter().position(|s| s.ip == ip && s.front == conn.front) {
            Some(i) => g.remove(i),
            None => Seen { ip, last: now, front: conn.front, browsers: HashSet::new() },
        };
        s.last = now;
        if let Some(b) = browser.filter(|_| s.browsers.len() < MAX_BROWSERS) {
            s.browsers.insert(aiscouter_hub::sha256(b.as_bytes())[..8].try_into().unwrap_or_default());
        }
        g.insert(0, s);
        g.truncate(MAX_SEEN);
    }

    fn refuse(&self, ip: IpAddr) {
        let (ip, now) = (aiscouter_core::front::plain(ip), now_ts());
        let mut g = lock(&self.refused);
        g.total += 1;
        let n = match g.last.iter().position(|x| x.0 == ip) {
            Some(i) => g.last.remove(i).1,
            None => 0,
        };
        g.last.insert(0, (ip, n + 1, now));
        g.last.truncate(MAX_REFUSED);
    }

    /// Not where the hub runs is decisive, but what it has seen: an address
    /// that Docker Desktop puts in place of all others need not be the gateway
    /// nor in the container's network.
    pub fn told(&self, cfg: &Config, conn: &Conn) -> Told {
        if conn.front {
            return Told::Yes("front");
        }
        let g = lock(&self.seen);
        let real: Vec<&Seen> = g.iter().filter(|s| !s.front && !s.ip.is_loopback() && !gate::many_behind(cfg, s.ip)).collect();
        // Two of the same kind: IPv4 and IPv6 may each have a stand-in.
        let several = |v4: bool| real.iter().filter(|s| s.ip.is_ipv4() == v4).count() > 1;
        if several(true) || several(false) {
            return Told::Yes("seen");
        }
        if gate::many_behind(cfg, conn.ip) {
            return Told::No("gateway");
        }
        if !cfg.in_container {
            return Told::Yes("native");
        }
        if real.iter().any(|s| s.browsers.len() > 1) { Told::No("one_address") } else { Told::Unknown("one_browser") }
    }

    /// Many people may be behind the address of this request.
    pub fn shared(&self, cfg: &Config, conn: &Conn) -> bool {
        !conn.front && (gate::many_behind(cfg, conn.ip) || matches!(self.told(cfg, conn), Told::No(_)))
    }

    fn json(&self, st: &AppState, conn: &Conn, list: &[Range]) -> serde_json::Value {
        let (told, why) = match self.told(&st.cfg, conn) {
            Told::Yes(w) => ("yes", w),
            Told::No(w) => ("no", w),
            Told::Unknown(w) => ("unknown", w),
        };
        let seen: Vec<_> = lock(&self.seen).iter().take(10).map(|s| json!({ "address": s.ip.to_string(), "last_at": fmt_ts(s.last), "browsers": s.browsers.len(), "shared": !s.front && gate::many_behind(&st.cfg, s.ip) })).collect();
        // Old news may be from before the port was closed.
        let direct = Some(*lock(&self.direct)).filter(|d| d.0 > 0 && now_ts() - d.1 < stats::DAY).map(|d| json!({ "count": d.0, "last_at": fmt_ts(d.1) }));
        let r = lock(&self.refused);
        let last: Vec<_> = r.last.iter().map(|(ip, n, t)| json!({ "address": ip.to_string(), "count": n, "last_at": fmt_ts(*t) })).collect();
        json!({
            "ranges": list, "own_address": aiscouter_core::front::plain(conn.ip).to_string(),
            "told_apart": told, "reason": why, "front_configured": st.cfg.front_secret.is_some(), "direct": direct,
            "seen": seen, "refused": { "since": fmt_ts(r.since), "total": r.total, "last": last },
        })
    }
}

/// The worker's routes; it calls them from inside the container network.
fn for_worker(path: &str) -> bool {
    ["/api/v1/gateway/", "/api/v1/collector/"].iter().any(|p| path.starts_with(p)) || path == "/api/v1/ingest"
}

/// From the machine or container network of the hub itself. Docker Desktop's
/// stand-in for the clients is not.
pub fn inside(cfg: &Config, conn: &Conn) -> bool {
    !conn.front && cfg.gateway_ip != Some(conn.ip) && (aiscouter_core::front::plain(conn.ip).is_loopback() || cfg.container_nets.iter().any(|n| n.contains(conn.ip)))
}

fn may(st: &AppState, path: &str, conn: &Conn) -> bool {
    st.reach.allowed.borrow().covers(conn.ip) || (inside(&st.cfg, conn) && (for_worker(path) || (path == "/healthz" && aiscouter_core::front::plain(conn.ip).is_loopback())))
}

/// Short, and nothing about what is here.
fn no_entry(h: &HeaderMap, path: &str, conn: &Conn) -> Response {
    let ip = aiscouter_core::front::plain(conn.ip);
    if !path.starts_with("/api/") && h.get(header::ACCEPT).and_then(|v| v.to_str().ok()).is_some_and(|a| a.contains("text/html")) {
        let page = format!("<!DOCTYPE html><html lang=\"ko\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>403</title><p>이 주소({ip})에서는 접근할 수 없습니다.<p lang=\"en\">Access from this address ({ip}) is not allowed.");
        return (StatusCode::FORBIDDEN, [(header::CONTENT_TYPE, "text/html; charset=utf-8"), (header::CONTENT_SECURITY_POLICY, "default-src 'none'")], page).into_response();
    }
    (StatusCode::FORBIDDEN, Json(json!({ "error": "access from this address is not allowed", "code": "address_refused", "address": ip.to_string() }))).into_response()
}

/// Around the whole application, also around addresses that do not exist.
pub async fn only_from_allowed(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let peer = req.extensions().get::<ConnectInfo<Peer>>().map(|c| c.0);
    let conn = Conn::of(req.headers(), peer, &st.cfg.trusted_proxies);
    let path = req.uri().path().to_string();
    // Only a restriction has to be looked at again; this process makes them.
    let due = !st.reach.allowed.borrow().everybody() && {
        let mut t = lock(&st.reach.read);
        let due = t.elapsed() >= READ_AGAIN;
        if due {
            *t = Instant::now();
        }
        due
    };
    if due {
        // If it cannot be read the last one stays in force.
        let reach = st.reach.clone();
        let _ = with_db(&st, move |c| reach.read_again(c)).await;
    }
    let mut changes = st.reach.allowed.subscribe();
    if !may(&st, &path, &conn) {
        st.reach.refuse(conn.ip);
        return no_entry(req.headers(), &path, &conn);
    }
    // A request that waits for something ends when its address is shut out. A
    // change that is being made is not cut off in the middle.
    let waits = req.method() == Method::GET;
    let headers = req.headers().clone();
    let run = next.run(req);
    tokio::pin!(run);
    loop {
        tokio::select! {
            biased;
            r = &mut run => return r,
            Ok(()) = changes.changed(), if waits => {
                if !may(&st, &path, &conn) {
                    st.reach.refuse(conn.ip);
                    return no_entry(&headers, &path, &conn);
                }
            }
        }
    }
}

// ---- API -------------------------------------------------------------------

type Reply = Result<Response, Response>;

pub async fn get_ranges(State(st): State<AppState>, Extension(c): Extension<Caller>) -> Reply {
    let list = gate::read(&st, |c| Ok(ranges::load(c)?)).await?;
    Ok(Json(st.reach.json(&st, &c.conn, &list)).into_response())
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    ranges: Vec<Range>,
}

pub async fn put_ranges(State(st): State<AppState>, Extension(c): Extension<Caller>, b: Bytes) -> Reply {
    let b: Change = body(&b)?;
    let no = |status, code: &str, more: serde_json::Value| {
        let mut v = json!({ "error": code, "code": code });
        v.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap_or_default());
        Err((status, Json(v)).into_response())
    };
    let list = match ranges::clean(&b.ranges) {
        Ok(l) => l,
        Err(w) => return no(StatusCode::UNPROCESSABLE_ENTITY, "invalid_ranges", json!({ "lines": w.iter().map(|(i, e)| json!({ "index": i, "code": e })).collect::<Vec<_>>() })),
    };
    let new = Allowed::of(&list);
    if !new.everybody() {
        if !matches!(st.reach.told(&st.cfg, &c.conn), Told::Yes(_)) {
            return no(StatusCode::CONFLICT, "addresses_unclear", json!({}));
        }
        if !new.covers(c.conn.ip) {
            return no(StatusCode::CONFLICT, "own_address_outside", json!({ "address": aiscouter_core::front::plain(c.conn.ip).to_string() }));
        }
    }
    let (by, keep, reach) = (c.actor(), list.clone(), st.reach.clone());
    let list = gate::act_then(&st, &c, move |c, now| {
        if ranges::load(c)? == keep {
            return Ok(keep);
        }
        ranges::save(c, &keep)?;
        let text = keep.iter().map(|r| r.range.as_str()).collect::<Vec<_>>().join(", ");
        let cut = if text.chars().count() > 300 { format!("{}…", text.chars().take(300).collect::<String>()) } else { text };
        if new.everybody() { audit::add(c, now, &by, "system", "ranges_off", &[])? } else { audit::add(c, now, &by, "system", "ranges_set", &[&cut])? }
        Ok(keep)
    }, move |l| reach.set(Allowed::of(l)))
    .await?;
    Ok(Json(st.reach.json(&st, &c.conn, &list)).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_workers_routes_are_the_ones_in_the_table() {
        for r in table() {
            assert_eq!(for_worker(&r.path.replace("{sid}", "x")), matches!(r.right, gate::Right::Ingest | gate::Right::Gateway), "{}", r.path);
        }
    }
}
