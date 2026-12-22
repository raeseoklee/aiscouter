//! Notices: what is worth telling, to whom, and when.
//!
//! Whoever owns an account sets its notices. There is one plan for the shared
//! accounts of the installation (the admins'), one per group for the group's own
//! team accounts (its managers'), and one per person for their own accounts,
//! each with optional differences per account. Two engines work on the plans: one for
//! things that need somebody to act (a login expired, collection stopped, ...)
//! and one for usage. Both only write to the database: messages go into the
//! in-app list and into the outbox, which the hub delivers.

use crate::access::{strip_emails, Sight};
use crate::people::{self, Person};
use crate::settings::{self, Lang};
use crate::{fmt_ts, random_hex, registry, Did};
use aiscouter_core::{Window, STATUS_AUTH_ERROR, STATUS_ERROR, STATUS_RATE_LIMITED};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

const DAY: i64 = 86_400;
/// Problems that start within this time of each other become one message (the
/// collectors report every 5 minutes, so one cause shows up over 5 minutes).
pub const GROUP_WAIT: i64 = 300;
/// A window reset that is noticed later than this is not news any more.
const LATE: i64 = 6 * 3600;
const KEEP_NOTICES: i64 = 200;
const MAX_LINES: usize = 20;
/// Owner of the plan and the channels for team accounts.
pub const SHARED: &str = "";

/// A plan owner that is a group (ids of groups begin with `g-`, of people with `p-`).
pub fn is_group(owner: &str) -> bool {
    owner.starts_with("g-")
}

/// A plan owner that is one person.
pub fn is_person(owner: &str) -> bool {
    owner != SHARED && !is_group(owner)
}
pub const MAX_OWN_CHANNELS: i64 = 3;
pub const MAX_CHANNELS: i64 = 50;

pub fn init(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS notice_plans (owner TEXT PRIMARY KEY, value TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS notice_items (account_id TEXT PRIMARY KEY, value TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS channels (
            id TEXT PRIMARY KEY, owner TEXT NOT NULL, kind TEXT NOT NULL, name TEXT NOT NULL, url TEXT NOT NULL,
            allow_private INTEGER NOT NULL DEFAULT 0, enabled INTEGER NOT NULL DEFAULT 1, created_at INTEGER NOT NULL,
            last_at INTEGER, last_error TEXT, plain INTEGER NOT NULL DEFAULT 0);
         CREATE TABLE IF NOT EXISTS usage_state (
            account_id TEXT NOT NULL, kind TEXT NOT NULL, rule TEXT NOT NULL, t INTEGER NOT NULL, used REAL NOT NULL,
            resets_at INTEGER, level REAL NOT NULL, PRIMARY KEY (account_id, kind));
         CREATE TABLE IF NOT EXISTS usage_events (
            id INTEGER PRIMARY KEY, owner TEXT NOT NULL, t INTEGER NOT NULL, present INTEGER NOT NULL, line TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS incidents (
            key TEXT PRIMARY KEY, owner TEXT NOT NULL, cause TEXT NOT NULL, since INTEGER NOT NULL, told TEXT,
            told_at INTEGER, thread TEXT, recovered_at INTEGER);
         CREATE TABLE IF NOT EXISTS notices (
            id INTEGER PRIMARY KEY, person_id TEXT NOT NULL, t INTEGER NOT NULL, body TEXT NOT NULL, read_at INTEGER);
         CREATE INDEX IF NOT EXISTS notices_person ON notices(person_id, id);
         CREATE TABLE IF NOT EXISTS outbox (
            id INTEGER PRIMARY KEY, owner TEXT NOT NULL, channel TEXT, person_id TEXT, body TEXT NOT NULL,
            tries INTEGER NOT NULL DEFAULT 0, next_at INTEGER NOT NULL, created_at INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS channel_groups (
            channel_id TEXT NOT NULL, group_id TEXT NOT NULL, PRIMARY KEY (channel_id, group_id));",
    )?;
    let have: i64 = conn.query_row("SELECT COUNT(*) FROM pragma_table_info('channels') WHERE name = 'plain'", [], |r| r.get(0))?;
    if have == 0 {
        conn.execute_batch("ALTER TABLE channels ADD COLUMN plain INTEGER NOT NULL DEFAULT 0;")?;
    }
    Ok(())
}

// ---- plans -----------------------------------------------------------------

/// Where one type of notice goes. The people of a shared plan only ever get
/// what they may see; a personal plan goes to its owner alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Target {
    pub channels: Vec<String>,
    /// All admins (shared plan only).
    pub admins: bool,
    pub people: Vec<String>,
    pub groups: Vec<String>,
    pub in_app: bool,
    pub mail: bool,
}

impl Default for Target {
    fn default() -> Self {
        Target { channels: vec![], admins: true, people: vec![], groups: vec![], in_app: true, mail: false }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Action {
    pub on: bool,
    /// A problem has to last this long before anybody is told.
    pub after_min: i64,
    pub daily_reminder: bool,
    /// Conditions: login expired, collection stopped, vendor refuses or fails,
    /// and (shared plan only) the worker is offline.
    pub login: bool,
    pub stopped: bool,
    pub vendor: bool,
    pub worker: bool,
    pub to: Target,
}

impl Default for Action {
    fn default() -> Self {
        Action { on: true, after_min: 10, daily_reminder: false, login: true, stopped: true, vendor: true, worker: true, to: Target::default() }
    }
}

/// What follows after the threshold was reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Repeat {
    #[serde(rename = "every_1")]
    Every1,
    /// Nothing: a single message, not even one at 100.
    #[serde(rename = "once")]
    Once,
    /// Every `every` points, counted from the threshold, and at 100.
    #[serde(rename = "every_n")]
    EveryN,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub on: bool,
    /// Percent, 50 to 100.
    pub threshold: i64,
    pub repeat: Repeat,
    /// 2 to 50, for `every_n` only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub every: Option<i64>,
}

impl Rule {
    /// Points between two messages; `None` = only one message.
    fn step(&self) -> Option<i64> {
        match self.repeat {
            Repeat::Every1 => Some(1),
            Repeat::Once => None,
            Repeat::EveryN => Some(self.every.unwrap_or(1).max(1)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    pub weekly: Rule,
    pub five_hour: Rule,
    /// The weekly window of a single model.
    pub model_weekly: Rule,
}

impl Default for Rules {
    fn default() -> Self {
        let r = |on| Rule { on, threshold: 95, repeat: Repeat::Every1, every: None };
        Rules { weekly: r(true), five_hour: r(false), model_weekly: r(false) }
    }
}

impl Rules {
    fn of(&self, kind: &str) -> Option<Rule> {
        let r = match kind {
            "weekly" => self.weekly,
            // The budget of an API key follows the same rule as a weekly limit.
            aiscouter_core::provider::BUDGET => self.weekly,
            "five_hour" => self.five_hour,
            k if k.starts_with("weekly_") => self.model_weekly,
            _ => return None,
        };
        r.on.then_some(r)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Usage {
    pub on: bool,
    pub windows: Rules,
    /// Tell when a window that had reached its threshold starts again.
    pub reset: bool,
    pub to: Target,
}

impl Default for Usage {
    fn default() -> Self {
        Usage { on: true, windows: Rules::default(), reset: true, to: Target::default() }
    }
}

/// Usage notices are held during these hours and summed up afterwards.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Quiet {
    pub on: bool,
    /// `HH:MM` in the configured time zone; may cross midnight.
    pub from: String,
    pub to: String,
}

impl Default for Quiet {
    fn default() -> Self {
        Quiet { on: false, from: "22:00".into(), to: "08:00".into() }
    }
}

fn hhmm(s: &str) -> Option<i64> {
    let (h, m) = s.split_once(':')?;
    let n = |x: &str, max: i64| if x.len() == 2 { x.parse::<i64>().ok().filter(|v| (0..max).contains(v)) } else { None };
    Some(n(h, 24)? * 60 + n(m, 60)?)
}

impl Quiet {
    pub fn now(&self, now: i64, utc_offset_min: i64) -> bool {
        let (Some(a), Some(b)) = (hhmm(&self.from), hhmm(&self.to)) else { return false };
        let t = (now.div_euclid(60) + utc_offset_min).rem_euclid(1440);
        self.on && if a <= b { (a..b).contains(&t) } else { t >= a || t < b }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Plan {
    pub action: Action,
    pub usage: Usage,
    pub quiet: Quiet,
}

/// What is different for one account.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Item {
    /// No notices at all about this account.
    pub off: bool,
    /// Own thresholds; absent = the plan's.
    pub windows: Option<Rules>,
}

fn check_rules(r: &Rules) -> Did<()> {
    for x in [r.weekly, r.five_hour, r.model_weekly] {
        if !(50..=100).contains(&x.threshold) {
            return Err("invalid_threshold".into());
        }
        let ok = match x.repeat {
            Repeat::EveryN => x.every.is_some_and(|n| (2..=50).contains(&n)),
            _ => x.every.is_none(),
        };
        if !ok {
            return Err("invalid_repeat".into());
        }
    }
    Ok(())
}

impl Item {
    pub fn check(&self) -> Did<()> {
        self.windows.as_ref().map_or(Ok(()), check_rules)
    }
}

impl Plan {
    /// Check a plan for `owner` ([`SHARED`] or a person) and drop what does not
    /// apply: only admins choose other people, and nobody names a channel that
    /// is not theirs.
    pub fn clean(mut self, conn: &Connection, owner: &str) -> Did<Plan> {
        if !(1..=1440).contains(&self.action.after_min) {
            return Err("invalid_after_min".into());
        }
        check_rules(&self.usage.windows)?;
        if hhmm(&self.quiet.from).is_none() || hhmm(&self.quiet.to).is_none() || self.quiet.from == self.quiet.to {
            return Err("invalid_quiet_hours".into());
        }
        for t in [&mut self.action.to, &mut self.usage.to] {
            if is_person(owner) && !(t.people.is_empty() && t.groups.is_empty()) {
                return Err("not_allowed".into());
            }
            // A group's notices go to its members and to the channels admins allowed for it.
            if is_group(owner) && (t.admins || t.groups.iter().any(|g| g != owner)) {
                return Err("not_allowed".into());
            }
            for (list, sql, code) in [
                (
                    &mut t.channels,
                    "SELECT EXISTS(SELECT 1 FROM channels c WHERE c.id = ?1 AND (c.owner = ?2 OR (?2 LIKE 'g-%' AND c.owner = ''
                        AND EXISTS(SELECT 1 FROM channel_groups x WHERE x.channel_id = c.id AND x.group_id = ?2))))",
                    "unknown_channel",
                ),
                (&mut t.people, "SELECT EXISTS(SELECT 1 FROM people WHERE id = ?1 AND (?2 = '' OR EXISTS(SELECT 1 FROM group_people g WHERE g.group_id = ?2 AND g.person_id = ?1)))", "unknown_person"),
                (&mut t.groups, "SELECT EXISTS(SELECT 1 FROM people_groups WHERE id = ?1 AND (?2 = '' OR id = ?2))", "unknown_group"),
            ] {
                let mut seen = HashSet::new();
                list.retain(|x| seen.insert(x.clone()));
                for id in list.iter() {
                    if !conn.query_row(sql, params![id, owner], |r| r.get::<_, bool>(0))? {
                        return Err(code.into());
                    }
                }
            }
        }
        Ok(self)
    }

    /// What a group starts with: its members, on the page.
    pub fn for_group(group: &str) -> Plan {
        let mut p = Plan::default();
        for t in [&mut p.action.to, &mut p.usage.to] {
            *t = Target { admins: false, groups: vec![group.to_string()], ..Target::default() };
        }
        p
    }

    /// The starting plan of new people has no channels.
    pub fn as_default(mut self) -> Plan {
        for t in [&mut self.action.to, &mut self.usage.to] {
            *t = Target { in_app: t.in_app, mail: t.mail, ..Target::default() };
        }
        self
    }
}

const DEFAULTS: &str = "notice_defaults";

/// What new people start with.
pub fn defaults(conn: &Connection) -> rusqlite::Result<Plan> {
    Ok(settings::raw(conn, DEFAULTS)?.and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default())
}

pub fn set_defaults(conn: &Connection, p: &Plan) -> rusqlite::Result<()> {
    settings::set(conn, DEFAULTS, p)
}

pub fn plan(conn: &Connection, owner: &str) -> rusqlite::Result<Plan> {
    let own: Option<String> = conn.query_row("SELECT value FROM notice_plans WHERE owner = ?1", [owner], |r| r.get(0)).optional()?;
    match own.and_then(|v| serde_json::from_str(&v).ok()) {
        Some(p) => Ok(p),
        None if owner == SHARED => Ok(Plan::default()),
        None if is_group(owner) => Ok(Plan::for_group(owner)),
        None => defaults(conn),
    }
}

pub fn set_plan(conn: &Connection, owner: &str, p: &Plan) -> rusqlite::Result<()> {
    let v = serde_json::to_string(p).unwrap_or_default();
    conn.execute("INSERT INTO notice_plans (owner, value) VALUES (?1, ?2) ON CONFLICT(owner) DO UPDATE SET value = excluded.value", params![owner, v]).map(|_| ())
}

/// A new person gets a copy of the defaults, so changing those later does not
/// change what people have.
pub fn welcome(conn: &Connection, person: &str) -> rusqlite::Result<()> {
    set_plan(conn, person, &defaults(conn)?)
}

pub fn items(conn: &Connection) -> rusqlite::Result<HashMap<String, Item>> {
    conn.prepare("SELECT account_id, value FROM notice_items")?
        .query_map([], |r| Ok((r.get(0)?, serde_json::from_str(&r.get::<_, String>(1)?).unwrap_or_default())))?
        .collect()
}

pub fn set_item(conn: &Connection, account: &str, i: &Item) -> rusqlite::Result<()> {
    if *i == Item::default() {
        return conn.execute("DELETE FROM notice_items WHERE account_id = ?1", [account]).map(|_| ());
    }
    let v = serde_json::to_string(i).unwrap_or_default();
    conn.execute("INSERT INTO notice_items (account_id, value) VALUES (?1, ?2) ON CONFLICT(account_id) DO UPDATE SET value = excluded.value", params![account, v]).map(|_| ())
}

/// A group is gone: its plan and everything on its way.
pub fn forget_group(conn: &Connection, group: &str) -> rusqlite::Result<()> {
    forget_owner(conn, group)?;
    conn.execute("DELETE FROM channel_groups WHERE group_id = ?1", [group]).map(|_| ())
}

/// A person is gone: their plan, channels and everything on its way.
pub fn forget_owner(conn: &Connection, person: &str) -> rusqlite::Result<()> {
    for t in ["notice_plans", "channels", "usage_events", "incidents", "outbox"] {
        conn.execute(&format!("DELETE FROM {t} WHERE owner = ?1"), [person])?;
    }
    Ok(())
}

pub fn forget_account(conn: &Connection, id: &str) -> rusqlite::Result<()> {
    crate::watches::forget_account(conn, id)?;
    crate::report::set_price(conn, id, None)?;
    for (t, c) in [("notice_items", "account_id"), ("usage_state", "account_id"), ("incidents", "key")] {
        conn.execute(&format!("DELETE FROM {t} WHERE {c} = ?1"), [id])?;
    }
    Ok(())
}

// ---- channels --------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Channel {
    pub id: String,
    pub owner: String,
    /// `google_chat`, `slack`, `teams` or `generic`.
    pub kind: String,
    pub name: String,
    /// The whole address is a secret. Empty after restoring a backup without
    /// logins: it has to be entered again.
    pub url: String,
    pub allow_private: bool,
    pub enabled: bool,
    pub last_at: Option<i64>,
    pub last_error: Option<String>,
    /// Google Chat refused a card here and took the same as text.
    pub plain: bool,
}

const CHANNEL: &str = "id, owner, kind, name, url, allow_private, enabled, last_at, last_error, plain";

fn channel_row(r: &rusqlite::Row) -> rusqlite::Result<Channel> {
    Ok(Channel {
        id: r.get(0)?,
        owner: r.get(1)?,
        kind: r.get(2)?,
        name: r.get(3)?,
        url: r.get(4)?,
        allow_private: r.get(5)?,
        enabled: r.get(6)?,
        last_at: r.get(7)?,
        last_error: r.get(8)?,
        plain: r.get(9)?,
    })
}

/// The channels of a plan. A group has none of its own: it may use the shared
/// ones that admins allowed for it.
pub fn channels(conn: &Connection, owner: &str) -> rusqlite::Result<Vec<Channel>> {
    if is_group(owner) {
        return conn
            .prepare(&format!("SELECT {CHANNEL} FROM channels WHERE owner = '' AND id IN (SELECT channel_id FROM channel_groups WHERE group_id = ?1) ORDER BY created_at, id"))?
            .query_map([owner], channel_row)?
            .collect();
    }
    conn.prepare(&format!("SELECT {CHANNEL} FROM channels WHERE owner = ?1 ORDER BY created_at, id"))?.query_map([owner], channel_row)?.collect()
}

pub fn channel(conn: &Connection, owner: &str, id: &str) -> Did<Channel> {
    if is_group(owner) {
        return channels(conn, owner)?.into_iter().find(|c| c.id == id).ok_or(crate::Fail::Code("unknown_channel"));
    }
    Ok(conn.query_row(&format!("SELECT {CHANNEL} FROM channels WHERE owner = ?1 AND id = ?2"), params![owner, id], channel_row).optional()?.ok_or("unknown_channel")?)
}

/// Groups that may use a shared channel.
pub fn channel_groups(conn: &Connection) -> rusqlite::Result<HashMap<String, Vec<String>>> {
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    for row in conn.prepare("SELECT channel_id, group_id FROM channel_groups ORDER BY group_id")?.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (c, g) = row?;
        out.entry(c).or_default().push(g);
    }
    Ok(out)
}

/// Which groups may use the shared channel `id`. Plans of groups that lose it
/// stop naming it.
pub fn set_channel_groups(conn: &Connection, id: &str, groups: &[String]) -> Did<()> {
    channel(conn, SHARED, id)?;
    for g in groups {
        people::group_name(conn, g)?;
    }
    conn.execute("DELETE FROM channel_groups WHERE channel_id = ?1", [id])?;
    for g in groups {
        conn.execute("INSERT OR IGNORE INTO channel_groups (channel_id, group_id) VALUES (?1, ?2)", params![id, g])?;
    }
    prune_group_channels(conn)?;
    Ok(())
}

/// Group plans name only channels the group may still use.
fn prune_group_channels(conn: &Connection) -> rusqlite::Result<()> {
    let owners: Vec<String> = conn.prepare("SELECT owner FROM notice_plans WHERE owner LIKE 'g-%'")?.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    for o in owners {
        let ok: HashSet<String> = channels(conn, &o)?.into_iter().map(|c| c.id).collect();
        let mut p = plan(conn, &o)?;
        let before = p.clone();
        for t in [&mut p.action.to, &mut p.usage.to] {
            t.channels.retain(|c| ok.contains(c));
        }
        if p != before {
            set_plan(conn, &o, &p)?;
        }
    }
    Ok(())
}

pub fn add_channel(conn: &Connection, owner: &str, kind: &str, name: &str, url: &str, allow_private: bool, now: i64) -> Did<Channel> {
    let n: i64 = conn.query_row("SELECT COUNT(*) FROM channels WHERE owner = ?1", [owner], |r| r.get(0))?;
    if n >= if owner == SHARED { MAX_CHANNELS } else { MAX_OWN_CHANNELS } {
        return Err("too_many".into());
    }
    let id = format!("c-{}", random_hex(8)?);
    conn.execute(
        "INSERT INTO channels (id, owner, kind, name, url, allow_private, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![id, owner, kind, name, url, allow_private, now],
    )?;
    channel(conn, owner, &id)
}

pub fn save_channel(conn: &Connection, c: &Channel) -> rusqlite::Result<()> {
    // Another address is another space, which may well take cards.
    conn.execute("UPDATE channels SET name = ?2, plain = plain AND url = ?3, url = ?3, allow_private = ?4, enabled = ?5 WHERE id = ?1", params![c.id, c.name, c.url, c.allow_private, c.enabled]).map(|_| ())
}

pub fn drop_channel(conn: &Connection, owner: &str, id: &str) -> Did<Channel> {
    let c = channel(conn, owner, id)?;
    conn.execute("DELETE FROM channels WHERE id = ?1", [id])?;
    conn.execute("DELETE FROM outbox WHERE channel = ?1", [id])?;
    conn.execute("DELETE FROM channel_groups WHERE channel_id = ?1", [id])?;
    let mut p = plan(conn, owner)?;
    for t in [&mut p.action.to, &mut p.usage.to] {
        t.channels.retain(|x| x != id);
    }
    set_plan(conn, owner, &p)?;
    prune_group_channels(conn)?;
    Ok(c)
}

// ---- messages --------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Cause {
    Login,
    Stopped,
    Vendor,
    Worker,
}

impl Cause {
    fn text(self) -> &'static str {
        match self {
            Cause::Login => "login",
            Cause::Stopped => "stopped",
            Cause::Vendor => "vendor",
            Cause::Worker => "worker",
        }
    }
    fn parse(s: &str) -> Option<Cause> {
        [Cause::Login, Cause::Stopped, Cause::Vendor, Cause::Worker].into_iter().find(|c| c.text() == s)
    }
}

/// One account (or the worker) in a message.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Line {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_id: Option<String>,
    #[serde(default)]
    pub name: String,
    /// `claude` or `codex`: which icon goes with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<Cause>,
    /// Usage: kind of the window and the model's name, if it is one model's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Absent in a usage line: the window started again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_percent: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<String>,
    /// [`Event::Ownership`]: what happened, seen from the one who is told, and
    /// the admin who did it. Somebody who lost the account gets no id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moved: Option<Moved>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
}

/// What became of an account whose owner changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Moved {
    ToYou,
    ToShared,
    ToOther,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    Problem,
    Reminder,
    Recovered,
    Usage,
    /// What came together during quiet hours.
    UsageSummary,
    /// Already above the threshold when the notices were switched on.
    UsagePresent,
    /// An account became somebody else's. For the people concerned only, in
    /// the list on the page, whatever their plans say.
    Ownership,
    /// An account that somebody waited for opened again ([`crate::watches`]).
    /// For that person only: in the list and by mail, never to a channel.
    WatchOpen,
    Test,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Body {
    pub event: Event,
    pub at: String,
    pub lines: Vec<Line>,
    /// Messages about the same incident share it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
}

/// How to write times and which language.
#[derive(Debug, Clone)]
pub struct Style {
    pub lang: Lang,
    pub utc_offset_min: i64,
    /// Link to the page, if its address is known.
    pub url: Option<String>,
    /// Where Google Chat finds the icons ([`settings::ICONS`]); `None`: no icons.
    pub icons: Option<String>,
}

fn clock(ts: &str, st: &Style) -> String {
    use time::{format_description::well_known::Rfc3339, OffsetDateTime};
    let Some(d) = OffsetDateTime::parse(ts, &Rfc3339).ok().and_then(|d| OffsetDateTime::from_unix_timestamp(d.unix_timestamp() + st.utc_offset_min * 60).ok()) else { return String::new() };
    let wd = d.weekday().number_days_from_monday() as usize;
    let (m, day, h, min) = (d.month() as u8, d.day(), d.hour(), d.minute());
    match st.lang {
        Lang::Ko => format!("{m}/{day} ({}) {h:02}:{min:02}", ["월", "화", "수", "목", "금", "토", "일"][wd]),
        Lang::En => format!("{} {m}/{day} {h:02}:{min:02}", ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][wd]),
    }
}

/// Cut, not rounded: 99.96 is not 100 yet.
fn percent(v: f64) -> String {
    let t = (v * 10.0 + 1e-6).floor() / 10.0;
    if t.fract() == 0.0 { format!("{t:.0}%") } else { format!("{t:.1}%") }
}

impl Line {
    fn render(&self, event: Event, st: &Style) -> String {
        let ko = st.lang == Lang::Ko;
        if event == Event::Test {
            return if ko { "예시 계정: 알림이 이런 모양으로 나옵니다." } else { "Example account: notices look like this." }.into();
        }
        let name = strip_emails(&self.name);
        if event == Event::WatchOpen {
            let name = vendor(self.provider.as_deref()).map_or(name.clone(), |v| format!("{v} {name}"));
            return if ko { format!("{name}: 다시 열려서 지금 쓸 수 있습니다.") } else { format!("{name}: open again, usable now.") };
        }
        if let Some(m) = self.moved {
            return match (m, ko) {
                (Moved::ToYou, true) => format!("{name}: 내 계정이 되었습니다. 나와 관리자에게만 보입니다."),
                (Moved::ToYou, false) => format!("{name}: this is your own account now. Only you and the admins see it."),
                (Moved::ToShared, true) => format!("{name}: 팀 계정이 되었습니다. 저장된 로그인도 함께 넘어갔고 이제 관리자가 관리합니다."),
                (Moved::ToShared, false) => format!("{name}: this is a team account now. Its saved login went with it, and the admins manage it."),
                (Moved::ToOther, true) => format!("{name}: 다른 사람의 계정이 되었습니다. 저장된 로그인도 함께 넘어갔습니다."),
                (Moved::ToOther, false) => format!("{name}: this is another person's account now. Its saved login went with it."),
            };
        }
        if let Some(kind) = &self.window {
            let w = match (kind.as_str(), &self.model) {
                ("five_hour", _) => if ko { "5시간" } else { "5 hours" }.to_string(),
                (aiscouter_core::provider::BUDGET, _) => if ko { "예산" } else { "budget" }.to_string(),
                (_, Some(m)) => if ko { format!("{} 주간", strip_emails(m)) } else { format!("{} weekly", strip_emails(m)) },
                _ => if ko { "주간" } else { "weekly" }.to_string(),
            };
            let at = self.resets_at.as_deref().map(|t| clock(t, st)).filter(|t| !t.is_empty());
            return match (self.used_percent, at) {
                (None, _) if ko => format!("{name} {w} 초기화됨, 다시 쓸 수 있습니다"),
                (None, _) => format!("{name} {w}: reset, available again"),
                (Some(v), at) if v >= 100.0 => match at {
                    Some(t) if ko => format!("{name} {w} 소진, {t} 다시 열림"),
                    Some(t) => format!("{name} {w}: used up, opens again {t}"),
                    None if ko => format!("{name} {w} 소진"),
                    None => format!("{name} {w}: used up"),
                },
                (Some(v), Some(t)) if ko => format!("{name} {w} {} 사용, {t} 초기화", percent(v)),
                (Some(v), Some(t)) => format!("{name} {w}: {} used, resets {t}", percent(v)),
                (Some(v), None) if ko => format!("{name} {w} {} 사용", percent(v)),
                (Some(v), None) => format!("{name} {w}: {} used", percent(v)),
            };
        }
        let worker = self.cause == Some(Cause::Worker);
        if event == Event::Recovered {
            return match (ko, worker) {
                (true, true) => "수집 프로그램(worker)이 다시 연결되었습니다.".into(),
                (false, true) => "The collector (worker) is connected again.".into(),
                (true, false) => format!("{name}: 다시 정상입니다."),
                (false, false) => format!("{name}: working again."),
            };
        }
        match (self.cause, ko) {
            (Some(Cause::Login), true) => format!("{name}: 로그인이 만료되었습니다. 화면에서 다시 로그인하세요."),
            (Some(Cause::Login), false) => format!("{name}: the login has expired. Log in again on the page."),
            (Some(Cause::Stopped), true) => format!("{name}: 사용량 수집이 멈췄습니다. 화면에서 계정 상태를 확인하세요."),
            (Some(Cause::Stopped), false) => format!("{name}: collection has stopped. Check the account on the page."),
            (Some(Cause::Vendor), true) => format!("{name}: 업체가 요청을 거부하거나 오류로 답합니다. 계속되면 업체의 계정 화면을 확인하세요."),
            (Some(Cause::Vendor), false) => format!("{name}: the vendor refuses requests or answers with errors. If this goes on, check the account with the vendor."),
            (Some(Cause::Worker), true) => "수집 프로그램(worker)과 연결이 끊겨 모든 계정의 수집이 멈췄습니다. 서버에서 worker 컨테이너를 확인하세요.".into(),
            (Some(Cause::Worker), false) => "The collector (worker) is offline, so no account is being collected. Check the worker container on the server.".into(),
            (None, _) => name,
        }
    }
}

/// Name of a provider that has an icon.
pub fn vendor(provider: Option<&str>) -> Option<&'static str> {
    match provider {
        Some("claude") => Some("Claude"),
        Some("codex") => Some("Codex"),
        _ => None, // the icon folder has no picture that is known to exist
    }
}

/// What a message says about one account, for the forms with icons.
pub struct Part {
    pub provider: Option<String>,
    pub lines: Vec<String>,
}

impl Body {
    /// Two accounts that do not exist, so that a test shows what it will be like.
    pub fn test(now: i64) -> Body {
        let line = |p: &str| Line { name: "example".into(), provider: Some(p.into()), ..Line::default() };
        Body { event: Event::Test, at: fmt_ts(now), lines: vec![line("claude"), line("codex")], thread: None }
    }

    /// The lines of [`Body::text`], those of one account together, and how many
    /// were left out.
    pub fn parts(&self, st: &Style) -> (Vec<Part>, usize) {
        let mut out: Vec<(Option<&str>, Part)> = vec![];
        for l in self.lines.iter().take(MAX_LINES) {
            let (id, text) = (l.account_id.as_deref(), l.render(self.event, st));
            match out.iter_mut().find(|p| id.is_some() && p.0 == id) {
                Some(p) => p.1.lines.push(text),
                None => out.push((id, Part { provider: l.provider.clone(), lines: vec![text] })),
            }
        }
        (out.into_iter().map(|p| p.1).collect(), self.lines.len().saturating_sub(MAX_LINES))
    }

    pub fn title(&self, lang: Lang) -> &'static str {
        match (self.event, lang) {
            (Event::Problem, Lang::Ko) => "확인이 필요합니다",
            (Event::Problem, Lang::En) => "Needs attention",
            (Event::Reminder, Lang::Ko) => "아직 해결되지 않았습니다",
            (Event::Reminder, Lang::En) => "Still needs attention",
            (Event::Recovered, Lang::Ko) => "해결되었습니다",
            (Event::Recovered, Lang::En) => "Resolved",
            (Event::Usage, Lang::Ko) => "사용량 알림",
            (Event::Usage, Lang::En) => "Usage notice",
            (Event::UsageSummary, Lang::Ko) => "조용한 시간 동안의 사용량",
            (Event::UsageSummary, Lang::En) => "Usage during quiet hours",
            (Event::UsagePresent, Lang::Ko) => "이미 기준을 넘은 사용량",
            (Event::UsagePresent, Lang::En) => "Usage already above the threshold",
            (Event::Ownership, Lang::Ko) => "계정의 주인이 바뀌었습니다",
            (Event::Ownership, Lang::En) => "An account changed hands",
            (Event::WatchOpen, Lang::Ko) => "계정이 다시 열렸습니다",
            (Event::WatchOpen, Lang::En) => "An account is open again",
            (Event::Test, Lang::Ko) => "시험 메시지",
            (Event::Test, Lang::En) => "Test message",
        }
    }

    /// The message without its title: one line each, never an email address.
    pub fn text(&self, st: &Style) -> String {
        let ko = st.lang == Lang::Ko;
        if self.event == Event::Test {
            return if ko { "aiscouter 알림이 이곳으로 도착합니다." } else { "aiscouter notices arrive here." }.into();
        }
        let mut out: Vec<String> = self.lines.iter().take(MAX_LINES).map(|l| l.render(self.event, st)).collect();
        out.extend(and_more(self.lines.len().saturating_sub(MAX_LINES), st.lang));
        out.join("\n")
    }
}

pub fn and_more(n: usize, lang: Lang) -> Option<String> {
    (n > 0).then(|| if lang == Lang::Ko { format!("외 {n}개") } else { format!("and {n} more") })
}

/// The lines that `sight` covers. The worker's state is for admins.
fn visible(conn: &Connection, sight: &Sight, admin: bool, lines: &[Line]) -> rusqlite::Result<Vec<Line>> {
    let mut out = Vec::new();
    for mut l in lines.iter().cloned() {
        let ok = match &l.account_id {
            Some(id) => match sight.account(conn, id)? {
                Some(m) => {
                    l.provider = Some(m.provider);
                    true
                }
                None => false,
            },
            None => admin,
        };
        if ok {
            out.push(l);
        }
    }
    Ok(out)
}

/// Without accounts that became somebody else's since the message was queued:
/// what it says was meant for the plan of the former owner.
fn still_owned(conn: &Connection, owner: &str, lines: Vec<Line>) -> rusqlite::Result<Vec<Line>> {
    let mut out = Vec::with_capacity(lines.len());
    for l in lines {
        let now = match &l.account_id {
            Some(id) => registry::live(conn, id)?.map(|m| m.plan_owner()),
            None => Some(SHARED.to_string()),
        };
        if now.as_deref() == Some(owner) {
            out.push(l);
        }
    }
    Ok(out)
}

/// Who gets a message of `owner`'s plan, as far as people are concerned.
fn recipients(conn: &Connection, owner: &str, to: &Target) -> rusqlite::Result<Vec<Person>> {
    if is_person(owner) {
        return Ok(people::find(conn, owner)?.filter(|p| p.active).into_iter().collect());
    }
    if is_group(owner) {
        // Members only, also when one named in the plan has left since.
        let members: BTreeSet<String> = conn.prepare("SELECT person_id FROM group_people WHERE group_id = ?1")?.query_map([owner], |r| r.get(0))?.collect::<Result<_, _>>()?;
        let all = to.groups.iter().any(|g| g == owner);
        return Ok(people::all(conn)?.into_iter().filter(|p| p.active && members.contains(&p.id) && (all || to.people.contains(&p.id))).collect());
    }
    let mut ids: BTreeSet<String> = to.people.iter().cloned().collect();
    for g in &to.groups {
        for id in conn.prepare("SELECT person_id FROM group_people WHERE group_id = ?1")?.query_map([g], |r| r.get::<_, String>(0))? {
            ids.insert(id?);
        }
    }
    Ok(people::all(conn)?.into_iter().filter(|p| p.active && (ids.contains(&p.id) || (to.admins && p.admin))).collect())
}

/// What a channel of this plan may be told about: what its owner sees.
fn channel_sight(conn: &Connection, owner: &str) -> rusqlite::Result<Sight> {
    if owner == SHARED {
        return Ok(Sight::shared_password(false));
    }
    if is_group(owner) {
        return Sight::group(conn, owner);
    }
    people::find(conn, owner)?.map_or(Ok(Sight::nobody()), |p| Sight::person(conn, &p))
}

/// Put a message into the lists and the outbox of everybody it is for.
fn send(conn: &Connection, owner: &str, to: &Target, body: &Body, now: i64) -> rusqlite::Result<()> {
    let json = |b: &Body| serde_json::to_string(b).unwrap_or_default();
    let lines = visible(conn, &channel_sight(conn, owner)?, owner == SHARED, &body.lines)?;
    if !lines.is_empty() {
        let b = json(&Body { lines, ..body.clone() });
        for c in channels(conn, owner)?.iter().filter(|c| c.enabled && !c.url.is_empty() && to.channels.contains(&c.id)) {
            conn.execute("INSERT INTO outbox (owner, channel, body, next_at, created_at) VALUES (?1, ?2, ?3, ?4, ?4)", params![owner, c.id, b, now])?;
        }
    }
    let smtp = settings::load(conn)?.smtp.is_some();
    for p in recipients(conn, owner, to)? {
        let lines = visible(conn, &Sight::person(conn, &p)?, p.admin, &body.lines)?;
        if lines.is_empty() {
            continue;
        }
        let b = json(&Body { lines, ..body.clone() });
        if to.in_app {
            add_notice(conn, &p.id, &b, false, now)?;
        }
        // The one thing people decide about shared notices: no mail copies.
        if to.mail && smtp && (is_person(owner) || p.mail_notices) {
            conn.execute("INSERT INTO outbox (owner, person_id, body, next_at, created_at) VALUES (?1, ?2, ?3, ?4, ?4)", params![owner, p.id, b, now])?;
        }
    }
    Ok(())
}

// ---- in-app list -----------------------------------------------------------

pub(crate) fn add_notice(conn: &Connection, person: &str, body: &str, read: bool, now: i64) -> rusqlite::Result<()> {
    conn.execute("INSERT INTO notices (person_id, t, body, read_at) VALUES (?1, ?2, ?3, ?4)", params![person, now, body, read.then_some(now)])?;
    conn.execute("DELETE FROM notices WHERE person_id = ?1 AND id <= (SELECT id FROM notices WHERE person_id = ?1 ORDER BY id DESC LIMIT 1 OFFSET ?2)", params![person, KEEP_NOTICES]).map(|_| ())
}

/// Tell `person` that an account came to them or went away. Several in a row
/// become one notice. What somebody did themselves is listed as read.
#[allow(clippy::too_many_arguments)]
pub fn tell_moved(conn: &Connection, person: &str, id: &str, name: &str, what: Moved, by: &str, read: bool, now: i64) -> Did<()> {
    let line = Line { account_id: (what == Moved::ToYou).then(|| id.to_string()), name: name.into(), moved: Some(what), by: Some(by.into()), ..Line::default() };
    let last: Option<(i64, String)> = conn
        .query_row("SELECT id, body FROM (SELECT * FROM notices WHERE person_id = ?1 ORDER BY id DESC LIMIT 1) WHERE t >= ?2 AND (read_at IS NOT NULL) = ?3", params![person, now - 60, read], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    if let Some((at, mut b)) = last.and_then(|(at, b)| Some((at, serde_json::from_str::<Body>(&b).ok()?))).filter(|(_, b)| b.event == Event::Ownership) {
        b.lines.push(line);
        conn.execute("UPDATE notices SET body = ?2 WHERE id = ?1", params![at, serde_json::to_string(&b).unwrap_or_default()])?;
        return Ok(());
    }
    let b = Body { event: Event::Ownership, at: fmt_ts(now), lines: vec![line], thread: None };
    Ok(add_notice(conn, person, &serde_json::to_string(&b).unwrap_or_default(), read, now)?)
}

pub struct Notice {
    pub id: i64,
    pub t: i64,
    pub body: Body,
    pub read: bool,
}

/// Newest first, without anything the person may not see (any more).
pub fn notices(conn: &Connection, p: &Person, before: Option<i64>, limit: i64) -> rusqlite::Result<Vec<Notice>> {
    let sight = Sight::person(conn, p)?;
    let all: Vec<(i64, i64, String, bool)> = conn
        .prepare("SELECT id, t, body, read_at IS NOT NULL FROM notices WHERE person_id = ?1 AND id < ?2 ORDER BY id DESC")?
        .query_map(params![p.id, before.unwrap_or(i64::MAX)], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for (id, t, b, read) in all {
        let Ok(mut body) = serde_json::from_str::<Body>(&b) else { continue };
        // Written for this person alone; whoever lost an account is told so.
        if body.event != Event::Ownership {
            body.lines = visible(conn, &sight, p.admin, &body.lines)?;
        }
        if !body.lines.is_empty() {
            out.push(Notice { id, t, body, read });
        }
        if out.len() as i64 >= limit {
            break;
        }
    }
    Ok(out)
}

pub fn mark_read(conn: &Connection, person: &str, up_to: i64, now: i64) -> rusqlite::Result<()> {
    conn.execute("UPDATE notices SET read_at = ?3 WHERE person_id = ?1 AND id <= ?2 AND read_at IS NULL", params![person, up_to, now]).map(|_| ())
}

// ---- outbox ----------------------------------------------------------------

pub struct Mail {
    pub to: String,
    pub smtp: settings::Smtp,
    pub password: Option<String>,
}

pub enum Way {
    Channel(Channel),
    Mail(Mail),
}

pub struct Due {
    pub id: i64,
    pub owner: String,
    pub body: Body,
    pub tries: i64,
    pub way: Way,
}

const RETRY: [i64; 5] = [30, 120, 600, 3600, 3 * 3600];

/// What has to be sent now, checked again: a recipient who lost access, an
/// account that belongs to somebody else by now, a channel that was switched off and a message older than a day are dropped.
/// At most 20 per destination, so that a long queue hides no other.
pub fn due(conn: &Connection, now: i64) -> rusqlite::Result<Vec<Due>> {
    conn.execute("DELETE FROM outbox WHERE created_at < ?1", [now - DAY])?;
    // id, owner, channel, person, body, tries
    type Row = (i64, String, Option<String>, Option<String>, String, i64);
    let rows: Vec<Row> = conn
        .prepare("SELECT id, owner, channel, person_id, body, tries FROM (
            SELECT *, ROW_NUMBER() OVER (PARTITION BY COALESCE(channel, '') ORDER BY id) AS n FROM outbox WHERE next_at <= ?1)
         WHERE n <= 20 ORDER BY id")?
        .query_map([now], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?
        .collect::<Result<_, _>>()?;
    let set = settings::load(conn)?;
    let mut out = Vec::new();
    for (id, owner, ch, person, body, tries) in rows {
        let found = (|| -> rusqlite::Result<Option<Due>> {
            let Ok(mut body) = serde_json::from_str::<Body>(&body) else { return Ok(None) };
            let way = match (ch, person) {
                (Some(c), _) => match channel(conn, &owner, &c) {
                    Ok(c) if c.enabled && !c.url.is_empty() => {
                        body.lines = still_owned(conn, &owner, visible(conn, &channel_sight(conn, &owner)?, owner == SHARED, &body.lines)?)?;
                        if body.lines.is_empty() {
                            return Ok(None);
                        }
                        Way::Channel(c)
                    }
                    _ => return Ok(None),
                },
                (None, Some(p)) => {
                    let (Some(p), Some(smtp)) = (people::find(conn, &p)?.filter(|p| p.active), set.smtp.clone()) else { return Ok(None) };
                    body.lines = visible(conn, &Sight::person(conn, &p)?, p.admin, &body.lines)?;
                    // A watch is the person's own, whoever owns the account.
                    if body.event != Event::WatchOpen {
                        body.lines = still_owned(conn, &owner, body.lines)?;
                    }
                    // A watch mail also stops when the person turned mail off while it waited.
                    if body.lines.is_empty() || ((!is_person(&owner) || body.event == Event::WatchOpen) && !p.mail_notices) {
                        return Ok(None);
                    }
                    Way::Mail(Mail { to: p.email, smtp, password: settings::raw(conn, settings::SMTP_PASSWORD)? })
                }
                _ => return Ok(None),
            };
            Ok(Some(Due { id, owner: owner.clone(), body, tries, way }))
        })()?;
        match found {
            Some(d) => out.push(d),
            None => drop(conn.execute("DELETE FROM outbox WHERE id = ?1", [id])?),
        }
    }
    Ok(out)
}

/// `Ok`, or an error text (never with an address in it) and whether trying
/// again makes sense.
pub type Sent = Result<(), (String, bool)>;

pub fn delivered(conn: &Connection, d: &Due, r: &Sent, now: i64) -> rusqlite::Result<()> {
    let err = r.as_ref().err();
    match &d.way {
        Way::Channel(c) => drop(conn.execute("UPDATE channels SET last_at = ?2, last_error = ?3 WHERE id = ?1", params![c.id, now, err.map(|e| &e.0)])?),
        Way::Mail(_) => note_mail(conn, r, now)?,
    }
    match err {
        Some((_, true)) if (d.tries as usize) < RETRY.len() => postpone(conn, d.id, d.tries + 1, now + RETRY[d.tries as usize]),
        _ => conn.execute("DELETE FROM outbox WHERE id = ?1", [d.id]).map(|_| ()),
    }
}

pub fn note_mail(conn: &Connection, r: &Sent, now: i64) -> rusqlite::Result<()> {
    settings::set(conn, settings::SMTP_LAST, &serde_json::json!({ "at": fmt_ts(now), "error": r.as_ref().err().map(|e| &e.0) }))
}

pub fn postpone(conn: &Connection, id: i64, tries: i64, next_at: i64) -> rusqlite::Result<()> {
    conn.execute("UPDATE outbox SET tries = ?2, next_at = ?3 WHERE id = ?1", params![id, tries, next_at]).map(|_| ())
}

// ---- what there is to watch ------------------------------------------------

/// What the hub knows besides the database.
#[derive(Debug, Clone, Default)]
pub struct World {
    pub now: i64,
    pub stale_secs: i64,
    pub utc_offset_min: i64,
    /// `online`, `offline` or `unknown` (the hub has just started).
    pub worker: &'static str,
    /// Accounts whose collector process keeps failing.
    pub broken: HashSet<String>,
    pub open_ingest: bool,
}

struct Watched {
    id: String,
    name: String,
    owner: String,
    /// Collection is on.
    on: bool,
    status: Option<String>,
    stale: bool,
    last_ok: Option<i64>,
    windows: Vec<Window>,
}

fn watched(conn: &Connection, w: &World) -> rusqlite::Result<Vec<Watched>> {
    conn.prepare(&format!(
        "SELECT m.account_id, COALESCE(m.label, m.account_id), COALESCE(m.owner, m.group_id, ''), {}, a.status, a.updated_at, a.last_ok_at, COALESCE(a.windows, '[]')
         FROM managed m LEFT JOIN accounts a ON a.account_id = m.account_id WHERE m.deleted_at IS NULL ORDER BY m.sort, m.account_id",
        registry::COLLECTS
    ))?
    .query_map([], |r| {
        Ok(Watched {
            id: r.get(0)?,
            name: r.get(1)?,
            owner: r.get(2)?,
            on: r.get(3)?,
            status: r.get(4)?,
            stale: r.get::<_, Option<i64>>(5)?.is_some_and(|t| w.now - t > w.stale_secs),
            last_ok: r.get(6)?,
            windows: serde_json::from_str(&r.get::<_, String>(7)?).unwrap_or_default(),
        })
    })?
    .collect()
}

/// Plans by owner, read once per round.
fn plans(conn: &Connection, all: &[Watched]) -> rusqlite::Result<BTreeMap<String, Plan>> {
    let mut out = BTreeMap::from([(SHARED.to_string(), plan(conn, SHARED)?)]);
    for a in all {
        if !out.contains_key(&a.owner) {
            out.insert(a.owner.clone(), plan(conn, &a.owner)?);
        }
    }
    Ok(out)
}

/// Both engines, once. Call it in a transaction every half minute or so.
pub fn round(conn: &Connection, w: &World) -> Did<()> {
    let all = watched(conn, w)?;
    let plans = plans(conn, &all)?;
    let items = items(conn)?;
    if registry::exported_at(conn)?.is_some() {
        // Collection rests on purpose: no problems, and no late recoveries.
        conn.execute("DELETE FROM incidents", [])?;
        return Ok(());
    }
    action_round(conn, w, &all, &plans, &items)?;
    usage_round(conn, w, &all, &plans, &items)?;
    crate::watches::fire(conn, w.now).map(|_| ())
}

/// An account belongs to somebody else now, whose settings count from here on.
/// How it stands at this moment is where they start: nothing is told about it.
pub fn moved(conn: &Connection, w: &World, id: &str) -> Did<()> {
    for (t, c) in [("notice_items", "account_id"), ("usage_state", "account_id"), ("incidents", "key"), ("usage_events", "json_extract(line, '$.account_id')")] {
        conn.execute(&format!("DELETE FROM {t} WHERE {c} = ?1"), [id])?;
    }
    if registry::exported_at(conn)?.is_some() {
        return Ok(());
    }
    let Some(a) = watched(conn, w)?.into_iter().find(|a| a.id == id) else { return Ok(()) };
    let p = plan(conn, &a.owner)?;
    if let Seen::Bad(c) = look(&a, &p.action, false, w) {
        // As if told already, so that its end and a reminder are still news.
        conn.execute("INSERT INTO incidents (key, owner, cause, since, told, told_at, thread) VALUES (?1, ?2, ?3, ?4, ?3, ?4, ?5)", params![id, a.owner, c.text(), w.now, random_hex(8)?])?;
    }
    let Some(t) = a.last_ok.filter(|_| p.usage.on) else { return Ok(()) };
    for win in &a.windows {
        let Some(rule) = p.usage.windows.of(&win.kind) else { continue };
        remember(conn, id, &win.kind, &rule, &Sample::of(win, t), level(win.used_percent, &rule))?;
    }
    Ok(())
}

/// After a start the hub has not heard from anybody for a while, which is not
/// the collector's fault: what has not been told yet has to last anew.
pub fn started(conn: &Connection, now: i64) -> rusqlite::Result<()> {
    conn.execute("UPDATE incidents SET since = ?1 WHERE cause IN ('stopped', 'worker') AND told IS NOT cause", [now]).map(|_| ())
}

// ---- action notices --------------------------------------------------------

struct Incident {
    key: String,
    owner: String,
    cause: Cause,
    since: i64,
    told: Option<Cause>,
    told_at: i64,
    thread: Option<String>,
    recovered_at: Option<i64>,
}

fn incidents(conn: &Connection) -> rusqlite::Result<Vec<Incident>> {
    conn.prepare("SELECT key, owner, cause, since, told, COALESCE(told_at, 0), thread, recovered_at FROM incidents ORDER BY since, key")?
        .query_map([], |r| {
            Ok(Incident {
                key: r.get(0)?,
                owner: r.get(1)?,
                cause: Cause::parse(&r.get::<_, String>(2)?).unwrap_or(Cause::Stopped),
                since: r.get(3)?,
                told: r.get::<_, Option<String>>(4)?.as_deref().and_then(Cause::parse),
                told_at: r.get(5)?,
                thread: r.get(6)?,
                recovered_at: r.get(7)?,
            })
        })?
        .collect()
}

/// Key of the incident "the worker is offline" (not a valid account id).
const WORKER: &str = "/worker";

enum Seen {
    /// Not watched (paused, switched off, never logged in): forget it quietly.
    Skip,
    /// Cannot be told at the moment: leave everything as it is.
    Unclear,
    Fine,
    Bad(Cause),
}

fn look(a: &Watched, p: &Action, off: bool, w: &World) -> Seen {
    if !a.on || !p.on || off {
        return Seen::Skip;
    }
    // A new account that nobody has logged in yet is no incident.
    let never = a.last_ok.is_none();
    let cause = match a.status.as_deref() {
        None => return Seen::Skip,
        Some(STATUS_AUTH_ERROR) if never => return Seen::Skip,
        _ if a.stale || w.broken.contains(&a.id) => Some(Cause::Stopped),
        Some(STATUS_AUTH_ERROR) => Some(Cause::Login),
        Some(STATUS_ERROR | STATUS_RATE_LIMITED) => Some(Cause::Vendor),
        _ => None,
    };
    match cause {
        None => Seen::Fine,
        // The worker's own incident says it for all of them.
        Some(Cause::Stopped) if w.worker != "online" && !w.open_ingest => Seen::Unclear,
        Some(Cause::Login) if !p.login => Seen::Skip,
        Some(Cause::Stopped) if !p.stopped => Seen::Skip,
        Some(Cause::Vendor) if !p.vendor => Seen::Skip,
        Some(c) => Seen::Bad(c),
    }
}

fn action_round(conn: &Connection, w: &World, all: &[Watched], plans: &BTreeMap<String, Plan>, items: &HashMap<String, Item>) -> Did<()> {
    let now = w.now;
    let mut seen: HashMap<String, (String, Seen)> = HashMap::new();
    for a in all {
        let off = items.get(&a.id).is_some_and(|i| i.off);
        seen.insert(a.id.clone(), (a.owner.clone(), look(a, &plans[&a.owner].action, off, w)));
    }
    let shared = &plans[SHARED].action;
    let worker = match w.worker {
        _ if !shared.on || !shared.worker || w.open_ingest || !all.iter().any(|a| a.on) => Seen::Skip,
        "online" => Seen::Fine,
        "offline" => Seen::Bad(Cause::Worker),
        _ => Seen::Unclear,
    };
    seen.insert(WORKER.into(), (SHARED.into(), worker));

    let old: HashMap<String, Incident> = incidents(conn)?.into_iter().map(|i| (i.key.clone(), i)).collect();
    for (key, i) in &old {
        match seen.get(key).map(|s| &s.1) {
            None | Some(Seen::Skip) => drop(conn.execute("DELETE FROM incidents WHERE key = ?1", [key])?),
            Some(Seen::Unclear) => {}
            Some(Seen::Fine) if i.told.is_none() => drop(conn.execute("DELETE FROM incidents WHERE key = ?1", [key])?),
            Some(Seen::Fine) => drop(conn.execute("UPDATE incidents SET recovered_at = COALESCE(recovered_at, ?2) WHERE key = ?1", params![key, now])?),
            Some(Seen::Bad(c)) => {
                // Another cause has to last as long as the first one had to.
                // (A clock that was set back starts the wait again.)
                let since = if *c == i.cause && i.since <= now { i.since } else { now };
                conn.execute("UPDATE incidents SET cause = ?2, since = ?3, recovered_at = NULL WHERE key = ?1", params![key, c.text(), since])?;
            }
        }
    }
    for (key, (owner, s)) in &seen {
        if let (Seen::Bad(c), false) = (s, old.contains_key(key)) {
            conn.execute("INSERT INTO incidents (key, owner, cause, since) VALUES (?1, ?2, ?3, ?4)", params![key, owner, c.text(), now])?;
        }
    }

    let names: HashMap<&str, &str> = all.iter().map(|a| (a.id.as_str(), a.name.as_str())).collect();
    let line = |i: &Incident| {
        let id = Some(i.key.clone()).filter(|k| k != WORKER);
        Line { name: names.get(i.key.as_str()).unwrap_or(&"").to_string(), account_id: id, cause: Some(i.cause), ..Line::default() }
    };
    let list = incidents(conn)?;
    for (owner, plan) in plans {
        let p = &plan.action;
        let mine: Vec<&Incident> = list.iter().filter(|i| i.owner == *owner).collect();
        let body = |event, of: &[&Incident], thread: Option<String>| Body { event, at: fmt_ts(now), lines: of.iter().map(|i| line(i)).collect(), thread };

        // New problems: as soon as one is due, unless others are about to be.
        let after = p.after_min * 60;
        let (due, soon): (Vec<&Incident>, Vec<&Incident>) =
            mine.iter().copied().filter(|i| i.recovered_at.is_none() && i.told != Some(i.cause)).partition(|i| now - i.since >= after);
        if let Some(first) = due.iter().map(|i| i.since + after).min().filter(|f| soon.is_empty() || now - f >= GROUP_WAIT) {
            debug_assert!(first <= now);
            let thread = random_hex(8)?;
            for i in &due {
                conn.execute("UPDATE incidents SET told = cause, told_at = ?2, thread = ?3 WHERE key = ?1", params![i.key, now, thread])?;
            }
            send(conn, owner, &p.to, &body(Event::Problem, &due, Some(thread)), now)?;
        }

        // Recoveries and reminders go under the message they belong to.
        let threads: BTreeSet<&String> = mine.iter().filter(|i| i.told.is_some()).filter_map(|i| i.thread.as_ref()).collect();
        for th in threads {
            let (good, open): (Vec<&Incident>, Vec<&Incident>) = mine.iter().copied().filter(|i| i.thread.as_ref() == Some(th)).partition(|i| i.recovered_at.is_some());
            let first = good.iter().filter_map(|i| i.recovered_at).min();
            if first.is_some_and(|f| open.is_empty() || now - f >= GROUP_WAIT) {
                for i in &good {
                    conn.execute("DELETE FROM incidents WHERE key = ?1", [&i.key])?;
                }
                send(conn, owner, &p.to, &body(Event::Recovered, &good, Some(th.clone())), now)?;
            }
            let old: Vec<&Incident> = open.into_iter().filter(|i| i.told == Some(i.cause) && now - i.told_at >= DAY).collect();
            if p.daily_reminder && !old.is_empty() {
                for i in &old {
                    conn.execute("UPDATE incidents SET told_at = ?2 WHERE key = ?1", params![i.key, now])?;
                }
                send(conn, owner, &p.to, &body(Event::Reminder, &old, Some(th.clone())), now)?;
            }
        }
    }
    Ok(())
}

// ---- usage notices ---------------------------------------------------------

/// The highest step that `v` has reached; 0 = below the threshold. 100 is the
/// last one, however far above it the samples go.
fn level(v: f64, r: &Rule) -> f64 {
    const EPS: f64 = 1e-9;
    let t = r.threshold as f64;
    if v + EPS < t {
        return 0.0;
    }
    let Some(s) = r.step().map(|s| s as f64) else { return t };
    if v + EPS >= 100.0 {
        100.0
    } else {
        t + ((v - t + EPS) / s).floor() * s
    }
}

struct Sample {
    t: i64,
    used: f64,
    resets_at: Option<i64>,
}

impl Sample {
    fn of(w: &Window, t: i64) -> Sample {
        Sample { t, used: w.used_percent, resets_at: w.resets_at.as_deref().and_then(parse_ts) }
    }
}

/// Another rule makes another signature: then the window is looked at afresh.
fn signature(r: &Rule) -> String {
    format!("{}/{}", r.threshold, r.step().unwrap_or(0))
}

fn remember(conn: &Connection, id: &str, kind: &str, rule: &Rule, s: &Sample, level: f64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO usage_state (account_id, kind, rule, t, used, resets_at, level) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![id, kind, signature(rule), s.t, s.used, s.resets_at, level],
    )
    .map(|_| ())
}

/// When the window started again between two samples, if it did. Like the
/// weekly statistics (`stats.rs`) this looks at the reset time first, but a
/// value that merely wobbles is no reset here: that would repeat notices.
fn reset_between(a: &Sample, b: &Sample) -> Option<i64> {
    // Above 100 there is nothing to lose: 130 -> 105 is still used up.
    let drop = a.used.min(100.0) - b.used.min(100.0);
    let passed = a.resets_at.filter(|r| *r <= b.t);
    let later = matches!((a.resets_at, b.resets_at), (Some(x), Some(y)) if y - x > 120);
    let gone = b.resets_at.is_none() && drop > 0.0;
    // Early: by the vendor, or with a reset credit.
    let early = (later && drop >= 2.0) || drop >= 20.0;
    match passed {
        Some(r) if later || gone || early => Some(r),
        // Somewhere between the samples: certain only if they are close.
        _ if early => Some(if b.t - a.t > LATE { a.t } else { b.t }),
        _ => None,
    }
}

fn parse_ts(s: &str) -> Option<i64> {
    time::OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339).ok().map(|d| d.unix_timestamp())
}

fn model_name(w: &Window) -> Option<String> {
    w.kind.starts_with("weekly_").then(|| {
        let l = if w.label.is_empty() { w.kind.trim_start_matches("weekly_").trim_start_matches("model:") } else { &w.label };
        l.trim_start_matches("7d").trim().to_string()
    })
}

fn usage_round(conn: &Connection, w: &World, all: &[Watched], plans: &BTreeMap<String, Plan>, items: &HashMap<String, Item>) -> Did<()> {
    let now = w.now;
    for a in all {
        let p = &plans[&a.owner].usage;
        let item = items.get(&a.id);
        let rules = item.and_then(|i| i.windows).unwrap_or(p.windows);
        let watching = p.on && !item.is_some_and(|i| i.off);
        // Switched off: forget the state, so that switching on starts afresh.
        let kinds: Vec<String> = conn.prepare("SELECT kind FROM usage_state WHERE account_id = ?1")?.query_map([&a.id], |r| r.get(0))?.collect::<Result<_, _>>()?;
        for k in kinds.iter().filter(|k| !watching || rules.of(k).is_none()) {
            conn.execute("DELETE FROM usage_state WHERE account_id = ?1 AND kind = ?2", params![a.id, k])?;
        }
        // Paused, logged out or silent: say nothing, remember everything.
        let Some(t) = a.last_ok.filter(|_| watching && a.on && !a.stale && a.status.as_deref() != Some(STATUS_AUTH_ERROR)) else { continue };
        for win in &a.windows {
            let Some(rule) = rules.of(&win.kind) else { continue };
            let sig = signature(&rule);
            let new = Sample::of(win, t);
            let line = |used: Option<f64>| Line {
                account_id: Some(a.id.clone()),
                name: a.name.clone(),
                window: Some(win.kind.clone()),
                model: model_name(win),
                used_percent: used,
                resets_at: win.resets_at.clone(),
                ..Line::default()
            };
            let event = |present: bool, l: &Line| -> rusqlite::Result<()> {
                conn.execute("INSERT INTO usage_events (owner, t, present, line) VALUES (?1, ?2, ?3, ?4)", params![a.owner, now, present, serde_json::to_string(l).unwrap_or_default()]).map(|_| ())
            };
            let old: Option<(String, Sample, f64)> = conn
                .query_row("SELECT rule, t, used, resets_at, level FROM usage_state WHERE account_id = ?1 AND kind = ?2", params![a.id, win.kind], |r| {
                    Ok((r.get(0)?, Sample { t: r.get(1)?, used: r.get(2)?, resets_at: r.get(3)? }, r.get(4)?))
                })
                .optional()?;
            let reached = level(new.used, &rule);
            let now_at = match old {
                Some((s, prev, told)) if s == sig => {
                    if prev.t == new.t {
                        continue;
                    }
                    let mut told = told;
                    if let Some(at) = reset_between(&prev, &new) {
                        if told > 0.0 && p.reset && now - at < LATE {
                            event(false, &line(None))?;
                        }
                        told = 0.0;
                    }
                    if reached > told {
                        event(false, &line(Some(new.used)))?;
                    }
                    told.max(reached)
                }
                // First look at this window, or another threshold: what is
                // above it already is told once, together.
                _ => {
                    if reached > 0.0 {
                        event(true, &line(Some(new.used)))?;
                    }
                    reached
                }
            };
            remember(conn, &a.id, &win.kind, &rule, &new, now_at)?;
        }
    }
    flush_usage(conn, w, plans)
}

fn flush_usage(conn: &Connection, w: &World, plans: &BTreeMap<String, Plan>) -> Did<()> {
    let now = w.now;
    let owners: Vec<String> = conn.prepare("SELECT DISTINCT owner FROM usage_events")?.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    for owner in owners {
        let p = match plans.get(&owner) {
            Some(p) => p.clone(),
            None => plan(conn, &owner)?,
        };
        if p.usage.on && p.quiet.now(now, w.utc_offset_min) {
            continue;
        }
        let rows: Vec<(i64, bool, String)> =
            conn.prepare("SELECT t, present, line FROM usage_events WHERE owner = ?1 ORDER BY id")?.query_map([&owner], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
        conn.execute("DELETE FROM usage_events WHERE owner = ?1", [&owner])?;
        if !p.usage.on {
            continue;
        }
        let held = rows.iter().any(|r| r.0 < now);
        let present = rows.iter().all(|r| r.1);
        // Of one window only the latest counts.
        let mut last: BTreeMap<(Option<String>, Option<String>), Line> = BTreeMap::new();
        for l in rows.iter().filter_map(|r| serde_json::from_str::<Line>(&r.2).ok()) {
            last.insert((l.account_id.clone(), l.window.clone()), l);
        }
        let mut lines: Vec<Line> = last.into_values().collect();
        lines.sort_by(|a, b| b.used_percent.unwrap_or(-1.0).total_cmp(&a.used_percent.unwrap_or(-1.0)).then_with(|| a.name.cmp(&b.name)));
        let event = if held { Event::UsageSummary } else if present { Event::UsagePresent } else { Event::Usage };
        send(conn, &owner, &p.usage.to, &Body { event, at: fmt_ts(now), lines, thread: None }, now)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "alerts_tests.rs"]
mod tests;
