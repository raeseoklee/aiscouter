//! The one place that decides who a request comes from and what it may do.
//! Every route is registered in one table with the right it needs
//! ([`crate::table`]) and passes through [`gate`]; what is not granted here is
//! refused. Which accounts somebody sees and manages is [`Sight`].

use crate::tls::Peer;
use crate::*;
use aiscouter_hub::access::Sight;
use aiscouter_hub::audit::Actor;
use aiscouter_hub::people::{self, Monitor, Person};
use aiscouter_hub::{change, settings, Did, Fail};

/// What a route requires.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Right {
    /// Is the hub alive; always answered.
    Health,
    /// Files without any content of this installation; not even looked at.
    Static,
    /// Anybody: signing in, using a one-time link, asking who one is.
    Public,
    /// The page itself. Nothing secret, but as long as a view password is in
    /// use the browser has to ask for it here.
    Page,
    /// Usage, for everybody who sees at least something.
    Read,
    /// Somebody who is signed in, about themselves.
    Me,
    /// Accounts and their logins; which ones is decided per account.
    Manage,
    Login,
    /// What the present page has to know before the login password was typed.
    LoginConfig,
    /// Exchange the login password for a short-lived token, until there is an
    /// admin.
    Unlock,
    /// The installation as a whole: backup, resume. Before there is an admin
    /// the common login password will do.
    Operate,
    Admin,
    /// Programs with a token of their own.
    Ingest,
    Gateway,
    Script,
    /// A person's own machine with a personal token: reporting what it uses
    /// and the small MCP endpoint. Nothing else takes a personal token, and
    /// these routes take nothing else.
    Token,
}

/// Whose accounts a request is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    Own,
    Shared,
    /// The team accounts of one group (its managers and admins).
    Group,
}

#[derive(Debug, Clone)]
pub enum Who {
    Nobody,
    Person(Person),
    /// An admin looking at the page as somebody else sees it.
    Preview { shown: Person },
    /// The common view password (or no password at all before the setup).
    SharedView,
    /// The login password. Only while no admin can sign in.
    SharedLogin,
    Monitor(Monitor),
}

#[derive(Debug, Clone)]
pub struct Caller {
    pub who: Who,
    pub sight: Sight,
    /// Key of the session this request came with.
    pub session: Option<String>,
    /// That session was started from a monitor link's sign-in (short-lived).
    pub board: bool,
    /// The personal token this request came with ([`Right::Token`] only).
    pub token: Option<String>,
    pub setup_needed: bool,
    /// The view password opens the page.
    pub view_on: bool,
    /// Tell the browser to use HTTPS only: the set address is this one.
    hsts: bool,
    pub conn: Conn,
    /// There are no people at all yet.
    fresh: bool,
    /// A monitor link was presented that does not (any longer) exist.
    monitor_gone: bool,
    /// An unlock token was presented that is not valid (any longer).
    stale_unlock: bool,
}

/// How the request reached the hub.
#[derive(Debug, Clone)]
pub struct Conn {
    pub ip: IpAddr,
    /// `aiscouter-front` says that this is the client's address.
    pub front: bool,
    pub https: bool,
    /// Address the browser used, without the scheme.
    pub host: Option<String>,
    /// The page that signs people in. Its 401 must not open the browser's own
    /// password dialog.
    pub new_page: bool,
}

impl Conn {
    pub fn of(h: &HeaderMap, peer: Option<Peer>, trusted: &[Net4or6]) -> Conn {
        // Absent only in in-process tests.
        let peer = peer.unwrap_or(Peer { addr: SocketAddr::from(([0, 0, 0, 0], 0)), tls: false, front: false });
        let text = |n: &str| h.get(n).and_then(|v| v.to_str().ok());
        let mut c = Conn {
            ip: peer.addr.ip(),
            front: peer.front,
            https: peer.tls,
            host: text("host").filter(|h| settings::host_ok(h)).map(str::to_string),
            new_page: REQUEST_HEADERS.iter().any(|n| text(n) == Some("2")),
        };
        let trust = |ip: IpAddr| trusted.iter().any(|n| n.contains(ip));
        if !trust(c.ip) {
            return c;
        }
        // Only a configured proxy is believed, and of a chain only the part
        // that configured proxies wrote.
        c.https = c.https || text("x-forwarded-proto").is_some_and(|p| p.rsplit(',').next().unwrap_or("").trim().eq_ignore_ascii_case("https"));
        if let Some(h) = text("x-forwarded-host").map(|h| h.rsplit(',').next().unwrap_or("").trim()).filter(|h| settings::host_ok(h)) {
            c.host = Some(h.to_string());
        }
        for part in h.get_all("x-forwarded-for").iter().filter_map(|v| v.to_str().ok()).collect::<Vec<_>>().join(",").rsplit(',') {
            let Ok(ip) = part.trim().parse::<IpAddr>() else { break };
            c.ip = ip;
            if !trust(ip) {
                break;
            }
        }
        c
    }

    /// Passwords travel readable over a network. (`localhost` in the address
    /// bar counts as this machine, also through Docker's own network.)
    pub fn insecure(&self) -> bool {
        let local = self.host.as_deref().is_some_and(|h| {
            let name = if h.starts_with('[') { h.trim_start_matches('[').split(']').next().unwrap_or("") } else { h.split(':').next().unwrap_or("") };
            name.eq_ignore_ascii_case("localhost") || name.parse::<IpAddr>().is_ok_and(|i| i.is_loopback())
        });
        !self.https && !local && !self.ip.is_loopback()
    }

    fn cookie_name(&self, base: &str) -> String {
        // With HTTPS the prefix keeps other hosts and plain HTTP from planting one.
        if self.https { format!("__Host-{base}") } else { base.to_string() }
    }

    pub fn cookie(&self, h: &HeaderMap, base: &str) -> Option<String> {
        let name = self.cookie_name(base);
        h.get_all(header::COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|v| v.split(';'))
            .filter_map(|p| p.trim().split_once('='))
            .find(|(k, v)| *k == name && aiscouter_hub::token_shape(v))
            .map(|(_, v)| v.to_string())
    }

    /// `Set-Cookie` value; an empty `v` removes the cookie.
    pub fn set_cookie(&self, base: &str, v: &str, secs: i64) -> String {
        let secure = if self.https { "; Secure" } else { "" };
        format!("{}={v}; Path=/; Max-Age={}; HttpOnly; SameSite=Lax{secure}", self.cookie_name(base), if v.is_empty() { 0 } else { secs })
    }
}

pub const SESSION: &str = "aiscouter_session";
pub const DEVICE: &str = "aiscouter_device";
pub const MONITOR_HEADER: &str = "x-aiscouter-monitor";
pub const VIEW_AS_HEADER: &str = "x-aiscouter-view-as";

pub use aiscouter_hub::ranges::Net4or6;

impl Caller {
    pub fn person(&self) -> Option<&Person> {
        match &self.who {
            Who::Person(p) => Some(p),
            _ => None,
        }
    }

    /// Nobody who is known by name: gets no email addresses.
    /// (Before the first admin the view password shows what it always did.)
    pub fn is_guest(&self) -> bool {
        matches!(self.who, Who::Monitor(_)) || self.is_shared_viewer()
    }

    pub fn is_shared_viewer(&self) -> bool {
        matches!(self.who, Who::SharedView) && !self.setup_needed
    }

    /// The same request, made by nobody in particular.
    pub fn anonymous(&self) -> Caller {
        Caller { who: Who::Nobody, ..self.clone() }
    }

    pub fn is_admin(&self) -> bool {
        self.person().is_some_and(|p| p.admin)
    }

    /// For the audit log. The common login password has no name.
    pub fn actor(&self) -> Actor {
        self.person().map(|p| Actor { id: p.id.clone(), name: p.name.clone() }).unwrap_or_default()
    }

    /// Owner of the accounts this requester adds (`None` = shared). Only admins
    /// add shared ones, and do so unless they say otherwise; what a user adds
    /// is always theirs.
    pub fn owner(&self, scope: Option<Scope>) -> Result<Option<&str>, &'static str> {
        match (self.person(), scope) {
            (Some(p), Some(Scope::Own)) => Ok(Some(&p.id)),
            (Some(p), None) if !p.admin => Ok(Some(&p.id)),
            (Some(p), Some(Scope::Shared)) if !p.admin => Err("not_allowed"),
            // Shared, of a group; whether the requester manages it is checked with the group.
            (Some(_), Some(Scope::Group)) => Ok(None),
            (None, Some(Scope::Group)) => Err("not_allowed"),
            // The login password before the set-up is nobody in particular.
            (None, Some(Scope::Own)) => Err("not_allowed"),
            _ => Ok(None),
        }
    }

    /// The same question again, for a request that waited: whoever was signed
    /// out, suspended or lost access in the meantime sees nothing.
    pub fn look_again(&self, conn: &Connection) -> rusqlite::Result<Sight> {
        match &self.who {
            Who::Person(p) => {
                let alive: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE token = ?1 AND person_id = ?2)", [self.session.as_deref().unwrap_or(""), &p.id], |r| r.get(0))?;
                match people::find(conn, &p.id)?.filter(|_| alive) {
                    Some(p) => Sight::person(conn, &p),
                    None => Ok(Sight::nobody()),
                }
            }
            Who::SharedLogin if people::setup_needed(conn)? => Ok(self.sight.clone()),
            _ => Ok(Sight::nobody()),
        }
    }

    /// `Ok` = granted. This is the whole table of rights.
    fn may(&self, right: Right, cfg: &Config) -> Result<(), No> {
        use {Right as R, Who as W};
        match (right, &self.who) {
            (R::Health | R::Static | R::Public, _) => Ok(()),
            (R::Token, W::Person(_)) if self.token.is_some() => Ok(()),
            (R::Token, _) => Err(No::SignIn),
            // A personal token is good for its own routes only.
            (_, _) if self.token.is_some() => Err(No::Forbidden),
            (R::Page, W::Nobody) if self.view_on && cfg.view_password.is_some() => Err(No::AskPassword),
            (R::Page, _) => Ok(()),

            (R::Read, W::Person(_) | W::Preview { .. } | W::SharedView | W::SharedLogin | W::Monitor(_)) => Ok(()),
            (R::LoginConfig, W::Person(_) | W::SharedView | W::SharedLogin) => Ok(()),
            (R::Me, W::Person(_)) => Ok(()),
            (R::Manage | R::Login, W::Person(_) | W::SharedLogin) => Ok(()),
            (R::Operate | R::Admin, W::Person(p)) if p.admin => Ok(()),
            (R::Operate, W::SharedLogin) => Ok(()),
            (R::Unlock, _) if !self.setup_needed => Err(No::Absent),
            (R::Unlock, W::Monitor(_) | W::Preview { .. }) => Err(No::Forbidden),
            (R::Unlock, _) if self.monitor_gone => Err(No::MonitorGone),
            (R::Unlock, _) if cfg.login_password.is_none() => Err(No::NotConfigured),
            (R::Unlock, _) => Ok(()),

            (_, W::Preview { .. }) => Err(No::ReadOnly),
            (_, W::Nobody) if self.monitor_gone => Err(No::MonitorGone),
            (R::Read, W::Nobody) => Err(No::AskPassword),
            (R::LoginConfig, W::Nobody) if self.view_on => Err(No::ViewPassword),
            // Before there are people the login password is the only way in.
            (R::Manage | R::Login | R::Operate, W::Nobody | W::SharedView) if self.setup_needed && cfg.login_password.is_none() => Err(No::NotConfigured),
            (R::Manage | R::Login | R::Operate, W::Nobody | W::SharedView) if self.setup_needed && !self.conn.new_page => Err(No::Locked),
            (_, W::Nobody) => Err(No::SignIn),
            // A common password is nobody in particular.
            (_, W::SharedView) | (R::Me | R::Admin, W::SharedLogin) => Err(No::SignIn),
            _ => Err(No::Forbidden),
        }
    }

    fn refusal(&self, no: No, cfg: &Config) -> Response {
        match no {
            No::AskPassword if self.view_on && cfg.view_password.is_some() && !self.conn.new_page => (
                StatusCode::UNAUTHORIZED,
                // Realm kept from before the rename: browsers cache Basic credentials per
                // realm, so changing it would make everyone type the password again.
                [(header::WWW_AUTHENTICATE, "Basic realm=\"subwatch\"")],
                "unauthorized",
            )
                .into_response(),
            No::AskPassword | No::SignIn => refuse("signed_out"),
            No::MonitorGone => refuse("monitor_gone"),
            No::ViewPassword => json_err(StatusCode::FORBIDDEN, "view password required"),
            No::NotConfigured => json_code(StatusCode::FORBIDDEN, "not_configured", "no login password is configured (AISCOUTER_LOGIN_PASSWORD)"),
            No::Absent => refuse("not_found"),
            No::Locked if self.stale_unlock => locked("the unlock has expired; enter the login password again"),
            No::Locked if matches!(self.who, Who::SharedView) => locked("login password required (the view password only allows viewing)"),
            No::Locked => locked("login password required"),
            No::ReadOnly => refuse("read_only"),
            No::Forbidden => refuse("forbidden"),
        }
    }
}

enum No {
    /// 401, with the browser's password dialog for the present page.
    AskPassword,
    SignIn,
    MonitorGone,
    ViewPassword,
    NotConfigured,
    Absent,
    Locked,
    ReadOnly,
    Forbidden,
}

/// Status and English text of every code a [`Fail`] or a refusal carries.
pub fn refuse(code: &'static str) -> Response {
    use StatusCode as S;
    let (status, text) = match code {
        "signed_out" => (S::UNAUTHORIZED, "sign in first"),
        "monitor_gone" => (S::UNAUTHORIZED, "this monitor link was revoked"),
        "bad_credentials" => (S::UNAUTHORIZED, "the email or the password is not right"),
        "bad_password" => (S::FORBIDDEN, "the password is not correct"),
        "suspended" => (S::FORBIDDEN, "this person is suspended"),
        "read_only" => (S::FORBIDDEN, "this view is read-only"),
        "forbidden" | "not_allowed" => (S::FORBIDDEN, "not allowed"),
        "use_https" => (S::FORBIDDEN, "this hub has a certificate; use https"),
        "not_found" => (S::NOT_FOUND, "not found"),
        "too_many_changes" => (S::TOO_MANY_REQUESTS, "too many changes in a short time; try again later"),
        "invite_refused" => (S::CONFLICT, "an invite cannot be created for this address"),
        "too_many_requests" => (S::TOO_MANY_REQUESTS, "too many requests; try again later"),
        "board_session" => (S::FORBIDDEN, "not from a wall-screen session; sign in on your own device"),
        "too_many_tokens" => (S::CONFLICT, "there are as many personal tokens as allowed (5)"),
        "unknown_token" => (S::NOT_FOUND, "no such token"),
        "invalid_weeks" => (S::UNPROCESSABLE_ENTITY, "weeks has to be 4, 8 or 12"),
        "invalid_price" => (S::UNPROCESSABLE_ENTITY, "a price is an amount from 0 and a currency of three letters"),
        "invalid_minutes" => (S::UNPROCESSABLE_ENTITY, "minutes have to be between 1 and 1440"),
        "too_many_creations" => (S::TOO_MANY_REQUESTS, "too many accounts were added in a short time; try again later"),
        "unknown_account" => (S::NOT_FOUND, "unknown account"),
        "unknown_item" => (S::NOT_FOUND, "no such shared item"),
        "unknown_person" => (S::NOT_FOUND, "no such person"),
        "unknown_group" => (S::NOT_FOUND, "no such group"),
        "unknown_invite" => (S::NOT_FOUND, "no such invite"),
        "unknown_monitor" => (S::NOT_FOUND, "no such monitor link"),
        "unknown_channel" => (S::NOT_FOUND, "no such channel"),
        "unknown_session" => (S::NOT_FOUND, "no such session"),
        "link_gone" => (S::GONE, "the link has expired or was used"),
        "invite_groups_gone" => (S::GONE, "the invite has expired: who made it no longer manages any of its groups"),
        "no_groups" => (S::UNPROCESSABLE_ENTITY, "choose at least one group"),
        "email_taken" => (S::CONFLICT, "this address is already registered"),
        "already_invited" => (S::CONFLICT, "this address already has an open invite"),
        "name_taken" => (S::CONFLICT, "this name is already used"),
        "setup_done" => (S::CONFLICT, "there is an admin already"),
        "last_admin" => (S::CONFLICT, "the last admin has to stay"),
        "self" => (S::CONFLICT, "another admin has to do this"),
        "use_off" => (S::CONFLICT, "the mark is switched off for this item"),
        "use_at_max" => (S::CONFLICT, "the longest time is reached"),
        "not_in_use" => (S::CONFLICT, "there is no mark to change"),
        "not_waiting" => (S::CONFLICT, "the account is not waiting for a reset"),
        "share_all_off" => (S::FORBIDDEN, "sharing with everybody is switched off"),
        "login_active" => (S::CONFLICT, "a login of this account is in progress; finish or cancel it first"),
        "receiver_suspended" => (S::CONFLICT, "the new owner is suspended"),
        "receiver_limit" => (S::CONFLICT, "the new owner has as many accounts as allowed"),
        "own_limit" => (S::CONFLICT, "the limit of own accounts is reached"),
        "group_limit" => (S::CONFLICT, "the limit of accounts of this group is reached"),
        "group_has_accounts" => (S::CONFLICT, "the group still has accounts of its own; move or delete them first"),
        "not_member" => (S::CONFLICT, "only a member of the group can manage it"),
        "is_admin" => (S::CONFLICT, "an admin manages every group already"),
        "too_many" => (S::CONFLICT, "there are too many of these"),
        "no_url" => (S::CONFLICT, "the address of this channel has to be entered again"),
        "no_litellm_url" => (S::CONFLICT, "an admin has to set the address of LiteLLM first"),
        "no_smtp" => (S::CONFLICT, "no mail server is configured"),
        "too_many_sends" => (S::TOO_MANY_REQUESTS, "too many messages; try again later"),
        "too_many_accounts" => (S::INSUFFICIENT_STORAGE, "account limit reached (AISCOUTER_MAX_ACCOUNTS)"),
        "invalid_body" => (S::UNPROCESSABLE_ENTITY, "invalid body"),
        "invalid_slack_url" => (S::UNPROCESSABLE_ENTITY, "a Slack webhook looks like https://hooks.slack.com/services/T.../B.../..."),
        "invalid_teams_url" => (S::UNPROCESSABLE_ENTITY, "a Teams Workflows webhook is an https address under api.powerplatform.com or logic.azure.com with /workflows/, /triggers/ and sig="),
        "internal" | "no_random" => (S::INTERNAL_SERVER_ERROR, "internal error"),
        other => (S::UNPROCESSABLE_ENTITY, other),
    };
    json_code(status, code, text)
}

pub fn failed(e: Fail) -> Response {
    if let Fail::Db(e) = &e {
        eprintln!("internal error: {e}");
    }
    refuse(e.code())
}

pub async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, Response> {
    tokio::task::spawn_blocking(f).await.map_err(|e| internal(e).into_response())
}

/// Run a read in the database.
pub async fn read<T: Send + 'static>(st: &AppState, f: impl FnOnce(&Connection) -> Did<T> + Send + 'static) -> Result<T, Response> {
    let db = st.db.clone();
    blocking(move || f(&db.lock().unwrap_or_else(|e| e.into_inner()))).await?.map_err(failed)
}

/// Run a change in one transaction: all of it, or nothing. Whoever was
/// suspended, removed or demoted after the request came in changes nothing.
pub async fn act<T: Send + 'static>(st: &AppState, c: &Caller, f: impl FnOnce(&Connection, i64) -> Did<T> + Send + 'static) -> Result<T, Response> {
    act_then(st, c, f, |_| ()).await
}

/// `then` runs after the commit and before anybody else gets at the database:
/// what is kept in memory changes in the same order.
pub async fn act_then<T: Send + 'static>(st: &AppState, c: &Caller, f: impl FnOnce(&Connection, i64) -> Did<T> + Send + 'static, then: impl FnOnce(&T) + Send + 'static) -> Result<T, Response> {
    let (db, me) = (st.db.clone(), c.person().map(|p| (p.id.clone(), p.admin)));
    blocking(move || {
        let mut g = db.lock().unwrap_or_else(|e| e.into_inner());
        change(&mut g, |tx| {
            if let Some((id, admin)) = me {
                let p = people::find(tx, &id)?.filter(|p| p.active).ok_or("signed_out")?;
                if p.admin != admin {
                    return Err("forbidden".into());
                }
            }
            f(tx, now_ts())
        })
        .inspect(then)
    })
    .await?
    .map_err(failed)
}

/// Cross-site requests cannot carry the custom header without a CORS preflight,
/// and CORS is never enabled.
fn own_page(right: Right, req: &Request) -> Result<(), Response> {
    let write = req.method() != Method::GET && req.method() != Method::HEAD;
    if !write && matches!(right, Right::Public | Right::Page | Right::Read) {
        return Ok(());
    }
    let h = req.headers();
    let text = |n| h.get(n).and_then(|v| v.to_str().ok()).unwrap_or("");
    if !REQUEST_HEADERS.iter().any(|n| matches!(text(*n), "1" | "2")) {
        return Err(json_err(StatusCode::FORBIDDEN, "missing X-Aiscouter-Request header"));
    }
    if write && !text("content-type").trim_start().to_ascii_lowercase().starts_with("application/json") {
        return Err(json_err(StatusCode::FORBIDDEN, "content type must be application/json"));
    }
    Ok(())
}

async fn identify(st: &AppState, right: Right, h: &HeaderMap, peer: Option<Peer>, change: bool) -> Result<Caller, Response> {
    let conn = Conn::of(h, peer, &st.cfg.trusted_proxies);
    let text = |n: &str| h.get(n).and_then(|v| v.to_str().ok()).map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
    let (cookie, monitor, view_as) = (conn.cookie(h, SESSION), text(MONITOR_HEADER), text(VIEW_AS_HEADER));
    let gone = monitor.is_some();
    let (cfg, host, https) = (st.cfg.clone(), conn.host.clone(), conn.https);
    let (hsts, fresh, (who, sight, session, board, setup_needed, on)) = read(st, move |c| {
        let set = settings::load(c)?;
        // Browsers apply it to every port of a name, so only when an admin has
        // said that this name is served over HTTPS.
        let hsts = https && set.public_url.or_else(|| cfg.public_url.clone()).zip(host).is_some_and(|(u, h)| u.strip_prefix("https://").is_some_and(|u| u.eq_ignore_ascii_case(&h)));
        let (setup, on) = (people::setup_needed(c)?, set.shared_passwords);
        let found = (|| {
        let now = now_ts();
        let no = |w| Ok((w, Sight::nobody(), None, false, setup, on));
        if let Some(t) = monitor {
            return match people::monitor(c, &t, now)? {
                Some(m) => Ok((Who::Monitor(m.clone()), Sight::monitor(c, &m)?, None, false, setup, on)),
                None => no(Who::Nobody),
            };
        }
        let Some((p, s)) = cookie.map_or(Ok(None), |t| people::session(c, &t, now, change))? else { return no(Who::Nobody) };
        match view_as {
            None => Ok((Who::Person(p.clone()), Sight::person(c, &p)?, Some(s.key), s.board, setup, on)),
            Some(_) if !p.admin => Err("forbidden".into()),
            Some(id) => {
                let shown = people::get(c, &id)?;
                if !shown.active {
                    return Err("suspended".into());
                }
                Ok((Who::Preview { shown: shown.clone() }, Sight::preview(c, &shown)?, Some(s.key), s.board, setup, on))
            }
        }
        })();
        let fresh = setup && people::nobody(c)?;
        found.map(|f| (hsts, fresh, f))
    })
    .await?;
    let mut c = Caller { monitor_gone: gone && matches!(who, Who::Nobody), who, sight, session, board, token: None, setup_needed, view_on: on, hsts, fresh, conn, stale_unlock: false };
    if matches!(c.who, Who::Nobody) && !c.monitor_gone && (on || setup_needed) {
        shared_password(st, right, h, &mut c)?;
    }
    Ok(c)
}

/// Who a personal token belongs to. A token that is unknown, revoked or of
/// somebody suspended is nobody.
async fn identify_token(st: &AppState, h: &HeaderMap, peer: Option<Peer>) -> Result<Caller, Response> {
    let conn = Conn::of(h, peer, &st.cfg.trusted_proxies);
    let raw = h.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")).map(|v| v.trim().to_string()).unwrap_or_default();
    let (who, sight, token, setup_needed) = read(st, move |c| {
        let setup = people::setup_needed(c)?;
        Ok(match people::by_token(c, &raw, now_ts())? {
            Some((p, t)) => (Who::Person(p.clone()), Sight::person(c, &p)?, Some(t.id), setup),
            None => (Who::Nobody, Sight::nobody(), None, setup),
        })
    })
    .await?;
    Ok(Caller { who, sight, session: None, board: false, token, setup_needed, view_on: false, hsts: false, conn, fresh: false, monitor_gone: false, stale_unlock: false })
}

/// The passwords from the environment, as before there were people.
fn shared_password(st: &AppState, right: Right, h: &HeaderMap, c: &mut Caller) -> Result<(), Response> {
    let (ip, now) = (limiter::key(c.conn.ip), Instant::now());
    if h.contains_key(header::AUTHORIZATION) {
        if let Some(secs) = st.limiter.blocked(&ip, now) {
            return Err(too_many_attempts(secs));
        }
    }
    let cred = classify(h, &st.cfg);
    // Only a header that matches neither password is a failure. One that is
    // right takes nothing back: whoever knows the view password could go on
    // guessing others without end.
    if cred == Cred::Wrong && (st.cfg.view_password.is_some() || !matches!(right, Right::Page | Right::Read)) {
        st.limiter.fail(ip, now);
    }
    let token = unlock_token(h).filter(|_| c.setup_needed).map(|t| st.unlocks.check(t, now, false).is_some());
    c.stale_unlock = token == Some(false);
    let open = st.cfg.view_password.is_none() && c.fresh;
    c.who = match cred {
        // Worth nothing any more once there is an admin.
        Cred::Login if !c.setup_needed => return Ok(()),
        Cred::Login => Who::SharedLogin,
        // The token stands for the login password, but only where that is asked for.
        _ if token == Some(true) && !matches!(right, Right::Read | Right::Page) => Who::SharedLogin,
        Cred::View if c.view_on => Who::SharedView,
        _ if open => Who::SharedView,
        _ => return Ok(()),
    };
    c.sight = Sight::shared_password(matches!(c.who, Who::SharedLogin));
    Ok(())
}

pub async fn gate(State((st, right)): State<(AppState, Right)>, mut req: Request, next: Next) -> Response {
    if st.cfg.tls && !st.cfg.plain_http {
        if let Some(r) = plain_http(&st, right, &req) {
            return r;
        }
    }
    if right == Right::Health {
        return next.run(req).await;
    }
    let (headers, peer) = (req.headers().clone(), req.extensions().get::<ConnectInfo<Peer>>().map(|c| c.0));
    if right == Right::Static {
        st.reach.note(&st.cfg, &Conn::of(&headers, peer, &st.cfg.trusted_proxies), None);
        return next.run(req).await;
    }
    let program = match right {
        Right::Ingest => Some(authorize(&st.cfg.token, req.headers())),
        Right::Gateway => Some(match &st.cfg.gateway_token {
            Some(t) => authorize(t, req.headers()),
            None => Err(ApiError(StatusCode::FORBIDDEN, "web login gateway is disabled (AISCOUTER_GATEWAY_TOKEN not set)".into())),
        }),
        Right::Script => Some(match &st.cfg.admin_token {
            Some(t) => authorize(t, req.headers()),
            None => Err(ApiError(StatusCode::FORBIDDEN, "deleting accounts is disabled (AISCOUTER_ADMIN_TOKEN not set)".into())),
        }),
        _ => None,
    };
    match program {
        Some(Ok(())) => return next.run(req).await,
        Some(Err(e)) => return e.into_response(),
        None => {}
    }
    // A bearer token is no cookie: a browser never sends it on its own, so no
    // request header against other sites is needed here.
    if right != Right::Token {
        if let Err(r) = own_page(right, &req) {
            return r;
        }
    }
    let change = req.method() != Method::GET && req.method() != Method::HEAD;
    let found = if right == Right::Token { identify_token(&st, &headers, peer).await } else { identify(&st, right, &headers, peer, change).await };
    let c = match found {
        Ok(c) => c,
        Err(r) => return r,
    };
    let monitor = if let Who::Monitor(m) = &c.who { Some(m.id.as_str()) } else { None };
    st.reach.note(&st.cfg, &c.conn, c.session.as_deref().or(monitor));
    if let Err(no) = c.may(right, &st.cfg) {
        return c.refusal(no, &st.cfg);
    }
    if right == Right::Login {
        if let Some(why) = web_login_off(&st.cfg, c.setup_needed) {
            return json_err(StatusCode::FORBIDDEN, why);
        }
    }
    if matches!(right, Right::Manage | Right::Login | Right::Operate) && extends_unlock(req.method(), req.uri().path()) {
        if let Some(t) = unlock_token(req.headers()) {
            st.unlocks.check(t, Instant::now(), true);
        }
    }
    let hsts = c.hsts;
    req.extensions_mut().insert(c);
    let mut res = next.run(req).await;
    if hsts {
        res.headers_mut().insert(header::STRICT_TRANSPORT_SECURITY, HeaderValue::from_static("max-age=15552000"));
    }
    res
}

/// With a certificate nothing that could carry a password is taken over plain
/// HTTP: pages lead to HTTPS, the API refuses. The worker may go on as before
/// inside the container network.
///
/// "Inside" goes by address. With `network_mode: host`, macvlan or ipvlan the
/// hub's network is the LAN itself, so there every neighbour counts as inside:
/// the worker's routes answer them over plain HTTP too, and all that protects
/// those is their token. The compose file uses a network of its own.
fn plain_http(st: &AppState, right: Right, req: &Request) -> Option<Response> {
    let peer = req.extensions().get::<ConnectInfo<Peer>>().map(|c| c.0);
    let conn = Conn::of(req.headers(), peer, &st.cfg.trusted_proxies);
    // Whoever comes through `aiscouter-front` is a client, wherever they are.
    let near = !conn.front && (wire::is_private(conn.ip) || st.cfg.container_nets.iter().any(|n| n.contains(conn.ip)));
    let inside = near && st.cfg.gateway_ip != Some(conn.ip);
    match right {
        _ if conn.https => None,
        Right::Health => None,
        Right::Ingest | Right::Gateway if inside => None,
        Right::Page | Right::Static => {
            let to = format!("https://{}{}", conn.host?, req.uri().path_and_query().map_or("/", |p| p.as_str()));
            Some((StatusCode::TEMPORARY_REDIRECT, [(header::LOCATION, to)]).into_response())
        }
        _ => Some(refuse("use_https")),
    }
}

/// The default gateway in the text of `/proc/net/route` (Linux).
pub fn default_gateway(route: &str) -> Option<IpAddr> {
    route.lines().skip(1).find_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        (f.get(1) == Some(&"00000000")).then(|| f.get(2).and_then(|g| u32::from_str_radix(g, 16).ok()))?.map(|g| IpAddr::from(g.to_le_bytes())).filter(|g| !g.is_unspecified())
    })
}

/// The networks this machine is attached to, from the same text.
pub fn own_networks(route: &str) -> Vec<Net4or6> {
    let hex = |s: Option<&&str>| s.and_then(|g| u32::from_str_radix(g, 16).ok()).map(u32::to_le_bytes);
    route
        .lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let (to, via, mask) = (hex(f.get(1))?, hex(f.get(2))?, u32::from_be_bytes(hex(f.get(7))?));
            (via == [0; 4] && mask != 0).then(|| Net4or6 { ip: IpAddr::from(to), bits: mask.leading_ones() as u8 })
        })
        .collect()
}

/// Whether `ip` stands for many clients: the gateway of the container network
/// (Docker Desktop) or a neighbour in it (a proxy that is not configured).
/// Nothing is assumed about the range. An address outside of both can stand for
/// many as well; what was seen tells ([`crate::reach::Reach::told`]).
///
/// With `network_mode: host`, macvlan or ipvlan the neighbours are the real
/// clients of the LAN. This cannot be told from inside, so their addresses
/// count as shared there: the log says so, and address ranges are not offered.
pub fn many_behind(cfg: &Config, ip: IpAddr) -> bool {
    cfg.gateway_ip == Some(ip) || cfg.container_nets.iter().any(|n| n.contains(ip))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn networks_of_the_container_in_any_range() {
        // Docker can be given any range, also one that is not private.
        let t = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\tMTU\neth0\t00000000\t017100CB\t0003\t0\t0\t0\t00000000\t0\neth0\t007100CB\t00000000\t0001\t0\t0\t0\t00FFFFFF\t0\n";
        assert_eq!(default_gateway(t), Some("203.0.113.1".parse().unwrap()));
        assert_eq!(own_networks(t), [Net4or6::parse("203.0.113.0/24").unwrap()]);
        assert!(own_networks("").is_empty() && own_networks("Iface\nbroken line\n").is_empty());
        assert!(!wire::is_private("203.0.113.1".parse().unwrap()));
    }

    #[test]
    fn gateway_of_the_container_network() {
        let t = "Iface\tDestination\tGateway\tFlags\neth0\t00000000\t016433C6\t0003\neth0\t006433C6\t00000000\t0001\n";
        assert_eq!(default_gateway(t), Some("198.51.100.1".parse().unwrap()));
        assert_eq!(default_gateway("Iface\n"), None);
    }

    #[test]
    fn forwarded_headers_count_only_from_configured_proxies() {
        let trusted = [Net4or6::parse("10.0.0.0/8").unwrap(), Net4or6::parse("fd00::1").unwrap()];
        let of = |peer: &str, hs: &[(&'static str, &str)]| {
            let mut h = HeaderMap::new();
            for (k, v) in hs {
                h.append(*k, HeaderValue::from_str(v).unwrap());
            }
            let c = Conn::of(&h, Some(Peer { addr: SocketAddr::new(peer.parse().unwrap(), 1), tls: false, front: false }), &trusted);
            (c.ip.to_string(), c.https, c.host.clone().unwrap_or_default(), c.insecure())
        };
        let fw = [("host", "10.0.0.9:8080"), ("x-forwarded-for", "1.1.1.1, 203.0.113.7, 10.0.0.2"), ("x-forwarded-proto", "https"), ("x-forwarded-host", "hub.example.com")];
        assert_eq!(of("10.0.0.1", &fw), ("203.0.113.7".into(), true, "hub.example.com".into(), false), "1.1.1.1 was written by the client");
        assert_eq!(of("192.0.2.1", &fw), ("192.0.2.1".into(), false, "10.0.0.9:8080".into(), true), "not a proxy of ours");
        assert!(of("::ffff:10.0.0.1", &fw).1);
        assert!(!of("198.51.100.1", &[("host", "localhost:8080")]).3, "through Docker, on the same machine");
        assert!(!of("127.0.0.1", &[("host", "hub")]).3);
        assert!(of("192.0.2.1", &[("host", "localhost.evil.test")]).3);
        for (n, ip, want) in [("10.0.0.0/8", "10.255.0.1", true), ("10.0.0.0/9", "10.255.0.1", false), ("0.0.0.0/0", "8.8.8.8", true), ("::/0", "8.8.8.8", false), ("fd00::/8", "fd12::1", true)] {
            assert_eq!(Net4or6::parse(n).unwrap().contains(ip.parse().unwrap()), want, "{n} {ip}");
        }
        assert!(Net4or6::parse("10.0.0.0/33").is_none() && Net4or6::parse("proxy").is_none());
    }
}
