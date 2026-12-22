mod gate;
mod limiter;
mod login;
mod mail;
mod manage;
mod notify;
mod people_api;
mod places;
mod reach;
mod report_api;
mod stats;
mod team;
mod auto;
mod tls;
mod unlock;
mod watch_api;
mod wire;

use aiscouter_hub::access::strip_emails;
use aiscouter_hub::people::{self, ACCOUNT};
use aiscouter_hub::{audit, db, fmt_ts, hex, inuse, now_ts, registry, settings, sha256, share};
use gate::{act, Caller, Right, Who};
use tls::Peer;

use axum::{
    body::Bytes,
    extract::{ConnectInfo, DefaultBodyLimit, Path, Query, Request, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, patch, post, put, MethodRouter},
    Extension, Json, Router,
};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, SocketAddr};
use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use aiscouter_core::{valid_account_id, Account, Snapshot};
use time::{format_description::well_known::Rfc3339, OffsetDateTime};

/// The page: one document, joined from the files in `web/page` in this order.
const DASHBOARD: &str = concat!(
    include_str!("../web/page/head.html"),
    include_str!("../web/page/base.css"),
    include_str!("../web/page/monitor.css"),
    include_str!("../web/page/people.css"),
    include_str!("../web/page/admin.css"),
    include_str!("../web/page/aux.css"),
    include_str!("../web/page/narrow.css"),
    include_str!("../web/page/usage.css"),
    include_str!("../web/page/help.css"),
    include_str!("../web/page/body.html"),
    include_str!("../web/page/utils.js"),
    include_str!("../web/page/text.js"),
    include_str!("../web/page/text-people.js"),
    include_str!("../web/page/text-admin.js"),
    include_str!("../web/page/text-aux.js"),
    include_str!("../web/page/text-main.js"),
    include_str!("../web/page/text-usage.js"),
    include_str!("../web/page/help-ko.js"),
    include_str!("../web/page/help-en.js"),
    include_str!("../web/page/api.js"),
    include_str!("../web/page/demo.js"),
    include_str!("../web/page/demo-people.js"),
    include_str!("../web/page/demo-report.js"),
    include_str!("../web/page/model.js"),
    include_str!("../web/page/forecast.js"),
    include_str!("../web/page/list.js"),
    include_str!("../web/page/narrow.js"),
    include_str!("../web/page/facts.js"),
    include_str!("../web/page/week.js"),
    include_str!("../web/page/login.js"),
    include_str!("../web/page/accounts.js"),
    include_str!("../web/page/monitor.js"),
    include_str!("../web/page/session.js"),
    include_str!("../web/page/people.js"),
    include_str!("../web/page/notices.js"),
    include_str!("../web/page/reach.js"),
    include_str!("../web/page/team.js"),
    include_str!("../web/page/auto.js"),
    include_str!("../web/page/admin.js"),
    include_str!("../web/page/report.js"),
    include_str!("../web/page/help.js"),
    include_str!("../web/page/boot.js"),
    include_str!("../web/page/end.html"),
);
/// Icons of the installed monitor app (web app manifest), drawn from assets/logo/mark-dark.svg.
const PWA_ICONS: &[(&str, &[u8])] = &[
    ("icon-192.png", include_bytes!("../web/pwa/icon-192.png")),
    ("icon-512.png", include_bytes!("../web/pwa/icon-512.png")),
    ("icon-maskable-512.png", include_bytes!("../web/pwa/icon-maskable-512.png")),
    ("apple-touch-icon.png", include_bytes!("../web/pwa/apple-touch-icon.png")),
];
const SERVICE_WORKER: &str = include_str!("../web/pwa/sw.js");
/// Pretendard v1.3.9 (SIL OFL 1.1), unmodified. The version is in the path, so
/// the response can be cached forever; a new font file needs a new path.
const FONT: &[u8] = include_bytes!("../web/fonts/PretendardVariable.woff2");
/// Screenshots in the help manual, taken from the demo data only (no real names or addresses).
/// Served like the typeface: they are part of the page.
const HELP_IMG: &[(&str, &[u8])] = &[
    ("main.ko.webp", include_bytes!("../web/help/main.ko.webp")),
    ("main.en.webp", include_bytes!("../web/help/main.en.webp")),
    ("inuse.ko.webp", include_bytes!("../web/help/inuse.ko.webp")),
    ("inuse.en.webp", include_bytes!("../web/help/inuse.en.webp")),
    ("ask.ko.webp", include_bytes!("../web/help/ask.ko.webp")),
    ("ask.en.webp", include_bytes!("../web/help/ask.en.webp")),
    ("watch.ko.webp", include_bytes!("../web/help/watch.ko.webp")),
    ("watch.en.webp", include_bytes!("../web/help/watch.en.webp")),
    ("share.ko.webp", include_bytes!("../web/help/share.ko.webp")),
    ("share.en.webp", include_bytes!("../web/help/share.en.webp")),
    ("auto.ko.webp", include_bytes!("../web/help/auto.ko.webp")),
    ("auto.en.webp", include_bytes!("../web/help/auto.en.webp")),
    ("invite.ko.webp", include_bytes!("../web/help/invite.ko.webp")),
    ("invite.en.webp", include_bytes!("../web/help/invite.en.webp")),
    ("ranges.ko.webp", include_bytes!("../web/help/ranges.ko.webp")),
    ("ranges.en.webp", include_bytes!("../web/help/ranges.en.webp")),
    ("limits.ko.webp", include_bytes!("../web/help/limits.ko.webp")),
    ("limits.en.webp", include_bytes!("../web/help/limits.en.webp")),
];
const FONT_PATH: &str = "/fonts/pretendard-1.3.9.woff2";
const FONT_LICENSE: &str = include_str!("../web/fonts/Pretendard-LICENSE.txt");
/// Placeholder in the page replaced by the build id when `/` is served.
const PAGE_BUILD_PLACEHOLDER: &str = "__PAGE_BUILD__";
/// Header carrying an unlock token on the browser-side login endpoints, and
/// the CSRF marker header. The `x-subwatch-*` names are what a page loaded
/// before the rename still sends; both spellings are accepted.
const UNLOCK_HEADERS: [&str; 2] = ["x-aiscouter-unlock", "x-subwatch-unlock"];
const REQUEST_HEADERS: [&str; 2] = ["x-aiscouter-request", "x-subwatch-request"];
const MAX_WINDOWS: usize = 16;
const MAX_RESET_CREDITS: u32 = 1000;
const MAX_RESET_EXPIRIES: usize = 20;
const MAX_SHORT: usize = 64;
const MAX_EMAIL: usize = 254;
const MAX_ERROR: usize = 200;
const MAX_INGEST_BODY: usize = 64 * 1024;
const MIN_BUCKET_SECS: i64 = 60;
const MAX_BUCKETS: i64 = 2000;
const MAX_PERCENT: f64 = 1000.0;
const CSP: &str = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; font-src 'self'; connect-src 'self'; img-src 'self' data:; manifest-src 'self'; worker-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
const STATUSES: [&str; 4] = ["ok", "auth_error", "rate_limited", "error"];

struct Config {
    token: String,
    admin_token: Option<String>,
    /// Bearer token of the login gateway; the ONLY credential `/gateway/*` accepts.
    gateway_token: Option<String>,
    view_password: Option<String>,
    /// Password for the browser-side login actions (`/api/v1/login/*`).
    login_password: Option<String>,
    /// AISCOUTER_WEB_LOGIN=off.
    web_login_off: bool,
    /// Address of the page for links, unless an admin set another one.
    public_url: Option<String>,
    /// Proxies whose `X-Forwarded-*` headers are believed.
    trusted_proxies: Vec<gate::Net4or6>,
    /// The hub has a certificate of its own: passwords only over HTTPS.
    tls: bool,
    /// AISCOUTER_TLS_ALLOW_HTTP=1 with a certificate: plain HTTP is still served
    /// as without one, for clients that cannot move to HTTPS yet.
    plain_http: bool,
    /// Gateway of the container network. Docker Desktop shows every client with
    /// this address, so it says nothing about who it is.
    gateway_ip: Option<IpAddr>,
    /// Networks this container is attached to. Their addresses need not be
    /// private ones: Docker can be given any range.
    container_nets: Vec<gate::Net4or6>,
    /// Elsewhere the addresses of clients are what they are.
    in_container: bool,
    /// Secret of `aiscouter-front`, which tells the real address of a client.
    front_secret: Option<String>,
    max_accounts: i64,
    stale_secs: i64,
    utc_offset_min: i64,
    /// Accept snapshots of unknown accounts (old one-agent-per-account setup).
    open_ingest: bool,
}

#[derive(Clone)]
struct AppState {
    db: Arc<Mutex<Connection>>,
    cfg: Arc<Config>,
    login: Arc<login::Logins>,
    /// Failed attempts by address. Many people may share one: a high limit.
    limiter: Arc<limiter::Limiter<IpAddr>>,
    /// Failed attempts by account and by known browser: the main brake.
    signins: Arc<limiter::Limiter<String>>,
    /// Password hashing takes memory: a few at a time.
    hashing: Arc<tokio::sync::Semaphore>,
    net: Arc<wire::Net>,
    sends: Arc<notify::Sends>,
    pace: Arc<notify::Pace>,
    /// Destinations that are being delivered to right now.
    lanes: Arc<Mutex<HashSet<String>>>,
    unlocks: Arc<unlock::Unlocks>,
    collector: Arc<manage::Collector>,
    reach: Arc<reach::Reach>,
    data_dir: Arc<std::path::PathBuf>,
}

/// View passwords shorter than this are refused at startup.
const MIN_VIEW_PASSWORD: usize = 12;

struct ApiError(StatusCode, String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(serde_json::json!({ "error": self.1 }))).into_response()
    }
}

fn bad(msg: impl Into<String>) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, msg.into())
}

fn unprocessable(msg: impl Into<String>) -> ApiError {
    ApiError(StatusCode::UNPROCESSABLE_ENTITY, msg.into())
}

fn internal(e: impl std::fmt::Display) -> ApiError {
    eprintln!("internal error: {e}");
    ApiError(StatusCode::INTERNAL_SERVER_ERROR, "internal error".into())
}

fn parse_ts(s: &str) -> Option<i64> {
    OffsetDateTime::parse(s, &Rfc3339).ok().map(|d| d.unix_timestamp())
}

fn env_or<T: std::str::FromStr>(name: &str, default: T) -> T {
    aiscouter_core::env::var(name).and_then(|v| v.parse().ok()).unwrap_or(default)
}

async fn with_db<T, F>(st: &AppState, f: F) -> Result<T, ApiError>
where
    T: Send + 'static,
    F: FnOnce(&mut Connection) -> rusqlite::Result<T> + Send + 'static,
{
    let db = st.db.clone();
    tokio::task::spawn_blocking(move || {
        let mut g = db.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut g)
    })
    .await
    .map_err(internal)?
    .map_err(internal)
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff = a.len() ^ b.len();
    for i in 0..a.len().max(b.len()) {
        diff |= (*a.get(i).unwrap_or(&0) ^ *b.get(i).unwrap_or(&0)) as usize;
    }
    diff == 0
}

/// A set password must have at least [`MIN_VIEW_PASSWORD`] characters.
fn check_password_strength(name: &str, pw: Option<&str>) -> Result<(), String> {
    match pw {
        Some(p) if p.chars().count() < MIN_VIEW_PASSWORD => Err(format!(
            "{name} must be at least {MIN_VIEW_PASSWORD} characters (try: openssl rand -base64 18); unset it to leave it disabled"
        )),
        _ => Ok(()),
    }
}

/// Trim a secret and enforce the minimum quality rules.
fn check_secret(name: &str, raw: &str) -> Result<String, String> {
    let v = raw.trim();
    if v == "change-me" {
        return Err(format!("{name} must not be the placeholder 'change-me'"));
    }
    if v.len() < 16 {
        return Err(format!("{name} must be at least 16 characters (try: openssl rand -hex 24)"));
    }
    Ok(v.to_string())
}

fn authorize(expected: &str, h: &HeaderMap) -> Result<(), ApiError> {
    let given = h
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("");
    if ct_eq(given.as_bytes(), expected.as_bytes()) {
        Ok(())
    } else {
        Err(ApiError(StatusCode::UNAUTHORIZED, "unauthorized".into()))
    }
}

/// Build id of the embedded page: crate version + a hash of the page source.
fn page_build() -> &'static str {
    static B: OnceLock<String> = OnceLock::new();
    B.get_or_init(|| {
        let h = hex(&sha256(DASHBOARD.as_bytes()));
        format!("{}-{}", env!("CARGO_PKG_VERSION"), &h[..12])
    })
}

/// The page with its build id filled in.
fn page_html() -> &'static str {
    static P: OnceLock<String> = OnceLock::new();
    P.get_or_init(|| DASHBOARD.replace(PAGE_BUILD_PLACEHOLDER, page_build()))
}

async fn dashboard() -> Response {
    (
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CONTENT_SECURITY_POLICY, CSP),
        ],
        page_html(),
    )
        .into_response()
}

/// The page's typeface. Public (nothing secret) and the only cacheable response.
async fn font() -> Response {
    (
        [
            (header::CONTENT_TYPE, "font/woff2"),
            (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
        ],
        FONT,
    )
        .into_response()
}

async fn help_img(Path(name): Path<String>) -> Response {
    match HELP_IMG.iter().find(|(n, _)| *n == name) {
        Some((_, img)) => ([(header::CONTENT_TYPE, "image/webp"), (header::CACHE_CONTROL, "public, max-age=86400")], *img).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[derive(Deserialize)]
struct ManifestQuery {
    start: Option<String>,
}

/// The web app manifest: monitor mode as an installable app. `?start=monitor` (the page at /monitor asks for it)
/// opens the monitor link this browser saw last; the token stays in the browser (see head.html), never in an address
/// sent to the hub. Any other value means the wall of whoever is signed in (/?board=1).
async fn manifest(Query(q): Query<ManifestQuery>) -> Response {
    let start = if q.start.as_deref() == Some("monitor") { "/monitor" } else { "/?board=1" };
    let icon = |src: &str, size: &str, purpose: &str| serde_json::json!({ "src": src, "sizes": size, "type": "image/png", "purpose": purpose });
    let m = serde_json::json!({
        "name": "aiscouter monitor",
        "short_name": "aiscouter",
        "id": start,
        "start_url": start,
        "scope": "/",
        "display": "fullscreen",
        "display_override": ["fullscreen", "standalone"],
        "background_color": "#0E1218",
        "theme_color": "#0E1218",
        "icons": [
            icon("/pwa/icon-192.png", "192x192", "any"),
            icon("/pwa/icon-512.png", "512x512", "any"),
            icon("/pwa/icon-maskable-512.png", "512x512", "maskable"),
        ],
    });
    ([(header::CONTENT_TYPE, "application/manifest+json"), (header::CACHE_CONTROL, "public, max-age=3600")], m.to_string()).into_response()
}

async fn pwa_icon(Path(name): Path<String>) -> Response {
    match PWA_ICONS.iter().find(|(n, _)| *n == name) {
        Some((_, img)) => ([(header::CONTENT_TYPE, "image/png"), (header::CACHE_CONTROL, "public, max-age=86400")], *img).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Registered by the page on HTTPS (and localhost) only, so that browsers offer to install it. It keeps nothing.
async fn service_worker() -> Response {
    ([(header::CONTENT_TYPE, "text/javascript; charset=utf-8")], SERVICE_WORKER).into_response()
}

async fn font_license() -> Response {
    ([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], FONT_LICENSE).into_response()
}

/// Standard base64 decoder (Basic auth credentials only).
fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.trim_end_matches('=').bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// True if `h` carries HTTP Basic credentials whose password equals `password`
/// (any username, constant-time comparison).
fn basic_ok(h: &HeaderMap, password: &str) -> bool {
    let Some(b64) = h
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Basic "))
    else {
        return false;
    };
    let Some(raw) = b64_decode(b64.trim()) else { return false };
    let given = match raw.iter().position(|b| *b == b':') {
        Some(i) => &raw[i + 1..],
        None => &[][..],
    };
    ct_eq(given, password.as_bytes())
}

fn too_many_attempts(secs: u64) -> Response {
    (
        StatusCode::TOO_MANY_REQUESTS,
        [(header::RETRY_AFTER, secs.to_string())],
        Json(serde_json::json!({ "error": "too many failed attempts; try again later", "code": "too_many_attempts" })),
    )
        .into_response()
}

/// What the request's Basic credentials are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cred {
    /// No Authorization header.
    Missing,
    /// A header that matches neither password.
    Wrong,
    View,
    Login,
}

fn classify(h: &HeaderMap, cfg: &Config) -> Cred {
    if !h.contains_key(header::AUTHORIZATION) {
        return Cred::Missing;
    }
    // Both passwords are always compared (no early exit on the first match).
    let login = cfg.login_password.as_deref().is_some_and(|p| basic_ok(h, p));
    let view = cfg.view_password.as_deref().is_some_and(|p| basic_ok(h, p));
    if login {
        Cred::Login
    } else if view {
        Cred::View
    } else {
        Cred::Wrong
    }
}

/// Security headers on every response.
async fn security_headers(req: Request, next: Next) -> Response {
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    // Only the font route sets its own Cache-Control.
    h.entry(header::CACHE_CONTROL).or_insert(HeaderValue::from_static("no-store"));
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    res
}

fn trunc(s: &str, max: usize) -> String {
    if s.chars().count() > max {
        s.chars().take(max).collect()
    } else {
        s.to_string()
    }
}

async fn healthz() -> &'static str {
    "ok"
}

async fn ingest(State(st): State<AppState>, body: Bytes) -> Result<StatusCode, ApiError> {
    let mut snap: Snapshot =
        serde_json::from_slice(&body).map_err(|e| unprocessable(format!("invalid body: {e}")))?;
    if !valid_account_id(&snap.account_id) {
        return Err(unprocessable("invalid account_id"));
    }
    if !aiscouter_core::provider::known(&snap.provider) {
        return Err(unprocessable("invalid provider"));
    }
    if !STATUSES.contains(&snap.status.as_str()) {
        return Err(unprocessable("invalid status"));
    }
    if snap.windows.len() > MAX_WINDOWS {
        return Err(unprocessable("too many windows"));
    }
    let mut resets = Vec::with_capacity(snap.windows.len());
    for w in &mut snap.windows {
        if w.kind.is_empty() || !w.used_percent.is_finite() || !(0.0..=MAX_PERCENT).contains(&w.used_percent) {
            return Err(unprocessable("invalid window"));
        }
        w.kind = trunc(&w.kind, MAX_SHORT);
        w.label = trunc(&w.label, MAX_SHORT);
        resets.push(match &w.resets_at {
            Some(s) => Some(parse_ts(s).ok_or_else(|| unprocessable("invalid resets_at"))?),
            None => None,
        });
    }
    if snap.spend.as_ref().is_some_and(|s| !s.valid()) {
        return Err(unprocessable("invalid spend"));
    }
    if let Some(c) = &mut snap.reset_credits {
        if c.available > MAX_RESET_CREDITS || c.expires_at.len() > MAX_RESET_EXPIRIES {
            return Err(unprocessable("invalid reset_credits"));
        }
        let mut ts = Vec::with_capacity(c.expires_at.len());
        for e in &c.expires_at {
            ts.push(parse_ts(e).ok_or_else(|| unprocessable("invalid reset_credits"))?);
        }
        ts.sort_unstable();
        c.expires_at = ts.into_iter().map(fmt_ts).collect();
    }
    // Keep stored strings short.
    for (s, max) in [
        (&mut snap.label, MAX_SHORT),
        (&mut snap.plan, MAX_SHORT),
        (&mut snap.agent_version, MAX_SHORT),
        (&mut snap.email, MAX_EMAIL),
        (&mut snap.error, MAX_ERROR),
    ] {
        if let Some(s) = s {
            *s = trunc(s, max);
        }
    }
    // The agent clock is not trusted or stored: samples carry hub time.
    let now = now_ts();
    let cap = st.cfg.max_accounts;
    let (account, status, sender) = (snap.account_id.clone(), snap.status.clone(), snap.instance.clone());
    let open = st.cfg.open_ingest;
    match with_db(&st, move |c| db::ingest(c, &snap, now, &resets, cap, open)).await? {
        db::Ingested::Stored => {
            st.login.on_snapshot(&account, &status, Instant::now());
            st.collector.note_sender(&account, sender.as_deref(), Instant::now());
            Ok(StatusCode::NO_CONTENT)
        }
        db::Ingested::ProviderMismatch => Err(ApiError(StatusCode::CONFLICT, "account_id exists with a different provider".into())),
        db::Ingested::TooManyAccounts => {
            Err(ApiError(StatusCode::INSUFFICIENT_STORAGE, "account limit reached (AISCOUTER_MAX_ACCOUNTS)".into()))
        }
        db::Ingested::NotManaged => Err(ApiError(StatusCode::FORBIDDEN, "unknown account; add it on the page first".into())),
        db::Ingested::Deleted => Err(ApiError(StatusCode::GONE, "the account was deleted".into())),
    }
}

/// Account as `GET /accounts` returns it: the snapshot and what it means to
/// the requester.
#[derive(Serialize)]
struct Shown {
    #[serde(flatten)]
    account: Account,
    shared: bool,
    /// The person it belongs to (absent for team accounts).
    owner: Option<serde_json::Value>,
    /// The group a team account belongs to, `{id, name}`; null = the installation's.
    group: Option<serde_json::Value>,
    mine: bool,
    can_manage: bool,
    /// With whom the owner shares the view (for the owner and admins).
    sharing: Option<serde_json::Value>,
    /// Why a user sees it: names of groups. Null: a team account granted
    /// directly, or a person's own that is shared with everybody.
    via: Vec<Option<String>>,
    /// The "in use" mark; null where there is none.
    #[serde(rename = "use")]
    in_use: serde_json::Value,
    can_use: bool,
    /// The signed-in person waits for it to open ("tell me when it opens").
    /// Absent for everybody else.
    #[serde(skip_serializing_if = "Option::is_none")]
    watched: Option<bool>,
}

async fn accounts(State(st): State<AppState>, Extension(c): Extension<Caller>) -> Result<Json<serde_json::Value>, ApiError> {
    let now = now_ts();
    let stale = st.cfg.stale_secs;
    let states = st.login.login_states(Instant::now());
    let (shown, exported, (columns, forecast)) = with_db(&st, move |db| {
        let rows: std::collections::HashMap<String, registry::Managed> = registry::living(db)?.into_iter().map(|m| (m.account_id.clone(), m)).collect();
        let names: std::collections::HashMap<String, String> = people::all(db)?.into_iter().map(|p| (p.id, p.name)).collect();
        let (viewer, me) = match &c.who {
            Who::Person(p) => (Some(p.clone()), true),
            Who::Preview { shown, .. } => (Some(shown.clone()), false),
            _ => (None, false),
        };
        let mut why = match viewer.as_ref().filter(|p| !p.admin) {
            Some(p) => people::reasons(db, &p.id, ACCOUNT)?,
            None => Default::default(),
        };
        let mut given = match &viewer {
            Some(p) if !p.admin => share::given(db, &p.id)?,
            _ => Default::default(),
        };
        let sharing = share::every(db)?;
        let groups = people::group_names(db)?;
        let mut uses = inuse::current(db, ACCOUNT, now)?;
        let rules = inuse::all_rules(db, ACCOUNT)?;
        let set = settings::load(db)?;
        let default = inuse::Rules { enabled: true, times: set.use_times, own: false };
        let watched = match &c.who {
            Who::Person(p) => Some(aiscouter_hub::watches::ids(db, &p.id)?),
            _ => None,
        };
        // Not for a person who is known: no email addresses.
        let wall = c.is_guest();
        let mut out: Vec<serde_json::Value> = Vec::new();
        for mut a in db::list_accounts(db, now, stale, fmt_ts)? {
            let Some(m) = rows.get(&a.snapshot.account_id).filter(|m| c.sight.sees(m)) else { continue };
            let id = &m.account_id;
            a.login_state = states.get(id).map(|s| s.to_string());
            if wall {
                a.snapshot.email = None;
                a.snapshot.error = None;
                a.snapshot.label = a.snapshot.label.map(|l| strip_emails(&l));
            }
            let guest = viewer.is_some() && c.sight.only_looks(m);
            if guest {
                a.snapshot.email = None;
                a.snapshot.error = None;
                a.snapshot.label = a.snapshot.label.map(|l| strip_emails(&l));
            }
            let shared = m.owner.is_none();
            let mine = !shared && m.owner == viewer.as_ref().map(|p| p.id.clone());
            let with = sharing.get(id).filter(|_| !shared).cloned().unwrap_or_default();
            let markable = (shared || !with.is_private()) && !aiscouter_core::provider::metered(&m.provider);
            let r = rules.get(id).unwrap_or(&default);
            let clears = me && ((mine) || (shared && m.group_id.as_deref().is_some_and(|g| c.sight.manages_group(g))));
            let in_use = if markable { people_api::use_json(&c, r, &uses.remove(id).unwrap_or_default(), clears) } else { serde_json::Value::Null };
            let soon = if set.forecast { aiscouter_hub::forecast::of(db, &a, now)? } else { vec![] };
            let shown = Shown {
                shared,
                group: m.group_id.as_ref().filter(|_| shared).map(|g| serde_json::json!({ "id": g, "name": groups.get(g) })),
                owner: m.owner.as_ref().map(|o| if guest { serde_json::json!({ "name": names.get(o) }) } else { serde_json::json!({ "id": o, "name": names.get(o) }) }),
                mine,
                sharing: (!shared && !guest).then(|| manage::sharing_json(&with, &groups)),
                can_manage: c.sight.manages(m),
                via: if guest { given.remove(id).unwrap_or_default() } else { why.remove(id).filter(|_| shared).into_iter().flatten().map(|g| g.map(|g| g.1)).collect() },
                can_use: me && markable && r.enabled,
                watched: watched.as_ref().map(|w| w.contains(id)),
                in_use,
                account: a,
            };
            let mut v = serde_json::to_value(&shown).map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))?;
            aiscouter_hub::forecast::mark(&mut v, &soon);
            out.push(v);
        }
        Ok((out, registry::exported_at(db)?, (set.board_columns, set.forecast)))
    })
    .await?;
    let mut v = serde_json::json!({
        "generated_at": fmt_ts(now),
        "stale_after_secs": stale,
        "accounts": shown,
        "page_build": page_build(),
        "board_columns": columns,
        "forecast": forecast,
    });
    if let Some(t) = exported {
        v["exported_at"] = fmt_ts(t).into();
    }
    Ok(Json(v))
}

async fn delete_account(State(st): State<AppState>, Path(id): Path<String>) -> Result<StatusCode, ApiError> {
    if st.cfg.open_ingest {
        // Old setup: the account returns with its agent's next snapshot.
        with_db(&st, move |c| db::erase_account(c, &id)).await?;
    } else {
        manage::delete_managed(&st, &id, false).await?;
        // Deleted earlier with its history kept: remove that as well.
        with_db(&st, move |c| registry::forget_history(c, &id)).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct HistoryQuery {
    account_id: String,
    kind: String,
    from: Option<String>,
    to: Option<String>,
    bucket_secs: Option<i64>,
}

#[derive(Serialize)]
struct Point {
    t: String,
    used_percent: f64,
    resets_at: Option<String>,
}

async fn history(
    State(st): State<AppState>,
    Extension(caller): Extension<Caller>,
    Query(q): Query<HistoryQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let now = now_ts();
    let to = match &q.to {
        Some(s) => parse_ts(s).ok_or_else(|| bad("invalid to"))?,
        None => now,
    };
    let from = match &q.from {
        Some(s) => parse_ts(s).ok_or_else(|| bad("invalid from"))?,
        None => to - 7 * stats::DAY,
    };
    let bucket = q.bucket_secs.unwrap_or(3600);
    if bucket < MIN_BUCKET_SECS {
        return Err(bad("bucket_secs must be at least 60"));
    }
    // Keep the result at most MAX_BUCKETS points: widen the bucket instead of failing.
    let span = (to - from).max(0);
    let bucket = bucket.max((span + MAX_BUCKETS - 1) / MAX_BUCKETS);
    let (id, kind) = (q.account_id, q.kind);
    let rows = with_db(&st, move |c| {
        let seen = registry::find(c, &id)?.is_some_and(|m| (m.deleted_at.is_none() || m.keep_history) && caller.sight.sees(&m));
        if seen { db::history(c, &id, &kind, from, to, bucket).map(Some) } else { Ok(None) }
    })
    .await?
    .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "unknown account".into()))?;
    let points: Vec<Point> = rows
        .into_iter()
        .map(|(t, v, r)| Point { t: fmt_ts(t), used_percent: v, resets_at: r.map(fmt_ts) })
        .collect();
    Ok(Json(serde_json::json!({ "points": points })))
}

#[derive(Deserialize)]
struct WeekQuery {
    offset: Option<i64>,
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn round_vec(v: &[f64]) -> Vec<f64> {
    v.iter().map(|x| round2(*x)).collect()
}

/// UTC instant of local Monday 00:00 of the week `offset` weeks from `now`'s.
fn week_start(now: i64, utc_offset_min: i64, offset_weeks: i64) -> i64 {
    let local = now + utc_offset_min * 60;
    let day = local.div_euclid(stats::DAY);
    // 1970-01-01 was a Thursday: with Monday = 0 it is weekday 3.
    let weekday = (day + 3).rem_euclid(7);
    (day - weekday + offset_weeks * 7) * stats::DAY - utc_offset_min * 60
}

fn local_date(t: i64) -> String {
    match OffsetDateTime::from_unix_timestamp(t) {
        Ok(d) => format!("{:04}-{:02}-{:02}", d.year(), d.month() as u8, d.day()),
        Err(_) => String::new(),
    }
}

async fn stats_week(
    State(st): State<AppState>,
    Extension(caller): Extension<Caller>,
    Query(q): Query<WeekQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let off = q.offset.unwrap_or(0);
    if !(-5000..=5000).contains(&off) {
        return Err(bad("offset out of range"));
    }
    let utc_off = st.cfg.utc_offset_min;
    let start = week_start(now_ts(), utc_off, off);
    let end = start + 7 * stats::DAY;
    let (accts, series) = with_db(&st, move |c| {
        let mut a = registry::living(c)?;
        a.extend(registry::remembered(c)?);
        a.sort_by(|x, y| (x.sort, &x.account_id).cmp(&(y.sort, &y.account_id)));
        let s = db::week_samples(c, start, end, ["weekly", "five_hour"])?;
        Ok((a, s))
    })
    .await?;

    let days: Vec<String> = (0..7).map(|i| local_date(start + i * stats::DAY + utc_off * 60)).collect();
    let mut fleet_w = [0.0f64; 7];
    let mut fleet_f = [0.0f64; 7];
    let mut fleet_h = [0u32; 7];
    let mut heat = [[0.0f64; 24]; 7];
    let mut out = Vec::new();
    let wall = caller.is_guest();
    for a in &accts {
        let id = &a.account_id;
        let removed = a.deleted_at.is_some();
        // The sums, too, are over nothing but what the requester may see.
        // An API key has no 5-hour or weekly window to count.
        if (removed && !a.keep_history) || !caller.sight.sees(a) || aiscouter_core::provider::metered(&a.provider) {
            continue;
        }
        let mut weekly = stats::Consumption::default();
        let mut five = stats::Consumption::default();
        let mut peak = 0.0f64;
        let mut samples = 0usize;
        for (aid, kind, s) in &series {
            if aid != id {
                continue;
            }
            let in_week = s.iter().filter(|x| x.0 >= start && x.0 < end).count();
            samples += in_week;
            if kind == "weekly" {
                weekly = stats::consumption(s, start, 100.0);
                peak = s
                    .iter()
                    .filter(|x| x.0 >= start && x.0 < end)
                    .map(|x| x.1)
                    .fold(0.0, f64::max);
            } else {
                five = stats::consumption(s, start, 100.0);
            }
        }
        // Deleted accounts appear only in weeks they have data for.
        if removed && samples == 0 {
            continue;
        }
        for d in 0..7 {
            fleet_w[d] += weekly.daily[d];
            fleet_f[d] += five.daily[d];
            fleet_h[d] += five.limit_hits[d];
            for (cell, add) in heat[d].iter_mut().zip(five.hourly[d]) {
                *cell += add;
            }
        }
        out.push(serde_json::json!({
            "account_id": id,
            "provider": a.provider,
            "label": if wall || caller.sight.only_looks(a) { a.label.as_deref().map(strip_emails) } else { a.label.clone() },
            "shared": a.owner.is_none(),
            "removed": removed,
            "weekly_consumed": round_vec(&weekly.daily),
            "five_hour_consumed": round_vec(&five.daily),
            "five_hour_limit_hits": five.limit_hits,
            "weekly_peak": round2(peak),
            "samples": samples,
        }));
    }
    let hourly: Vec<Vec<f64>> = heat.iter().map(|r| round_vec(r)).collect();
    Ok(Json(serde_json::json!({
        "week_start": fmt_ts(start),
        "week_end": fmt_ts(end),
        "utc_offset_min": utc_off,
        "days": days,
        "accounts": out,
        "fleet": {
            "weekly_consumed": round_vec(&fleet_w),
            "five_hour_consumed": round_vec(&fleet_f),
            "five_hour_limit_hits": fleet_h,
            "hourly_five_hour_consumed": hourly,
        }
    })))
}

// ---- web login: browser side -------------------------------------------

fn json_err(code: StatusCode, msg: &str) -> Response {
    (code, Json(serde_json::json!({ "error": msg }))).into_response()
}

fn json_code(code: StatusCode, err_code: &str, msg: &str) -> Response {
    (code, Json(serde_json::json!({ "error": msg, "code": err_code }))).into_response()
}

/// 403 that tells the page to ask for the login password again.
fn locked(msg: &str) -> Response {
    json_code(StatusCode::FORBIDDEN, "locked", msg)
}

/// The unlock token on this request, if any.
fn unlock_token(h: &HeaderMap) -> Option<&str> {
    UNLOCK_HEADERS
        .iter()
        .find_map(|n| h.get(*n).and_then(|v| v.to_str().ok()).map(str::trim).filter(|v| !v.is_empty()))
}

/// Requests that do not extend an unlock token: reading the config, the session
/// list and the account list happen on page load and on timers, not because
/// the owner did something.
fn extends_unlock(method: &Method, path: &str) -> bool {
    let idle = matches!(path, "/api/v1/login/config" | "/api/v1/login/sessions") || (method == Method::GET && path == "/api/v1/manage/accounts");
    !idle
}

/// Why nobody can log an account in from the page, if that is so.
fn web_login_off(cfg: &Config, setup_needed: bool) -> Option<&'static str> {
    if cfg.web_login_off {
        Some("web login is turned off (AISCOUTER_WEB_LOGIN=off)")
    } else if cfg.login_password.is_none() && setup_needed {
        Some("set AISCOUTER_LOGIN_PASSWORD to enable web login")
    } else if cfg.gateway_token.is_none() {
        Some("set AISCOUTER_GATEWAY_TOKEN to enable web login")
    } else {
        None
    }
}

async fn login_config(State(st): State<AppState>, Extension(c): Extension<Caller>, h: HeaderMap) -> Json<serde_json::Value> {
    let now = Instant::now();
    let off = web_login_off(&st.cfg, c.setup_needed);
    let may = matches!(c.who, Who::SharedLogin | Who::Person(_));
    let left = unlock_token(&h).filter(|_| matches!(c.who, Who::SharedLogin)).and_then(|t| st.unlocks.check(t, now, false));
    let mut v = serde_json::json!({
        "enabled": off.is_none(),
        "can_login": off.is_none() && may,
        "manage_enabled": c.person().is_some() || (c.setup_needed && st.cfg.login_password.is_some()),
        "can_manage": may,
        "gateway_online": st.login.gateway_online(now),
        "max_sessions": st.login.max_sessions(),
        "unlock_secs": st.unlocks.lifetime_secs(),
        "unlock_secs_left": left,
    });
    if let Some(r) = off {
        v["reason"] = r.into();
    }
    // Whether LiteLLM keys can be added, and whether they travel encrypted; not
    // the address itself.
    if let Ok(Some(u)) = with_db(&st, |c| Ok(settings::load(c)?.litellm_url)).await {
        v["litellm"] = if u.starts_with("https:") { "https" } else { "http" }.into();
    }
    Json(v)
}

#[derive(Deserialize)]
struct UnlockBody {
    password: String,
}

/// Check the login password. Every guess counts, whoever makes it: a session
/// or a link of another kind is no way around the limiter.
fn guess_login_password(st: &AppState, ip: IpAddr, given: &str) -> Result<(), Response> {
    let (ip, now) = (limiter::key(ip), Instant::now());
    if let Some(secs) = st.limiter.blocked(&ip, now) {
        return Err(too_many_attempts(secs));
    }
    st.limiter.fail(ip, now);
    if !st.cfg.login_password.as_deref().is_some_and(|p| ct_eq(given.as_bytes(), p.as_bytes())) {
        return Err(json_code(StatusCode::FORBIDDEN, "bad_password", "the login password is not correct"));
    }
    st.limiter.undo(&ip);
    Ok(())
}

/// Trade the login password for an unlock token. Only until the first admin
/// exists; afterwards the route is not there.
async fn login_unlock(State(st): State<AppState>, Extension(c): Extension<Caller>, body: Bytes) -> Response {
    let Ok(b) = serde_json::from_slice::<UnlockBody>(&body) else {
        return json_err(StatusCode::UNPROCESSABLE_ENTITY, "invalid body");
    };
    if let Err(r) = guess_login_password(&st, c.conn.ip, &b.password) {
        return r;
    }
    match st.unlocks.issue(Instant::now()) {
        Ok((token, secs)) => Json(serde_json::json!({ "token": token, "expires_in_secs": secs })).into_response(),
        Err(()) => internal("OS random source unavailable; no unlock token issued").into_response(),
    }
}

/// Revoke the presented unlock token (always 204).
async fn login_lock(State(st): State<AppState>, h: HeaderMap) -> StatusCode {
    if let Some(t) = unlock_token(&h) {
        st.unlocks.revoke(t, Instant::now());
    }
    StatusCode::NO_CONTENT
}

fn no_session() -> ApiError {
    ApiError(StatusCode::NOT_FOUND, "no such login session".into())
}

/// Only logins of accounts the requester may log in.
async fn login_list(State(st): State<AppState>, Extension(c): Extension<Caller>) -> Result<Json<serde_json::Value>, ApiError> {
    st.login.sweep(Instant::now());
    let mut list = st.login.list();
    list = with_db(&st, move |db| {
        let mut rows = registry::living(db)?;
        rows.extend(registry::pending(db)?);
        list.retain(|l| rows.iter().any(|m| m.account_id == l.account_id && c.sight.logs_in(m)));
        Ok(list)
    })
    .await?;
    Ok(Json(serde_json::json!({ "sessions": list })))
}

/// A login session the requester may drive; every other one does not exist.
async fn own_login(st: &AppState, c: &Caller, sid: &str) -> Result<(), ApiError> {
    let (account, _) = st.login.summary(sid).ok_or_else(no_session)?;
    let c = c.clone();
    let ok = with_db(st, move |db| Ok(registry::find(db, &account)?.is_some_and(|m| c.sight.logs_in(&m)))).await?;
    if ok { Ok(()) } else { Err(no_session()) }
}

#[derive(Deserialize)]
struct StartBody {
    account_id: String,
}

async fn login_start(State(st): State<AppState>, Extension(c): Extension<Caller>, body: Bytes) -> Result<Response, ApiError> {
    let b: StartBody = serde_json::from_slice(&body).map_err(|_| unprocessable("invalid body"))?;
    if !valid_account_id(&b.account_id) {
        return Err(unprocessable("invalid account_id"));
    }
    let id = b.account_id.clone();
    let sight = c.sight.clone();
    let (account, exported, litellm) = with_db(&st, move |c| Ok((sight.account(c, &id)?, registry::exported_at(c)?, settings::load(c)?.litellm_url))).await?;
    let account = account.ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "unknown account".into()))?;
    if !c.sight.logs_in(&account) {
        return Ok(gate::refuse("forbidden"));
    }
    let provider = account.provider;
    if exported.is_some() {
        return Ok(manage::exported_error());
    }
    let def = aiscouter_core::provider::find(&provider).filter(|p| p.login != aiscouter_core::provider::Login::Nothing);
    let Some(def) = def else { return Err(unprocessable(format!("{provider} accounts have no login"))) };
    let base_url = litellm.filter(|_| def.needs_url);
    if def.needs_url && base_url.is_none() {
        return Ok(gate::refuse("no_litellm_url"));
    }
    let now = Instant::now();
    st.login.sweep(now);
    let starter = match c.person() {
        Some(p) if !p.admin => login::Starter::User(p.id.clone()),
        _ => login::Starter::Admin,
    };
    match st.login.start_as(starter, &b.account_id, &provider, base_url, fmt_ts(now_ts()), now) {
        Ok(sid) => {
            // Deleted or given to somebody else while the session was being
            // created: that found no session, so it is cancelled here.
            let (id, who) = (b.account_id.clone(), c.clone());
            if !with_db(&st, move |c| Ok(registry::live(c, &id)?.is_some_and(|m| who.look_again(c).is_ok_and(|s| s.logs_in(&m))))).await? {
                st.login.cancel(&sid, now);
                return Err(ApiError(StatusCode::NOT_FOUND, "unknown account".into()));
            }
            eprintln!("aiscouter-hub: web login queued for {}", b.account_id);
            Ok((StatusCode::CREATED, Json(serde_json::json!({ "session_id": sid }))).into_response())
        }
        Err(login::StartError::AccountBusy(sid)) => Ok((
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "error": "a login for this account is already in progress",
                "code": "account_busy",
                "account_id": b.account_id,
                "session_id": sid,
            })),
        )
            .into_response()),
        Err(login::StartError::OneAtATime(sid, account)) => Ok((
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "error": "you have a login in progress already; finish or cancel it first",
                "code": "own_login_active",
                "account_id": account,
                "session_id": sid,
            })),
        )
            .into_response()),
        Err(login::StartError::TooMany(max)) => Ok((
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "error": format!("{max} logins are already in progress (AISCOUTER_LOGIN_MAX_SESSIONS); wait for one to finish"),
                "code": "too_many_sessions",
                "max_sessions": max,
            })),
        )
            .into_response()),
        Err(login::StartError::NoRandom) => Err(internal("OS random source unavailable; login session not created")),
        Err(login::StartError::GatewayOffline) => Ok(json_err(
            StatusCode::SERVICE_UNAVAILABLE,
            "the login gateway is offline (is the worker container running?)",
        )),
    }
}

#[derive(Deserialize)]
struct PollQuery {
    after: Option<u64>,
    /// The state the client last saw; a different state answers at once.
    state: Option<String>,
    wait: Option<u64>,
}

const POLL_WAIT_SECS: u64 = 20;

async fn login_poll(
    State(st): State<AppState>,
    Extension(c): Extension<Caller>,
    Path(sid): Path<String>,
    Query(q): Query<PollQuery>,
) -> Result<Json<login::View>, ApiError> {
    own_login(&st, &c, &sid).await?;
    let after = q.after.unwrap_or(0);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(q.wait.unwrap_or(POLL_WAIT_SECS).min(POLL_WAIT_SECS));
    let mut rx = st.login.subscribe();
    let mut first = None;
    loop {
        st.login.sweep(Instant::now());
        let v = st
            .login
            .view(&sid, after)
            .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "no such login session".into()))?;
        let f = *first.get_or_insert(v.state);
        let differs = q.state.as_deref().is_some_and(|s| s != v.state.as_str());
        if !v.chunks.is_empty() || v.state != f || differs || !v.state.active() {
            return Ok(Json(v));
        }
        let last = tokio::time::timeout_at(deadline, rx.changed()).await.is_err();
        // Time has passed: is this still somebody who may read it?
        let (who, account) = (c.clone(), v.account_id.clone());
        if !with_db(&st, move |db| Ok(registry::find(db, &account)?.is_some_and(|m| who.look_again(db).is_ok_and(|s| s.logs_in(&m))))).await? {
            return Err(no_session());
        }
        if last {
            return Ok(Json(v));
        }
    }
}

#[derive(Deserialize)]
struct InputBody {
    line: String,
}

async fn login_input(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(sid): Path<String>, body: Bytes) -> Result<StatusCode, ApiError> {
    own_login(&st, &c, &sid).await?;
    let b: InputBody = serde_json::from_slice(&body).map_err(|_| unprocessable("invalid body"))?;
    let mut line = b.line;
    if line.ends_with('\n') {
        line.pop();
    }
    if line.ends_with('\r') {
        line.pop();
    }
    if line.chars().count() > login::MAX_LINE_CHARS {
        return Err(unprocessable("line too long"));
    }
    if line.chars().any(char::is_control) {
        return Err(unprocessable("control characters are not allowed"));
    }
    match st.login.input(&sid, line) {
        Ok(()) => Ok(StatusCode::NO_CONTENT),
        Err(login::InputError::NotFound) => Err(ApiError(StatusCode::NOT_FOUND, "no such login session".into())),
        Err(login::InputError::NotActive) => Err(ApiError(StatusCode::CONFLICT, "the login session is not running".into())),
        Err(login::InputError::TooMany) => Err(ApiError(StatusCode::TOO_MANY_REQUESTS, "too many queued lines".into())),
    }
}

async fn login_cancel(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(sid): Path<String>) -> Result<StatusCode, ApiError> {
    own_login(&st, &c, &sid).await?;
    if st.login.cancel(&sid, Instant::now()) {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError(StatusCode::NOT_FOUND, "no such login session".into()))
    }
}

// ---- web login: gateway side (bearer gateway token) ---------------------

#[derive(Deserialize)]
struct WaitQuery {
    wait: Option<u64>,
}

#[derive(Deserialize)]
struct NextQuery {
    wait: Option<u64>,
    /// Comma-separated ids of the sessions the gateway is still running.
    /// Absent = an older gateway that runs one session at a time.
    live: Option<String>,
    /// Free worker slots; 0 = report only, hand out no job.
    free: Option<usize>,
}

/// Parse the gateway's live set (bounded).
fn parse_live(s: &str) -> HashSet<String> {
    s.split(',').map(str::trim).filter(|x| !x.is_empty() && x.len() <= 64).take(64).map(str::to_string).collect()
}

async fn gw_next(State(st): State<AppState>, Query(q): Query<NextQuery>) -> Result<Response, ApiError> {
    let live = q.live.as_deref().map(parse_live);
    let free = q.free.unwrap_or(1);
    let wait = if free == 0 { 0 } else { q.wait.unwrap_or(25).min(30) };
    let deadline = tokio::time::Instant::now() + Duration::from_secs(wait);
    let mut rx = st.login.subscribe();
    loop {
        let now = Instant::now();
        st.login.sweep(now);
        if let Some(job) = st.login.take_job(now, live.as_ref(), free) {
            eprintln!("aiscouter-hub: web login running for {}", job.account_id);
            return Ok(Json(job).into_response());
        }
        if free == 0 || tokio::time::timeout_at(deadline, rx.changed()).await.is_err() {
            st.login.touch_polled(Instant::now());
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
    }
}

#[derive(Deserialize)]
struct OutputBody {
    seq: u64,
    text: String,
}

async fn gw_output(
    State(st): State<AppState>,
    Path(sid): Path<String>,
    body: Bytes,
) -> Result<StatusCode, ApiError> {
    let b: OutputBody = serde_json::from_slice(&body).map_err(|_| unprocessable("invalid body"))?;
    match st.login.gw_output(&sid, b.seq, b.text, Instant::now()) {
        Ok(()) => Ok(StatusCode::NO_CONTENT),
        Err(true) => Err(ApiError(StatusCode::NOT_FOUND, "no such login session".into())),
        Err(false) => Err(ApiError(StatusCode::CONFLICT, "the login session is not running".into())),
    }
}

async fn gw_input(
    State(st): State<AppState>,
    Path(sid): Path<String>,
    Query(q): Query<WaitQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(q.wait.unwrap_or(2).min(10));
    let mut rx = st.login.subscribe();
    loop {
        let (lines, cancel) = st
            .login
            .gw_input(&sid, Instant::now())
            .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "no such login session".into()))?;
        if !lines.is_empty() || cancel || tokio::time::timeout_at(deadline, rx.changed()).await.is_err() {
            return Ok(Json(serde_json::json!({ "lines": lines, "cancel": cancel })));
        }
    }
}

#[derive(Deserialize)]
struct FinishBody {
    ok: bool,
    #[serde(default)]
    message: Option<String>,
}

async fn gw_finish(
    State(st): State<AppState>,
    Path(sid): Path<String>,
    body: Bytes,
) -> Result<StatusCode, ApiError> {
    let b: FinishBody = serde_json::from_slice(&body).map_err(|_| unprocessable("invalid body"))?;
    if !st.login.gw_finish(&sid, b.ok, b.message, Instant::now()) {
        return Err(ApiError(StatusCode::NOT_FOUND, "no such login session".into()));
    }
    if let Some((account, state)) = st.login.summary(&sid) {
        eprintln!("aiscouter-hub: web login for {account} ended: {}", state.as_str());
    }
    Ok(StatusCode::NO_CONTENT)
}

/// One route: what it needs is written next to it and checked by the gate
/// before the handler runs. There is no way to add a route without a right.
pub(crate) struct Route {
    method: &'static str,
    path: &'static str,
    right: Right,
    run: MethodRouter<AppState>,
}

pub(crate) fn table() -> Vec<Route> {
    use notify as n;
    use people_api as p;
    use Right::*;
    let r = |method, path, right, run| Route { method, path, right, run };
    let big = || DefaultBodyLimit::max(manage::MAX_REPORT_BODY);
    let mut t = vec![
        r("GET", "/healthz", Health, get(healthz)),
        r("GET", FONT_PATH, Static, get(font)),
        r("GET", "/fonts/pretendard-license.txt", Static, get(font_license)),
        r("GET", "/", Page, get(dashboard)),
        // The same page; it has to open before anybody is signed in.
        r("GET", "/signin", Static, get(dashboard)),
        r("GET", "/setup", Static, get(dashboard)),
        r("GET", "/invite", Static, get(dashboard)),
        r("GET", "/reset", Static, get(dashboard)),
        r("GET", "/monitor", Static, get(dashboard)),
        r("GET", "/admin", Static, get(dashboard)),
        r("GET", "/team", Static, get(dashboard)),
        r("GET", "/help", Static, get(dashboard)),
        r("GET", "/help/img/{name}", Static, get(help_img)),
        // Monitor mode as an installable app.
        r("GET", "/manifest.webmanifest", Static, get(manifest)),
        r("GET", "/pwa/{name}", Static, get(pwa_icon)),
        r("GET", "/sw.js", Static, get(service_worker)),
        r("GET", "/hook/aiscouter-hook.sh", Static, get(auto::hook_sh)),
        r("GET", "/hook/aiscouter-hook.ps1", Static, get(auto::hook_ps1)),
        r("POST", "/mcp", Token, post(auto::mcp)),
        r("GET", "/mcp", Public, get(auto::mcp_get)),
        r("POST", "/api/v1/inuse/ping", Token, post(auto::ping)),
        // Data.
        r("GET", "/api/v1/accounts", Read, get(accounts)),
        r("GET", "/api/v1/history", Read, get(history)),
        r("GET", "/api/v1/stats/week", Read, get(stats_week)),
        // Signing in and one-time links.
        r("GET", "/api/v1/me", Public, get(p::me)),
        r("POST", "/api/v1/setup", Public, post(p::setup)),
        r("POST", "/api/v1/signin", Public, post(p::sign_in)),
        r("POST", "/api/v1/signout", Public, post(p::sign_out)),
        r("POST", "/api/v1/invite/open", Public, post(p::invite_open)),
        r("POST", "/api/v1/invite/accept", Public, post(p::invite_accept)),
        r("POST", "/api/v1/reset/open", Public, post(p::reset_open)),
        r("POST", "/api/v1/reset/accept", Public, post(p::reset_accept)),
        // Oneself.
        r("PATCH", "/api/v1/me", Me, patch(p::me_change)),
        r("POST", "/api/v1/me/password", Me, post(p::me_password)),
        r("GET", "/api/v1/me/sessions", Me, get(p::me_sessions)),
        r("GET", "/api/v1/me/tokens", Me, get(auto::my_tokens)),
        r("POST", "/api/v1/me/tokens", Me, post(auto::token_create)),
        r("POST", "/api/v1/me/tokens/{id}/delete", Me, post(auto::token_drop)),
        r("GET", "/api/v1/people/{id}/tokens", Admin, get(auto::person_tokens)),
        r("POST", "/api/v1/people/{id}/tokens/{tid}/delete", Admin, post(auto::person_token_drop)),
        r("POST", "/api/v1/me/sessions/{id}/end", Me, post(p::me_session_end)),
        r("GET", "/api/v1/me/notices", Me, get(n::inbox)),
        r("POST", "/api/v1/me/notices/read", Me, post(n::inbox_read)),
        r("POST", "/api/v1/use/start", Me, post(p::use_start)),
        r("POST", "/api/v1/use/extend", Me, post(p::use_extend)),
        r("POST", "/api/v1/use/stop", Me, post(p::use_stop)),
        // "Tell me when it opens."
        r("GET", "/api/v1/watches", Me, get(watch_api::list)),
        r("PUT", "/api/v1/watches/{account_id}", Me, put(watch_api::put_one)),
        r("DELETE", "/api/v1/watches/{account_id}", Me, delete(watch_api::delete_one)),
        // Accounts and their logins.
        r("GET", "/api/v1/manage/accounts", Manage, get(manage::list)),
        r("POST", "/api/v1/manage/accounts", Manage, post(manage::create)),
        r("POST", "/api/v1/manage/accounts/bulk", Manage, post(manage::create_bulk)),
        r("PATCH", "/api/v1/manage/accounts/{id}", Manage, patch(manage::update)),
        r("POST", "/api/v1/manage/accounts/{id}/delete", Manage, post(manage::remove)),
        r("POST", "/api/v1/manage/accounts/{id}/share", Manage, post(manage::set_sharing)),
        r("POST", "/api/v1/manage/accounts/{id}/owner", Admin, post(manage::set_owner)),
        r("POST", "/api/v1/manage/resume", Operate, post(manage::resume)),
        r("GET", "/api/v1/manage/backup", Operate, get(manage::backup)),
        r("GET", "/api/v1/login/config", LoginConfig, get(login_config)),
        r("POST", "/api/v1/login/unlock", Unlock, post(login_unlock)),
        r("POST", "/api/v1/login/lock", Unlock, post(login_lock)),
        r("POST", "/api/v1/login/start", Login, post(login_start)),
        r("GET", "/api/v1/login/sessions", Login, get(login_list)),
        r("GET", "/api/v1/login/sessions/{sid}", Login, get(login_poll)),
        r("POST", "/api/v1/login/sessions/{sid}/input", Login, post(login_input)),
        r("POST", "/api/v1/login/sessions/{sid}/cancel", Login, post(login_cancel)),
        // People, sharing, settings.
        r("GET", "/api/v1/people", Admin, get(p::list)),
        r("GET", "/api/v1/people/{id}", Admin, get(p::one)),
        r("PATCH", "/api/v1/people/{id}", Admin, patch(p::change_role)),
        r("POST", "/api/v1/people/{id}/suspend", Admin, post(p::suspend)),
        r("POST", "/api/v1/people/{id}/resume", Admin, post(p::resume)),
        r("POST", "/api/v1/people/{id}/delete", Admin, post(p::remove)),
        r("POST", "/api/v1/people/{id}/reset-link", Admin, post(p::reset_link)),
        r("POST", "/api/v1/invites", Admin, post(p::invite)),
        r("POST", "/api/v1/invites/{id}/renew", Admin, post(p::invite_renew)),
        r("POST", "/api/v1/invites/{id}/delete", Admin, post(p::invite_drop)),
        r("GET", "/api/v1/groups", Admin, get(p::groups)),
        r("POST", "/api/v1/groups", Admin, post(p::group_add)),
        r("PATCH", "/api/v1/groups/{id}", Admin, patch(p::group_rename)),
        r("POST", "/api/v1/groups/{id}/delete", Admin, post(p::group_drop)),
        r("POST", "/api/v1/groups/{id}/people", Admin, post(p::group_person)),
        r("POST", "/api/v1/groups/{id}/items", Admin, post(p::group_item)),
        r("POST", "/api/v1/groups/{id}/managers", Admin, post(p::group_manager)),
        // A group, for its managers: which ones is decided per group.
        r("GET", "/api/v1/team", Me, get(team::list)),
        r("POST", "/api/v1/team/invites", Me, post(team::invites)),
        r("POST", "/api/v1/team/people", Me, post(team::people_add)),
        r("GET", "/api/v1/team/{id}", Me, get(team::one)),
        r("POST", "/api/v1/team/{id}/people", Me, post(team::person)),
        r("POST", "/api/v1/team/{id}/invites", Me, post(team::invite)),
        r("POST", "/api/v1/team/{id}/invites/{inv}/renew", Me, post(team::invite_renew)),
        r("POST", "/api/v1/team/{id}/invites/{inv}/delete", Me, post(team::invite_drop)),
        r("GET", "/api/v1/team/{id}/notices", Me, get(team::notices_get)),
        r("PUT", "/api/v1/team/{id}/notices", Me, put(team::notices_put)),
        r("PUT", "/api/v1/team/{id}/notices/accounts/{acct}", Me, put(team::notices_item)),
        r("GET", "/api/v1/team/{id}/audit", Me, get(team::audit_list)),
        r("GET", "/api/v1/team/{id}/report", Me, get(report_api::group)),
        r("GET", "/api/v1/report", Admin, get(report_api::all)),
        r("PUT", "/api/v1/report/prices/{id}", Admin, put(report_api::set_price)),
        r("POST", "/api/v1/grants", Admin, post(p::grant)),
        r("GET", "/api/v1/shared", Admin, get(p::shared)),
        r("PATCH", "/api/v1/shared/use", Admin, patch(p::use_rules)),
        r("GET", "/api/v1/monitors", Admin, get(p::monitors)),
        r("POST", "/api/v1/monitors", Admin, post(p::monitor_add)),
        r("POST", "/api/v1/monitors/{id}/renew", Admin, post(p::monitor_renew)),
        r("POST", "/api/v1/monitors/{id}/delete", Admin, post(p::monitor_drop)),
        r("GET", "/api/v1/audit", Admin, get(p::audit_list)),
        r("GET", "/api/v1/settings", Admin, get(p::settings_get)),
        r("PATCH", "/api/v1/settings", Admin, patch(p::settings_set)),
        r("POST", "/api/v1/settings/smtp/test", Admin, post(n::smtp_test)),
        r("GET", "/api/v1/settings/ranges", Admin, get(reach::get_ranges)),
        r("PUT", "/api/v1/settings/ranges", Admin, put(reach::put_ranges)),
        // Notices: the team accounts' (admins) and one's own.
        r("GET", "/api/v1/notices/shared", Admin, get(n::shared_get)),
        r("PUT", "/api/v1/notices/shared", Admin, put(n::shared_put)),
        r("PUT", "/api/v1/notices/shared/accounts/{id}", Admin, put(n::shared_item)),
        r("POST", "/api/v1/notices/shared/channels", Admin, post(n::shared_channel_add)),
        r("PATCH", "/api/v1/notices/shared/channels/{id}", Admin, patch(n::shared_channel_change)),
        r("POST", "/api/v1/notices/shared/channels/{id}/delete", Admin, post(n::shared_channel_drop)),
        r("POST", "/api/v1/notices/shared/channels/{id}/test", Admin, post(n::shared_channel_test)),
        r("GET", "/api/v1/notices/own", Me, get(n::own_get)),
        r("PUT", "/api/v1/notices/own", Me, put(n::own_put)),
        r("PUT", "/api/v1/notices/own/accounts/{id}", Me, put(n::own_item)),
        r("POST", "/api/v1/notices/own/channels", Me, post(n::own_channel_add)),
        r("PATCH", "/api/v1/notices/own/channels/{id}", Me, patch(n::own_channel_change)),
        r("POST", "/api/v1/notices/own/channels/{id}/delete", Me, post(n::own_channel_drop)),
        r("POST", "/api/v1/notices/own/channels/{id}/test", Me, post(n::own_channel_test)),
        // Programs.
        r("POST", "/api/v1/ingest", Ingest, post(ingest)),
        r("GET", "/api/v1/collector/desired", Ingest, get(manage::desired)),
        r("POST", "/api/v1/collector/report", Ingest, post(manage::report).layer(big())),
        r("DELETE", "/api/v1/accounts/{account_id}", Script, delete(delete_account)),
        r("GET", "/api/v1/gateway/next", Gateway, get(gw_next)),
        r("POST", "/api/v1/gateway/sessions/{sid}/output", Gateway, post(gw_output)),
        r("GET", "/api/v1/gateway/sessions/{sid}/input", Gateway, get(gw_input)),
        r("POST", "/api/v1/gateway/sessions/{sid}/finish", Gateway, post(gw_finish)),
    ];
    t.sort_by_key(|r| r.path);
    t
}

fn router(st: AppState) -> Router {
    let mut app = Router::new();
    for r in table() {
        debug_assert!(["GET", "POST", "PATCH", "PUT", "DELETE"].contains(&r.method));
        app = app.route(r.path, r.run.route_layer(middleware::from_fn_with_state((st.clone(), r.right), gate::gate)));
    }
    app.layer(DefaultBodyLimit::max(MAX_INGEST_BODY))
        .layer(middleware::from_fn_with_state(st.clone(), reach::only_from_allowed))
        .layer(middleware::from_fn(security_headers))
        .with_state(st)
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! { _ = ctrl_c => {}, _ = term => {} }
}

fn main() {
    let data_dir: String = env_or("AISCOUTER_DATA_DIR", "./data".to_string());
    // Before the first thread and the first database.
    if let Err(e) = aiscouter_hub::workdir::claim(std::path::Path::new(&data_dir)) {
        eprintln!("aiscouter-hub: cannot use the data directory {data_dir}: {e}");
        std::process::exit(1);
    }
    serve(data_dir)
}

#[tokio::main]
async fn serve(data_dir: String) {
    let secret = |name: &str| -> Option<String> {
        let raw = aiscouter_core::env::var(name)?;
        Some(check_secret(name, &raw).unwrap_or_else(|e| {
            eprintln!("aiscouter-hub: {e}");
            std::process::exit(1);
        }))
    };
    let Some(token) = secret("AISCOUTER_TOKEN") else {
        eprintln!("aiscouter-hub: AISCOUTER_TOKEN is required (at least 16 characters; try: openssl rand -hex 24)");
        std::process::exit(1);
    };
    let admin_token = secret("AISCOUTER_ADMIN_TOKEN");
    if admin_token.as_deref() == Some(token.as_str()) {
        eprintln!("aiscouter-hub: AISCOUTER_ADMIN_TOKEN must differ from AISCOUTER_TOKEN");
        std::process::exit(1);
    }
    let gateway_token = secret("AISCOUTER_GATEWAY_TOKEN");
    if let Some(g) = gateway_token.as_deref() {
        if g == token || Some(g) == admin_token.as_deref() {
            eprintln!("aiscouter-hub: AISCOUTER_GATEWAY_TOKEN must differ from AISCOUTER_TOKEN and AISCOUTER_ADMIN_TOKEN");
            std::process::exit(1);
        }
    }
    let front_secret = secret("AISCOUTER_FRONT_SECRET");
    if front_secret.as_ref().is_some_and(|f| *f == token || [&admin_token, &gateway_token].iter().any(|t| t.as_ref() == Some(f)) || f.len() > aiscouter_core::front::MAX_SECRET) {
        eprintln!("aiscouter-hub: AISCOUTER_FRONT_SECRET must differ from the tokens and be at most {} characters long", aiscouter_core::front::MAX_SECRET);
        std::process::exit(1);
    }
    let view_password = aiscouter_core::env::var("AISCOUTER_VIEW_PASSWORD");
    let login_password = aiscouter_core::env::var("AISCOUTER_LOGIN_PASSWORD");
    for (name, pw) in [("AISCOUTER_VIEW_PASSWORD", &view_password), ("AISCOUTER_LOGIN_PASSWORD", &login_password)] {
        if let Err(e) = check_password_strength(name, pw.as_deref()) {
            eprintln!("aiscouter-hub: {e}");
            std::process::exit(1);
        }
    }
    if login_password.is_some() && login_password == view_password {
        eprintln!("aiscouter-hub: AISCOUTER_LOGIN_PASSWORD must differ from AISCOUTER_VIEW_PASSWORD");
        std::process::exit(1);
    }
    let listen: String = env_or("AISCOUTER_LISTEN", "0.0.0.0:8080".to_string());
    let retention_days: i64 = env_or("AISCOUTER_RETENTION_DAYS", 120);
    let web_login_is_off = aiscouter_core::env::var("AISCOUTER_WEB_LOGIN").is_some_and(|v| v.trim().eq_ignore_ascii_case("off"));
    let quit = |e: String| -> ! {
        eprintln!("aiscouter-hub: {e}");
        std::process::exit(1);
    };
    let public_url = aiscouter_core::env::var("AISCOUTER_PUBLIC_URL").map(|u| settings::clean_url(&u).unwrap_or_else(|_| quit("AISCOUTER_PUBLIC_URL must look like https://scouter.example.com, without a path".into())));
    let trusted_proxies: Vec<gate::Net4or6> = aiscouter_core::env::var("AISCOUTER_TRUSTED_PROXIES")
        .unwrap_or_default()
        .split(',')
        .filter(|p| !p.trim().is_empty())
        .map(|p| gate::Net4or6::parse(p).unwrap_or_else(|| quit("AISCOUTER_TRUSTED_PROXIES must be a list of addresses or networks, such as 192.0.2.5".into())))
        .collect();
    let routes = std::fs::read_to_string("/proc/net/route").unwrap_or_default();
    let gateway_ip = gate::default_gateway(&routes);
    // Only in a container: outside, the neighbours are real clients. They are
    // in a container with `network_mode: host`, macvlan or ipvlan as well, where
    // these are the networks of the host and the LAN. Nothing inside tells the
    // difference; what follows from it is said at `gate::many_behind` and
    // `gate::plain_http`, and in docs/configuration.md.
    let in_container = ["/.dockerenv", "/run/.containerenv"].iter().any(|f| std::path::Path::new(f).exists());
    let container_nets = if in_container { gate::own_networks(&routes) } else { vec![] };
    for p in &trusted_proxies {
        if gateway_ip.is_some_and(|g| p.contains(g)) {
            eprintln!("aiscouter-hub: warning: AISCOUTER_TRUSTED_PROXIES contains this container network's gateway; with Docker Desktop every client has that address and could then claim any other");
        } else if !p.is_single() {
            eprintln!("aiscouter-hub: warning: AISCOUTER_TRUSTED_PROXIES contains a whole network; everybody in it could claim any address. Name the proxy's exact address instead");
        }
    }
    let file = |n: &str| aiscouter_core::env::var(n).map(std::path::PathBuf::from);
    let certs = match (file("AISCOUTER_TLS_CERT"), file("AISCOUTER_TLS_KEY")) {
        (Some(c), Some(k)) => Some(Arc::new(tls::Certs::new(c, k).unwrap_or_else(|e| quit(format!("HTTPS: {e}"))))),
        (None, None) => None,
        _ => quit("set both AISCOUTER_TLS_CERT and AISCOUTER_TLS_KEY, or neither".into()),
    };
    let allow_http = aiscouter_core::env::var("AISCOUTER_TLS_ALLOW_HTTP").is_some_and(|v| v == "1");
    match (allow_http, certs.is_some()) {
        (true, false) => eprintln!("aiscouter-hub: warning: AISCOUTER_TLS_ALLOW_HTTP has no effect without AISCOUTER_TLS_CERT and AISCOUTER_TLS_KEY"),
        (true, true) => eprintln!("aiscouter-hub: warning: AISCOUTER_TLS_ALLOW_HTTP=1: plain HTTP is still served, and passwords sent over it can be read on the network"),
        _ => {}
    }
    let extra_ca = file("AISCOUTER_CA_FILE").map(|f| std::fs::read(&f).unwrap_or_else(|e| quit(format!("AISCOUTER_CA_FILE: cannot read {}: {e}", f.display()))));
    let net = wire::Net::new(extra_ca.as_deref()).unwrap_or_else(|e| quit(format!("AISCOUTER_CA_FILE: {e}")));
    let cfg = Config {
        token,
        admin_token,
        gateway_token,
        view_password,
        login_password,
        web_login_off: web_login_is_off,
        public_url,
        trusted_proxies,
        tls: certs.is_some(),
        plain_http: certs.is_some() && allow_http,
        gateway_ip,
        container_nets,
        in_container,
        front_secret,
        max_accounts: env_or("AISCOUTER_MAX_ACCOUNTS", 500i64).max(1),
        stale_secs: env_or("AISCOUTER_STALE_SECS", 900),
        utc_offset_min: env_or("AISCOUTER_UTC_OFFSET_MIN", 540),
        open_ingest: aiscouter_core::env::var("AISCOUTER_OPEN_INGEST").is_some_and(|v| v == "1"),
    };
    if cfg.open_ingest {
        eprintln!("aiscouter-hub: open ingest is on: unknown accounts are added by their agents, the worker's collector stays idle");
    }
    let conn = match db::open(std::path::Path::new(&data_dir)) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("aiscouter-hub: cannot open database in {data_dir}: {e}");
            std::process::exit(1);
        }
    };
    if let Err(e) = registry::note_open_ingest(&conn, cfg.open_ingest) {
        eprintln!("aiscouter-hub: cannot write the database: {e}");
        std::process::exit(1);
    }
    match people::setup_needed(&conn) {
        Ok(needed) => {
            eprintln!("aiscouter-hub: web login {}", web_login_off(&cfg, needed).unwrap_or("enabled"));
            if needed && cfg.login_password.is_some() {
                eprintln!("aiscouter-hub: there is no admin yet; the page sets one up with the login password");
            }
        }
        Err(e) => quit(format!("cannot read the database: {e}")),
    }
    let max_sessions = login::clamp_max_sessions(aiscouter_core::env::var("AISCOUTER_LOGIN_MAX_SESSIONS").and_then(|v| v.parse().ok()));
    let unlock_secs = unlock::clamp_secs(aiscouter_core::env::var("AISCOUTER_LOGIN_UNLOCK_SECS").and_then(|v| v.parse().ok()));
    eprintln!("aiscouter-hub: up to {max_sessions} concurrent web logins, unlock lasts {unlock_secs}s");
    let reach = reach::Reach::new(&conn).unwrap_or_else(|e| quit(format!("cannot read the database: {e}")));
    let st = AppState {
        db: Arc::new(Mutex::new(conn)),
        reach: Arc::new(reach),
        cfg: Arc::new(cfg),
        login: Arc::new(login::Logins::new(login::Limits { max_sessions, ..login::Limits::default() })),
        limiter: Arc::new(limiter::Limiter::new(limiter::ADDRESS)),
        unlocks: Arc::new(unlock::Unlocks::new(unlock_secs)),
        signins: Arc::new(limiter::Limiter::new(limiter::ACCOUNT)),
        hashing: Arc::new(tokio::sync::Semaphore::new(2)),
        net: Arc::new(net),
        sends: Arc::default(),
        pace: Arc::default(),
        lanes: Arc::default(),
        collector: Arc::new(manage::Collector::new(Instant::now())),
        data_dir: Arc::new(data_dir.into()),
    };
    tokio::spawn(notify::run(st.clone()));
    if let Some(c) = certs.clone() {
        tokio::spawn(async move {
            let mut said = String::new();
            loop {
                tokio::time::sleep(tls::RELOAD_EVERY).await;
                let c = c.clone();
                let now = match tokio::task::spawn_blocking(move || c.reload()).await {
                    Ok(Ok(true)) => "the renewed certificate is in use".to_string(),
                    Ok(Ok(false)) => String::new(),
                    Ok(Err(e)) => format!("the certificate files changed but do not work, the old one stays in use: {e}"),
                    Err(_) => String::new(),
                };
                if !now.is_empty() && now != said {
                    eprintln!("aiscouter-hub: HTTPS: {now}");
                }
                said = now;
            }
        });
    }

    // Expire web login sessions even when nobody is polling.
    let sweep = st.login.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(5));
        loop {
            tick.tick().await;
            sweep.sweep(Instant::now());
        }
    });

    let prune_st = st.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(86_400));
        loop {
            tick.tick().await;
            let before = now_ts() - retention_days * stats::DAY;
            match with_db(&prune_st, move |c| db::prune(c, before)).await {
                Ok(n) => eprintln!("aiscouter-hub: pruned {n} old samples"),
                Err(_) => eprintln!("aiscouter-hub: prune failed"),
            }
            let tidy = with_db(&prune_st, |c| {
                let now = now_ts();
                people::prune(c, now)?;
                inuse::prune(c, now)?;
                registry::forget_tombstones(c, now - stats::DAY)?;
                audit::prune(c, now - settings::load(c)?.audit_days * stats::DAY)
            });
            if tidy.await.is_err() {
                eprintln!("aiscouter-hub: prune failed");
            }
        }
    });

    let listener = match tokio::net::TcpListener::bind(&listen).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("aiscouter-hub: cannot listen on {listen}: {e}");
            std::process::exit(1);
        }
    };
    eprintln!("aiscouter-hub: listening on {listen}{}", if certs.is_some() { " (HTTPS and HTTP)" } else { "" });
    let speaks = tls::Speaks { certs, front: st.cfg.front_secret.as_deref().map(Into::into), ..tls::Speaks::default() };
    let (reach, cfg) = (st.reach.clone(), st.cfg.clone());
    tls::serve(listener, speaks, router(st), Arc::new(move |p| reach.kind(&cfg, p)), shutdown_signal()).await;
}

#[cfg(test)]
mod access_tests;
#[cfg(test)]
mod group_tests;
#[cfg(test)]
mod auto_tests;
#[cfg(all(test, unix))]
mod hook_tests;
#[cfg(test)]
mod forecast_tests;
#[cfg(test)]
mod report_tests;
#[cfg(test)]
mod people_tests;
#[cfg(test)]
mod watch_tests;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn week_start_is_local_monday() {
        // 2026-01-07 (Wednesday) 12:00:00 UTC, offset +540 -> local Wed 21:00.
        let now = parse_ts("2026-01-07T12:00:00Z").unwrap();
        let s = week_start(now, 540, 0);
        assert_eq!(fmt_ts(s), "2026-01-04T15:00:00Z"); // Mon 2026-01-05 00:00 +09:00
        assert_eq!(fmt_ts(week_start(now, 540, -1)), "2025-12-28T15:00:00Z");
        // Sunday local 23:30 still belongs to the previous week.
        let sun = parse_ts("2026-01-11T14:30:00Z").unwrap();
        assert_eq!(week_start(sun, 540, 0), s);
        assert_eq!(local_date(s + 540 * 60), "2026-01-05");
    }

    #[test]
    fn secret_rules() {
        assert!(check_secret("T", "short").is_err());
        assert!(check_secret("T", "change-me").is_err());
        assert!(check_secret("T", "                ").is_err());
        assert_eq!(check_secret("T", "  0123456789abcdef \n").unwrap(), "0123456789abcdef");
    }

    #[test]
    fn basic_auth_parsing() {
        let mk = |v: &str| {
            let mut h = HeaderMap::new();
            h.insert(header::AUTHORIZATION, HeaderValue::from_str(v).unwrap());
            h
        };
        // "anyone:s3cret" and ":s3cret"
        assert!(basic_ok(&mk("Basic YW55b25lOnMzY3JldA=="), "s3cret"));
        assert!(basic_ok(&mk("Basic OnMzY3JldA=="), "s3cret"));
        assert!(!basic_ok(&mk("Basic YW55b25lOnMzY3JldA=="), "other"));
        assert!(!basic_ok(&mk("Bearer abc"), "s3cret"));
        assert!(!basic_ok(&HeaderMap::new(), "s3cret"));
    }

    #[test]
    fn ct_eq_works() {
        assert!(ct_eq(b"abc", b"abc"));
        assert!(!ct_eq(b"abc", b"abd"));
        assert!(!ct_eq(b"abc", b"ab"));
    }

    // ---- web login (router level) -----------------------------------------

    use axum::body::Body;
    use tower::ServiceExt;

    pub(crate) const TOKEN: &str = "ingest-token-0123456789";
    pub(crate) const GW_TOKEN: &str = "gateway-token-0123456789";
    pub(crate) const BASIC: &str = "Basic OnMzY3JldA=="; // ":s3cret" (view password)
    pub(crate) const LOGIN_PW: &str = "l0gin-secret";
    pub(crate) const BASIC_LOGIN: &str = "Basic OmwwZ2luLXNlY3JldA=="; // ":l0gin-secret"

    pub(crate) fn test_app(view_password: Option<&str>, off: bool) -> (Router, AppState) {
        test_app_cfg(view_password, Some(LOGIN_PW), off, Some(GW_TOKEN))
    }

    fn test_app_gw(view_password: Option<&str>, off: bool, gw: Option<&str>) -> (Router, AppState) {
        test_app_cfg(view_password, Some(LOGIN_PW), off, gw)
    }

    fn full_cfg(view_password: Option<&str>, login_pw: Option<&str>, off: bool, gw: Option<&str>) -> Config {
        Config {
            token: TOKEN.into(),
            admin_token: None,
            gateway_token: gw.map(str::to_string),
            view_password: view_password.map(str::to_string),
            login_password: login_pw.map(str::to_string),
            web_login_off: off,
            public_url: None,
            trusted_proxies: vec![],
            tls: false,
            plain_http: false,
            gateway_ip: None,
            container_nets: vec![],
            in_container: false,
            front_secret: None,
            max_accounts: 100,
            stale_secs: 900,
            utc_offset_min: 0,
            open_ingest: false,
        }
    }

    pub(crate) fn cfg(view_password: Option<&str>) -> Config {
        full_cfg(view_password, Some(LOGIN_PW), false, Some(GW_TOKEN))
    }

    pub(crate) fn test_app_cfg(view_password: Option<&str>, login_pw: Option<&str>, off: bool, gw: Option<&str>) -> (Router, AppState) {
        let conn = Connection::open_in_memory().unwrap();
        db::init(&conn).unwrap();
        let mut conn = conn;
        for (id, provider) in [("claude-01", "claude"), ("codex-01", "codex"), ("mock-01", "mock")] {
            let snap = Snapshot {
                account_id: id.into(),
                provider: provider.into(),
                label: None,
                email: None,
                plan: None,
                status: "auth_error".into(),
                error: Some("not logged in".into()),
                collected_at: fmt_ts(0),
                agent_version: None,
                instance: None,
                windows: vec![],
                reset_credits: None, spend: None, org: None,
            };
            db::ingest(&mut conn, &snap, now_ts(), &[], 100, true).unwrap();
        }
        let cfg = full_cfg(view_password, login_pw, off, gw);
        let st = AppState {
            reach: Arc::new(reach::Reach::new(&conn).unwrap()),
            db: Arc::new(Mutex::new(conn)),
            cfg: Arc::new(cfg),
            login: Arc::new(login::Logins::new(login::Limits::default())),
            limiter: Arc::new(limiter::Limiter::new(limiter::ADDRESS)),
            unlocks: Arc::new(unlock::Unlocks::new(600)),
            signins: Arc::new(limiter::Limiter::new(limiter::ACCOUNT)),
            hashing: Arc::new(tokio::sync::Semaphore::new(4)),
            net: Arc::new(wire::Net::new(None).unwrap()),
            sends: Arc::default(),
            pace: Arc::default(),
            lanes: Arc::default(),
            collector: Arc::new(manage::Collector::new(Instant::now())),
            data_dir: Arc::new(std::env::temp_dir()),
        };
        (router(st.clone()), st)
    }

    pub(crate) async fn call(app: &Router, method: &str, uri: &str, headers: &[(&str, &str)], body: &str) -> (StatusCode, serde_json::Value) {
        call_from(app, "192.0.2.1", method, uri, headers, body).await
    }

    pub(crate) async fn call_from(app: &Router, peer: &str, method: &str, uri: &str, headers: &[(&str, &str)], body: &str) -> (StatusCode, serde_json::Value) {
        let mut b = Request::builder().method(method).uri(uri);
        for (k, v) in headers {
            b = b.header(*k, *v);
        }
        let mut req = b.body(Body::from(body.to_string())).unwrap();
        let addr = SocketAddr::new(peer.parse().unwrap(), 40000);
        req.extensions_mut().insert(ConnectInfo(Peer { addr, tls: false, front: false }));
        let res = app.clone().oneshot(req).await.unwrap();
        let code = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 23).await.unwrap();
        (code, serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null))
    }

    pub(crate) const BROWSER: [(&str, &str); 3] =
        [("authorization", BASIC_LOGIN), ("x-aiscouter-request", "1"), ("content-type", "application/json")];
    pub(crate) const VIEWER: [(&str, &str); 3] =
        [("authorization", BASIC), ("x-aiscouter-request", "1"), ("content-type", "application/json")];
    pub(crate) const GW: [(&str, &str); 2] = [("authorization", "Bearer gateway-token-0123456789"), ("content-type", "application/json")];
    pub(crate) const INGEST: [(&str, &str); 2] = [("authorization", "Bearer ingest-token-0123456789"), ("content-type", "application/json")];

    #[tokio::test]
    async fn web_login_disabled_without_login_password() {
        let (app, st) = test_app_cfg(Some("s3cret"), None, false, Some(GW_TOKEN));
        st.login.touch_gateway(Instant::now());
        let (c, v) = call(&app, "GET", "/api/v1/login/config", &VIEWER, "").await;
        assert_eq!(c, StatusCode::OK);
        assert_eq!((v["enabled"].clone(), v["can_login"].clone()), (false.into(), false.into()));
        assert!(v["reason"].as_str().unwrap().contains("AISCOUTER_LOGIN_PASSWORD"));
        let (c, _) = call(&app, "POST", "/api/v1/login/start", &VIEWER, r#"{"account_id":"claude-01"}"#).await;
        assert_eq!(c, StatusCode::FORBIDDEN);
        // AISCOUTER_WEB_LOGIN=off wins even with passwords.
        let (off, _) = test_app(Some("s3cret"), true);
        let (c, v) = call(&off, "GET", "/api/v1/login/config", &BROWSER, "").await;
        assert_eq!((c, v["enabled"].clone()), (StatusCode::OK, serde_json::Value::Bool(false)));
        let (c, _) = call(&off, "POST", "/api/v1/login/start", &BROWSER, r#"{"account_id":"claude-01"}"#).await;
        assert_eq!(c, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn view_password_cannot_log_in_but_login_password_can() {
        let (app, st) = test_app(Some("s3cret"), false);
        st.login.touch_gateway(Instant::now());
        let body = r#"{"account_id":"claude-01"}"#;
        let (c, v) = call(&app, "POST", "/api/v1/login/start", &VIEWER, body).await;
        assert_eq!(c, StatusCode::FORBIDDEN);
        assert!(v["error"].as_str().unwrap().contains("login password"), "{v}");
        // Viewer cannot poll, send input or cancel either.
        for (m, u) in [("GET", "/api/v1/login/sessions/x"), ("POST", "/api/v1/login/sessions/x/input"), ("POST", "/api/v1/login/sessions/x/cancel")] {
            let (c, _) = call(&app, m, u, &VIEWER, r#"{"line":"a"}"#).await;
            assert_eq!(c, StatusCode::FORBIDDEN, "{u}");
        }
        let (c, _) = call(&app, "POST", "/api/v1/login/start", &BROWSER, body).await;
        assert_eq!(c, StatusCode::CREATED);
        // config: can_login tells which credential this request carries.
        let (_, v) = call(&app, "GET", "/api/v1/login/config", &VIEWER, "").await;
        assert_eq!((v["enabled"].clone(), v["can_login"].clone()), (true.into(), false.into()));
        let (_, v) = call(&app, "GET", "/api/v1/login/config", &BROWSER, "").await;
        assert_eq!((v["enabled"].clone(), v["can_login"].clone()), (true.into(), true.into()));
        // Wrong password: no config either.
        let (c, _) = call(&app, "GET", "/api/v1/login/config", &[("authorization", "Basic Ondyb25n"), BROWSER[1]], "").await;
        assert_eq!(c, StatusCode::FORBIDDEN);
        // The login password also opens the read side.
        let (c, _) = call(&app, "GET", "/api/v1/accounts", &[("authorization", BASIC_LOGIN)], "").await;
        assert_eq!(c, StatusCode::OK);
        let (c, _) = call(&app, "GET", "/api/v1/accounts", &[("authorization", BASIC)], "").await;
        assert_eq!(c, StatusCode::OK);
    }

    #[test]
    fn login_password_must_be_strong_and_differ() {
        assert!(check_password_strength("AISCOUTER_LOGIN_PASSWORD", Some("short")).unwrap_err().contains("AISCOUTER_LOGIN_PASSWORD"));
    }

    #[tokio::test]
    async fn old_and_new_header_names_are_accepted() {
        let (app, st) = test_app(Some("s3cret"), false);
        st.login.touch_gateway(Instant::now());
        for req_h in ["x-aiscouter-request", "x-subwatch-request"] {
            let (c, _) = call(&app, "GET", "/api/v1/login/config", &[("authorization", BASIC_LOGIN), (req_h, "1")], "").await;
            assert_eq!(c, StatusCode::OK, "{req_h}");
        }
        let (c, _) = call(&app, "GET", "/api/v1/login/config", &[("authorization", BASIC_LOGIN), ("x-other-request", "1")], "").await;
        assert_eq!(c, StatusCode::FORBIDDEN);
        let (c, v) = call(&app, "POST", "/api/v1/login/unlock", &[("x-subwatch-request", "1"), ("content-type", "application/json")], r#"{"password":"l0gin-secret"}"#).await;
        assert_eq!(c, StatusCode::OK);
        let tok = v["token"].as_str().unwrap().to_string();
        for unlock_h in ["x-aiscouter-unlock", "x-subwatch-unlock"] {
            for req_h in ["x-aiscouter-request", "x-subwatch-request"] {
                let hs = [(req_h, "1"), ("content-type", "application/json"), (unlock_h, tok.as_str())];
                let (c, v) = call(&app, "GET", "/api/v1/login/config", &hs, "").await;
                assert_eq!((c, v["can_login"].as_bool()), (StatusCode::OK, Some(true)), "{req_h} + {unlock_h}");
            }
        }
        let hs = [("x-aiscouter-request", "1"), ("x-subwatch-unlock", "wrong")];
        let (c, _) = call(&app, "GET", "/api/v1/login/sessions", &hs, "").await;
        assert_eq!(c, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn web_login_csrf_and_auth_rules() {
        let (app, st) = test_app(Some("s3cret"), false);
        st.login.touch_gateway(Instant::now());
        let body = r#"{"account_id":"claude-01"}"#;
        // No custom header.
        let (c, _) = call(&app, "POST", "/api/v1/login/start", &[BROWSER[0], BROWSER[2]], body).await;
        assert_eq!(c, StatusCode::FORBIDDEN);
        // Form content type (what a cross-site form could send).
        let (c, _) = call(&app, "POST", "/api/v1/login/start", &[BROWSER[0], BROWSER[1], ("content-type", "text/plain")], body).await;
        assert_eq!(c, StatusCode::FORBIDDEN);
        // Wrong / missing password.
        let (c, _) = call(&app, "POST", "/api/v1/login/start", &BROWSER[1..], body).await;
        assert_eq!(c, StatusCode::FORBIDDEN);
        let (c, _) = call(&app, "GET", "/api/v1/login/config", &[("x-aiscouter-request", "1")], "").await;
        assert_eq!(c, StatusCode::FORBIDDEN);
        // Gateway endpoints need the bearer token.
        let (c, _) = call(&app, "GET", "/api/v1/gateway/next?wait=0", &[("authorization", BASIC)], "").await;
        assert_eq!(c, StatusCode::UNAUTHORIZED);
        // All good.
        let (c, v) = call(&app, "GET", "/api/v1/login/config", &BROWSER, "").await;
        assert_eq!(c, StatusCode::OK);
        assert_eq!((v["enabled"].as_bool(), v["gateway_online"].as_bool()), (Some(true), Some(true)));
        let (c, _) = call(&app, "POST", "/api/v1/login/start", &BROWSER, body).await;
        assert_eq!(c, StatusCode::CREATED);
    }

    #[tokio::test]
    async fn web_login_start_errors() {
        let (app, st) = test_app(Some("s3cret"), false);
        let start = |id: &str| format!(r#"{{"account_id":"{id}"}}"#);
        let (c, _) = call(&app, "POST", "/api/v1/login/start", &BROWSER, &start("claude-01")).await;
        assert_eq!(c, StatusCode::SERVICE_UNAVAILABLE, "gateway never polled");
        // A gateway poll brings it online.
        let (c, _) = call(&app, "GET", "/api/v1/gateway/next?wait=0", &GW, "").await;
        assert_eq!(c, StatusCode::NO_CONTENT);
        let (c, _) = call(&app, "POST", "/api/v1/login/start", &BROWSER, &start("nobody")).await;
        assert_eq!(c, StatusCode::NOT_FOUND);
        let (c, _) = call(&app, "POST", "/api/v1/login/start", &BROWSER, &start("mock-01")).await;
        assert_eq!(c, StatusCode::UNPROCESSABLE_ENTITY);
        let (c, v) = call(&app, "POST", "/api/v1/login/start", &BROWSER, &start("claude-01")).await;
        assert_eq!(c, StatusCode::CREATED);
        assert!(v["session_id"].is_string());
        let first = v["session_id"].as_str().unwrap().to_string();
        // A second start for the same account answers 409 with that session.
        let (c, v) = call(&app, "POST", "/api/v1/login/start", &BROWSER, &start("claude-01")).await;
        assert_eq!(c, StatusCode::CONFLICT);
        assert_eq!((v["code"].as_str(), v["session_id"].as_str(), v["account_id"].as_str()), (Some("account_busy"), Some(first.as_str()), Some("claude-01")));
        // Another account runs concurrently.
        let (c, _) = call(&app, "POST", "/api/v1/login/start", &BROWSER, &start("codex-01")).await;
        assert_eq!(c, StatusCode::CREATED);
        assert!(st.login.gateway_online(Instant::now()));
    }

    #[tokio::test]
    async fn web_login_round_trip() {
        let (app, _) = test_app(Some("s3cret"), false);
        call(&app, "GET", "/api/v1/gateway/next?wait=0", &GW, "").await;
        let (_, v) = call(&app, "POST", "/api/v1/login/start", &BROWSER, r#"{"account_id":"codex-01"}"#).await;
        let sid = v["session_id"].as_str().unwrap().to_string();
        let (_, v) = call(&app, "GET", &format!("/api/v1/login/sessions/{sid}?after=0&wait=0"), &BROWSER, "").await;
        assert_eq!(v["state"], "queued");
        assert_eq!(v["provider"], "codex");
        let (c, job) = call(&app, "GET", "/api/v1/gateway/next?wait=0", &GW, "").await;
        assert_eq!(c, StatusCode::OK);
        assert_eq!((job["session_id"].as_str(), job["account_id"].as_str()), (Some(sid.as_str()), Some("codex-01")));
        let out = r#"{"seq":1,"text":"Open https://example.com/device\nCode: ABCD-12345\n"}"#;
        let (c, _) = call(&app, "POST", &format!("/api/v1/gateway/sessions/{sid}/output"), &GW, out).await;
        assert_eq!(c, StatusCode::NO_CONTENT);
        // `state` differs from what the client saw -> immediate answer.
        let (_, v) = call(&app, "GET", &format!("/api/v1/login/sessions/{sid}?after=0&state=queued"), &BROWSER, "").await;
        assert_eq!(v["state"], "running");
        assert!(v["chunks"][0]["text"].as_str().unwrap().contains("ABCD-12345"));
        let seq = v["chunks"][0]["seq"].as_u64().unwrap();
        // Input validation.
        let p = format!("/api/v1/login/sessions/{sid}/input");
        let (c, _) = call(&app, "POST", &p, &BROWSER, r#"{"line":"a\u0007b"}"#).await;
        assert_eq!(c, StatusCode::UNPROCESSABLE_ENTITY);
        let long = format!(r#"{{"line":"{}"}}"#, "x".repeat(4097));
        let (c, _) = call(&app, "POST", &p, &BROWSER, &long).await;
        assert_eq!(c, StatusCode::UNPROCESSABLE_ENTITY);
        let (c, _) = call(&app, "POST", &p, &BROWSER, r#"{"line":"the-code\n"}"#).await;
        assert_eq!(c, StatusCode::NO_CONTENT);
        let (_, inp) = call(&app, "GET", &format!("/api/v1/gateway/sessions/{sid}/input?wait=0"), &GW, "").await;
        assert_eq!(inp, serde_json::json!({ "lines": ["the-code"], "cancel": false }));
        let fin = r#"{"ok":true,"exit_code":0,"message":"logged in"}"#;
        let (c, _) = call(&app, "POST", &format!("/api/v1/gateway/sessions/{sid}/finish"), &GW, fin).await;
        assert_eq!(c, StatusCode::NO_CONTENT);
        let (_, v) = call(&app, "GET", &format!("/api/v1/login/sessions/{sid}?after={seq}"), &BROWSER, "").await;
        assert_eq!(v["state"], "succeeded");
        assert_eq!(v["message"], "logged in");
        assert_eq!(v["chunks"].as_array().unwrap().len(), 0);
        // Cancel of a finished session is a no-op; unknown sessions are 404.
        let (c, _) = call(&app, "POST", &format!("/api/v1/login/sessions/{sid}/cancel"), &BROWSER, "{}").await;
        assert_eq!(c, StatusCode::NO_CONTENT);
        let (c, _) = call(&app, "POST", "/api/v1/login/sessions/nope/cancel", &BROWSER, "{}").await;
        assert_eq!(c, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn gateway_routes_accept_only_the_gateway_token() {
        let (app, _) = test_app(Some("s3cret"), false);
        for (m, u) in [
            ("GET", "/api/v1/gateway/next?wait=0"),
            ("GET", "/api/v1/gateway/sessions/x/input?wait=0"),
            ("POST", "/api/v1/gateway/sessions/x/output"),
            ("POST", "/api/v1/gateway/sessions/x/finish"),
        ] {
            let (c, _) = call(&app, m, u, &INGEST, r#"{"seq":1,"text":"a","ok":true}"#).await;
            assert_eq!(c, StatusCode::UNAUTHORIZED, "ingest token on {u}");
        }
        let (c, _) = call(&app, "GET", "/api/v1/gateway/next?wait=0", &GW, "").await;
        assert_eq!(c, StatusCode::NO_CONTENT);
        // The gateway token does not work for ingest or delete.
        let snap = r#"{"account_id":"claude-01","provider":"claude","status":"ok","collected_at":"2026-01-01T00:00:00Z"}"#;
        let (c, _) = call(&app, "POST", "/api/v1/ingest", &GW, snap).await;
        assert_eq!(c, StatusCode::UNAUTHORIZED);
        let (c, _) = call(&app, "POST", "/api/v1/ingest", &INGEST, snap).await;
        assert_eq!(c, StatusCode::NO_CONTENT);

        // No gateway token configured: web login reported disabled, gateway routes 403.
        let (app, _) = test_app_gw(Some("s3cret"), false, None);
        let (c, v) = call(&app, "GET", "/api/v1/login/config", &BROWSER, "").await;
        assert_eq!(c, StatusCode::OK);
        assert_eq!(v["enabled"], false);
        assert!(v["reason"].as_str().unwrap().contains("AISCOUTER_GATEWAY_TOKEN"));
        for h in [&GW, &INGEST] {
            let (c, _) = call(&app, "GET", "/api/v1/gateway/next?wait=0", h, "").await;
            assert_eq!(c, StatusCode::FORBIDDEN);
        }
        let (c, _) = call(&app, "POST", "/api/v1/login/start", &BROWSER, r#"{"account_id":"claude-01"}"#).await;
        assert_eq!(c, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn reset_credits_validation_retention_and_clearing() {
        let (app, _) = test_app(None, false);
        let far = fmt_ts(now_ts() + 10 * 86_400);
        let soon = fmt_ts(now_ts() + 2 * 86_400);
        let body = |status: &str, rc: &str| {
            format!(r#"{{"account_id":"codex-01","provider":"codex","status":"{status}","collected_at":"x","windows":[{{"kind":"weekly","used_percent":5}}]{rc}}}"#)
        };
        let post = |b: String| {
            let app = app.clone();
            async move { call(&app, "POST", "/api/v1/ingest", &INGEST, &b).await.0 }
        };
        let get = || {
            let app = app.clone();
            async move {
                let (_, v) = call(&app, "GET", "/api/v1/accounts", &[], "").await;
                let a = v["accounts"].as_array().unwrap().iter().find(|a| a["account_id"] == "codex-01").unwrap().clone();
                a["reset_credits"].clone()
            }
        };
        assert!(get().await.is_null(), "nothing reported yet");
        let rc = format!(r#","reset_credits":{{"available":2,"expires_at":["{far}","{soon}"]}}"#);
        assert_eq!(post(body("ok", &rc)).await, StatusCode::NO_CONTENT);
        let v = get().await;
        assert_eq!(v["available"], 2);
        assert_eq!(v["expires_at"], serde_json::json!([soon, far]), "sorted soonest first");
        // An error snapshot keeps the last good value.
        assert_eq!(post(body("error", "")).await, StatusCode::NO_CONTENT);
        assert_eq!(get().await["available"], 2);
        // Validation.
        for bad in [
            r#","reset_credits":{"available":1001}"#.to_string(),
            r#","reset_credits":{"available":1,"expires_at":["nope"]}"#.to_string(),
            format!(r#","reset_credits":{{"available":1,"expires_at":[{}]}}"#, vec![format!("\"{far}\""); 21].join(",")),
            r#","reset_credits":{"available":-1}"#.to_string(),
        ] {
            assert_eq!(post(body("ok", &bad)).await, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
        }
        let many = format!(r#","reset_credits":{{"available":1000,"expires_at":[{}]}}"#, vec![format!("\"{far}\""); 20].join(","));
        assert_eq!(post(body("ok", &many)).await, StatusCode::NO_CONTENT);
        // An expiry in the past is dropped when serving, the count stays.
        let past = format!(r#","reset_credits":{{"available":1,"expires_at":["{}"]}}"#, fmt_ts(now_ts() - 60));
        assert_eq!(post(body("ok", &past)).await, StatusCode::NO_CONTENT);
        let v = get().await;
        assert_eq!((v["available"].as_u64(), v["expires_at"].as_array().map(|a| a.len())), (Some(1), Some(0)));
        // An ok snapshot without the field clears it.
        assert_eq!(post(body("ok", "")).await, StatusCode::NO_CONTENT);
        assert!(get().await.is_null());
    }

    #[tokio::test]
    async fn ingest_rejects_dot_account_ids() {
        let (app, _) = test_app(None, false);
        for id in ["..", ".", ".hidden", "-x", "_x", "a/b"] {
            let snap = format!(r#"{{"account_id":"{id}","provider":"claude","status":"ok","collected_at":"2026-01-01T00:00:00Z"}}"#);
            let (c, _) = call(&app, "POST", "/api/v1/ingest", &INGEST, &snap).await;
            assert_eq!(c, StatusCode::UNPROCESSABLE_ENTITY, "{id}");
        }
        let (c, _) = call(&app, "POST", "/api/v1/login/start", &BROWSER[1..], r#"{"account_id":".."}"#).await;
        assert_ne!(c, StatusCode::CREATED);
    }

    #[tokio::test]
    async fn input_while_queued_is_409() {
        let (app, _) = test_app(Some("s3cret"), false);
        call(&app, "GET", "/api/v1/gateway/next?wait=0", &GW, "").await;
        let (_, v) = call(&app, "POST", "/api/v1/login/start", &BROWSER, r#"{"account_id":"claude-01"}"#).await;
        let sid = v["session_id"].as_str().unwrap().to_string();
        let p = format!("/api/v1/login/sessions/{sid}/input");
        let (c, _) = call(&app, "POST", &p, &BROWSER, r#"{"line":"early"}"#).await;
        assert_eq!(c, StatusCode::CONFLICT);
        let (c, _) = call(&app, "GET", "/api/v1/gateway/next?wait=0", &GW, "").await;
        assert_eq!(c, StatusCode::OK);
        let (c, _) = call(&app, "POST", &p, &BROWSER, r#"{"line":"now"}"#).await;
        assert_eq!(c, StatusCode::NO_CONTENT);
    }

    #[test]
    fn view_password_strength() {
        assert!(check_password_strength("X", None).is_ok());
        assert!(check_password_strength("X", Some("elevenchars")).is_err());
        assert!(check_password_strength("X", Some("twelve-chars")).is_ok());
        assert!(check_password_strength("X", Some("s3cret")).unwrap_err().contains("at least 12"));
    }

    #[tokio::test]
    async fn bad_passwords_are_throttled_per_peer() {
        let (app, _) = test_app(Some("s3cret"), false);
        let bad = [("authorization", "Basic Ondyb25n")]; // ":wrong"
        let good = [("authorization", BASIC)];
        // Requests without credentials are not failed attempts.
        for _ in 0..15 {
            let (c, _) = call_from(&app, "198.51.100.7", "GET", "/api/v1/accounts", &[], "").await;
            assert_eq!(c, StatusCode::UNAUTHORIZED);
        }
        for i in 0..limiter::ADDRESS.free {
            let (c, _) = call_from(&app, "198.51.100.7", "GET", "/api/v1/accounts", &bad, "").await;
            assert_eq!(c, StatusCode::UNAUTHORIZED, "attempt {i}");
        }
        // Blocked now, even with the right password; the login API too.
        let (c, _) = call_from(&app, "198.51.100.7", "GET", "/api/v1/accounts", &good, "").await;
        assert_eq!(c, StatusCode::TOO_MANY_REQUESTS);
        let (c, _) = call_from(&app, "198.51.100.7", "GET", "/api/v1/login/config", &BROWSER, "").await;
        assert_eq!(c, StatusCode::TOO_MANY_REQUESTS);
        // Another peer is unaffected, and forwarded headers do not matter.
        let (c, _) = call_from(&app, "198.51.100.8", "GET", "/api/v1/accounts", &[good[0], ("x-forwarded-for", "198.51.100.7")], "").await;
        assert_eq!(c, StatusCode::OK);
        let (c, _) = call_from(&app, "198.51.100.7", "GET", "/api/v1/accounts", &[bad[0], ("x-forwarded-for", "203.0.113.9")], "").await;
        assert_eq!(c, StatusCode::TOO_MANY_REQUESTS);
        // Failures on the login API count as well.
        for _ in 0..limiter::ADDRESS.free {
            call_from(&app, "198.51.100.9", "GET", "/api/v1/login/config", &[bad[0], BROWSER[1]], "").await;
        }
        let (c, _) = call_from(&app, "198.51.100.9", "GET", "/api/v1/accounts", &good, "").await;
        assert_eq!(c, StatusCode::TOO_MANY_REQUESTS);
    }

    #[tokio::test]
    async fn long_poll_wakes_on_output() {
        let (app, st) = test_app(Some("s3cret"), false);
        st.login.touch_gateway(Instant::now());
        let sid = st.login.start("claude-01", "claude", "x".into(), Instant::now()).unwrap();
        st.login.take_job(Instant::now(), None, 1).unwrap();
        let st2 = st.clone();
        let sid2 = sid.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(150)).await;
            st2.login.gw_output(&sid2, 1, "hello\n".into(), Instant::now()).unwrap();
        });
        let t0 = Instant::now();
        let (_, v) = call(&app, "GET", &format!("/api/v1/login/sessions/{sid}?after=0"), &BROWSER, "").await;
        assert_eq!(v["chunks"][0]["text"], "hello\n");
        assert!(t0.elapsed() < Duration::from_secs(5));
    }

    // ---- concurrent logins, unlock tokens, page build ----------------------

    pub(crate) const NO_AUTH_POST: [(&str, &str); 2] = [("x-aiscouter-request", "1"), ("content-type", "application/json")];

    fn add_accounts(st: &AppState, ids: &[&str]) {
        let mut g = st.db.lock().unwrap();
        for id in ids {
            let snap = Snapshot {
                account_id: id.to_string(),
                provider: "claude".into(),
                label: None,
                email: None,
                plan: None,
                status: "auth_error".into(),
                error: Some("not logged in".into()),
                collected_at: fmt_ts(0),
                agent_version: None,
                instance: None,
                windows: vec![],
                reset_credits: None, spend: None, org: None,
            };
            db::ingest(&mut g, &snap, now_ts(), &[], 100, true).unwrap();
        }
    }

    async fn unlock_token(app: &Router, peer: &str, pw: &str) -> (StatusCode, serde_json::Value) {
        call_from(app, peer, "POST", "/api/v1/login/unlock", &NO_AUTH_POST, &format!(r#"{{"password":"{pw}"}}"#)).await
    }

    #[tokio::test]
    async fn cap_listing_and_unlock_token_flow() {
        let (app, st) = test_app(Some("s3cret"), false);
        add_accounts(&st, &["claude-02", "claude-03", "claude-04", "claude-05"]);
        st.login.touch_gateway(Instant::now());
        let (c, v) = unlock_token(&app, "192.0.2.1", LOGIN_PW).await;
        assert_eq!(c, StatusCode::OK);
        assert_eq!(v["expires_in_secs"], 600);
        let tok = v["token"].as_str().unwrap().to_string();
        assert_eq!(tok.len(), 64);
        // Only the token (plus the view password the browser sends by itself).
        let th = [("authorization", BASIC), ("x-aiscouter-request", "1"), ("content-type", "application/json"), ("x-aiscouter-unlock", tok.as_str())];
        let tonly = [th[1], th[2], th[3]];
        let (_, v) = call(&app, "GET", "/api/v1/login/config", &th, "").await;
        assert_eq!((v["can_login"].as_bool(), v["unlock_secs_left"].as_u64(), v["max_sessions"].as_u64()), (Some(true), Some(600), Some(4)));
        let (_, v) = call(&app, "GET", "/api/v1/login/config", &VIEWER, "").await;
        assert_eq!((v["can_login"].as_bool(), v["unlock_secs_left"].is_null()), (Some(false), true));
        // Four concurrent sessions, the fifth is over the cap.
        let mut sids = vec![];
        for id in ["claude-01", "claude-02", "claude-03", "claude-04"] {
            let (c, v) = call(&app, "POST", "/api/v1/login/start", &tonly, &format!(r#"{{"account_id":"{id}"}}"#)).await;
            assert_eq!(c, StatusCode::CREATED, "{id}: {v}");
            sids.push(v["session_id"].as_str().unwrap().to_string());
        }
        let (c, v) = call(&app, "POST", "/api/v1/login/start", &tonly, r#"{"account_id":"claude-05"}"#).await;
        assert_eq!((c, v["code"].as_str()), (StatusCode::CONFLICT, Some("too_many_sessions")));
        // Listing: four sessions, no output text.
        let (c, v) = call(&app, "GET", "/api/v1/login/sessions", &tonly, "").await;
        assert_eq!(c, StatusCode::OK);
        let list = v["sessions"].as_array().unwrap();
        assert_eq!(list.len(), 4);
        assert_eq!(list[0]["session_id"].as_str(), Some(sids[0].as_str()));
        assert_eq!(list[0]["state"], "queued");
        assert!(list[0].get("chunks").is_none() && list[0]["started_at"].is_string() && list[0]["provider"] == "claude");
        // The viewer cannot list.
        let (c, v) = call(&app, "GET", "/api/v1/login/sessions", &VIEWER, "").await;
        assert_eq!((c, v["code"].as_str()), (StatusCode::FORBIDDEN, Some("locked")));
        // accounts: login_state + page_build.
        let (_, v) = call(&app, "GET", "/api/v1/accounts", &[("authorization", BASIC)], "").await;
        assert_eq!(v["page_build"].as_str(), Some(page_build()));
        let a1 = v["accounts"].as_array().unwrap().iter().find(|a| a["account_id"] == "claude-01").unwrap().clone();
        assert_eq!(a1["login_state"], "running");
        let a5 = v["accounts"].as_array().unwrap().iter().find(|a| a["account_id"] == "claude-05").unwrap().clone();
        assert!(a5["login_state"].is_null());
        // Gateway with concurrency: two jobs handed out one by one.
        let (c, j1) = call(&app, "GET", "/api/v1/gateway/next?wait=0&free=4&live=", &GW, "").await;
        assert_eq!(c, StatusCode::OK);
        let q = format!("/api/v1/gateway/next?wait=0&free=3&live={}", j1["session_id"].as_str().unwrap());
        let (c, j2) = call(&app, "GET", &q, &GW, "").await;
        assert_eq!(c, StatusCode::OK);
        assert_ne!(j1["session_id"], j2["session_id"]);
        let (c, _) = call(&app, "GET", "/api/v1/gateway/next?wait=5&free=0&live=", &GW, "").await;
        assert_eq!(c, StatusCode::NO_CONTENT, "free=0 answers at once without a job");
        // Lock revokes the token.
        let (c, _) = call(&app, "POST", "/api/v1/login/lock", &tonly, "{}").await;
        assert_eq!(c, StatusCode::NO_CONTENT);
        let (c, v) = call(&app, "GET", "/api/v1/login/sessions", &tonly, "").await;
        assert_eq!((c, v["code"].as_str()), (StatusCode::FORBIDDEN, Some("locked")));
        let (_, v) = call(&app, "GET", "/api/v1/login/config", &th, "").await;
        assert_eq!(v["can_login"], false);
    }

    #[tokio::test]
    async fn garbage_expired_or_missing_token_is_locked() {
        let (app, st) = test_app(None, false);
        st.login.touch_gateway(Instant::now());
        let body = r#"{"account_id":"claude-01"}"#;
        let garbage = "ab".repeat(32);
        for h in [vec![NO_AUTH_POST[0], NO_AUTH_POST[1]], vec![NO_AUTH_POST[0], NO_AUTH_POST[1], ("x-aiscouter-unlock", "nonsense")], vec![NO_AUTH_POST[0], NO_AUTH_POST[1], ("x-aiscouter-unlock", garbage.as_str())]] {
            let (c, v) = call(&app, "POST", "/api/v1/login/start", &h, body).await;
            assert_eq!((c, v["code"].as_str()), (StatusCode::FORBIDDEN, Some("locked")), "{h:?}");
        }
        // An expired token: issued long ago (simulated via the store directly).
        let past = Instant::now() - Duration::from_secs(601);
        let (tok, _) = st.unlocks.issue(past).unwrap();
        let (c, v) = call(&app, "POST", "/api/v1/login/start", &[NO_AUTH_POST[0], NO_AUTH_POST[1], ("x-aiscouter-unlock", tok.as_str())], body).await;
        assert_eq!((c, v["code"].as_str()), (StatusCode::FORBIDDEN, Some("locked")));
        // Token use slides; config does not.
        let (tok, _) = st.unlocks.issue(Instant::now() - Duration::from_secs(300)).unwrap();
        let th = [NO_AUTH_POST[0], NO_AUTH_POST[1], ("x-aiscouter-unlock", tok.as_str())];
        let (_, v) = call(&app, "GET", "/api/v1/login/config", &th, "").await;
        assert!(v["unlock_secs_left"].as_u64().unwrap() <= 300);
        let (c, _) = call(&app, "POST", "/api/v1/login/start", &th, body).await;
        assert_eq!(c, StatusCode::CREATED);
        let (_, v) = call(&app, "GET", "/api/v1/login/config", &th, "").await;
        assert!(v["unlock_secs_left"].as_u64().unwrap() >= 599, "{v}");
        // The Basic login password still works without a token.
        let (c, v) = call(&app, "GET", "/api/v1/login/sessions", &BROWSER, "").await;
        assert_eq!((c, v["sessions"].as_array().unwrap().len()), (StatusCode::OK, 1));
    }

    #[tokio::test]
    async fn bad_unlock_passwords_are_throttled() {
        let (app, _) = test_app(Some("s3cret"), false);
        for i in 0..limiter::ADDRESS.free {
            let (c, v) = unlock_token(&app, "198.51.100.20", "not-the-password").await;
            assert_eq!((c, v["code"].as_str()), (StatusCode::FORBIDDEN, Some("bad_password")), "attempt {i}");
        }
        let (c, _) = unlock_token(&app, "198.51.100.20", LOGIN_PW).await;
        assert_eq!(c, StatusCode::TOO_MANY_REQUESTS, "blocked even with the right password");
        let (c, _) = unlock_token(&app, "198.51.100.21", LOGIN_PW).await;
        assert_eq!(c, StatusCode::OK, "another peer is unaffected");
        // The view password is not the login password.
        let (c, _) = unlock_token(&app, "198.51.100.22", "s3cret").await;
        assert_eq!(c, StatusCode::FORBIDDEN);
        // Guard rules still apply: no custom header / wrong content type.
        let (c, _) = call(&app, "POST", "/api/v1/login/unlock", &[("content-type", "application/json")], r#"{"password":"l0gin-secret"}"#).await;
        assert_eq!(c, StatusCode::FORBIDDEN);
        let (c, _) = call(&app, "POST", "/api/v1/login/unlock", &[("x-aiscouter-request", "1"), ("content-type", "text/plain")], r#"{"password":"l0gin-secret"}"#).await;
        assert_eq!(c, StatusCode::FORBIDDEN);
        // Web login off: the unlock still works (account management uses it).
        let (off, _) = test_app(Some("s3cret"), true);
        let (c, _) = unlock_token(&off, "198.51.100.23", LOGIN_PW).await;
        assert_eq!(c, StatusCode::OK);
        let (none, _) = test_app_cfg(Some("s3cret"), None, false, Some(GW_TOKEN));
        let (c, _) = unlock_token(&none, "198.51.100.24", "").await;
        assert_eq!(c, StatusCode::FORBIDDEN, "no login password configured");
    }

    /// The page is one script made of many files: a name used twice at the top
    /// level replaces the first one without a word.
    #[test]
    fn no_function_of_the_page_replaces_another() {
        let mut seen = std::collections::HashSet::new();
        for l in page_html().lines() {
            let l = l.strip_prefix("async ").unwrap_or(l);
            let Some(rest) = ["function ", "const ", "let "].iter().find_map(|k| l.strip_prefix(k)) else { continue };
            let name: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '$')).collect();
            assert!(name.is_empty() || seen.insert(name.clone()), "{name} is there twice");
        }
        assert!(seen.len() > 300, "{}", seen.len());
    }

    #[tokio::test]
    async fn page_build_is_substituted() {
        assert!(DASHBOARD.contains(PAGE_BUILD_PLACEHOLDER), "the page has the placeholder");
        let (app, _) = test_app(None, false);
        let req = Request::builder().uri("/").body(Body::empty()).unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        assert!(res.headers().get(header::CONTENT_SECURITY_POLICY).is_some());
        let html = String::from_utf8(axum::body::to_bytes(res.into_body(), 1 << 22).await.unwrap().to_vec()).unwrap();
        assert!(!html.contains(PAGE_BUILD_PLACEHOLDER));
        assert!(html.contains(&format!("\"{}\"", page_build())));
        assert!(page_build().starts_with(env!("CARGO_PKG_VERSION")));
        assert_eq!(page_build().len(), env!("CARGO_PKG_VERSION").len() + 13);
    }

    #[tokio::test]
    async fn font_is_public_and_cacheable() {
        // With a view password set: the page needs it, the font does not.
        let (app, _) = test_app(Some("s3cret"), false);
        let get = |path: &'static str| {
            let app = app.clone();
            async move { app.oneshot(Request::builder().uri(path).body(Body::empty()).unwrap()).await.unwrap() }
        };
        let hdr = |r: &Response, n: header::HeaderName| r.headers().get(n).map(|v| v.to_str().unwrap().to_string()).unwrap_or_default();
        let res = get("/").await;
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(hdr(&res, header::CACHE_CONTROL), "no-store");

        let res = get(FONT_PATH).await;
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(hdr(&res, header::CONTENT_TYPE), "font/woff2");
        assert_eq!(hdr(&res, header::CACHE_CONTROL), "public, max-age=31536000, immutable");
        assert_eq!(hdr(&res, header::X_CONTENT_TYPE_OPTIONS), "nosniff");
        let body = axum::body::to_bytes(res.into_body(), 1 << 23).await.unwrap();
        assert_eq!(body.len(), 2_057_688);
        assert_eq!(&body[..4], b"wOF2");

        let res = get("/fonts/pretendard-license.txt").await;
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(hdr(&res, header::CACHE_CONTROL), "no-store");
        let text = axum::body::to_bytes(res.into_body(), 1 << 16).await.unwrap();
        assert!(String::from_utf8_lossy(&text).contains("SIL OPEN FONT LICENSE"));
        assert!(DASHBOARD.contains(FONT_PATH), "the page uses the served path");
    }

    #[tokio::test]
    async fn monitor_app_manifest_icons_and_worker_are_public() {
        // With a view password set: the page needs it, the app's files do not.
        let (app, _) = test_app(Some("s3cret"), false);
        let get = |path: &str| {
            let (app, path) = (app.clone(), path.to_string());
            async move { app.oneshot(Request::builder().uri(path).body(Body::empty()).unwrap()).await.unwrap() }
        };
        let hdr = |r: &Response, n: header::HeaderName| r.headers().get(n).map(|v| v.to_str().unwrap().to_string()).unwrap_or_default();
        let json = |r: Response| async move { serde_json::from_slice::<serde_json::Value>(&axum::body::to_bytes(r.into_body(), 1 << 16).await.unwrap()).unwrap() };
        let res = get("/manifest.webmanifest").await;
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(hdr(&res, header::CONTENT_TYPE), "application/manifest+json");
        let m = json(res).await;
        assert_eq!((&m["start_url"], &m["id"], &m["scope"], &m["display"]), (&serde_json::json!("/?board=1"), &serde_json::json!("/?board=1"), &serde_json::json!("/"), &serde_json::json!("fullscreen")));
        assert_eq!(m["start_url"], m["id"]);
        let srcs: Vec<String> = m["icons"].as_array().unwrap().iter().map(|i| i["src"].as_str().unwrap().to_string()).collect();
        assert!(m["icons"].as_array().unwrap().iter().any(|i| i["purpose"] == "maskable"));
        assert_eq!(json(get("/manifest.webmanifest?start=monitor").await).await["start_url"], "/monitor");
        for odd in ["/manifest.webmanifest?start=https://example.com/", "/manifest.webmanifest?start=/admin"] {
            assert_eq!(json(get(odd).await).await["start_url"], "/?board=1", "only the two known starts");
        }
        let mut total = 0;
        for src in srcs.iter().map(String::as_str).chain(["/pwa/apple-touch-icon.png"]) {
            let res = get(src).await;
            assert_eq!((res.status(), hdr(&res, header::CONTENT_TYPE)), (StatusCode::OK, "image/png".into()), "{src}");
            let b = axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap();
            assert_eq!(&b[1..4], b"PNG");
            total += b.len();
        }
        assert!(total <= 50 * 1024, "icons stay small: {total}");
        assert_eq!(get("/pwa/nothing.png").await.status(), StatusCode::NOT_FOUND);
        let res = get("/sw.js").await;
        assert_eq!((res.status(), hdr(&res, header::CONTENT_TYPE)), (StatusCode::OK, "text/javascript; charset=utf-8".into()));
        assert_eq!(hdr(&res, header::CACHE_CONTROL), "no-store", "a new worker is found at once");
        assert!(DASHBOARD.contains("/manifest.webmanifest") && DASHBOARD.contains("/sw.js"), "the page links both");
    }

    #[tokio::test]
    async fn page_csp_allows_only_own_fonts() {
        let (app, _) = test_app(None, false);
        let res = app.oneshot(Request::builder().uri("/").body(Body::empty()).unwrap()).await.unwrap();
        let csp = res.headers().get(header::CONTENT_SECURITY_POLICY).unwrap().to_str().unwrap().to_string();
        assert!(csp.split("; ").any(|d| d == "font-src 'self'"), "{csp}");
        for d in ["manifest-src 'self'", "worker-src 'self'"] {
            assert!(csp.split("; ").any(|x| x == d), "the installable app: {csp}");
        }
        assert!(csp.starts_with("default-src 'none'"), "{csp}");
    }

    #[tokio::test]
    async fn successful_login_syncs_until_next_snapshot() {
        let (app, _) = test_app(None, false);
        call(&app, "GET", "/api/v1/gateway/next?wait=0&live=", &GW, "").await;
        let (_, v) = call(&app, "POST", "/api/v1/login/start", &BROWSER, r#"{"account_id":"claude-01"}"#).await;
        let sid = v["session_id"].as_str().unwrap().to_string();
        call(&app, "GET", "/api/v1/gateway/next?wait=0&live=", &GW, "").await;
        call(&app, "POST", &format!("/api/v1/gateway/sessions/{sid}/finish"), &GW, r#"{"ok":true,"message":"ok"}"#).await;
        let state = |v: &serde_json::Value| v["accounts"].as_array().unwrap().iter().find(|a| a["account_id"] == "claude-01").unwrap()["login_state"].clone();
        let (_, v) = call(&app, "GET", "/api/v1/accounts", &[], "").await;
        assert_eq!(state(&v), "syncing");
        // A stale "not logged in" right after the login does not end it.
        let stale = r#"{"account_id":"claude-01","provider":"claude","status":"auth_error","error":"not logged in","collected_at":"2026-01-01T00:00:00Z"}"#;
        call(&app, "POST", "/api/v1/ingest", &INGEST, stale).await;
        let (_, v) = call(&app, "GET", "/api/v1/accounts", &[], "").await;
        assert_eq!(state(&v), "syncing");
        let ok = r#"{"account_id":"claude-01","provider":"claude","status":"ok","collected_at":"2026-01-01T00:00:00Z"}"#;
        let (c, _) = call(&app, "POST", "/api/v1/ingest", &INGEST, ok).await;
        assert_eq!(c, StatusCode::NO_CONTENT);
        let (_, v) = call(&app, "GET", "/api/v1/accounts", &[], "").await;
        assert!(state(&v).is_null());
    }
}
