//! Account management: the browser's routes (`/api/v1/manage/*`) and the
//! collector's (`/api/v1/collector/*`).

use crate::*;
use aiscouter_core::{CollectorReport, WorkerReport, PAUSED_EXPORTED};
use gate::{read, refuse, Scope};
use people_api::Reply;
use registry::Managed;
use aiscouter_hub::share::{self, Sharing};
use std::collections::HashMap;
use std::io::Read;
use tokio::sync::watch;

/// Without any contact for this long the collector counts as offline. Longer
/// than an update of the worker container takes.
const COLLECTOR_OFFLINE: Duration = Duration::from_secs(120);
/// How often a waiting long poll looks for changes made by another process
/// (the export and import tool writes the database directly).
const RECHECK: Duration = Duration::from_secs(1);
pub const MAX_REPORT_BODY: usize = 4 * 1024 * 1024;

/// After a supervisor started, snapshots its predecessor had on the way may
/// still arrive for this long.
const HANDOVER: Duration = Duration::from_secs(30);
/// A second sender is reported for this long after its last snapshot (agents
/// report every 5 minutes by default, rate-limited ones once an hour).
const OTHER_SENDER_KEPT: Duration = Duration::from_secs(70 * 60);

#[derive(Default)]
struct Known {
    seen: Option<Instant>,
    workers: HashMap<String, WorkerReport>,
    /// The supervisor that reports, and since when.
    instance: Option<(String, Instant)>,
    /// Supervisors that reported before it (the newest few).
    earlier: Vec<String>,
    /// Accounts that somebody else sends snapshots for, too.
    others: HashMap<String, Instant>,
    /// Two supervisors take turns reporting.
    two_supervisors: Option<Instant>,
    /// The parts of a long report that have come so far.
    partial: HashMap<String, WorkerReport>,
}

/// What the hub knows about the collector (memory only).
pub struct Collector {
    started: Instant,
    inner: Mutex<Known>,
    changed: watch::Sender<u64>,
}

impl Collector {
    pub fn new(now: Instant) -> Self {
        Collector { started: now, inner: Mutex::default(), changed: watch::channel(0).0 }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Known> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn seen(&self, now: Instant) {
        self.lock().seen = Some(now);
    }

    /// A report of the supervisor `instance` (`None`: it does not say).
    fn reported(&self, instance: Option<String>, workers: HashMap<String, WorkerReport>, (part, parts): (u32, u32), now: Instant) {
        let mut g = self.lock();
        g.seen = Some(now);
        if part == 0 {
            g.partial.clear();
        }
        g.partial.extend(workers);
        if part + 1 >= parts {
            g.workers = std::mem::take(&mut g.partial);
        }
        let Some(new) = instance else { return };
        if g.instance.as_ref().is_some_and(|(i, _)| *i == new) {
            return;
        }
        if g.earlier.contains(&new) {
            g.two_supervisors = Some(now);
        }
        if let Some((old, _)) = g.instance.replace((new, now)) {
            g.earlier.retain(|e| *e != old);
            g.earlier.push(old);
            if g.earlier.len() > 8 {
                g.earlier.remove(0);
            }
        }
    }

    /// A snapshot for a managed account arrived. One that does not come from
    /// the current supervisor's collectors means that a second program uses
    /// the same login, usually an old agent container that was not removed.
    pub fn note_sender(&self, account: &str, instance: Option<&str>, now: Instant) {
        let mut g = self.lock();
        let Some((current, since)) = &g.instance else { return };
        if instance != Some(current.as_str()) && now.duration_since(*since) >= HANDOVER {
            g.others.insert(account.to_string(), now);
        }
    }

    /// Accounts with a second sender, and whether there are two supervisors.
    fn others(&self, now: Instant) -> (Vec<String>, bool) {
        let mut g = self.lock();
        g.others.retain(|_, t| now.duration_since(*t) < OTHER_SENDER_KEPT);
        let mut v: Vec<String> = g.others.keys().cloned().collect();
        v.sort();
        (v, g.two_supervisors.is_some_and(|t| now.duration_since(t) < Duration::from_secs(600)))
    }

    /// The registry changed: wake the collector's long poll.
    pub fn wake(&self) {
        self.changed.send_modify(|v| *v = v.wrapping_add(1));
    }

    /// For the notices: the state, and the accounts whose collector process
    /// keeps failing.
    pub fn health(&self, now: Instant) -> (&'static str, HashSet<String>) {
        let broken = self.lock().workers.values().filter(|w| matches!(w.state.as_str(), "backoff" | "error")).map(|w| w.account_id.clone()).collect();
        (self.state(now), broken)
    }

    /// `online`, `offline`, or `unknown` shortly after the hub itself started.
    fn state(&self, now: Instant) -> &'static str {
        match self.lock().seen {
            Some(t) if now.duration_since(t) < COLLECTOR_OFFLINE => "online",
            None if now.duration_since(self.started) < COLLECTOR_OFFLINE => "unknown",
            _ => "offline",
        }
    }
}

fn coded(status: StatusCode, code: &str, msg: &str) -> Response {
    json_code(status, code, msg)
}

// ---- browser ---------------------------------------------------------------

fn view(m: &Managed, w: Option<&WorkerReport>) -> serde_json::Value {
    serde_json::json!({
        "account_id": m.account_id,
        "provider": m.provider,
        "label": m.label,
        "enabled": m.enabled,
        "created_at": fmt_ts(m.created_at),
        "deleting": m.deleted_at.is_some(),
        "owner_id": m.owner,
        "group_id": m.group_id,
        "worker": w.map(|w| serde_json::json!({ "state": w.state, "restarts": w.restarts, "error": w.error })),
    })
}

#[derive(Deserialize)]
pub struct ListQuery {
    /// `own`: the requester's, also for an admin; `shared`: those of nobody;
    /// `group`: those of the group `group`. Absent = all they manage.
    scope: Option<Scope>,
    group: Option<String>,
}

/// `{all, groups: [{id, name}]}`.
pub fn sharing_json(s: &Sharing, names: &HashMap<String, String>) -> serde_json::Value {
    let groups: Vec<_> = s.groups.iter().filter_map(|g| Some(serde_json::json!({ "id": g, "name": names.get(g)? }))).collect();
    serde_json::json!({ "all": s.all, "groups": groups })
}

/// Live accounts and deletions the collector has not confirmed yet, as far as
/// the requester manages them.
pub async fn list(State(st): State<AppState>, Extension(c): Extension<Caller>, Query(q): Query<ListQuery>) -> Result<Json<serde_json::Value>, ApiError> {
    let sight = c.sight.clone();
    let me = c.person().map(|p| p.id.clone());
    // A user has no others than their own.
    let own_only = q.scope == Some(Scope::Own) || c.person().is_some_and(|p| !p.admin);
    let group = q.group.clone().filter(|_| q.scope == Some(Scope::Group));
    if q.scope == Some(Scope::Group) && !group.as_deref().is_some_and(|g| c.sight.manages_group(g)) {
        return Err(ApiError(StatusCode::FORBIDDEN, "not allowed".into()));
    }
    let person = c.person().cloned();
    let (rows, exported, own, sharing, names, options) = with_db(&st, move |c| {
        let mut rows = registry::living(c)?;
        rows.extend(registry::pending(c)?);
        rows.retain(|m| {
            sight.manages(m)
                && match q.scope {
                    Some(Scope::Own) => m.owner.is_some() && m.owner == me,
                    Some(Scope::Shared) => m.owner.is_none(),
                    Some(Scope::Group) => m.owner.is_none() && m.group_id == group,
                    None => true,
                }
        });
        rows.sort_by(|a, b| (a.sort, &a.account_id).cmp(&(b.sort, &b.account_id)));
        let set = settings::load(c)?;
        let options = match &person {
            Some(p) => serde_json::json!({ "all": set.share_with_all, "groups": share::choices(c, p)?.iter().map(|(id, name)| serde_json::json!({ "id": id, "name": name })).collect::<Vec<_>>() }),
            None => serde_json::Value::Null,
        };
        let own = if q.scope == Some(Scope::Group) { set.group_limit } else { set.own_limit };
        Ok((rows, registry::exported_at(c)?, own, share::every(c)?, people::group_names(c)?, options))
    })
    .await?;
    let state = st.collector.state(Instant::now());
    let (mut others, two) = st.collector.others(Instant::now());
    others.retain(|id| !st.cfg.open_ingest && rows.iter().any(|m| m.account_id == *id && m.deleted_at.is_none()));
    let g = st.collector.lock();
    let accounts: Vec<_> = rows.iter().filter(|m| m.purged_at.is_none()).map(|m| {
        let mut v = view(m, g.workers.get(&m.account_id));
        if m.owner.is_some() && m.deleted_at.is_none() {
            v["sharing"] = sharing_json(&sharing.get(&m.account_id).cloned().unwrap_or_default(), &names);
        }
        v
    }).collect();
    Ok(Json(serde_json::json!({
        "accounts": accounts,
        // What the requester may choose for their own accounts.
        "share_options": options,
        "collector": state,
        "other_senders": others,
        "two_supervisors": two && !own_only,
        "open_ingest": st.cfg.open_ingest,
        "exported_at": exported.map(fmt_ts),
        "max_accounts": if own_only || q.scope == Some(Scope::Group) { own } else { st.cfg.max_accounts },
    })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewAccount {
    provider: String,
    label: String,
    /// Groups that may see the new team account (admins).
    #[serde(default)]
    groups: Vec<String>,
    scope: Option<Scope>,
    /// With `scope: group`: the group it belongs to.
    group: Option<String>,
}

fn check_new(a: &NewAccount) -> Result<(String, String), (&'static str, String)> {
    if !aiscouter_core::provider::known(&a.provider) {
        return Err(("invalid_provider", "the provider must be claude, codex, openrouter or litellm".into()));
    }
    let label = registry::clean_label(&a.label).map_err(|(c, m)| (c, m.to_string()))?;
    Ok((a.provider.clone(), label))
}

fn invalid_body() -> Response {
    coded(StatusCode::UNPROCESSABLE_ENTITY, "invalid_body", "invalid body")
}

/// Add accounts for the requester, shared ones or their own (see
/// [`Caller::owner`]), or shared ones of a group they manage.
async fn make(st: &AppState, c: &Caller, items: Vec<(String, String)>, scope: Option<Scope>, groups: Vec<String>, group: Option<String>) -> Result<Vec<Managed>, Response> {
    let owner = c.owner(scope).map_err(refuse)?.map(str::to_string);
    let needs_url = |p: &str| aiscouter_core::provider::find(p).is_some_and(|p| p.needs_url);
    if items.iter().any(|(p, _)| needs_url(p)) && read(st, |c| Ok(settings::load(c)?.litellm_url)).await?.is_none() {
        return Err(refuse("no_litellm_url"));
    }
    if (scope == Some(Scope::Group)) != group.is_some() {
        return Err(invalid_body());
    }
    if let Some(g) = group {
        return make_for_group(st, c, items, g, groups).await;
    }
    // Only team accounts are given to groups.
    if !groups.is_empty() && (!c.is_admin() || owner.is_some()) {
        return Err(refuse("not_allowed"));
    }
    let (cap, by) = (st.cfg.max_accounts, c.actor());
    // Twice the limit in an hour is enough to correct mistakes, and keeps
    // anybody from feeding the collector new work without end.
    if let Some(o) = &owner {
        let limit = read(st, |c| Ok(settings::load(c)?.own_limit)).await?;
        if !st.sends.allow_many(&format!("new:{o}"), items.len(), (2 * limit.max(0) as usize).max(20), Instant::now()) {
            return Err(refuse("too_many_creations"));
        }
    }
    let v = act(st, c, move |c, now| {
        let own_cap = settings::load(c)?.own_limit;
        let v = registry::create_in(c, &items, owner.as_deref(), now, cap, own_cap)?;
        for m in &v {
            audit::add(c, now, &by, "acct", "account_add", &[m.label.as_deref().unwrap_or(""), if owner.is_some() { "own" } else { "shared" }])?;
            for g in &groups {
                people::group_name(c, g)?;
                people::group_item(c, g, ACCOUNT, &m.account_id, true)?;
            }
        }
        Ok(v)
    })
    .await?;
    st.collector.wake();
    for m in &v {
        eprintln!("aiscouter-hub: account {} added", m.account_id);
    }
    Ok(v)
}

/// Team accounts of a group: by its managers and admins. Only admins give
/// them to other groups as well.
async fn make_for_group(st: &AppState, c: &Caller, items: Vec<(String, String)>, group: String, groups: Vec<String>) -> Result<Vec<Managed>, Response> {
    if !c.sight.manages_group(&group) || (!groups.is_empty() && !c.is_admin()) {
        return Err(refuse("not_allowed"));
    }
    let (cap, by, g2) = (st.cfg.max_accounts, c.actor(), group.clone());
    let limit = read(st, move |c| {
        people::group_name(c, &g2)?;
        Ok(settings::load(c)?.group_limit)
    })
    .await?;
    if !st.sends.allow_many(&format!("new:{group}"), items.len(), (2 * limit.max(0) as usize).max(20), Instant::now()) {
        return Err(refuse("too_many_creations"));
    }
    let v = act(st, c, move |c, now| {
        let v = registry::create_for_group(c, &items, &group, now, cap, settings::load(c)?.group_limit)?;
        let gname = people::group_name(c, &group)?;
        for m in &v {
            audit::add_for(c, now, &by, "acct", "account_add", &[m.label.as_deref().unwrap_or(""), "group", &gname], Some(&group))?;
            for g in &groups {
                people::group_name(c, g)?;
                people::group_item(c, g, ACCOUNT, &m.account_id, true)?;
            }
        }
        Ok(v)
    })
    .await?;
    st.collector.wake();
    for m in &v {
        eprintln!("aiscouter-hub: account {} added", m.account_id);
    }
    Ok(v)
}

pub async fn create(State(st): State<AppState>, Extension(c): Extension<Caller>, body: Bytes) -> Response {
    let Ok(a) = serde_json::from_slice::<NewAccount>(&body) else { return invalid_body() };
    let item = match check_new(&a) {
        Ok(i) => i,
        Err((code, msg)) => return coded(StatusCode::UNPROCESSABLE_ENTITY, code, &msg),
    };
    match make(&st, &c, vec![item], a.scope, a.groups, a.group).await {
        Ok(v) => (StatusCode::CREATED, Json(view(&v[0], None))).into_response(),
        Err(r) => r,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Bulk {
    accounts: Vec<NewAccount>,
    #[serde(default)]
    groups: Vec<String>,
    scope: Option<Scope>,
    group: Option<String>,
}

/// All or none; an invalid entry is named by its index.
pub async fn create_bulk(State(st): State<AppState>, Extension(c): Extension<Caller>, body: Bytes) -> Response {
    let Ok(b) = serde_json::from_slice::<Bulk>(&body) else { return invalid_body() };
    if b.accounts.is_empty() || b.accounts.len() > registry::MAX_BULK {
        return coded(StatusCode::UNPROCESSABLE_ENTITY, "invalid_count", "between 1 and 200 accounts per request");
    }
    let mut items = Vec::with_capacity(b.accounts.len());
    for (i, a) in b.accounts.iter().enumerate() {
        if !a.groups.is_empty() || a.scope.is_some() || a.group.is_some() {
            return invalid_body();
        }
        match check_new(a) {
            Ok(x) => items.push(x),
            Err((code, msg)) => {
                return (StatusCode::UNPROCESSABLE_ENTITY, Json(serde_json::json!({ "error": msg, "code": code, "index": i }))).into_response()
            }
        }
    }
    match make(&st, &c, items, b.scope, b.groups, b.group).await {
        Ok(v) => (StatusCode::CREATED, Json(serde_json::json!({ "created": v.iter().map(|m| view(m, None)).collect::<Vec<_>>() }))).into_response(),
        Err(r) => r,
    }
}

/// The account, if the requester manages it. One they may not see is unknown
/// to them; one they may only see they may not change.
fn managed(c: &Connection, who: &Caller, id: &str) -> Result<Managed, aiscouter_hub::Fail> {
    let m = who.sight.account(c, id)?.ok_or("unknown_account")?;
    if who.sight.manages(&m) { Ok(m) } else { Err("forbidden".into()) }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    label: Option<String>,
    enabled: Option<bool>,
}

pub async fn update(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>, body: Bytes) -> Reply {
    let Ok(ch) = serde_json::from_slice::<Change>(&body) else { return Err(invalid_body()) };
    let label = match ch.label.as_deref().map(registry::clean_label).transpose() {
        Ok(l) => l,
        Err((code, msg)) => return Err(coded(StatusCode::UNPROCESSABLE_ENTITY, code, msg)),
    };
    if label.is_none() && ch.enabled.is_none() {
        return Err(invalid_body());
    }
    let (who, by) = (c.clone(), c.actor());
    let m = act(&st, &c, move |c, now| {
        let old = managed(c, &who, &id)?;
        let name = old.label.as_deref().unwrap_or(&id);
        let m = registry::update_in(c, &id, label.as_deref(), ch.enabled)?.ok_or("unknown_account")?;
        let g = old.group_id.as_deref();
        if let Some(l) = label.as_deref().filter(|l| *l != name) {
            audit::add_for(c, now, &by, "acct", "account_rename", &[name, l], g)?;
        }
        if m.enabled != old.enabled {
            audit::add_for(c, now, &by, "acct", if m.enabled { "account_resume" } else { "account_pause" }, &[m.label.as_deref().unwrap_or(&id)], g)?;
        }
        Ok(m)
    })
    .await?;
    st.collector.wake();
    let g = st.collector.lock();
    Ok(Json(view(&m, g.workers.get(&m.account_id))).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewSharing {
    all: bool,
    groups: Vec<String>,
}

/// Let others look at one's own account. An admin can end that for somebody
/// else, not extend it.
pub async fn set_sharing(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>, body: Bytes) -> Reply {
    let b: NewSharing = people_api::body(&body)?;
    let Some(me) = c.person().cloned() else { return Err(refuse("not_allowed")) };
    let want = Sharing { all: b.all, groups: b.groups };
    let (who, by) = (c.clone(), c.actor());
    people_api::ok(
        act(&st, &c, move |c, now| {
            let m = managed(c, &who, &id)?;
            let names = people::group_names(c)?;
            if share::set(c, &me, &m, &want)? {
                let owner = m.owner.as_deref().map_or(Ok(None), |o| people::find(c, o))?.map(|p| p.name).unwrap_or_default();
                let with: Vec<&str> = want.groups.iter().filter_map(|g| names.get(g)).map(String::as_str).collect();
                let how = if want.all { "all" } else if with.is_empty() { "nobody" } else { "groups" };
                audit::add(c, now, &by, "perm", "account_share", &[m.label.as_deref().unwrap_or(&id), &owner, how, &with.join(", ")])?;
            }
            Ok(serde_json::json!({ "sharing": sharing_json(&share::of(c, &id)?, &names) }))
        })
        .await?,
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewOwner {
    /// A person, or `null` for a team account. Has to be said either way.
    #[serde(default, deserialize_with = "people_api::given")]
    owner: Option<Option<String>>,
    /// With `owner: null`: the group it belongs to; absent or `null` = the installation.
    #[serde(default)]
    group: Option<String>,
}

/// Change whose an account is (admins). No new login is needed.
pub async fn set_owner(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>, body: Bytes) -> Reply {
    let b = people_api::body::<NewOwner>(&body)?;
    let Some(to) = b.owner else { return Err(invalid_body()) };
    if to.is_some() && b.group.is_some() {
        return Err(invalid_body());
    }
    let group = b.group;
    let (by, w, s) = (c.actor(), notify::world(&st, Instant::now()), st.clone());
    let m = act(&st, &c, move |c, _| {
        // Whoever is typing a code right now would finish a login of somebody
        // else's account. One that starts later looks at the owner again.
        if s.login.is_active(&id) {
            return Err("login_active".into());
        }
        let m = aiscouter_hub::owner::change(c, &id, to.as_deref(), group.as_deref(), &by, &w)?;
        s.login.forget_finished(&id);
        Ok(m)
    })
    .await?;
    st.collector.wake();
    eprintln!("aiscouter-hub: account {} is {} now", m.account_id, if m.owner.is_some() { "a person's" } else { "shared" });
    let g = st.collector.lock();
    Ok(Json(view(&m, g.workers.get(&m.account_id))).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Remove {
    keep_history: bool,
}

pub async fn remove(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>, body: Bytes) -> Reply {
    let Ok(b) = serde_json::from_slice::<Remove>(&body) else { return Err(invalid_body()) };
    let (who, by, sid) = (c.clone(), c.actor(), id.clone());
    act(&st, &c, move |c, now| {
        let m = managed(c, &who, &sid)?;
        registry::delete_in(c, &sid, b.keep_history, now)?;
        audit::add_for(c, now, &by, "acct", "account_delete", &[m.label.as_deref().unwrap_or(&sid)], m.group_id.as_deref())?;
        Ok(())
    })
    .await?;
    after_delete(&st, &id, b.keep_history);
    people_api::done()
}

/// Delete without asking who wants it (the script token).
pub async fn delete_managed(st: &AppState, id: &str, keep_history: bool) -> Result<bool, ApiError> {
    let sid = id.to_string();
    let found = with_db(st, move |c| {
        let name = registry::live(c, &sid)?.map(|m| m.label.unwrap_or(m.account_id));
        let found = registry::delete(c, &sid, keep_history, now_ts())?;
        if let Some(n) = name {
            audit::add(c, now_ts(), &Default::default(), "acct", "account_delete", &[&n])?;
        }
        Ok(found)
    })
    .await?;
    if found {
        after_delete(st, id, keep_history);
    }
    Ok(found)
}

/// An account was marked deleted: stop its login. The order matters: a login
/// that starts in between sees the deletion (`login_start` checks again after
/// it created the session). The collector is told once the login has ended.
pub fn after_delete(st: &AppState, id: &str, keep_history: bool) {
    st.login.cancel_account(id, Instant::now());
    st.collector.lock().workers.remove(id);
    st.collector.wake();
    eprintln!("aiscouter-hub: account {id} deleted (history {})", if keep_history { "kept" } else { "removed" });
    if st.cfg.open_ingest {
        eprintln!("aiscouter-hub: open ingest is on: if {id} has an agent of its own, stop it and remove its volume yourself; the login is still there");
    }
}

/// Collect again on this machine after an export.
pub async fn resume(State(st): State<AppState>, Extension(c): Extension<Caller>) -> Reply {
    let by = c.actor();
    act(&st, &c, move |c, now| {
        if registry::exported_at(c)?.is_some() {
            registry::set_exported(c, None)?;
            audit::add(c, now, &by, "system", "export_resume", &[])?;
        }
        Ok(())
    })
    .await?;
    st.collector.wake();
    eprintln!("aiscouter-hub: collection resumed after an export");
    people_api::done()
}

/// A file as a response body, read in pieces.
struct FileBody(std::fs::File, u64);

impl http_body::Body for FileBody {
    type Data = Bytes;
    type Error = std::io::Error;

    fn poll_frame(
        mut self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Result<http_body::Frame<Bytes>, std::io::Error>>> {
        let mut buf = vec![0u8; 64 * 1024];
        std::task::Poll::Ready(match self.0.read(&mut buf) {
            Ok(0) => None,
            Ok(n) => {
                buf.truncate(n);
                self.1 = self.1.saturating_sub(n as u64);
                Some(Ok(http_body::Frame::data(buf.into())))
            }
            Err(e) => Some(Err(e)),
        })
    }

    fn size_hint(&self) -> http_body::SizeHint {
        http_body::SizeHint::with_exact(self.1)
    }
}

/// Account list and history as a file, without logins (the hub has none).
pub async fn backup(State(st): State<AppState>, Extension(c): Extension<Caller>) -> Result<Response, ApiError> {
    let by = c.actor();
    with_db(&st, move |c| audit::add(c, now_ts(), &by, "system", "backup", &[])).await?;
    let dir = st.data_dir.clone();
    let file = with_db(&st, move |c| Ok(aiscouter_hub::transfer::history_file(c, &dir, aiscouter_hub::settings()))).await?.map_err(internal)?;
    let len = file.metadata().map_err(internal)?.len();
    let stamp: String = fmt_ts(now_ts()).chars().filter(|c| c.is_ascii_digit()).take(14).collect();
    let res = Response::builder()
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::CONTENT_DISPOSITION, format!("attachment; filename=\"aiscouter-history-{stamp}.aisb\""))
        .body(axum::body::Body::new(FileBody(file, len)));
    res.map_err(internal)
}

// ---- collector -------------------------------------------------------------

#[derive(Deserialize)]
pub struct DesiredQuery {
    rev: Option<i64>,
    wait: Option<u64>,
}

/// Long poll: answers as soon as the desired state differs from revision `rev`.
pub async fn desired(State(st): State<AppState>, Query(q): Query<DesiredQuery>) -> Result<Response, ApiError> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(q.wait.unwrap_or(25).min(30));
    let mut rx = st.collector.changed.subscribe();
    loop {
        st.collector.seen(Instant::now());
        st.login.sweep(Instant::now());
        let (login, open) = (st.login.clone(), st.cfg.open_ingest);
        if let Some(d) = with_db(&st, move |c| registry::desired(c, q.rev, open, &|id| login.is_active(id))).await? {
            return Ok(Json(d).into_response());
        }
        let now = tokio::time::Instant::now();
        if now >= deadline {
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
        let _ = tokio::time::timeout_at(deadline.min(now + RECHECK), rx.changed()).await;
    }
}

pub async fn report(State(st): State<AppState>, body: Bytes) -> Result<StatusCode, ApiError> {
    let r: CollectorReport = serde_json::from_slice(&body).map_err(|_| unprocessable("invalid body"))?;
    // No limit on the number: a report that is refused would be sent again and
    // again and nothing would ever get done. The body's size is the limit.
    if !r.workers.iter().map(|w| &w.account_id).chain(&r.deleted).all(|id| valid_account_id(id)) {
        return Err(unprocessable("invalid report"));
    }
    if let Some(id) = r.undone_import.clone() {
        with_db(&st, move |c| registry::import_undone(c, &id)).await?;
        st.collector.wake();
    }
    if !r.deleted.is_empty() {
        let (ids, now) = (r.deleted.clone(), now_ts());
        with_db(&st, move |c| registry::finish_deletes(c, &ids, now)).await?;
        for id in &r.deleted {
            eprintln!("aiscouter-hub: the saved login of {id} was removed");
        }
    }
    let workers = r
        .workers
        .into_iter()
        .map(|mut w| {
            w.state = trunc(&w.state, MAX_SHORT);
            w.error = w.error.map(|e| trunc(&e, MAX_ERROR));
            (w.account_id.clone(), w)
        })
        .collect();
    st.collector.reported(r.instance.map(|i| trunc(&i, MAX_SHORT)), workers, (r.part, r.parts), Instant::now());
    Ok(StatusCode::NO_CONTENT)
}

/// Answer for a login that cannot start because the logins moved away.
pub fn exported_error() -> Response {
    coded(StatusCode::CONFLICT, PAUSED_EXPORTED, "the logins were exported to another machine; resume collection here first")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{call, call_from, test_app, test_app_cfg, BASIC, BROWSER, GW, GW_TOKEN, INGEST, LOGIN_PW, NO_AUTH_POST, VIEWER};
    use serde_json::{json, Value};

    const ACCOUNTS: &str = "/api/v1/manage/accounts";

    fn snap(id: &str, provider: &str) -> String {
        json!({ "account_id": id, "provider": provider, "status": "ok", "collected_at": "x", "label": "from the agent",
                "email": "me@example.test", "windows": [{ "kind": "weekly", "used_percent": 5 }] })
        .to_string()
    }

    async fn want(app: &Router) -> Value {
        call(app, "GET", "/api/v1/collector/desired?wait=0", &INGEST, "").await.1
    }

    async fn shown(app: &Router, id: &str) -> Option<Value> {
        let (_, v) = call(app, "GET", "/api/v1/accounts", &BROWSER, "").await;
        v["accounts"].as_array().unwrap().iter().find(|a| a["account_id"] == id).cloned()
    }

    async fn managed(app: &Router, id: &str) -> Option<Value> {
        let (_, v) = call(app, "GET", ACCOUNTS, &BROWSER, "").await;
        v["accounts"].as_array().unwrap().iter().find(|a| a["account_id"] == id).cloned()
    }

    async fn del(app: &Router, id: &str, keep: bool) -> StatusCode {
        call(app, "POST", &format!("{ACCOUNTS}/{id}/delete"), &BROWSER, &json!({ "keep_history": keep }).to_string()).await.0
    }

    #[tokio::test]
    async fn every_route_needs_the_login_password_header_and_json() {
        let (app, st) = test_app(Some("s3cret"), false);
        let routes = [
            ("GET", ACCOUNTS, ""),
            ("POST", ACCOUNTS, r#"{"provider":"claude","label":"x"}"#),
            ("POST", "/api/v1/manage/accounts/bulk", r#"{"accounts":[{"provider":"claude","label":"x"}]}"#),
            ("PATCH", "/api/v1/manage/accounts/claude-01", r#"{"enabled":false}"#),
            ("POST", "/api/v1/manage/accounts/claude-01/delete", r#"{"keep_history":false}"#),
            ("POST", "/api/v1/manage/resume", "{}"),
            ("GET", "/api/v1/manage/backup", ""),
        ];
        let before = { registry::all(&st.db.lock().unwrap()).unwrap() };
        for (i, (m, u, b)) in routes.into_iter().enumerate() {
            let what = format!("{m} {u}");
            let (c, v) = call(&app, m, u, &VIEWER, b).await;
            assert_eq!((c, v["code"].as_str()), (StatusCode::FORBIDDEN, Some("locked")), "view password on {what}");
            let (c, v) = call(&app, m, u, &NO_AUTH_POST, b).await;
            assert_eq!((c, v["code"].as_str()), (StatusCode::FORBIDDEN, Some("locked")), "nothing on {what}");
            let garbage = "ab".repeat(32);
            let (c, _) = call(&app, m, u, &[NO_AUTH_POST[0], NO_AUTH_POST[1], ("x-aiscouter-unlock", &garbage)], b).await;
            assert_eq!(c, StatusCode::FORBIDDEN, "unknown token on {what}");
            for bearer in [GW[0], INGEST[0]] {
                // A bearer token is not Basic: counted as a wrong password, so use a fresh peer.
                let (c, _) = call_from(&app, &format!("198.51.100.{}", i + 1), m, u, &[bearer, NO_AUTH_POST[0], NO_AUTH_POST[1]], b).await;
                assert_eq!(c, StatusCode::FORBIDDEN, "{bearer:?} on {what}");
            }
            let (c, _) = call(&app, m, u, &[BROWSER[0], BROWSER[2]], b).await;
            assert_eq!(c, StatusCode::FORBIDDEN, "no custom header on {what}");
            if m != "GET" {
                let (c, _) = call(&app, m, u, &[BROWSER[0], BROWSER[1], ("content-type", "text/plain")], b).await;
                assert_eq!(c, StatusCode::FORBIDDEN, "form content type on {what}");
            }
        }
        assert_eq!(registry::all(&st.db.lock().unwrap()).unwrap(), before, "nothing happened");
        // Without a login password there is no account management at all.
        let (none, _) = test_app_cfg(None, None, false, Some(GW_TOKEN));
        let (c, v) = call(&none, "GET", ACCOUNTS, &NO_AUTH_POST, "").await;
        assert_eq!((c, v["code"].as_str()), (StatusCode::FORBIDDEN, Some("not_configured")));
        let (_, v) = call(&none, "GET", "/api/v1/login/config", &NO_AUTH_POST, "").await;
        assert_eq!(v["manage_enabled"], false);
        // It does not need web login; an unlock token is enough.
        let (off, _) = test_app(Some("s3cret"), true);
        let (_, v) = call(&off, "POST", "/api/v1/login/unlock", &NO_AUTH_POST, &json!({ "password": LOGIN_PW }).to_string()).await;
        let tok = v["token"].as_str().unwrap().to_string();
        let th = [NO_AUTH_POST[0], NO_AUTH_POST[1], ("x-aiscouter-unlock", tok.as_str())];
        assert_eq!(call(&off, "GET", ACCOUNTS, &th, "").await.0, StatusCode::OK);
        let (_, v) = call(&off, "GET", "/api/v1/login/config", &th, "").await;
        assert_eq!((v["can_manage"].as_bool(), v["manage_enabled"].as_bool(), v["can_login"].as_bool()), (Some(true), Some(true), Some(false)));
        // Failed attempts on these routes hit the same limiter.
        for _ in 0..limiter::ADDRESS.free {
            call_from(&app, "203.0.113.5", "GET", ACCOUNTS, &[("authorization", "Basic Ondyb25n"), BROWSER[1]], "").await;
        }
        assert_eq!(call_from(&app, "203.0.113.5", "GET", ACCOUNTS, &BROWSER, "").await.0, StatusCode::TOO_MANY_REQUESTS);
    }

    #[tokio::test]
    async fn collector_routes_accept_only_the_ingest_token() {
        let (app, _) = test_app(None, false);
        for (m, u) in [("GET", "/api/v1/collector/desired?wait=0"), ("POST", "/api/v1/collector/report")] {
            for h in [&GW[..], &BROWSER[..], &NO_AUTH_POST[..]] {
                assert_eq!(call(&app, m, u, h, r#"{"revision":1,"workers":[]}"#).await.0, StatusCode::UNAUTHORIZED, "{u} {h:?}");
            }
        }
        for bad in [r#"{"revision":1,"workers":[],"deleted":["../x"]}"#, r#"{"revision":1,"workers":[{"account_id":"","state":"x"}]}"#, "[]"] {
            assert_eq!(call(&app, "POST", "/api/v1/collector/report", &INGEST, bad).await.0, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
        }
    }

    #[tokio::test]
    async fn create_rename_pause() {
        let (app, _) = test_app(None, false);
        let (c, v) = call(&app, "POST", ACCOUNTS, &BROWSER, r#"{"provider":"claude","label":" Lab 10 "}"#).await;
        assert_eq!((c, v["account_id"].as_str(), v["label"].as_str()), (StatusCode::CREATED, Some("claude-lab-10"), Some("Lab 10")));
        // Shown at once as an account that has to be logged in.
        let a = shown(&app, "claude-lab-10").await.unwrap();
        assert_eq!((a["status"].as_str(), a["last_ok_at"].is_null(), a["enabled"].as_bool()), (Some("auth_error"), true, Some(true)));
        for (body, code) in [
            (r#"{"provider":"claude","label":"  "}"#, "empty_label"),
            (r#"{"provider":"other","label":"x"}"#, "invalid_provider"),
            (r#"{"provider":"claude","label":"a\u0000"}"#, "invalid_label"),
            (r#"{"provider":"claude","label":"x","account_id":"mine"}"#, "invalid_body"),
            ("{}", "invalid_body"),
        ] {
            let (c, v) = call(&app, "POST", ACCOUNTS, &BROWSER, body).await;
            assert_eq!((c, v["code"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some(code)), "{body}");
        }
        let one = format!("{ACCOUNTS}/claude-lab-10");
        let (c, v) = call(&app, "PATCH", &one, &BROWSER, r#"{"label":"연구실"}"#).await;
        assert_eq!((c, v["account_id"].as_str(), v["label"].as_str()), (StatusCode::OK, Some("claude-lab-10"), Some("연구실")), "the id stays");
        // The agent's label does not win over the registry.
        assert_eq!(call(&app, "POST", "/api/v1/ingest", &INGEST, &snap("claude-lab-10", "claude")).await.0, StatusCode::NO_CONTENT);
        assert_eq!(shown(&app, "claude-lab-10").await.unwrap()["label"], "연구실");
        let (c, _) = call(&app, "PATCH", &one, &BROWSER, r#"{"enabled":false}"#).await;
        assert_eq!(c, StatusCode::OK);
        assert_eq!(shown(&app, "claude-lab-10").await.unwrap()["enabled"], false);
        let d = want(&app).await;
        let entry = d["accounts"].as_array().unwrap().iter().find(|a| a["account_id"] == "claude-lab-10").unwrap().clone();
        assert_eq!(entry["enabled"], false);
        for (u, b, want) in [
            (one.as_str(), "{}", StatusCode::UNPROCESSABLE_ENTITY),
            (one.as_str(), r#"{"account_id":"z"}"#, StatusCode::UNPROCESSABLE_ENTITY),
            ("/api/v1/manage/accounts/nobody", r#"{"enabled":true}"#, StatusCode::NOT_FOUND),
        ] {
            assert_eq!(call(&app, "PATCH", u, &BROWSER, b).await.0, want, "{b}");
        }
    }

    #[tokio::test]
    async fn bulk_add_is_all_or_nothing() {
        let (app, _) = test_app(None, false); // 3 accounts, cap 100
        let bulk = |labels: Vec<String>| json!({ "accounts": labels.iter().map(|l| json!({ "provider": "codex", "label": l })).collect::<Vec<_>>() }).to_string();
        let post = |b: String| {
            let app = app.clone();
            async move { call(&app, "POST", "/api/v1/manage/accounts/bulk", &BROWSER, &b).await }
        };
        let (c, v) = post(bulk(vec!["a".into(), "a".into(), "둘".into()])).await;
        assert_eq!(c, StatusCode::CREATED);
        let ids: Vec<_> = v["created"].as_array().unwrap().iter().map(|a| a["account_id"].as_str().unwrap().to_string()).collect();
        assert_eq!(ids, ["codex-a", "codex-a-2", "codex-02"], "codex-01 exists already");
        let (c, v) = post(bulk(vec!["ok".into(), "x".repeat(65)])).await;
        assert_eq!((c, v["code"].as_str(), v["index"].as_u64()), (StatusCode::UNPROCESSABLE_ENTITY, Some("label_too_long"), Some(1)));
        let (c, v) = post(bulk((0..95).map(|i| format!("n{i}")).collect())).await;
        assert_eq!((c, v["code"].as_str()), (StatusCode::INSUFFICIENT_STORAGE, Some("too_many_accounts")));
        assert!(shown(&app, "codex-ok").await.is_none() && shown(&app, "codex-n0").await.is_none());
        for n in [0, 201] {
            assert_eq!(post(bulk(vec!["x".into(); n])).await.0, StatusCode::UNPROCESSABLE_ENTITY);
        }
        assert_eq!(post(bulk((0..94).map(|i| format!("n{i}")).collect())).await.0, StatusCode::CREATED);
    }

    #[tokio::test]
    async fn ingest_takes_only_managed_accounts_and_deleted_ones_stay_dead() {
        let (app, st) = test_app(None, false);
        let ingest = |id: &'static str| {
            let app = app.clone();
            async move { call(&app, "POST", "/api/v1/ingest", &INGEST, &snap(id, "claude")).await.0 }
        };
        assert_eq!(ingest("claude-77").await, StatusCode::FORBIDDEN);
        assert!(shown(&app, "claude-77").await.is_none());
        assert_eq!(ingest("claude-01").await, StatusCode::NO_CONTENT);
        assert_eq!(del(&app, "claude-01", true).await, StatusCode::NO_CONTENT);
        assert_eq!(del(&app, "claude-01", true).await, StatusCode::NOT_FOUND);
        // The collector is offline; snapshots on their way arrive late.
        assert_eq!(ingest("claude-01").await, StatusCode::GONE);
        assert!(shown(&app, "claude-01").await.is_none());
        assert_eq!(managed(&app, "claude-01").await.unwrap()["deleting"], true, "pending, visible in the dialog");
        // It returns, carries the deletion out and reports it.
        assert_eq!(want(&app).await["delete"], json!(["claude-01"]));
        let done = json!({ "revision": 9, "workers": [{ "account_id": "codex-01", "state": "running" }], "deleted": ["claude-01"] }).to_string();
        assert_eq!(call(&app, "POST", "/api/v1/collector/report", &INGEST, &done).await.0, StatusCode::NO_CONTENT);
        assert_eq!(want(&app).await["delete"], json!([]));
        assert!(managed(&app, "claude-01").await.is_none());
        assert_eq!(managed(&app, "codex-01").await.unwrap()["worker"]["state"], "running");
        assert_eq!(ingest("claude-01").await, StatusCode::GONE, "still dead");
        assert_eq!(call(&app, "POST", "/api/v1/login/start", &BROWSER, r#"{"account_id":"claude-01"}"#).await.0, StatusCode::NOT_FOUND);
        // Kept history: in the weekly statistics, marked, without the email.
        let (_, v) = call(&app, "GET", "/api/v1/stats/week", &BROWSER, "").await;
        let a = v["accounts"].as_array().unwrap().iter().find(|a| a["account_id"] == "claude-01").unwrap().clone();
        assert_eq!((a["removed"].as_bool(), a["samples"].as_u64()), (Some(true), Some(1)));
        let (_, v) = call(&app, "GET", "/api/v1/stats/week?offset=-3", &BROWSER, "").await;
        assert!(!v["accounts"].as_array().unwrap().iter().any(|a| a["account_id"] == "claude-01"), "only in weeks with data");
        let emails: i64 = st.db.lock().unwrap().query_row("SELECT COUNT(*) FROM accounts WHERE account_id = 'claude-01'", [], |r| r.get(0)).unwrap();
        assert_eq!(emails, 0);
        // Without history everything goes.
        call(&app, "POST", "/api/v1/ingest", &INGEST, &snap("codex-01", "codex")).await;
        assert_eq!(del(&app, "codex-01", false).await, StatusCode::NO_CONTENT);
        let n: i64 = st.db.lock().unwrap().query_row("SELECT COUNT(*) FROM samples WHERE account_id = 'codex-01'", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
        let (_, v) = call(&app, "GET", "/api/v1/stats/week", &BROWSER, "").await;
        assert!(!v["accounts"].as_array().unwrap().iter().any(|a| a["account_id"] == "codex-01"));
    }

    #[tokio::test]
    async fn open_ingest_keeps_the_old_behaviour() {
        let (_, mut st) = test_app(None, false);
        let mut cfg = crate::tests::cfg(None);
        cfg.open_ingest = true;
        cfg.admin_token = Some("admin-token-0123456789".into());
        st.cfg = Arc::new(cfg);
        let app = router(st);
        let snap_77 = snap("claude-77", "claude");
        let post = || call(&app, "POST", "/api/v1/ingest", &INGEST, &snap_77);
        assert_eq!(post().await.0, StatusCode::NO_CONTENT);
        assert_eq!(shown(&app, "claude-77").await.unwrap()["label"], "from the agent");
        assert_eq!(want(&app).await["paused"], "open_ingest", "the collector must not run beside the agents");
        let admin = [("authorization", "Bearer admin-token-0123456789")];
        assert_eq!(call(&app, "DELETE", "/api/v1/accounts/claude-77", &admin, "").await.0, StatusCode::NO_CONTENT);
        assert!(shown(&app, "claude-77").await.is_none());
        assert_eq!(post().await.0, StatusCode::NO_CONTENT, "comes back with its agent, as before");
        // A deletion on the page is final even here. It stays visible until
        // a worker reports that the login directory is gone.
        assert_eq!(del(&app, "claude-77", true).await, StatusCode::NO_CONTENT);
        assert_eq!(managed(&app, "claude-77").await.unwrap()["deleting"], true);
        assert_eq!(want(&app).await["delete"], json!(["claude-77"]));
        let done = r#"{"revision":1,"workers":[],"deleted":["claude-77"]}"#;
        assert_eq!(call(&app, "POST", "/api/v1/collector/report", &INGEST, done).await.0, StatusCode::NO_CONTENT);
        assert!(managed(&app, "claude-77").await.is_none());
        assert_eq!(post().await.0, StatusCode::GONE);
    }

    #[tokio::test]
    async fn deleting_cancels_the_login_first() {
        let (app, st) = test_app(None, false);
        call(&app, "GET", "/api/v1/gateway/next?wait=0&live=", &GW, "").await;
        let start = |id: &'static str| {
            let app = app.clone();
            async move { call(&app, "POST", "/api/v1/login/start", &BROWSER, &json!({ "account_id": id }).to_string()).await }
        };
        let (_, v) = start("claude-01").await;
        let sid = v["session_id"].as_str().unwrap().to_string();
        call(&app, "GET", "/api/v1/gateway/next?wait=0&live=", &GW, "").await; // running
        assert_eq!(del(&app, "claude-01", true).await, StatusCode::NO_CONTENT);
        let (_, inp) = call(&app, "GET", &format!("/api/v1/gateway/sessions/{sid}/input?wait=0"), &GW, "").await;
        assert_eq!(inp["cancel"], true);
        let d = want(&app).await;
        assert_eq!(d["delete"], json!([]), "the CLI may still write its credential");
        assert!(!d["accounts"].as_array().unwrap().iter().any(|a| a["account_id"] == "claude-01"), "the worker stops already");
        // The login even wins the race and reports success: then it goes.
        let rev = d["revision"].as_i64().unwrap();
        let app2 = app.clone();
        let poll = tokio::spawn(async move { call(&app2, "GET", &format!("/api/v1/collector/desired?wait=10&rev={rev}"), &INGEST, "").await });
        tokio::time::sleep(Duration::from_millis(50)).await;
        call(&app, "POST", &format!("/api/v1/gateway/sessions/{sid}/finish"), &GW, r#"{"ok":true,"message":"ok"}"#).await;
        let t = Instant::now();
        let (c, d) = poll.await.unwrap();
        assert_eq!((c, &d["delete"]), (StatusCode::OK, &json!(["claude-01"])));
        assert!(t.elapsed() < Duration::from_secs(3), "the waiting poll noticed");
        // A queued login never reaches the gateway.
        start("codex-01").await;
        assert_eq!(del(&app, "codex-01", false).await, StatusCode::NO_CONTENT);
        let (c, _) = call(&app, "GET", "/api/v1/gateway/next?wait=0&live=&free=4", &GW, "").await;
        assert_eq!(c, StatusCode::NO_CONTENT);
        assert!(!st.login.is_active("codex-01"));
    }

    #[tokio::test]
    async fn long_poll_wakes_at_once_and_sees_other_processes() {
        let (app, st) = test_app(None, false);
        let rev = want(&app).await["revision"].as_i64().unwrap();
        let wait = |rev: i64| {
            let app = app.clone();
            tokio::spawn(async move { call(&app, "GET", &format!("/api/v1/collector/desired?wait=20&rev={rev}"), &INGEST, "").await.1 })
        };
        let (c, _) = call(&app, "GET", &format!("/api/v1/collector/desired?wait=0&rev={rev}"), &INGEST, "").await;
        assert_eq!(c, StatusCode::NO_CONTENT);
        let p = wait(rev);
        tokio::time::sleep(Duration::from_millis(100)).await;
        let t = Instant::now();
        call(&app, "POST", ACCOUNTS, &BROWSER, r#"{"provider":"claude","label":"new"}"#).await;
        let d = p.await.unwrap();
        assert!(t.elapsed() < Duration::from_millis(900), "{:?}", t.elapsed());
        assert!(d["accounts"].as_array().unwrap().iter().any(|a| a["account_id"] == "claude-new"));
        // The export tool writes the database without telling the hub.
        let p = wait(d["revision"].as_i64().unwrap());
        registry::set_exported(&st.db.lock().unwrap(), Some(1_700_000_000)).unwrap();
        assert_eq!(p.await.unwrap()["paused"], "exported");
        let (_, v) = call(&app, "GET", "/api/v1/accounts", &[], "").await;
        assert_eq!(v["exported_at"], "2023-11-14T22:13:20Z");
        // No login while the logins live elsewhere; resuming ends all of it.
        st.login.touch_gateway(Instant::now());
        let (c, v) = call(&app, "POST", "/api/v1/login/start", &BROWSER, r#"{"account_id":"claude-01"}"#).await;
        assert_eq!((c, v["code"].as_str()), (StatusCode::CONFLICT, Some("exported")));
        assert_eq!(call(&app, "POST", "/api/v1/manage/resume", &BROWSER, "{}").await.0, StatusCode::NO_CONTENT);
        assert!(want(&app).await["paused"].is_null());
        let (_, v) = call(&app, "GET", "/api/v1/accounts", &[], "").await;
        assert!(v.get("exported_at").is_none());
        assert_eq!(call(&app, "POST", "/api/v1/login/start", &BROWSER, r#"{"account_id":"claude-01"}"#).await.0, StatusCode::CREATED);
    }

    #[tokio::test]
    async fn backup_download_has_history_but_no_settings_secret() {
        use tower::ServiceExt;
        let (app, _) = test_app(None, false);
        call(&app, "POST", "/api/v1/ingest", &INGEST, &snap("claude-01", "claude")).await;
        let mut b = Request::builder().uri("/api/v1/manage/backup").header("authorization", crate::tests::BASIC_LOGIN).header("x-aiscouter-request", "1");
        b = b.header("accept", "*/*");
        let res = app.oneshot(b.body(axum::body::Body::empty()).unwrap()).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        assert!(res.headers()["content-disposition"].to_str().unwrap().contains("aiscouter-history-"));
        let body = axum::body::to_bytes(res.into_body(), 1 << 24).await.unwrap();
        assert!(body.starts_with(b"aiscouter-backup"));
        let has = |n: &str| body.windows(n.len()).any(|w| w == n.as_bytes());
        assert!(has("claude-01"));
        for secret in [crate::tests::TOKEN, GW_TOKEN, LOGIN_PW, "s3cret", BASIC] {
            assert!(!has(secret));
        }
        // It opens as a bundle.
        let dir = std::env::temp_dir();
        let mut r = &body[..];
        let h = aiscouter_hub::bundle::read_header(&mut r).unwrap();
        assert!(!h.encrypted);
        let s = aiscouter_hub::transfer::stage(&dir, aiscouter_hub::bundle::Reader::new(r, h, "").unwrap()).unwrap();
        assert_eq!((s.manifest.credentials, s.manifest.accounts.len()), (false, 3));
    }

    #[tokio::test]
    async fn a_second_sender_is_shown() {
        let (app, st) = test_app(None, false);
        let report = |i: &str| json!({ "revision": 1, "workers": [], "instance": i }).to_string();
        let others = || async { let v = call(&app, "GET", ACCOUNTS, &BROWSER, "").await.1; (v["other_senders"].clone(), v["two_supervisors"].clone()) };
        call(&app, "POST", "/api/v1/collector/report", &INGEST, &report("sup-1")).await;
        // The supervisor has been there for a while.
        st.collector.lock().instance.as_mut().unwrap().1 = Instant::now().checked_sub(Duration::from_secs(40)).unwrap();
        let with = |i: Option<&str>| { let mut v: Value = serde_json::from_str(&snap("claude-01", "claude")).unwrap(); v["instance"] = json!(i); v.to_string() };
        assert_eq!(call(&app, "POST", "/api/v1/ingest", &INGEST, &with(Some("sup-1"))).await.0, StatusCode::NO_CONTENT);
        assert_eq!(others().await, (json!([]), json!(false)), "its own collector");
        assert_eq!(call(&app, "POST", "/api/v1/ingest", &INGEST, &with(None)).await.0, StatusCode::NO_CONTENT, "still accepted");
        assert_eq!(others().await.0, json!(["claude-01"]), "an old agent");
        // Deleted: nothing to warn about any more.
        del(&app, "claude-01", false).await;
        assert_eq!(others().await.0, json!([]));
        // Two supervisors in turns.
        call(&app, "POST", "/api/v1/collector/report", &INGEST, &report("sup-2")).await;
        assert_eq!(others().await.1, json!(false), "a restart");
        call(&app, "POST", "/api/v1/collector/report", &INGEST, &report("sup-1")).await;
        assert_eq!(others().await.1, json!(true));
    }

    #[test]
    fn a_handover_between_supervisors_is_not_a_second_sender() {
        let t = Instant::now();
        let c = Collector::new(t);
        c.note_sender("a", None, t + Duration::from_secs(100));
        c.reported(Some("new".into()), HashMap::new(), (0, 0), t + Duration::from_secs(101));
        c.note_sender("a", Some("old"), t + Duration::from_secs(120));
        assert!(c.others(t + Duration::from_secs(121)).0.is_empty());
        c.note_sender("a", Some("old"), t + Duration::from_secs(140));
        assert_eq!(c.others(t + Duration::from_secs(141)).0, ["a"]);
        assert!(c.others(t + Duration::from_secs(140) + OTHER_SENDER_KEPT).0.is_empty(), "the warning ends by itself");
    }

    #[test]
    fn a_short_absence_of_the_collector_is_not_offline() {
        let t = Instant::now();
        let c = Collector::new(t);
        assert_eq!(c.state(t + Duration::from_secs(60)), "unknown", "the hub itself just started");
        assert_eq!(c.state(t + Duration::from_secs(121)), "offline");
        c.seen(t + Duration::from_secs(200));
        assert_eq!(c.state(t + Duration::from_secs(290)), "online", "a rebuilt worker is back within 90 s");
        assert_eq!(c.state(t + Duration::from_secs(320)), "offline");
    }
}
