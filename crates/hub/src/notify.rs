//! Notices on the hub's side: the rounds of the engines, the delivery to Google
//! Chat, Slack, Teams, webhooks and mail, and the API for the settings. What is
//! told to whom is decided in [`alerts`].

use crate::gate::{act, blocking, failed, read, refuse, Caller};
use crate::people_api::{body, done, ok, Reply};
use crate::wire::{self, Net, Reach, Trouble, Url};
use crate::*;
use aiscouter_hub::alerts::{self, Body, Channel, Due, Event, Plan, Style, Way, World, SHARED};
use aiscouter_hub::settings::{self, Lang, Smtp};
use aiscouter_hub::{audit, change, people};
use axum::Extension;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};

const ROUND: Duration = Duration::from_secs(30);
/// Messages that one person's own notices may send in an hour.
const OWN_PER_HOUR: usize = 30;
/// Test messages and mailed links of one person in an hour.
pub const LINKS_PER_HOUR: usize = 60;
/// All webhooks of a Google Chat space share one request per second. Slack takes
/// one per second too, and Teams is not faster than that for long.
const CHAT_GAP: Duration = Duration::from_millis(1200);
/// Google Chat takes 4096 bytes of text.
const CHAT_MAX: usize = 3800;
/// A card may have 32 KB.
const CARD_MAX: usize = 30_000;
/// Slack: characters in the text of one block (bytes here, which are never fewer).
const SLACK_MAX: usize = 3000;
/// Teams refuses messages over "approximately 28 KB", which may be counted in
/// UTF-16: twice the bytes here.
const TEAMS_MAX: usize = 11_000;

/// Counts sends per key over the last hour.
#[derive(Default)]
pub struct Sends(Mutex<HashMap<String, VecDeque<Instant>>>);

impl Sends {
    pub fn allow(&self, key: &str, max: usize, now: Instant) -> bool {
        self.allow_many(key, 1, max, now)
    }

    /// `n` at once, all or none.
    pub fn allow_many(&self, key: &str, n: usize, max: usize, now: Instant) -> bool {
        let mut g = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let fresh = |t: &Instant| now.duration_since(*t) < Duration::from_secs(3600);
        g.retain(|_, q| q.back().is_some_and(fresh));
        let q = g.entry(key.to_string()).or_default();
        q.retain(fresh);
        let ok = q.len() + n <= max;
        if ok {
            q.extend(std::iter::repeat_n(now, n));
        }
        ok
    }
}

/// When a message last went to each Google Chat space or other chat channel.
#[derive(Default)]
pub struct Pace(Mutex<HashMap<String, Instant>>);

impl Pace {
    /// How long to wait before the next message; the place in line is taken.
    fn turn(&self, space: &str, now: Instant) -> Duration {
        let mut g = self.0.lock().unwrap_or_else(|e| e.into_inner());
        g.retain(|_, t| *t + CHAT_GAP > now);
        let at = g.get(space).map_or(now, |t| (*t + CHAT_GAP).max(now));
        g.insert(space.to_string(), at);
        at.saturating_duration_since(now)
    }
}

pub fn world(st: &AppState, now: Instant) -> World {
    let (worker, broken) = st.collector.health(now);
    World { now: now_ts(), stale_secs: st.cfg.stale_secs, utc_offset_min: st.cfg.utc_offset_min, worker, broken, open_ingest: st.cfg.open_ingest }
}

/// The engines look twice a minute, whatever the deliveries are doing: those
/// run beside them, one lane per destination.
pub async fn run(st: AppState) {
    run_every(st, ROUND).await;
}

pub async fn run_every(st: AppState, round: Duration) {
    let db = st.db.clone();
    let _ = blocking(move || alerts::started(&db.lock().unwrap_or_else(|e| e.into_inner()), now_ts())).await;
    loop {
        look(&st).await;
        start_lanes(&st).await;
        tokio::time::sleep(round).await;
    }
}

async fn look(st: &AppState) {
    let (db, w) = (st.db.clone(), world(st, Instant::now()));
    let r = blocking(move || change(&mut db.lock().unwrap_or_else(|e| e.into_inner()), |c| alerts::round(c, &w))).await;
    if !matches!(r, Ok(Ok(()))) {
        eprintln!("aiscouter-hub: the notices could not be worked out; trying again");
    }
}

/// Messages to one destination go one after the other; destinations do not
/// wait for each other.
fn lane(d: &Due) -> String {
    match &d.way {
        Way::Mail(_) => "mail".to_string(),
        Way::Channel(c) => Url::parse(&c.url).and_then(|u| wire::chat_space(&u)).unwrap_or_else(|| c.id.clone()),
    }
}

/// Marks a lane as busy for as long as it exists.
struct Busy(AppState, String);

impl Busy {
    fn take(st: &AppState, lane: &str) -> Option<Busy> {
        st.lanes.lock().unwrap_or_else(|e| e.into_inner()).insert(lane.to_string()).then(|| Busy(st.clone(), lane.to_string()))
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.lanes.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.1);
    }
}

/// Start delivering wherever something is due and nobody is at it already.
pub async fn start_lanes(st: &AppState) -> Vec<tokio::task::JoinHandle<()>> {
    let Ok(due) = read(st, |c| Ok(alerts::due(c, now_ts())?)).await else { return vec![] };
    let lanes: HashSet<String> = due.iter().map(lane).collect();
    lanes
        .into_iter()
        .filter_map(|l| {
            let busy = Busy::take(st, &l)?;
            let st = st.clone();
            Some(tokio::task::spawn_blocking(move || run_lane(&st, &busy.1)))
        })
        .collect()
}

fn run_lane(st: &AppState, mine: &str) {
    // Read only now that the lane is ours: what another run has just sent is
    // not in the list any more.
    let found = {
        let c = st.db.lock().unwrap_or_else(|e| e.into_inner());
        alerts::due(&c, now_ts()).and_then(|d| Ok((d, style(st, &c)?)))
    };
    let Ok((due, style)) = found else { return };
    for d in due.into_iter().filter(|d| lane(d) == mine) {
        // A server that cannot be reached is not asked again for every letter.
        if !deliver_one(st, &style, d) {
            break;
        }
    }
}

/// One round with everything it delivers.
#[cfg(test)]
pub async fn tick(st: &AppState) {
    look(st).await;
    deliver(st).await;
}

#[cfg(test)]
pub async fn deliver(st: &AppState) {
    for l in start_lanes(st).await {
        l.await.unwrap();
    }
}

/// False: the destination does not answer at all.
fn deliver_one(st: &AppState, style: &Style, d: Due) -> bool {
    let lock = || st.db.lock().unwrap_or_else(|e| e.into_inner());
    if d.owner != SHARED && !st.sends.allow(&format!("own:{}", d.owner), OWN_PER_HOUR, Instant::now()) {
        let _ = alerts::postpone(&lock(), d.id, d.tries, now_ts() + 600);
        return true;
    }
    let r = match &d.way {
        Way::Channel(c) => {
            let p = post(&st.net, &st.pace, c, &d.body, style);
            note_form(&lock(), &c.id, &p);
            p.result
        }
        Way::Mail(m) => {
            let (subject, content) = letter(&d.body, style);
            mail::send(&st.net, &m.smtp, m.password.as_deref(), &m.to, &subject, &content)
        }
    };
    if let Err(t) = &r {
        eprintln!("aiscouter-hub: a notice could not be delivered: {}", t.text());
    }
    let answers = !r.as_ref().is_err_and(|t| t.retry && t.code.is_none());
    let _ = alerts::delivered(&lock(), &d, &r.map_err(|t| (t.text(), t.retry)), now_ts());
    answers
}

fn style(st: &AppState, c: &Connection) -> rusqlite::Result<Style> {
    let s = settings::load(c)?;
    Ok(Style { lang: s.lang, icons: s.icons(), utc_offset_min: st.cfg.utc_offset_min, url: s.public_url.or_else(|| st.cfg.public_url.clone()) })
}

// ---- messages --------------------------------------------------------------

fn letter(b: &Body, style: &Style) -> (String, mail::Content) {
    let title = b.title(style.lang);
    let text = b.text(style);
    let subject = match b.lines.len() {
        // One account: say it in the subject.
        1 if b.event == Event::Usage => format!("aiscouter: {text}"),
        _ => format!("aiscouter: {title}"),
    };
    let link = style.url.as_ref().map(|u| format!("\n\n{u}")).unwrap_or_default();
    let (html, images) = page(b, style);
    (subject, mail::Content { text: format!("{text}{link}"), html: Some(html), images })
}

/// The marks of the page, 40 x 40 pixels without a background.
const MARKS: [(&str, &str, &[u8]); 2] = [
    ("claude", "claude.mark@aiscouter", include_bytes!("../assets/mail-claude.png")),
    ("codex", "codex.mark@aiscouter", include_bytes!("../assets/mail-codex.png")),
];

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 16);
    for c in s.chars() {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            '\'' => out += "&#39;",
            c => out.push(c),
        }
    }
    out
}

/// The letter as HTML: a row with its mark for each account. No colours, so
/// that a dark mail program shows it as it likes.
fn page(b: &Body, style: &Style) -> (String, Vec<(&'static str, &'static [u8])>) {
    let (parts, more) = b.parts(style);
    let mut images = vec![];
    let mut rows = String::new();
    for p in &parts {
        let mark = MARKS.iter().find(|m| p.provider.as_deref() == Some(m.0));
        let img = mark.zip(alerts::vendor(p.provider.as_deref())).map(|(m, name)| {
            if !images.contains(&(m.1, m.2)) {
                images.push((m.1, m.2));
            }
            format!("<img src=\"cid:{}\" width=\"20\" height=\"20\" alt=\"{name}\">", m.1)
        });
        let text = p.lines.iter().map(|l| escape(l)).collect::<Vec<_>>().join("<br>");
        rows += &format!("<tr><td width=\"20\" valign=\"top\" style=\"padding:6px 10px 6px 0\">{}</td><td valign=\"top\" style=\"padding:6px 0\">{text}</td></tr>", img.unwrap_or_default());
    }
    let para = |s: String| format!("<p style=\"margin:12px 0 0\">{s}</p>");
    let intro = if b.event == Event::Test { format!("<p style=\"margin:0 0 8px\">{}</p>", escape(&b.text(style))) } else { String::new() };
    let more = alerts::and_more(more, style.lang).map(&para).unwrap_or_default();
    let link = style.url.as_ref().map(|u| para(format!("<a href=\"{0}\">{0}</a>", escape(u)))).unwrap_or_default();
    let lang = if style.lang == Lang::Ko { "ko" } else { "en" };
    let html = format!(
        "<!DOCTYPE html><html lang=\"{lang}\"><head><meta charset=\"utf-8\"></head><body style=\"font-family:sans-serif;font-size:15px;line-height:1.5\">{intro}<table role=\"presentation\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\" style=\"font-size:15px;line-height:1.5\">{rows}</table>{more}{link}</body></html>"
    );
    (html, images)
}

/// Names are free text: nothing in them may become a mention (`<users/all>`),
/// a link or formatting.
fn chat_plain(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '<' => '‹',
            '>' => '›',
            '*' => '∗',
            '~' => '∼',
            '`' => '\'',
            c => c,
        })
        .collect()
}

fn cut(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...", &s[..end])
}

fn chat_body(b: &Body, style: &Style) -> Value {
    let link = style.url.as_ref().map(|u| format!("\n{u}")).unwrap_or_default();
    let mut v = json!({ "text": format!("*aiscouter: {}*\n{}{link}", b.title(style.lang), cut(&chat_plain(&b.text(style)), CHAT_MAX)) });
    if let Some(t) = &b.thread {
        v["thread"] = json!({ "threadKey": format!("aiscouter-{t}") });
    }
    v
}

/// The same as a card with the provider's icon at each account. `text` is what
/// a phone shows as the notification; the whole message stands in for a card
/// that cannot be shown. `None`: too large for one (32 KB).
fn chat_card(b: &Body, style: &Style) -> Option<Value> {
    let (parts, more) = b.parts(style);
    let para = |s: String| json!({ "textParagraph": { "text": s } });
    let mut widgets: Vec<Value> = vec![];
    if b.event == Event::Test {
        widgets.push(para(escape(&b.text(style))));
    }
    for p in &parts {
        let mut d = json!({ "text": p.lines.iter().map(|l| escape(l)).collect::<Vec<_>>().join("<br>"), "wrapText": true });
        if let (Some(name), Some(key)) = (alerts::vendor(p.provider.as_deref()), &p.provider) {
            d["topLabel"] = json!(name);
            if let Some(base) = &style.icons {
                d["startIcon"] = json!({ "iconUrl": format!("{base}{key}-color.png"), "altText": name });
            }
        }
        widgets.push(json!({ "decoratedText": d }));
    }
    widgets.extend(alerts::and_more(more, style.lang).map(&para));
    widgets.extend(style.url.as_ref().map(|u| para(format!("<a href=\"{0}\">{0}</a>", escape(u)))));
    let mut v = chat_body(b, style);
    let whole = v["text"].take();
    let mut names: Vec<String> = vec![];
    for l in b.lines.iter().filter(|l| l.account_id.is_some()) {
        let n = chat_plain(&aiscouter_hub::access::strip_emails(&l.name));
        if !names.contains(&n) {
            names.push(n);
        }
    }
    let rest = alerts::and_more(names.len().saturating_sub(3), style.lang).map(|m| format!(" {m}")).unwrap_or_default();
    names.truncate(3);
    let names = if names.is_empty() { String::new() } else { format!("\n{}{rest}", names.join(", ")) };
    v["text"] = json!(format!("*aiscouter: {}*{names}", b.title(style.lang)));
    v["fallbackText"] = whole;
    v["cardsV2"] = json!([{ "cardId": "aiscouter", "card": { "sections": [{ "widgets": widgets }] } }]);
    (v.to_string().len() <= CARD_MAX).then_some(v)
}

/// As many whole lines as fit, and how many do not.
fn fit_lines(lines: &[String], max: usize) -> (String, usize) {
    let mut out = String::new();
    for (i, l) in lines.iter().enumerate() {
        if i == 0 {
            out = cut(l, max.saturating_sub(3));
        } else if out.len() + 1 + l.len() <= max {
            out = format!("{out}\n{l}");
        } else {
            return (out, lines.len() - i);
        }
    }
    (out, 0)
}

/// Slack's Block Kit. What contains names is `plain_text`, where Slack looks
/// for no mentions, links or formatting. `text` is the notification on a phone
/// and what a screen reader says; it is always read for mentions, so nothing in
/// it may look like one.
fn slack_body(b: &Body, style: &Style) -> Value {
    let plain = |s: &str| json!({ "type": "section", "text": { "type": "plain_text", "text": chat_plain(s), "emoji": false } });
    let title = format!("aiscouter: {}", b.title(style.lang));
    let mut blocks = vec![json!({ "type": "header", "text": { "type": "plain_text", "text": title, "emoji": false } })];
    let whole = b.text(style);
    if b.event == Event::Test {
        blocks.push(plain(&whole));
    }
    let (parts, mut more) = b.parts(style);
    for p in parts {
        let lines: Vec<String> = alerts::vendor(p.provider.as_deref()).map(str::to_string).into_iter().chain(p.lines).collect();
        let (text, left) = fit_lines(&lines, SLACK_MAX);
        more += left;
        blocks.push(plain(&text));
    }
    blocks.extend(alerts::and_more(more, style.lang).map(|m| plain(&m)));
    let safe = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    blocks.extend(style.url.as_ref().map(|u| json!({ "type": "section", "text": { "type": "mrkdwn", "text": format!("<{}>", safe(u)) } })));
    let lines: Vec<String> = std::iter::once(title).chain(whole.lines().map(chat_plain)).map(|l| safe(&l)).collect();
    let (mut text, left) = fit_lines(&lines, SLACK_MAX);
    if let Some(m) = alerts::and_more(left, style.lang) {
        text = format!("{text}\n{m}");
    }
    json!({ "text": text, "mrkdwn": false, "blocks": blocks, "unfurl_links": false, "unfurl_media": false })
}

/// An Adaptive Card for the Teams app Workflows. A `RichTextBlock` knows no Markdown,
/// and a mention would need an entity that is never sent.
fn teams_body(b: &Body, style: &Style) -> Value {
    let run = |s: &str, bold: bool| json!({ "type": "TextRun", "text": s, "weight": if bold { "Bolder" } else { "Default" } });
    // One paragraph for each line: a run has no line breaks everywhere.
    let rows = |lines: &[(String, bool)]| {
        json!({ "type": "Container", "spacing": "Medium", "items": lines.iter().map(|(l, bold)| json!({ "type": "RichTextBlock", "spacing": "None", "inlines": [run(l, *bold)] })).collect::<Vec<_>>() })
    };
    let title = format!("aiscouter: {}", b.title(style.lang));
    let mut body = vec![rows(&[(title.clone(), true)])];
    if b.event == Event::Test {
        body.push(rows(&[(b.text(style), false)]));
    }
    let (parts, mut more) = b.parts(style);
    let mut size = 0;
    for p in parts {
        let mut lines: Vec<(String, bool)> = alerts::vendor(p.provider.as_deref()).map(|v| (v.to_string(), true)).into_iter().collect();
        let head = lines.len();
        for l in p.lines {
            let bytes = rows(&[(l.clone(), false)]).to_string().len();
            if size + bytes > TEAMS_MAX {
                more += 1;
            } else {
                size += bytes;
                lines.push((l, false));
            }
        }
        if lines.len() > head {
            size += 200;
            body.push(rows(&lines));
        }
    }
    body.extend(alerts::and_more(more, style.lang).map(|m| rows(&[(m, false)])));
    let mut card = json!({ "$schema": "http://adaptivecards.io/schemas/adaptive-card.json", "type": "AdaptiveCard", "version": "1.4", "msteams": { "width": "Full" }, "fallbackText": title, "body": body });
    if let Some(u) = &style.url {
        card["actions"] = json!([{ "type": "Action.OpenUrl", "title": if style.lang == Lang::Ko { "aiscouter 열기" } else { "Open aiscouter" }, "url": u }]);
    }
    json!({ "type": "message", "attachments": [{ "contentType": "application/vnd.microsoft.card.adaptive", "contentUrl": null, "content": card }] })
}

/// How a message went, and for Google Chat what it thinks of cards: `Some(true)`
/// means that it refused this one and took the text.
struct Posted {
    result: Result<(), Trouble>,
    plain: Option<bool>,
}

impl From<Result<(), Trouble>> for Posted {
    fn from(result: Result<(), Trouble>) -> Posted {
        Posted { result, plain: None }
    }
}

/// Whether incoming webhooks may send cards is not written down clearly, so a
/// refusal is answered with the plain form. 429 only means "later".
fn refuses_cards(t: &Trouble) -> bool {
    t.what == "http_error" && t.code.is_some_and(|c| (400..500).contains(&c) && c != 429)
}

fn post(net: &Net, pace: &Pace, c: &Channel, b: &Body, style: &Style) -> Posted {
    let broken = || Err(wire::trouble("invalid_url", false)).into();
    let body = match c.kind.as_str() {
        "google_chat" => None,
        "slack" => Some((wire::is_slack as fn(&Url) -> bool, slack_body(b, style))),
        "teams" => Some((wire::is_teams as fn(&Url) -> bool, teams_body(b, style))),
        _ => return post_generic(net, c, b, style).into(),
    };
    if let Some((right, v)) = body {
        let Some(u) = Url::parse(&c.url).filter(right) else { return broken() };
        std::thread::sleep(pace.turn(&c.id, Instant::now()));
        return wire::post_json(net, &u, Reach::Public, &v.to_string()).into();
    }
    let Some(u) = Url::parse(&c.url) else { return broken() };
    let Some(space) = wire::chat_space(&u) else { return broken() };
    // A reply if the thread is (still) there, else a new one.
    let path = if b.thread.is_some() { format!("{}&messageReplyOption=REPLY_MESSAGE_FALLBACK_TO_NEW_THREAD", u.path) } else { u.path.clone() };
    let u = Url { path, ..u };
    let send = |v: Value| {
        std::thread::sleep(pace.turn(&space, Instant::now()));
        wire::post_json(net, &u, Reach::Public, &v.to_string())
    };
    match chat_card(b, style).filter(|_| !c.plain).map(send) {
        Some(Err(t)) if refuses_cards(&t) => {
            let result = send(chat_body(b, style));
            // If the text does not get through either, it was not the card.
            Posted { plain: result.is_ok().then_some(true), result }
        }
        Some(r) => Posted { plain: r.is_ok().then_some(false), result: r },
        None => send(chat_body(b, style)).into(),
    }
}

/// Remember how a channel likes its messages.
fn note_form(conn: &Connection, channel: &str, p: &Posted) {
    if let Some(plain) = p.plain {
        let _ = conn.execute("UPDATE channels SET plain = ?2 WHERE id = ?1", rusqlite::params![channel, plain]);
    }
}

fn post_generic(net: &Net, c: &Channel, b: &Body, style: &Style) -> Result<(), Trouble> {
    let u = Url::parse(&c.url).ok_or(wire::trouble("invalid_url", false))?;
    let reach = match (c.allow_private, u.https) {
        (true, true) => Reach::Any,
        (true, false) => Reach::Private,
        (false, true) => Reach::Public,
        (false, false) => return Err(wire::trouble("https_required", false)),
    };
    let v = json!({
        "source": "aiscouter", "event": b.event, "at": b.at, "title": b.title(style.lang), "text": b.text(style), "url": style.url, "thread": b.thread,
        "accounts": b.lines.iter().map(|l| { let mut l = l.clone(); l.name = aiscouter_hub::access::strip_emails(&l.name); l }).collect::<Vec<_>>(),
    });
    wire::post_json(net, &u, reach, &v.to_string())
}

pub async fn send_mail(st: &AppState, smtp: Smtp, to: String, subject: String, content: mail::Content) -> Result<(), Trouble> {
    let s = st.clone();
    blocking(move || {
        let lock = || s.db.lock().unwrap_or_else(|e| e.into_inner());
        let pw = settings::raw(&lock(), settings::SMTP_PASSWORD).ok().flatten();
        let r = mail::send(&s.net, &smtp, pw.as_deref(), &to, &subject, &content);
        let _ = alerts::note_mail(&lock(), &r.clone().map_err(|t| (t.text(), t.retry)), now_ts());
        r
    })
    .await
    .unwrap_or_else(|_| Err(wire::trouble("internal", true)))
}

// ---- API: the list of a person ---------------------------------------------

#[derive(Deserialize)]
pub struct ListQuery {
    before: Option<i64>,
    limit: Option<i64>,
}

pub async fn inbox(State(st): State<AppState>, Extension(c): Extension<Caller>, Query(q): Query<ListQuery>) -> Reply {
    let p = c.person().cloned().ok_or_else(|| refuse("signed_out"))?;
    let s = st.clone();
    ok(read(&st, move |c| {
        let style = style(&s, c)?;
        let limit = q.limit.unwrap_or(50).clamp(1, 200);
        let l = alerts::notices(c, &p, q.before, limit)?;
        let all = alerts::notices(c, &p, None, i64::MAX)?;
        let next = l.last().filter(|_| l.len() as i64 == limit).map(|n| n.id);
        let list: Vec<_> = l
            .iter()
            .map(|n| json!({ "id": n.id, "at": fmt_ts(n.t), "read": n.read, "event": n.body.event, "title": n.body.title(style.lang), "text": n.body.text(&style), "lines": n.body.lines }))
            .collect();
        Ok(json!({ "unread": all.iter().filter(|n| !n.read).count(), "notices": list, "next_before": next }))
    })
    .await?)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpTo {
    up_to: i64,
}

pub async fn inbox_read(State(st): State<AppState>, Extension(c): Extension<Caller>, b: Bytes) -> Reply {
    let b: UpTo = body(&b)?;
    let id = c.actor().id;
    act(&st, &c, move |c, now| Ok(alerts::mark_read(c, &id, b.up_to, now)?)).await?;
    done()
}

// ---- API: settings of the team accounts' and of one's own notices --------

/// `shared` in the path: the admins' plan; `own`: the requester's.
fn owner(c: &Caller, shared: bool) -> String {
    if shared { SHARED.into() } else { c.actor().id }
}

fn channel_json(c: &Channel) -> Value {
    json!({
        "id": c.id, "kind": c.kind, "name": c.name, "enabled": c.enabled, "allow_private": c.allow_private,
        // The address is a secret; this much helps to tell channels apart.
        "url_hint": Url::parse(&c.url).map(|u| u.hint()), "url_set": !c.url.is_empty(),
        "last_at": c.last_at.map(fmt_ts), "last_error": c.last_error,
        // Google Chat took no card here: messages go as text without icons.
        "plain_text": c.plain,
    })
}

pub fn plan_json(c: &Connection, owner: &str) -> aiscouter_hub::Did<Value> {
    let mine = |m: &&registry::Managed| m.plan_owner() == owner;
    let items = alerts::items(c)?;
    let list: Vec<_> = registry::living(c)?
        .iter()
        .filter(mine)
        .map(|m| {
            let i = items.get(&m.account_id).cloned().unwrap_or_default();
            json!({ "account_id": m.account_id, "provider": m.provider, "label": m.label, "off": i.off, "windows": i.windows })
        })
        .collect();
    let allowed = if owner == SHARED { alerts::channel_groups(c)? } else { Default::default() };
    let channels: Vec<_> = alerts::channels(c, owner)?
        .iter()
        .map(|ch| {
            let mut v = channel_json(ch);
            if owner == SHARED {
                v["groups"] = json!(allowed.get(&ch.id).cloned().unwrap_or_default());
            }
            v
        })
        .collect();
    Ok(json!({ "plan": alerts::plan(c, owner)?, "accounts": list, "channels": channels, "mail_available": settings::load(c)?.smtp.is_some(),
               "max_channels": if owner == SHARED { alerts::MAX_CHANNELS } else if alerts::is_group(owner) { 0 } else { alerts::MAX_OWN_CHANNELS } }))
}

async fn plan_get(st: AppState, c: Caller, shared: bool) -> Reply {
    let o = owner(&c, shared);
    ok(read(&st, move |c| plan_json(c, &o)).await?)
}

async fn plan_put(st: AppState, c: Caller, b: Bytes, shared: bool) -> Reply {
    let p: Plan = body(&b)?;
    let (o, by) = (owner(&c, shared), c.actor());
    ok(act(&st, &c, move |c, now| {
        alerts::set_plan(c, &o, &p.clean(c, &o)?)?;
        if shared {
            audit::add(c, now, &by, "system", "notices_shared", &[])?;
        }
        plan_json(c, &o)
    })
    .await?)
}

async fn item_put(st: AppState, c: Caller, id: String, b: Bytes, shared: bool) -> Reply {
    let i: alerts::Item = body(&b)?;
    i.check().map_err(failed)?;
    let (o, by) = (owner(&c, shared), c.actor());
    act(&st, &c, move |c, now| {
        let m = registry::live(c, &id)?.filter(|m| m.plan_owner() == o).ok_or("unknown_account")?;
        alerts::set_item(c, &id, &i)?;
        if shared {
            audit::add(c, now, &by, "system", "notices_item", &[m.label.as_deref().unwrap_or(&id)])?;
        }
        Ok(())
    })
    .await?;
    done()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewChannel {
    kind: String,
    name: String,
    url: String,
    #[serde(default)]
    allow_private: bool,
}

fn check_channel(kind: &str, url: &str, allow_private: bool, shared: bool) -> Result<(), Response> {
    let u = Url::parse(url).ok_or_else(|| refuse("invalid_url"))?;
    match kind {
        "google_chat" | "slack" | "teams" if allow_private => Err(refuse("invalid_body")),
        "google_chat" => wire::chat_space(&u).map(|_| ()).ok_or_else(|| refuse("invalid_chat_url")),
        "slack" => if wire::is_slack(&u) { Ok(()) } else { Err(refuse("invalid_slack_url")) },
        "teams" => if wire::is_teams(&u) { Ok(()) } else { Err(refuse("invalid_teams_url")) },
        "generic" if !shared => Err(refuse("not_allowed")),
        "generic" if !u.https && !allow_private => Err(refuse("https_required")),
        "generic" => match u.host.trim_matches(['[', ']']).parse::<IpAddr>() {
            // Names are checked when they are resolved, at every message.
            Ok(ip) if !wire::reachable(ip, if !u.https { Reach::Private } else if allow_private { Reach::Any } else { Reach::Public }) => Err(refuse("address_not_allowed")),
            _ => Ok(()),
        },
        _ => Err(refuse("invalid_kind")),
    }
}

async fn channel_add(st: AppState, c: Caller, b: Bytes, shared: bool) -> Reply {
    let b: NewChannel = body(&b)?;
    let name = people::clean_name(&b.name).map_err(failed)?;
    check_channel(&b.kind, &b.url, b.allow_private, shared)?;
    let (o, by) = (owner(&c, shared), c.actor());
    let v = act(&st, &c, move |c, now| {
        let ch = alerts::add_channel(c, &o, &b.kind, &name, b.url.trim(), b.allow_private, now)?;
        if shared {
            audit::add(c, now, &by, "system", "channel_add", &[&name])?;
        }
        Ok(channel_json(&ch))
    })
    .await?;
    Ok((StatusCode::CREATED, Json(v)).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChannelChange {
    name: Option<String>,
    url: Option<String>,
    allow_private: Option<bool>,
    enabled: Option<bool>,
    /// Groups whose managers may send their notices here (shared channels).
    groups: Option<Vec<String>>,
}

async fn channel_change(st: AppState, c: Caller, id: String, b: Bytes, shared: bool) -> Reply {
    let b: ChannelChange = body(&b)?;
    if b.groups.is_some() && !shared {
        return Err(refuse("not_allowed"));
    }
    let name = b.name.as_deref().map(people::clean_name).transpose().map_err(failed)?;
    let (o, i) = (owner(&c, shared), id.clone());
    let mut ch = read(&st, move |c| alerts::channel(c, &o, &i)).await?;
    if b.url.is_some() || b.allow_private.is_some() {
        ch.url = b.url.map_or(ch.url, |u| u.trim().to_string());
        ch.allow_private = b.allow_private.unwrap_or(ch.allow_private);
        check_channel(&ch.kind, &ch.url, ch.allow_private, shared)?;
    }
    ch.name = name.unwrap_or(ch.name);
    ch.enabled = b.enabled.unwrap_or(ch.enabled);
    let (by, groups) = (c.actor(), b.groups);
    ok(act(&st, &c, move |c, now| {
        alerts::channel(c, &ch.owner, &id)?;
        alerts::save_channel(c, &ch)?;
        if let Some(g) = &groups {
            alerts::set_channel_groups(c, &id, g)?;
        }
        if shared {
            audit::add(c, now, &by, "system", "channel_change", &[&ch.name])?;
        }
        let mut v = channel_json(&ch);
        if shared {
            v["groups"] = json!(alerts::channel_groups(c)?.remove(&id).unwrap_or_default());
        }
        Ok(v)
    })
    .await?)
}

async fn channel_drop(st: AppState, c: Caller, id: String, shared: bool) -> Reply {
    let (o, by) = (owner(&c, shared), c.actor());
    act(&st, &c, move |c, now| {
        let ch = alerts::drop_channel(c, &o, &id)?;
        if shared {
            audit::add(c, now, &by, "system", "channel_delete", &[&ch.name])?;
        }
        Ok(())
    })
    .await?;
    done()
}

fn result(r: Result<(), Trouble>) -> Reply {
    ok(match r {
        Ok(()) => json!({ "sent": true }),
        Err(t) => json!({ "sent": false, "error": t.what, "status": t.code }),
    })
}

fn test_allowed(st: &AppState, c: &Caller) -> Result<(), Response> {
    if st.sends.allow(&format!("links:{}", c.actor().id), LINKS_PER_HOUR, Instant::now()) { Ok(()) } else { Err(refuse("too_many_sends")) }
}

async fn channel_test(st: AppState, c: Caller, id: String, shared: bool) -> Reply {
    let (o, s) = (owner(&c, shared), st.clone());
    let (ch, style) = read(&st, move |c| Ok((alerts::channel(c, &o, &id)?, style(&s, c)?))).await?;
    if ch.url.is_empty() {
        return Err(refuse("no_url"));
    }
    test_allowed(&st, &c)?;
    let s = st.clone();
    let r = blocking(move || {
        // A test asks anew whether cards are taken.
        let ch = Channel { plain: false, ..ch };
        let p = post(&s.net, &s.pace, &ch, &Body::test(now_ts()), &style);
        let db = s.db.lock().unwrap_or_else(|e| e.into_inner());
        note_form(&db, &ch.id, &p);
        let r = p.result;
        let _ = db.execute(
            "UPDATE channels SET last_at = ?2, last_error = ?3 WHERE id = ?1",
            rusqlite::params![ch.id, now_ts(), r.as_ref().err().map(|t| t.text())],
        );
        r
    })
    .await?;
    result(r)
}

/// A test mail to the admin who asks.
pub async fn smtp_test(State(st): State<AppState>, Extension(c): Extension<Caller>) -> Reply {
    let s = st.clone();
    let (set, style) = read(&st, move |c| Ok((settings::load(c)?, style(&s, c)?))).await?;
    let (Some(smtp), Some(me)) = (set.smtp, c.person()) else { return Err(refuse("no_smtp")) };
    test_allowed(&st, &c)?;
    let (s, t) = match set.lang {
        Lang::Ko => ("aiscouter 시험 메일", "메일 설정이 잘 동작합니다."),
        Lang::En => ("aiscouter test mail", "The mail settings work."),
    };
    let (_, look) = letter(&Body::test(now_ts()), &style);
    result(send_mail(&st, smtp, me.email.clone(), s.into(), mail::Content { text: t.into(), ..look }).await)
}

/// The same handlers under `/notices/shared` (admins) and `/notices/own`.
macro_rules! both {
    ($($shared:ident $own:ident = $f:ident($($a:ident : $t:ty),*);)*) => { $(
        pub async fn $shared(State(st): State<AppState>, Extension(c): Extension<Caller>, $($a: $t),*) -> Reply { $f(st, c, $($a.into_inner_value(),)* true).await }
        pub async fn $own(State(st): State<AppState>, Extension(c): Extension<Caller>, $($a: $t),*) -> Reply { $f(st, c, $($a.into_inner_value(),)* false).await }
    )* };
}

trait Inner {
    type V;
    fn into_inner_value(self) -> Self::V;
}
impl Inner for Path<String> {
    type V = String;
    fn into_inner_value(self) -> String {
        self.0
    }
}
impl Inner for Bytes {
    type V = Bytes;
    fn into_inner_value(self) -> Bytes {
        self
    }
}

both! {
    shared_get own_get = plan_get();
    shared_put own_put = plan_put(b: Bytes);
    shared_item own_item = item_put(id: Path<String>, b: Bytes);
    shared_channel_add own_channel_add = channel_add(b: Bytes);
    shared_channel_change own_channel_change = channel_change(id: Path<String>, b: Bytes);
    shared_channel_drop own_channel_drop = channel_drop(id: Path<String>);
    shared_channel_test own_channel_test = channel_test(id: Path<String>);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_messages_fit_slack_and_teams() {
        let style = Style { lang: Lang::En, utc_offset_min: 0, url: Some("https://hub.example.com/".into()), icons: None };
        let long = "가".repeat(700);
        // One account with many lines, then many accounts; 25 are more than any message shows.
        for same in [true, false] {
            let lines: Vec<Value> = (0..25).map(|i| json!({ "account_id": if same { "a".into() } else { format!("a{i}") }, "provider": "claude", "name": format!("n{i}{long}"), "cause": "login" })).collect();
            let b: Body = serde_json::from_value(json!({ "event": "problem", "at": "x", "lines": lines })).unwrap();
            let shown = |v: &Value| (0..25).filter(|i| v.to_string().contains(&format!("n{i}가"))).count();
            let v = slack_body(&b, &style);
            let blocks = v["blocks"].as_array().unwrap();
            assert!(blocks.len() <= 50 && blocks.iter().all(|x| (1..=3000).contains(&x["text"]["text"].as_str().unwrap().chars().count())));
            let n = shown(&json!(blocks));
            assert!(n > 0 && json!(blocks).to_string().contains(&format!("and {} more", 25 - n)), "{n}");
            assert!(v["text"].as_str().unwrap().len() < SLACK_MAX + 100 && v["text"].as_str().unwrap().contains(" more"));
            let v = teams_body(&b, &style);
            let n = shown(&v);
            assert!(v.to_string().encode_utf16().count() * 2 < 28_000 && v.to_string().len() < 28_000);
            assert!(n > 0 && v.to_string().contains(&format!("and {} more", 25 - n)), "{n}");
        }
    }
}
