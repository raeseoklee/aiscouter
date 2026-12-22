//! Signing in, people, groups, sharing, monitor links, "in use", settings and
//! the audit log.

use crate::gate::{act, blocking, failed, read, refuse, Caller, Who, DEVICE, SESSION};
use crate::*;
use aiscouter_hub::access::{strip_emails, Sight};
use aiscouter_hub::people::{self, Link, Person, ACCOUNT};
use aiscouter_hub::settings::{self, Lang, Settings, Smtp, Times};
use aiscouter_hub::{alerts, audit, inuse, password, share, Did, Fail};
use axum::Extension;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

pub type Reply = Result<Response, Response>;

pub fn body<T: DeserializeOwned>(b: &Bytes) -> Result<T, Response> {
    serde_json::from_slice(b).map_err(|_| refuse("invalid_body"))
}

pub fn ok(v: Value) -> Reply {
    Ok(Json(v).into_response())
}

pub fn done() -> Reply {
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// Keeps "absent" (`None`) apart from `null` (`Some(None)`).
pub fn given<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
    Option::deserialize(d).map(Some)
}

// ---- signing in ------------------------------------------------------------

/// Hash or verify: a few at a time, each takes memory and a moment.
pub(crate) async fn slow<T: Send + 'static>(st: &AppState, f: impl FnOnce() -> T + Send + 'static) -> Result<T, Response> {
    let _permit = st.hashing.clone().acquire_owned().await.map_err(|e| internal(e).into_response())?;
    blocking(f).await
}

fn cookies(mut r: Response, list: &[String]) -> Response {
    for c in list {
        if let Ok(v) = HeaderValue::from_str(c) {
            r.headers_mut().append(header::SET_COOKIE, v);
        }
    }
    r
}

fn agent(h: &HeaderMap) -> String {
    h.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or("").to_string()
}

fn me_json(p: &Person) -> Value {
    json!({ "id": p.id, "email": p.email, "name": p.name, "role": p.role(), "mail_copies": p.mail_notices })
}

/// Sign `p` in on this browser: a new session, and the old one ends. `board`:
/// signed in on a wall screen through a monitor link, so the session is short.
fn enter(c: &Connection, at: &Caller, h: &HeaderMap, p: &Person, board: bool, now: i64) -> Did<Vec<String>> {
    if let Some(old) = at.conn.cookie(h, SESSION) {
        people::end_session(c, &old)?;
    }
    let t = people::start_session(c, &p.id, &at.conn.ip.to_string(), &agent(h), board, now)?;
    let mut out = vec![at.conn.set_cookie(SESSION, &t, if board { people::BOARD_LIFE } else { people::SESSION_LIFE })];
    let known = match at.conn.cookie(h, DEVICE) {
        Some(d) => people::knows_device(c, &d, &p.email, now)?,
        None => false,
    };
    if !known {
        out.push(at.conn.set_cookie(DEVICE, &people::remember_device(c, &p.id, now)?, people::DEVICE_LIFE));
    }
    Ok(out)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SignIn {
    email: String,
    password: String,
    /// Signed in from a monitor link on a wall screen.
    #[serde(default)]
    board: bool,
}

pub async fn sign_in(State(st): State<AppState>, Extension(c): Extension<Caller>, h: HeaderMap, b: Bytes) -> Reply {
    let b: SignIn = body(&b)?;
    // An impossible address is treated like an unknown one.
    let email = people::clean_email(&b.email).unwrap_or_default();
    let (e, device) = (email.clone(), c.conn.cookie(&h, DEVICE));
    let dev = device.clone();
    let (known, person, stored) = read(&st, move |c| {
        let known = match dev {
            Some(d) => people::knows_device(c, &d, &e, now_ts())?,
            None => false,
        };
        let p = people::by_email(c, &e)?;
        let hash = p.as_ref().map_or(Ok(None), |p| people::password_of(c, &p.id))?;
        Ok((known, p, hash))
    })
    .await?;
    // A browser that signed in as this person before counts for itself.
    // Everybody else counts by address and by account.
    let now = Instant::now();
    let (key, address) = match device.filter(|_| known) {
        Some(d) => (format!("d:{}", aiscouter_hub::token_hash(&d)), None),
        None => (format!("a:{}", hex(&sha256(email.as_bytes()))), Some(limiter::key(c.conn.ip))),
    };
    if let Some(secs) = st.signins.blocked(&key, now).max(address.and_then(|a| st.limiter.blocked(&a, now))) {
        return Err(too_many_attempts(secs));
    }
    st.signins.fail(key.clone(), now);
    if let Some(a) = address {
        st.limiter.fail(a, now);
    }
    let (pw, board) = (b.password, b.board);
    let right = slow(&st, move || password::verify(&pw, stored.as_deref())).await?;
    let ip = c.conn.ip.to_string();
    // An address that is everybody's names no culprit: say so.
    let shared = if st.reach.shared(&st.cfg, &c.conn) { "shared" } else { "" };
    let Some(p) = person.filter(|_| right) else {
        // What was typed is not written down: it may be a password.
        let who = read(&st, move |c| Ok(people::by_email(c, &email)?.map(|p| p.name).unwrap_or_default())).await?;
        act(&st, &c.anonymous(), move |c, now| Ok(audit::add(c, now, &Default::default(), "signin", "signin_failed", &[&who, &ip, shared])?)).await?;
        return Err(refuse("bad_credentials"));
    };
    if let Some(a) = address {
        st.limiter.undo(&a);
    }
    st.signins.undo(&key);
    if !p.active {
        act(&st, &c.anonymous(), move |c, now| Ok(audit::add(c, now, &Default::default(), "signin", "signin_failed", &[&p.name, &ip, shared])?)).await?;
        return Err(refuse("suspended"));
    }
    st.signins.ok(&key);
    let (at, me) = (c.clone(), p.clone());
    let set = act(&st, &c.anonymous(), move |c, now| {
        // Suspended or given another password in this very moment.
        let p = people::get(c, &p.id)?;
        if !p.active {
            return Err("suspended".into());
        }
        audit::add(c, now, &audit::Actor { id: p.id.clone(), name: p.name.clone() }, "signin", if board { "signin_board" } else { "signin" }, &[])?;
        enter(c, &at, &h, &p, board, now)
    })
    .await?;
    Ok(cookies(Json(json!({ "person": me_json(&me) })).into_response(), &set))
}

pub async fn sign_out(State(st): State<AppState>, Extension(c): Extension<Caller>, h: HeaderMap) -> Reply {
    if let Some(t) = c.conn.cookie(&h, SESSION) {
        act(&st, &c.anonymous(), move |c, _| Ok(people::end_session(c, &t)?)).await?;
    }
    Ok(cookies(StatusCode::NO_CONTENT.into_response(), &[c.conn.set_cookie(SESSION, "", 0)]))
}

/// Who is asking, and what the page needs to know before anything else.
pub async fn me(State(st): State<AppState>, Extension(c): Extension<Caller>) -> Reply {
    let shown = match &c.who {
        Who::Person(p) | Who::Preview { shown: p, .. } => Some(p.clone()),
        _ => None,
    };
    let (p, live) = (shown.clone(), c.person().is_some());
    let (set, unread, own, teams) = read(&st, move |c| {
        let unread = match p.as_ref().filter(|_| live) {
            Some(p) => alerts::notices(c, p, None, i64::MAX)?.iter().filter(|n| !n.read).count(),
            None => 0,
        };
        // Groups managed: admins have the console instead.
        let teams = match p.as_ref().filter(|p| live && !p.admin && p.active) {
            Some(p) => people::managed_by(c, &p.id)?,
            None => vec![],
        };
        let own = p.map_or(Ok(0), |p| own_accounts(c, &p.id).map(|l| l.len()))?;
        Ok((settings::load(c)?, unread, own, teams))
    })
    .await?;
    let access = match &c.who {
        Who::Nobody => "none",
        Who::Person(_) => "person",
        Who::Preview { .. } => "preview",
        Who::SharedView => "shared_view",
        Who::SharedLogin => "shared_login",
        Who::Monitor(_) => "monitor",
    };
    let live = c.person();
    ok(json!({
        "access": access,
        "person": shown.as_ref().map(me_json),
        "monitor": if let Who::Monitor(m) = &c.who { json!({ "name": strip_emails(&m.name) }) } else { Value::Null },
        "setup_needed": c.setup_needed,
        "setup_possible": c.setup_needed && st.cfg.login_password.is_some(),
        "shared_passwords": c.view_on,
        "unread": unread,
        "own_accounts": own,
        "own_account_limit": set.own_limit,
        "manages": teams.iter().map(|(id, name)| json!({ "id": id, "name": name })).collect::<Vec<_>>(),
        "board_session": c.board,
        "mail": set.smtp.is_some(),
        "https": c.conn.https,
        "insecure": c.conn.insecure(),
        // Once per admin, until it is put away.
        "show_http_hint": c.conn.insecure() && live.is_some_and(|p| p.admin && !p.http_hint_seen),
        "password_min": password::MIN_CHARS,
        "page_build": page_build(),
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Setup {
    login_password: String,
    email: String,
    name: String,
    password: String,
    /// Whether the view password goes on opening the page for those who have
    /// it, read-only.
    #[serde(default = "yes")]
    keep_view_password: bool,
}

fn yes() -> bool {
    true
}

/// The first admin, created by whoever knows the login password of `.env`.
pub async fn setup(State(st): State<AppState>, Extension(c): Extension<Caller>, h: HeaderMap, b: Bytes) -> Reply {
    let b: Setup = body(&b)?;
    if !c.setup_needed {
        return Err(refuse("setup_done"));
    }
    if st.cfg.login_password.is_none() {
        return Err(json_code(StatusCode::FORBIDDEN, "not_configured", "set AISCOUTER_LOGIN_PASSWORD to set up the first admin"));
    }
    guess_login_password(&st, c.conn.ip, &b.login_password)?;
    let (email, name) = (people::clean_email(&b.email).map_err(failed)?, people::clean_name(&b.name).map_err(failed)?);
    let hash = slow(&st, move || password::hash(&b.password)).await?.map_err(failed)?;
    let at = c.clone();
    let (p, set) = act(&st, &c.anonymous(), move |c, now| {
        let p = people::setup(c, &email, &name, &hash, now)?;
        audit::add(c, now, &audit::Actor { id: p.id.clone(), name: p.name.clone() }, "perm", "setup", &[])?;
        settings::set(c, "shared_passwords", &b.keep_view_password)?;
        let set = enter(c, &at, &h, &p, false, now)?;
        Ok((p, set))
    })
    .await?;
    eprintln!("aiscouter-hub: the first admin was set up");
    Ok(cookies((StatusCode::CREATED, Json(json!({ "person": me_json(&p) }))).into_response(), &set))
}

// ---- one-time links --------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Token {
    token: String,
}

fn gone(by: Option<String>) -> Response {
    (StatusCode::GONE, Json(json!({ "error": "the link has expired or was used", "code": "link_gone", "by": by }))).into_response()
}

pub async fn invite_open(State(st): State<AppState>, b: Bytes) -> Reply {
    let b: Token = body(&b)?;
    let l = read(&st, move |c| {
        let l = match people::open_link(c, &b.token, true, now_ts())? {
            Ok(l) => l,
            Err(by) => return Ok(Err(by)),
        };
        // Made by a manager who no longer manages any of its groups: 410 invite_groups_gone.
        let keep = people::invite_groups(c, &l)?;
        let groups: Vec<_> = people::groups(c)?.into_iter().filter(|g| keep.contains(&g.id)).collect();
        let items: HashSet<_> = groups.iter().flat_map(|g| g.items.iter().map(|x| &x.1).chain(&g.owned)).collect();
        let n = items.len();
        Ok(Ok(json!({ "email": l.email, "by": l.made_by_name, "role": if l.admin { "admin" } else { "user" }, "expires_at": fmt_ts(l.expires_at),
            "groups": groups.iter().map(|g| &g.name).collect::<Vec<_>>(), "shared_accounts": n })))
    })
    .await?;
    l.map_or_else(|by| Err(gone(by)), ok)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Join {
    token: String,
    name: String,
    password: String,
}

pub async fn invite_accept(State(st): State<AppState>, Extension(c): Extension<Caller>, h: HeaderMap, b: Bytes) -> Reply {
    let b: Join = body(&b)?;
    let name = people::clean_name(&b.name).map_err(failed)?;
    password::check_rules(&b.password).map_err(failed)?;
    // Nobody makes the hub hash without a link that works.
    let t = b.token.clone();
    read(&st, move |c| Ok(people::open_link(c, &t, true, now_ts())?)).await?.map_err(gone)?;
    let hash = slow(&st, move || password::hash(&b.password)).await?.map_err(failed)?;
    let at = c.clone();
    let (p, set) = act(&st, &c.anonymous(), move |c, now| {
        let p = people::join(c, &b.token, &name, &hash, now)?;
        let me = audit::Actor { id: p.id.clone(), name: p.name.clone() };
        audit::add(c, now, &me, "signin", "join", &[])?;
        // One entry per group the invite put the person into, in that group's log.
        for g in people::groups(c)?.iter().filter(|g| g.people.contains(&p.id)) {
            audit::add_for(c, now, &me, "perm", "invite_join", &[&g.name, &p.name], Some(&g.id))?;
        }
        let set = enter(c, &at, &h, &p, false, now)?;
        Ok((p, set))
    })
    .await?;
    Ok(cookies((StatusCode::CREATED, Json(json!({ "person": me_json(&p) }))).into_response(), &set))
}

pub async fn reset_open(State(st): State<AppState>, b: Bytes) -> Reply {
    let b: Token = body(&b)?;
    let l = read(&st, move |c| {
        Ok(match people::open_link(c, &b.token, false, now_ts())? {
            Ok(l) => Ok(json!({ "email": l.email, "name": people::find(c, l.person_id.as_deref().unwrap_or(""))?.map(|p| p.name), "expires_at": fmt_ts(l.expires_at) })),
            Err(by) => Err(by),
        })
    })
    .await?;
    l.map_or_else(|by| Err(gone(by)), ok)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reset {
    token: String,
    password: String,
}

/// Sets the password; the person signs in with it afterwards.
pub async fn reset_accept(State(st): State<AppState>, Extension(c): Extension<Caller>, b: Bytes) -> Reply {
    let b: Reset = body(&b)?;
    password::check_rules(&b.password).map_err(failed)?;
    let t = b.token.clone();
    read(&st, move |c| Ok(people::open_link(c, &t, false, now_ts())?)).await?.map_err(gone)?;
    let hash = slow(&st, move || password::hash(&b.password)).await?.map_err(failed)?;
    let p = act(&st, &c.anonymous(), move |c, now| {
        let p = people::reset_password(c, &b.token, &hash, now)?;
        audit::add(c, now, &audit::Actor { id: p.id.clone(), name: p.name.clone() }, "signin", "password_reset", &[])?;
        Ok(p)
    })
    .await?;
    // Whatever others tried before: the person can sign in now.
    st.signins.ok(&format!("a:{}", hex(&sha256(p.email.as_bytes()))));
    done()
}

// ---- about oneself ---------------------------------------------------------

pub(crate) fn myself(c: &Caller) -> Result<Person, Response> {
    c.person().cloned().ok_or_else(|| refuse("signed_out"))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    name: Option<String>,
    mail_copies: Option<bool>,
    http_hint_seen: Option<bool>,
}

pub async fn me_change(State(st): State<AppState>, Extension(c): Extension<Caller>, b: Bytes) -> Reply {
    let (b, p): (Profile, _) = (body(&b)?, myself(&c)?);
    let name = b.name.as_deref().map(people::clean_name).transpose().map_err(failed)?;
    let p = act(&st, &c, move |c, _| {
        if let Some(n) = &name {
            people::set_name(c, &p.id, n)?;
        }
        if let Some(on) = b.mail_copies {
            people::set_mail_notices(c, &p.id, on)?;
        }
        if b.http_hint_seen == Some(true) {
            people::dismiss_http_hint(c, &p.id)?;
        }
        people::get(c, &p.id)
    })
    .await?;
    ok(json!({ "person": me_json(&p) }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewPassword {
    old: String,
    new: String,
}

/// Other sessions end; this one continues under a new token.
pub async fn me_password(State(st): State<AppState>, Extension(c): Extension<Caller>, h: HeaderMap, b: Bytes) -> Reply {
    let (b, p): (NewPassword, _) = (body(&b)?, myself(&c)?);
    password::check_rules(&b.new).map_err(failed)?;
    let (key, now) = (format!("p:{}", p.id), Instant::now());
    if let Some(secs) = st.signins.blocked(&key, now) {
        return Err(too_many_attempts(secs));
    }
    st.signins.fail(key.clone(), now);
    let id = p.id.clone();
    let stored = read(&st, move |c| Ok(people::password_of(c, &id)?)).await?;
    let hash = slow(&st, move || if password::verify(&b.old, stored.as_deref()) { password::hash(&b.new) } else { Err(Fail::Code("bad_password")) }).await?.map_err(failed)?;
    st.signins.ok(&key);
    let at = c.clone();
    let set = act(&st, &c, move |c, now| {
        people::set_password(c, &p.id, &hash, None)?;
        audit::add(c, now, &at.actor(), "signin", "password", &[])?;
        enter(c, &at, &h, &p, false, now)
    })
    .await?;
    Ok(cookies(StatusCode::NO_CONTENT.into_response(), &set))
}

pub async fn me_sessions(State(st): State<AppState>, Extension(c): Extension<Caller>) -> Reply {
    let p = myself(&c)?;
    let list = read(&st, move |c| Ok(people::sessions_of(c, &p.id, now_ts())?)).await?;
    let list: Vec<_> = list
        .iter()
        .map(|s| json!({ "id": s.id, "current": c.session.as_ref() == Some(&s.key), "created_at": fmt_ts(s.created_at), "used_at": fmt_ts(s.used_at), "ip": s.ip, "agent": s.agent, "board": s.board }))
        .collect();
    ok(json!({ "sessions": list }))
}

pub async fn me_session_end(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>) -> Reply {
    let p = myself(&c)?;
    act(&st, &c, move |c, _| if people::end_session_id(c, &p.id, &id)? { Ok(()) } else { Err("unknown_session".into()) }).await?;
    done()
}

// ---- people (admins) -------------------------------------------------------

pub(crate) fn person_json(p: &Person) -> Value {
    json!({ "id": p.id, "email": p.email, "name": p.name, "role": p.role(), "state": p.state(), "has_password": p.has_password,
            "created_at": fmt_ts(p.created_at), "last_seen_at": p.last_seen_at.map(fmt_ts) })
}

/// Why an admin cannot demote, suspend or delete this person.
fn locked_by(all: &[Person], p: &Person, me: &Person) -> Option<&'static str> {
    let works = |p: &&Person| p.admin && p.active && p.has_password;
    if works(&p) && all.iter().filter(works).count() < 2 {
        Some("last_admin")
    } else if p.id == me.id {
        Some("self")
    } else {
        None
    }
}

fn own_accounts(c: &Connection, id: &str) -> rusqlite::Result<Vec<registry::Managed>> {
    registry::owned(c, id)
}

fn visible_shared(c: &Connection, p: &Person) -> rusqlite::Result<Vec<registry::Managed>> {
    // Also for somebody who is suspended: what they would see.
    let sight = Sight::person(c, &Person { active: true, ..p.clone() })?;
    Ok(registry::living(c)?.into_iter().filter(|m| m.owner.is_none() && sight.sees(m)).collect())
}

pub(crate) fn invite_json(l: &Link) -> Value {
    json!({ "id": l.id, "email": l.email, "role": if l.admin { "admin" } else { "user" }, "groups": l.groups, "by": l.made_by_name, "by_id": l.made_by,
            "created_at": fmt_ts(l.created_at), "expires_at": fmt_ts(l.expires_at), "expired": l.expires_at <= now_ts() })
}

pub async fn list(State(st): State<AppState>, Extension(c): Extension<Caller>) -> Reply {
    let me = myself(&c)?;
    ok(read(&st, move |c| {
        let (all, groups) = (people::all(c)?, people::groups(c)?);
        let mut out = vec![];
        for p in &all {
            let mut v = person_json(p);
            v["groups"] = json!(groups.iter().filter(|g| g.people.contains(&p.id)).map(|g| &g.id).collect::<Vec<_>>());
            v["manages"] = json!(groups.iter().filter(|g| g.managers.contains(&p.id) && g.people.contains(&p.id)).map(|g| &g.id).collect::<Vec<_>>());
            v["shared_accounts"] = json!(visible_shared(c, p)?.len());
            v["own_accounts"] = json!(own_accounts(c, &p.id)?.len());
            v["locked"] = json!(locked_by(&all, p, &me));
            out.push(v);
        }
        Ok(json!({ "people": out, "invites": people::invites(c)?.iter().map(invite_json).collect::<Vec<_>>() }))
    })
    .await?)
}

pub async fn one(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>) -> Reply {
    let me = myself(&c)?;
    ok(read(&st, move |c| {
        let p = people::get(c, &id)?;
        let why = people::reasons(c, &id, ACCOUNT)?;
        let mut v = person_json(&p);
        v["locked"] = json!(locked_by(&people::all(c)?, &p, &me));
        let groups = people::groups(c)?;
        v["groups"] = json!(groups.iter().filter(|g| g.people.contains(&id)).map(|g| &g.id).collect::<Vec<_>>());
        v["manages"] = json!(groups.iter().filter(|g| g.managers.contains(&id) && g.people.contains(&id)).map(|g| &g.id).collect::<Vec<_>>());
        v["shared"] = visible_shared(c, &p)?.iter().map(|m| json!({ "account_id": m.account_id, "provider": m.provider, "label": m.label, "why": why_json(why.get(&m.account_id)) })).collect();
        v["own"] = own_accounts(c, &id)?.iter().map(|m| json!({ "account_id": m.account_id, "provider": m.provider, "label": m.label, "enabled": m.enabled })).collect();
        // That notices are on, not where they go.
        let plan = alerts::plan(c, &id)?;
        v["notices"] = json!({ "action": plan.action.on, "usage": plan.usage.on });
        Ok(v)
    })
    .await?)
}

fn why_json(r: Option<&people::Reasons>) -> Value {
    r.into_iter().flatten().map(|x| match x { Some((id, name)) => json!({ "group_id": id, "group": name }), None => json!({ "direct": true }) }).collect()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PersonChange {
    role: String,
}

/// Not on oneself: a slip must not lock the last hand out.
fn not_self(c: &Caller, id: &str) -> Result<(), Response> {
    if c.person().is_some_and(|p| p.id == id) { Err(refuse("self")) } else { Ok(()) }
}

pub async fn change_role(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>, b: Bytes) -> Reply {
    let b: PersonChange = body(&b)?;
    let admin = people::parse_role(&b.role).map_err(failed)?;
    not_self(&c, &id)?;
    let by = c.actor();
    let p = act(&st, &c, move |c, now| {
        let p = people::get(c, &id)?;
        if p.admin != admin {
            people::set_role(c, &id, admin)?;
            audit::add(c, now, &by, "perm", "role", &[&p.name, &b.role])?;
        }
        people::get(c, &id)
    })
    .await?;
    ok(person_json(&p))
}

async fn set_active(st: &AppState, c: &Caller, id: String, on: bool) -> Reply {
    not_self(c, &id)?;
    let by = c.actor();
    let (p, own) = act(st, c, move |c, now| {
        let p = people::get(c, &id)?;
        if p.active != on {
            people::set_active(c, &id, on)?;
            audit::add(c, now, &by, "perm", if on { "resume" } else { "suspend" }, &[&p.name])?;
        }
        Ok((people::get(c, &id)?, own_accounts(c, &id)?))
    })
    .await?;
    if !on {
        own.iter().for_each(|m| st.login.cancel_account(&m.account_id, Instant::now()));
    }
    st.collector.wake();
    ok(person_json(&p))
}

pub async fn suspend(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>) -> Reply {
    set_active(&st, &c, id, false).await
}

pub async fn resume(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>) -> Reply {
    set_active(&st, &c, id, true).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Remove {
    keep_history: bool,
}

pub async fn remove(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>, b: Bytes) -> Reply {
    let b: Remove = body(&b)?;
    not_self(&c, &id)?;
    let by = c.actor();
    let own = act(&st, &c, move |c, now| {
        let p = people::get(c, &id)?;
        let own = people::remove(c, &id, b.keep_history, now)?;
        audit::add(c, now, &by, "perm", "person_delete", &[&p.name, &own.len().to_string()])?;
        Ok(own)
    })
    .await?;
    for a in &own {
        manage::after_delete(&st, a, b.keep_history);
    }
    ok(json!({ "deleted_accounts": own.len() }))
}

// ---- invites and reset links -----------------------------------------------

/// Address of the page as the admin who asks reaches it, unless one is set.
pub(crate) fn base_url(st: &AppState, set: &Settings, c: &Caller) -> Option<String> {
    set.public_url.clone().or_else(|| st.cfg.public_url.clone()).or_else(|| Some(format!("{}://{}", if c.conn.https { "https" } else { "http" }, c.conn.host.as_ref()?)))
}

/// The part after `#` never reaches a server, so it is in no proxy's log.
pub(crate) fn link_json(base: Option<&str>, page: &str, token: &str) -> Value {
    let path = format!("/{page}#{token}");
    json!({ "token": token, "path": path, "url": base.map(|b| format!("{b}{path}")) })
}

/// Mail a link right away: it is not stored, so it cannot wait in the outbox.
pub(crate) async fn mail_link(st: &AppState, c: &Caller, set: &Settings, to: &str, link: &Value, invite: bool) -> Value {
    let (Some(smtp), Some(url)) = (set.smtp.clone(), link["url"].as_str()) else { return json!({ "sent": false, "error": "no_smtp" }) };
    let key = format!("links:{}", c.actor().id);
    if !st.sends.allow(&key, notify::LINKS_PER_HOUR, Instant::now()) {
        return json!({ "sent": false, "error": "too_many_sends" });
    }
    let by = strip_emails(&c.actor().name);
    let (subject, text): (String, String) = match (set.lang, invite) {
        (Lang::Ko, true) => ("aiscouter 초대".to_string(), format!("{by}님이 aiscouter에 초대했습니다.\n아래 링크를 열어 이름과 비밀번호를 정하면 바로 시작합니다.\n\n{url}\n\n링크는 7일 동안 한 번만 쓸 수 있습니다.")),
        (Lang::En, true) => ("You are invited to aiscouter".into(), format!("{by} invited you to aiscouter.\nOpen this link to choose a name and a password:\n\n{url}\n\nThe link works once and for 7 days.")),
        (Lang::Ko, false) => ("aiscouter 비밀번호 재설정".into(), format!("아래 링크에서 새 비밀번호를 정하세요.\n\n{url}\n\n링크는 24시간 동안 한 번만 쓸 수 있습니다. 요청한 적이 없다면 관리자에게 알려 주세요.")),
        (Lang::En, false) => ("aiscouter password reset".into(), format!("Choose a new password here:\n\n{url}\n\nThe link works once and for 24 hours. If you did not ask for it, tell an admin.")),
    };
    match notify::send_mail(st, smtp, to.to_string(), subject, text.into()).await {
        Ok(()) => json!({ "sent": true }),
        Err(t) => json!({ "sent": false, "error": t.what, "smtp_code": t.code }),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Invite {
    email: String,
    role: String,
    #[serde(default)]
    groups: Vec<String>,
    #[serde(default)]
    send_mail: bool,
}

/// The answer about a new invite link; `names`: the groups it puts into.
pub(crate) async fn invited(st: &AppState, c: &Caller, l: Link, token: String, send: bool, set: &Settings, names: Vec<String>) -> Reply {
    let link = link_json(base_url(st, set, c).as_deref(), "invite", &token);
    let mail = if send { mail_link(st, c, set, &l.email, &link, true).await } else { Value::Null };
    let mut v = invite_json(&l);
    v["group_names"] = json!(names);
    Ok((StatusCode::CREATED, Json(json!({ "invite": v, "link": link, "mail": mail }))).into_response())
}

pub(crate) async fn load_settings(st: &AppState) -> Result<Settings, Response> {
    read(st, |c| Ok(settings::load(c)?)).await
}

pub async fn invite(State(st): State<AppState>, Extension(c): Extension<Caller>, b: Bytes) -> Reply {
    let (b, me): (Invite, _) = (body(&b)?, myself(&c)?);
    let (email, admin) = (people::clean_email(&b.email).map_err(failed)?, people::parse_role(&b.role).map_err(failed)?);
    let set = load_settings(&st).await?;
    if b.send_mail && set.smtp.is_none() {
        return Err(refuse("no_smtp"));
    }
    let by = c.actor();
    let (l, t, names) = act(&st, &c, move |c, now| {
        let (l, t) = people::invite(c, &me, &email, admin, &b.groups, now)?;
        audit::add(c, now, &by, "perm", "invite", &[&email])?;
        let names = l.groups.iter().map(|g| people::group_name(c, g)).collect::<Did<Vec<String>>>()?;
        Ok((l, t, names))
    })
    .await?;
    invited(&st, &c, l, t, b.send_mail, &set, names).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SendMail {
    #[serde(default)]
    send_mail: bool,
}

pub async fn invite_renew(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>, b: Bytes) -> Reply {
    let (b, me): (SendMail, _) = (body(&b)?, myself(&c)?);
    let set = load_settings(&st).await?;
    if b.send_mail && set.smtp.is_none() {
        return Err(refuse("no_smtp"));
    }
    let by = c.actor();
    let (l, t, names) = act(&st, &c, move |c, now| {
        let (l, t) = people::renew_invite(c, &me, &id, now)?;
        audit::add(c, now, &by, "perm", "invite_renew", &[&l.email])?;
        let names = l.groups.iter().filter_map(|g| people::group_name(c, g).ok()).collect::<Vec<String>>();
        Ok((l, t, names))
    })
    .await?;
    invited(&st, &c, l, t, b.send_mail, &set, names).await
}

pub async fn invite_drop(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>) -> Reply {
    let by = c.actor();
    act(&st, &c, move |c, now| {
        let l = people::drop_invite(c, &id)?;
        Ok(audit::add(c, now, &by, "perm", "invite_cancel", &[&l.email])?)
    })
    .await?;
    done()
}

pub async fn reset_link(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>, b: Bytes) -> Reply {
    let b: SendMail = body(&b)?;
    let set = load_settings(&st).await?;
    if b.send_mail && set.smtp.is_none() {
        return Err(refuse("no_smtp"));
    }
    let by = c.actor();
    let (p, t, exp) = act(&st, &c, move |c, now| {
        let p = people::get(c, &id)?;
        let (t, exp) = people::reset_link(c, (&by.id, &by.name), &p, now)?;
        audit::add(c, now, &by, "perm", "reset_link", &[&p.name])?;
        Ok((p, t, exp))
    })
    .await?;
    let link = link_json(base_url(&st, &set, &c).as_deref(), "reset", &t);
    let mail = if b.send_mail { mail_link(&st, &c, &set, &p.email, &link, false).await } else { Value::Null };
    Ok((StatusCode::CREATED, Json(json!({ "link": link, "expires_at": fmt_ts(exp), "mail": mail }))).into_response())
}

// ---- groups and sharing ----------------------------------------------------

fn groups_json(c: &Connection) -> Did<Value> {
    Ok(people::groups(c)?
        .iter()
        .map(|g| {
            json!({ "id": g.id, "name": g.name, "people": g.people, "items": g.items.iter().map(|(k, i)| json!({ "kind": k, "id": i })).collect::<Vec<_>>(),
                    "managers": g.managers.iter().filter(|m| g.people.contains(m)).collect::<Vec<_>>(), "accounts": g.owned })
        })
        .collect())
}

pub async fn groups(State(st): State<AppState>) -> Reply {
    ok(read(&st, |c| Ok(json!({ "groups": groups_json(c)? }))).await?)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Named {
    name: String,
}

pub async fn group_add(State(st): State<AppState>, Extension(c): Extension<Caller>, b: Bytes) -> Reply {
    let b: Named = body(&b)?;
    let (name, by) = (people::clean_name(&b.name).map_err(failed)?, c.actor());
    let id = act(&st, &c, move |c, now| {
        let id = people::add_group(c, &name, now)?;
        audit::add(c, now, &by, "perm", "group_create", &[&name])?;
        Ok(id)
    })
    .await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))).into_response())
}

pub async fn group_rename(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>, b: Bytes) -> Reply {
    let b: Named = body(&b)?;
    let (name, by) = (people::clean_name(&b.name).map_err(failed)?, c.actor());
    act(&st, &c, move |c, now| {
        let old = people::rename_group(c, &id, &name)?;
        if old != name {
            audit::add(c, now, &by, "perm", "group_rename", &[&old, &name])?;
        }
        Ok(())
    })
    .await?;
    done()
}

pub async fn group_drop(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>) -> Reply {
    let by = c.actor();
    act(&st, &c, move |c, now| {
        let name = people::drop_group(c, &id)?;
        // Notices go by this list, too.
        let mut p = alerts::plan(c, alerts::SHARED)?;
        for t in [&mut p.action.to, &mut p.usage.to] {
            t.groups.retain(|g| *g != id);
        }
        alerts::set_plan(c, alerts::SHARED, &p)?;
        Ok(audit::add(c, now, &by, "perm", "group_delete", &[&name])?)
    })
    .await?;
    done()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Member {
    person_id: String,
    member: bool,
}

pub async fn group_person(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>, b: Bytes) -> Reply {
    let b: Member = body(&b)?;
    let by = c.actor();
    act(&st, &c, move |c, now| {
        let (g, p) = (people::group_name(c, &id)?, people::get(c, &b.person_id)?);
        if people::group_person(c, &id, &p.id, b.member)? {
            audit::add_for(c, now, &by, "perm", if b.member { "group_add" } else { "group_remove" }, &[&g, &p.name], Some(&id))?;
        }
        Ok(())
    })
    .await?;
    done()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manager {
    person_id: String,
    manager: bool,
}

/// Name a member a manager of the group, or not any more (admins).
pub async fn group_manager(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>, b: Bytes) -> Reply {
    let b: Manager = body(&b)?;
    let by = c.actor();
    act(&st, &c, move |c, now| {
        let (g, p) = (people::group_name(c, &id)?, people::get(c, &b.person_id)?);
        if people::set_manager(c, &id, &p.id, b.manager)? {
            audit::add_for(c, now, &by, "perm", if b.manager { "manager_add" } else { "manager_remove" }, &[&g, &p.name], Some(&id))?;
        }
        Ok(())
    })
    .await?;
    done()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ItemMember {
    kind: String,
    id: String,
    member: bool,
}

pub async fn group_item(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>, b: Bytes) -> Reply {
    let b: ItemMember = body(&b)?;
    let by = c.actor();
    act(&st, &c, move |c, now| {
        let (g, item) = (people::group_name(c, &id)?, item_for(c, &b.kind, &b.id, b.member)?);
        if people::group_item(c, &id, &b.kind, &b.id, b.member)? {
            audit::add(c, now, &by, "perm", if b.member { "group_add" } else { "group_remove" }, &[&g, &item])?;
        }
        Ok(())
    })
    .await?;
    done()
}

/// Access is given to live items only, but taken from deleted ones as well.
fn item_for(c: &Connection, kind: &str, id: &str, give: bool) -> Did<String> {
    if give { people::shared_item(c, kind, id) } else { people::shared_item_before(c, kind, id) }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grant {
    person_id: String,
    kind: String,
    id: String,
    allowed: bool,
}

pub async fn grant(State(st): State<AppState>, Extension(c): Extension<Caller>, b: Bytes) -> Reply {
    let b: Grant = body(&b)?;
    let by = c.actor();
    act(&st, &c, move |c, now| {
        let (p, item) = (people::get(c, &b.person_id)?, item_for(c, &b.kind, &b.id, b.allowed)?);
        if people::grant(c, &p.id, &b.kind, &b.id, b.allowed)? {
            audit::add(c, now, &by, "perm", if b.allowed { "grant_add" } else { "grant_remove" }, &[&p.name, &item])?;
        }
        Ok(())
    })
    .await?;
    done()
}

/// The shared items with everybody who may see them.
pub async fn shared(State(st): State<AppState>) -> Reply {
    ok(read(&st, |c| {
        let (groups, grants, users, rules, notices) = (people::groups(c)?, people::grants(c)?, people::all(c)?, inuse::all_rules(c, ACCOUNT)?, alerts::items(c)?);
        let default = settings::load(c)?.use_times;
        let mut why = vec![];
        for p in users.iter().filter(|p| !p.admin) {
            why.push((p, people::reasons(c, &p.id, ACCOUNT)?));
        }
        let mut out = vec![];
        for m in registry::living(c)?.iter().filter(|m| m.owner.is_none()) {
            let id = &m.account_id;
            let r = rules.get(id).copied().unwrap_or(inuse::Rules { enabled: true, times: default, own: false });
            out.push(json!({
                "kind": ACCOUNT, "id": id, "provider": m.provider, "label": m.label, "enabled": m.enabled, "group": m.group_id,
                "groups": groups.iter().filter(|g| g.items.iter().any(|(k, i)| k == ACCOUNT && i == id)).map(|g| &g.id).collect::<Vec<_>>(),
                "direct": grants.iter().filter(|g| g.1 == ACCOUNT && g.2 == *id).map(|g| &g.0).collect::<Vec<_>>(),
                "people": why.iter().filter_map(|(p, w)| Some(json!({ "id": p.id, "name": p.name, "state": p.state(), "why": why_json(Some(w.get(id)?)) }))).collect::<Vec<_>>(),
                "use": { "enabled": r.enabled, "own_times": r.own, "times": r.times },
                "notices": notices.get(id).cloned().unwrap_or_default(),
            }));
        }
        // Deleted, but their past weeks are still shown to these.
        let mut removed = vec![];
        for m in registry::remembered(c)?.iter().filter(|m| m.owner.is_none()) {
            let (groups, direct) = people::access_left(c, ACCOUNT, &m.account_id)?;
            removed.push(json!({ "kind": ACCOUNT, "id": m.account_id, "provider": m.provider, "label": m.label, "groups": groups, "direct": direct }));
        }
        Ok(json!({ "items": out, "removed": removed }))
    })
    .await?)
}

// ---- monitor links ---------------------------------------------------------

fn monitor_json(c: &Connection, m: &people::Monitor) -> Did<Value> {
    let sight = Sight::monitor(c, m)?;
    let n = registry::living(c)?.iter().filter(|a| sight.sees(a)).count();
    Ok(json!({ "id": m.id, "name": m.name, "scope": if m.everything { "all" } else { "groups" }, "groups": m.groups, "accounts": n, "created_at": fmt_ts(m.created_at), "used_at": m.used_at.map(fmt_ts) }))
}

pub async fn monitors(State(st): State<AppState>) -> Reply {
    ok(read(&st, |c| {
        let l = people::monitors(c)?.iter().map(|m| monitor_json(c, m)).collect::<Did<Vec<_>>>()?;
        Ok(json!({ "monitors": l }))
    })
    .await?)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewMonitor {
    name: String,
    scope: String,
    #[serde(default)]
    groups: Vec<String>,
}

pub async fn monitor_add(State(st): State<AppState>, Extension(c): Extension<Caller>, b: Bytes) -> Reply {
    let b: NewMonitor = body(&b)?;
    let (name, by) = (people::clean_name(&b.name).map_err(failed)?, c.actor());
    let all = match b.scope.as_str() {
        "all" if b.groups.is_empty() => true,
        "groups" => false,
        _ => return Err(refuse("invalid_body")),
    };
    monitor_made(&st, &c, move |c, now| {
        let x = people::add_monitor(c, &name, (!all).then_some(&b.groups), now)?;
        audit::add(c, now, &by, "perm", "monitor_create", &[&name])?;
        Ok(x)
    })
    .await
}

async fn monitor_made(st: &AppState, c: &Caller, f: impl FnOnce(&Connection, i64) -> Did<(people::Monitor, String)> + Send + 'static) -> Reply {
    let set = load_settings(st).await?;
    let (m, t) = act(st, c, move |c, now| {
        let (m, t) = f(c, now)?;
        Ok((monitor_json(c, &m)?, t))
    })
    .await?;
    let link = link_json(base_url(st, &set, c).as_deref(), "monitor", &t);
    Ok((StatusCode::CREATED, Json(json!({ "monitor": m, "link": link }))).into_response())
}

pub async fn monitor_renew(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>) -> Reply {
    let by = c.actor();
    monitor_made(&st, &c, move |c, now| {
        let x = people::renew_monitor(c, &id)?;
        audit::add(c, now, &by, "perm", "monitor_renew", &[&x.0.name])?;
        Ok(x)
    })
    .await
}

pub async fn monitor_drop(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>) -> Reply {
    let by = c.actor();
    act(&st, &c, move |c, now| {
        let m = people::drop_monitor(c, &id)?;
        Ok(audit::add(c, now, &by, "perm", "monitor_revoke", &[&m.name])?)
    })
    .await?;
    done()
}

// ---- "in use" --------------------------------------------------------------

/// The marks on one item as this requester sees them. Ids of people are for
/// those who may stop any mark: admins, and `clears` = the owner of the account
/// or a manager of the group it belongs to.
pub fn use_json(c: &Caller, r: &inuse::Rules, users: &[inuse::Use], clears: bool) -> Value {
    let stops = c.is_admin() || clears;
    if !r.enabled {
        return Value::Null;
    }
    let me = c.person().map(|p| p.id.as_str());
    let wall = c.is_guest();
    // The view password shows who, for the list, and no more.
    let times = !c.is_shared_viewer();
    let mut list: Vec<_> = users
        .iter()
        .map(|u| {
            let mine = me == Some(u.person_id.as_str());
            let mut v = json!({ "name": if wall { strip_emails(&u.name) } else { u.name.clone() }, "me": mine, "auto": u.auto, "work": if u.auto { json!(u.work) } else { Value::Null }, "started_at": times.then(|| fmt_ts(u.started_at)), "ends_at": times.then(|| fmt_ts(u.ends_at)) });
            if mine {
                v["max_ends_at"] = json!(u.longest(&r.times).map(fmt_ts));
                v["extend_secs"] = json!(u.room(&r.times));
            }
            if stops {
                v["person_id"] = json!(u.person_id);
            }
            v
        })
        .collect();
    list.sort_by_key(|v| v["me"] != true);
    json!({ "times": r.times, "users": list })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    kind: String,
    id: String,
    /// Stopping somebody else's mark (admins, and the owner of the account).
    person_id: Option<String>,
}

/// May clear anybody's mark on it: its owner, or a manager of its group.
fn owns(c: &Connection, who: &Caller, id: &str) -> rusqlite::Result<bool> {
    Ok(registry::live(c, id)?.is_some_and(|m| {
        (m.owner.is_some() && m.owner.as_deref() == who.person().map(|p| p.id.as_str())) || (m.owner.is_none() && m.group_id.as_deref().is_some_and(|g| who.sight.manages_group(g)))
    }))
}

async fn using(st: &AppState, c: &Caller, b: Item, f: impl FnOnce(&Connection, &Item, i64) -> Did<()> + Send + 'static) -> Reply {
    let who = c.clone();
    let v = act(st, c, move |c, now| {
        // What somebody may not see does not exist for them.
        if b.kind != ACCOUNT || who.sight.account(c, &b.id)?.is_none() {
            return Err("unknown_item".into());
        }
        share::markable(c, &b.kind, &b.id)?;
        let mine = owns(c, &who, &b.id)?;
        f(c, &b, now)?;
        let users = inuse::current(c, &b.kind, now)?.remove(&b.id).unwrap_or_default();
        Ok(json!({ "use": use_json(&who, &inuse::rules(c, &b.kind, &b.id)?, &users, mine) }))
    })
    .await?;
    ok(v)
}

pub async fn use_start(State(st): State<AppState>, Extension(c): Extension<Caller>, b: Bytes) -> Reply {
    let (b, me): (Item, _) = (body(&b)?, myself(&c)?.id);
    using(&st, &c, b, move |c, b, now| inuse::start(c, &b.kind, &b.id, &me, now)).await
}

pub async fn use_extend(State(st): State<AppState>, Extension(c): Extension<Caller>, b: Bytes) -> Reply {
    let (b, me): (Item, _) = (body(&b)?, myself(&c)?.id);
    using(&st, &c, b, move |c, b, now| inuse::extend(c, &b.kind, &b.id, &me, now)).await
}

pub async fn use_stop(State(st): State<AppState>, Extension(c): Extension<Caller>, b: Bytes) -> Reply {
    let (b, me): (Item, _) = (body(&b)?, myself(&c)?);
    let other = b.person_id.clone().filter(|p| *p != me.id);
    if other.is_some() && !me.admin {
        let (who, id) = (c.clone(), b.id.clone());
        if !read(&st, move |c| Ok(owns(c, &who, &id)?)).await? {
            return Err(refuse("forbidden"));
        }
    }
    let by = c.actor();
    using(&st, &c, b, move |c, b, now| {
        let Some(id) = other else { return Ok(inuse::stop(c, &b.kind, &b.id, &me.id, now).map(|_| ())?) };
        let (p, item) = (people::get(c, &id)?, share::markable(c, &b.kind, &b.id)?);
        if inuse::stop(c, &b.kind, &b.id, &id, now)? {
            let g = registry::live(c, &b.id)?.and_then(|m| m.group_id);
            audit::add_for(c, now, &by, "acct", "use_cleared", &[&p.name, &item], g.as_deref())?;
        }
        Ok(())
    })
    .await
}

fn time_error((code, field): (&'static str, &'static str)) -> Response {
    (StatusCode::UNPROCESSABLE_ENTITY, Json(json!({ "error": code, "code": code, "field": field }))).into_response()
}

fn minutes(t: &Times) -> [String; 3] {
    [t.auto_off_min.to_string(), t.extend_min.to_string(), t.max_min.map(|m| m.to_string()).unwrap_or_default()]
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UseRules {
    kind: String,
    id: String,
    enabled: Option<bool>,
    /// `null` = the default again.
    #[serde(default, deserialize_with = "given")]
    times: Option<Option<Times>>,
}

pub async fn use_rules(State(st): State<AppState>, Extension(c): Extension<Caller>, b: Bytes) -> Reply {
    let b: UseRules = body(&b)?;
    if let Some(Some(t)) = &b.times {
        t.check().map_err(time_error)?;
    }
    let by = c.actor();
    let r = act(&st, &c, move |c, now| {
        let item = people::shared_item(c, &b.kind, &b.id)?;
        let old = inuse::rules(c, &b.kind, &b.id)?;
        if let Some(on) = b.enabled.filter(|on| *on != old.enabled) {
            inuse::set_enabled(c, &b.kind, &b.id, on)?;
            audit::add(c, now, &by, "acct", if on { "use_on" } else { "use_off" }, &[&item])?;
        }
        match &b.times {
            Some(Some(t)) if !(old.own && old.times == *t) => {
                inuse::set_times(c, &b.kind, &b.id, Some(t))?;
                let [x, y, z] = minutes(t);
                audit::add(c, now, &by, "acct", "use_item_times", &[&item, &x, &y, &z])?;
            }
            Some(None) if old.own => {
                inuse::set_times(c, &b.kind, &b.id, None)?;
                audit::add(c, now, &by, "acct", "use_item_default", &[&item])?;
            }
            _ => {}
        }
        Ok(inuse::rules(c, &b.kind, &b.id)?)
    })
    .await?;
    ok(json!({ "enabled": r.enabled, "own_times": r.own, "times": r.times }))
}

// ---- settings and log ------------------------------------------------------

fn settings_json(c: &Connection, st: &AppState, conn: &gate::Conn) -> Did<Value> {
    let s = settings::load(c)?;
    let smtp = s.smtp.as_ref().and_then(|m| serde_json::to_value(m).ok()).map(|mut v| -> Did<Value> {
        v["password_set"] = json!(settings::raw(c, settings::SMTP_PASSWORD)?.is_some());
        v["last"] = settings::raw(c, settings::SMTP_LAST)?.and_then(|l| serde_json::from_str(&l).ok()).unwrap_or(Value::Null);
        Ok(v)
    });
    Ok(json!({
        "use_times": s.use_times, "own_account_limit": s.own_limit, "group_account_limit": s.group_limit, "auto_inuse_minutes": s.auto_inuse_minutes, "auto_inuse_max_hours": s.auto_inuse_max_hours, "shared_passwords": s.shared_passwords, "share_with_all": s.share_with_all,
        "shared_view_configured": st.cfg.view_password.is_some(), "shared_login_configured": st.cfg.login_password.is_some(),
        // With Docker Desktop all clients come from one address.
        "client_addresses_shared": st.reach.shared(&st.cfg, conn),
        "audit_days": s.audit_days, "public_url": s.public_url, "public_url_default": st.cfg.public_url, "language": s.lang,
        "icon_base": s.icon_base, "icon_base_default": settings::ICONS, "board_columns": s.board_columns, "litellm_url": s.litellm_url, "forecast": s.forecast,
        "smtp": smtp.transpose()?, "notice_defaults": alerts::defaults(c)?.as_default(),
    }))
}

pub async fn settings_get(State(st): State<AppState>, Extension(who): Extension<Caller>) -> Reply {
    let s = st.clone();
    ok(read(&st, move |c| settings_json(c, &s, &who.conn)).await?)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    use_times: Option<Times>,
    own_account_limit: Option<i64>,
    group_account_limit: Option<i64>,
    auto_inuse_minutes: Option<i64>,
    auto_inuse_max_hours: Option<i64>,
    shared_passwords: Option<bool>,
    share_with_all: Option<bool>,
    audit_days: Option<i64>,
    #[serde(default, deserialize_with = "given")]
    public_url: Option<Option<String>>,
    language: Option<Lang>,
    /// `null` = the built-in place, `""` = no icons.
    #[serde(default, deserialize_with = "given")]
    icon_base: Option<Option<String>>,
    #[serde(default, deserialize_with = "given")]
    smtp: Option<Option<Smtp>>,
    /// Write-only. Absent: the stored one stays, as long as it is the same
    /// server and user.
    #[serde(default, deserialize_with = "given")]
    smtp_password: Option<Option<String>>,
    notice_defaults: Option<alerts::Plan>,
    board_columns: Option<i64>,
    forecast: Option<bool>,
    #[serde(default, deserialize_with = "given")]
    litellm_url: Option<Option<String>>,
}

pub async fn settings_set(State(st): State<AppState>, Extension(c): Extension<Caller>, b: Bytes) -> Reply {
    let b: Change = body(&b)?;
    if let Some(t) = &b.use_times {
        t.check().map_err(time_error)?;
    }
    if b.own_account_limit.is_some_and(|n| !(0..=500).contains(&n)) || b.group_account_limit.is_some_and(|n| !(0..=1000).contains(&n)) || b.auto_inuse_minutes.is_some_and(|n| !(5..=240).contains(&n)) || b.auto_inuse_max_hours.is_some_and(|n| !(1..=24).contains(&n)) || b.board_columns.is_some_and(|n| !(0..=16).contains(&n)) {
        return Err(refuse("invalid_limit"));
    }
    if b.audit_days.is_some_and(|n| !(7..=3650).contains(&n)) {
        return Err(refuse("invalid_days"));
    }
    if b.smtp_password.as_ref().is_some_and(|p| p.as_ref().is_some_and(|p| p.is_empty() || p.len() > 500 || p.contains(['\0', '\r', '\n']))) {
        return Err(refuse("invalid_smtp_password"));
    }
    let url = b.public_url.map(|u| u.filter(|u| !u.trim().is_empty()).map(|u| settings::clean_url(&u)).transpose()).transpose().map_err(failed)?;
    let litellm = b.litellm_url.map(|u| u.filter(|u| !u.trim().is_empty()).map(|u| settings::clean_service_url(&u)).transpose()).transpose().map_err(failed)?;
    let icons = b.icon_base.map(|u| u.map(|u| settings::clean_icon_base(&u)).transpose()).transpose().map_err(failed)?;
    let smtp = b.smtp.map(|s| s.map(Smtp::clean).transpose()).transpose().map_err(failed)?;
    let (by, s2, conn) = (c.actor(), st.clone(), c.conn.clone());
    let v = act(&st, &c, move |c, now| {
        let old = settings::load(c)?;
        let log = |action: &str, args: &[&str]| audit::add(c, now, &by, "system", action, args);
        if let Some(t) = b.use_times.filter(|t| *t != old.use_times) {
            settings::set(c, "use", &t)?;
            let [x, y, z] = minutes(&t);
            audit::add(c, now, &by, "acct", "use_times", &[&x, &y, &z])?;
        }
        if let Some(n) = b.own_account_limit.filter(|n| *n != old.own_limit) {
            settings::set(c, "own_limit", &n)?;
            log("own_limit", &[&n.to_string()])?;
        }
        if let Some(n) = b.auto_inuse_minutes.filter(|n| *n != old.auto_inuse_minutes) {
            settings::set(c, "auto_inuse_minutes", &n)?;
            log("auto_inuse_minutes", &[&n.to_string()])?;
        }
        if let Some(n) = b.auto_inuse_max_hours.filter(|n| *n != old.auto_inuse_max_hours) {
            settings::set(c, "auto_inuse_max_hours", &n)?;
            log("auto_inuse_max_hours", &[&n.to_string()])?;
        }
        if let Some(n) = b.group_account_limit.filter(|n| *n != old.group_limit) {
            settings::set(c, "group_limit", &n)?;
            log("group_limit", &[&n.to_string()])?;
        }
        if let Some(on) = b.shared_passwords.filter(|on| *on != old.shared_passwords) {
            settings::set(c, "shared_passwords", &on)?;
            log(if on { "shared_passwords_on" } else { "shared_passwords_off" }, &[])?;
        }
        if let Some(on) = b.share_with_all.filter(|on| *on != old.share_with_all) {
            settings::set(c, "share_with_all", &on)?;
            if !on {
                share::end_all(c)?;
            }
            log(if on { "share_all_on" } else { "share_all_off" }, &[])?;
        }
        if let Some(n) = b.board_columns.filter(|n| *n != old.board_columns) {
            settings::set(c, "board_columns", &n)?;
            log("board_columns", &[&n.to_string()])?;
        }
        if let Some(on) = b.forecast.filter(|on| *on != old.forecast) {
            settings::set(c, "forecast", &on)?;
            log(if on { "forecast_on" } else { "forecast_off" }, &[])?;
        }
        if let Some(u) = litellm.filter(|u| *u != old.litellm_url) {
            settings::set(c, "litellm_url", &u)?;
            log(if u.is_some() { "litellm_url" } else { "litellm_off" }, &[u.as_deref().unwrap_or("")])?;
        }
        if let Some(n) = b.audit_days.filter(|n| *n != old.audit_days) {
            settings::set(c, "audit_days", &n)?;
            log("audit_days", &[&n.to_string()])?;
        }
        if let Some(u) = url.filter(|u| *u != old.public_url) {
            settings::set(c, "public_url", &u)?;
            log("public_url", &[u.as_deref().unwrap_or("")])?;
        }
        if let Some(l) = b.language.filter(|l| *l != old.lang) {
            settings::set(c, "lang", &l)?;
            log("language", &[if l == Lang::Ko { "ko" } else { "en" }])?;
        }
        if let Some(u) = icons.map(|u| u.filter(|u| u != settings::ICONS)).filter(|u| *u != old.icon_base) {
            settings::set(c, "icon_base", &u)?;
            log(if u.as_deref() == Some("") { "icons_off" } else { "icon_base" }, &[u.as_deref().unwrap_or(settings::ICONS)])?;
        }
        if let Some(s) = &smtp {
            let same = |a: &Smtp, b: &Smtp| (&a.host, a.port, &a.user) == (&b.host, b.port, &b.user);
            if !s.as_ref().zip(old.smtp.as_ref()).is_some_and(|(a, b)| same(a, b)) {
                // A password never goes to another server than it was meant for.
                settings::set_raw(c, settings::SMTP_PASSWORD, None)?;
                settings::set_raw(c, settings::SMTP_LAST, None)?;
            }
            settings::set(c, "smtp", s)?;
            log(if s.is_some() { "smtp" } else { "smtp_off" }, &s.as_ref().map(|s| vec![s.host.as_str()]).unwrap_or_default())?;
        }
        if let Some(p) = &b.smtp_password {
            settings::set_raw(c, settings::SMTP_PASSWORD, p.as_deref())?;
            log("smtp_password", &[])?;
        }
        if let Some(p) = b.notice_defaults {
            let p = p.as_default().clean(c, "new people")?;
            if p != alerts::defaults(c)? {
                alerts::set_defaults(c, &p)?;
                log("notice_defaults", &[])?;
            }
        }
        settings_json(c, &s2, &conn)
    })
    .await?;
    ok(v)
}

#[derive(Deserialize)]
pub struct AuditQuery {
    kind: Option<String>,
    before: Option<i64>,
    limit: Option<i64>,
}

pub async fn audit_list(State(st): State<AppState>, Query(q): Query<AuditQuery>) -> Reply {
    if q.kind.as_ref().is_some_and(|k| !audit::KINDS.contains(&k.as_str())) {
        return Err(refuse("invalid_kind"));
    }
    let limit = q.limit.unwrap_or(100).clamp(1, audit::MAX_PAGE);
    let l = read(&st, move |c| Ok(audit::list(c, q.kind.as_deref(), q.before, limit)?)).await?;
    let next = l.last().filter(|_| l.len() as i64 == limit).map(|e| e.id);
    ok(json!({ "entries": l, "next_before": next }))
}
