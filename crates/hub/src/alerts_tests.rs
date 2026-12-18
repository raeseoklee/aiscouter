use super::*;
use crate::settings::{Security, Smtp};

const T0: i64 = 1_797_300_000; // 2026-12-15 02:00 UTC
const W: &str = "weekly";

struct Lab {
    c: Connection,
    w: World,
    admin: String,
}

impl Lab {
    fn new() -> Lab {
        let c = Connection::open_in_memory().unwrap();
        crate::db::init(&c).unwrap();
        let admin = people::setup(&c, "admin@x.test", "Admin", "h", 1).unwrap().id;
        Lab { c, w: World { now: T0, stale_secs: 900, utc_offset_min: 540, worker: "online", ..World::default() }, admin }
    }
    fn person(&self, mail: &str) -> String {
        let a = people::get(&self.c, &self.admin).unwrap();
        let (_, t) = people::invite(&self.c, &a, mail, false, &[], T0).unwrap();
        people::join(&self.c, &t, mail.split('@').next().unwrap(), "h", T0).unwrap().id
    }
    fn account(&self, label: &str, owner: Option<&str>) -> String {
        let id = registry::create_in(&self.c, &[("claude".into(), label.into())], owner, 1, 500, 500).unwrap()[0].account_id.clone();
        self.c.execute("INSERT INTO accounts (account_id, provider, label, email, status, collected_at, updated_at) VALUES (?1, 'claude', ?2, 'secret@mail.test', 'auth_error', 1, ?3)", params![id, label, self.w.now]).unwrap();
        id
    }
    fn sample(&self, id: &str, kind: &str, used: f64, resets: Option<i64>) {
        let w = serde_json::to_string(&[Window { kind: kind.into(), label: "7d Fable".into(), used_percent: used, resets_at: resets.map(fmt_ts) }]).unwrap();
        self.c.execute("UPDATE accounts SET status = 'ok', windows = ?2, last_ok_at = ?3, updated_at = ?3 WHERE account_id = ?1", params![id, w, self.w.now]).unwrap();
    }
    fn status(&self, id: &str, status: &str) {
        self.c.execute("UPDATE accounts SET status = ?2, updated_at = ?3, last_ok_at = COALESCE(last_ok_at, 5) WHERE account_id = ?1", params![id, status, self.w.now]).unwrap();
    }
    fn round(&self) {
        round(&self.c, &self.w).unwrap();
    }
    fn texts(&self, person: &str) -> Vec<String> {
        let p = people::get(&self.c, person).unwrap();
        let st = Style { lang: Lang::Ko, utc_offset_min: 540, url: None, icons: None };
        let mut v: Vec<String> = notices(&self.c, &p, None, 500).unwrap().iter().map(|n| format!("{:?}: {}", n.body.event, n.body.text(&st))).collect();
        v.reverse();
        v
    }
    /// What came since the last call.
    fn news(&self, person: &str) -> Vec<String> {
        let t = self.texts(person);
        self.c.execute("DELETE FROM notices WHERE person_id = ?1", [person]).unwrap();
        t
    }
    /// One sample every five minutes; returns what the admin was told.
    fn run(&mut self, id: &str, resets: i64, values: &[f64]) -> Vec<String> {
        let mut out = vec![];
        for v in values {
            self.w.now += 300;
            self.sample(id, W, *v, Some(resets));
            self.round();
            self.round(); // the same sample again changes nothing
            out.extend(self.news(&self.admin).iter().map(|s| short(s)));
        }
        out
    }
    fn rule(&self, threshold: i64, repeat: Repeat, every: Option<i64>) {
        let mut p = plan(&self.c, SHARED).unwrap();
        p.usage.windows.weekly = Rule { on: true, threshold, repeat, every };
        set_plan(&self.c, SHARED, &p.clean(&self.c, SHARED).unwrap()).unwrap();
    }
}

/// `Usage: a 주간 97% 사용, ...` -> `97%`; used up and resets by their word.
fn short(s: &str) -> String {
    let s = s.split(',').next().unwrap();
    for w in ["소진", "초기화됨"] {
        if s.contains(w) {
            return w.into();
        }
    }
    s.split(' ').find(|x| x.ends_with('%')).unwrap_or(s).to_string()
}

// ---- usage -----------------------------------------------------------------

#[test]
fn the_usual_climb_to_the_limit_and_the_reset() {
    let mut l = Lab::new();
    let a = l.account("research", None);
    let r = T0 + 5 * DAY;
    assert_eq!(l.run(&a, r, &[93.0, 95.2, 96.0, 99.0, 100.0, 100.0, 103.5, 130.0, 105.0, 100.0]), ["95.2%", "96%", "99%", "소진"]);
    l.w.now = r + 60;
    l.sample(&a, W, 1.0, Some(r + 7 * DAY));
    l.round();
    assert_eq!(l.news(&l.admin), ["Usage: research 주간 초기화됨, 다시 쓸 수 있습니다"]);
    assert_eq!(l.run(&a, r + 7 * DAY, &[2.0, 94.9, 95.0]), ["95%"], "the next period starts afresh; exactly 95.0 counts");
}

#[test]
fn the_text_says_when_it_resets_in_local_time() {
    let l = Lab::new();
    let st = |lang| Style { lang, utc_offset_min: 540, url: None, icons: None };
    let line = |v| Line { account_id: Some(String::new()), name: "research".into(), window: Some(W.into()), used_percent: v, resets_at: Some("2026-12-22T00:59:59Z".into()), ..Line::default() };
    let text = |v, lang| Body { event: Event::Usage, at: String::new(), lines: vec![line(v)], thread: None }.text(&st(lang));
    assert_eq!(text(Some(97.0), Lang::Ko), "research 주간 97% 사용, 12/22 (화) 09:59 초기화");
    assert_eq!(text(Some(100.4), Lang::Ko), "research 주간 소진, 12/22 (화) 09:59 다시 열림");
    assert_eq!(text(Some(97.0), Lang::En), "research weekly: 97% used, resets Tue 12/22 09:59");
    assert_eq!(text(Some(99.97), Lang::En), "research weekly: 99.9% used, resets Tue 12/22 09:59", "not 100 before it is 100");
    assert_eq!(text(None, Lang::En), "research weekly: reset, available again");
    drop(l);
}

#[test]
fn a_jump_is_one_message_and_jitter_is_none() {
    let mut l = Lab::new();
    let a = l.account("a", None);
    let r = T0 + 5 * DAY;
    assert_eq!(l.run(&a, r, &[60.0, 98.4]), ["98.4%"]);
    assert_eq!(l.run(&a, r, &[98.0, 97.9, 98.0, 98.4, 97.2, 98.9]), [""; 0], "around a boundary");
    assert_eq!(l.run(&a, r + 30, &[99.0, 98.9, 99.0]), ["99%"], "a reset time that wobbles is no reset");
}

#[test]
fn repeat_modes() {
    let climb = [79.0, 80.0, 81.0, 85.5, 86.9, 87.0, 93.9, 94.0, 99.0, 99.9, 100.0, 100.0, 101.0, 140.0, 100.0];
    for (threshold, repeat, every, want) in [
        (80, Repeat::EveryN, Some(7), vec!["80%", "87%", "94%", "소진"]),
        (80, Repeat::EveryN, Some(5), vec!["80%", "85.5%", "93.9%", "99%", "소진"]),
        (80, Repeat::EveryN, Some(50), vec!["80%", "소진"]),
        (80, Repeat::Once, None, vec!["80%"]),
        (100, Repeat::Every1, None, vec!["소진"]),
        (100, Repeat::Once, None, vec!["소진"]),
        (100, Repeat::EveryN, Some(3), vec!["소진"]),
        (80, Repeat::Every1, None, vec!["80%", "81%", "85.5%", "86.9%", "87%", "93.9%", "94%", "99%", "소진"]),
    ] {
        let mut l = Lab::new();
        l.rule(threshold, repeat, every);
        let a = l.account("a", None);
        assert_eq!(l.run(&a, T0 + 5 * DAY, &climb), want, "{threshold} {repeat:?} {every:?}");
        // The reset is told in every mode: the threshold had been reached.
        l.w.now = T0 + 5 * DAY + 60;
        l.sample(&a, W, 0.0, Some(T0 + 12 * DAY));
        l.round();
        assert_eq!(l.news(&l.admin).len(), 1);
    }
    for bad in [(49, Repeat::Every1, None), (101, Repeat::Once, None), (80, Repeat::EveryN, None), (80, Repeat::EveryN, Some(1)), (80, Repeat::EveryN, Some(51)), (80, Repeat::Every1, Some(3))] {
        let mut p = Plan::default();
        p.usage.windows.five_hour = Rule { on: false, threshold: bad.0, repeat: bad.1, every: bad.2 };
        assert!(p.clean(&Lab::new().c, SHARED).is_err(), "{bad:?}");
    }
    let j = serde_json::to_value(Rule { on: true, threshold: 80, repeat: Repeat::EveryN, every: Some(5) }).unwrap();
    assert_eq!(j, serde_json::json!({ "on": true, "threshold": 80, "repeat": "every_n", "every": 5 }));
}

#[test]
fn resets_are_told_only_after_the_threshold_early_ones_too() {
    let mut l = Lab::new();
    let a = l.account("a", None);
    let r = T0 + 2 * DAY;
    l.run(&a, r, &[94.0]);
    l.w.now = r + 10;
    assert!(l.run(&a, r + 7 * DAY, &[0.0]).is_empty(), "an idle window resets silently");
    l.run(&a, r + 7 * DAY, &[97.0]);
    // The vendor (or a reset credit) starts the window again days too early.
    assert_eq!(l.run(&a, r + 9 * DAY, &[3.0]), ["초기화됨"]);
    l.run(&a, r + 9 * DAY, &[97.0]);
    assert_eq!(l.run(&a, r + 9 * DAY, &[0.0]), ["초기화됨"], "also when the reset time stays");
    // Used up again before the next sample: one message with what is true now.
    l.run(&a, r + 9 * DAY, &[97.0]);
    assert_eq!(l.run(&a, r + 16 * DAY, &[95.0]), ["95%"]);
    let mut p = plan(&l.c, SHARED).unwrap();
    p.usage.reset = false;
    set_plan(&l.c, SHARED, &p).unwrap();
    assert!(l.run(&a, r + 20 * DAY, &[1.0]).is_empty(), "switched off");
}

#[test]
fn an_outage_across_the_reset() {
    for (late, want) in [(5 * 3600, 1), (7 * 3600, 0)] {
        let mut l = Lab::new();
        let a = l.account("a", None);
        let r = T0 + DAY;
        l.run(&a, r, &[98.0]);
        l.w.now = r + late - 300;
        l.round();
        assert!(l.news(&l.admin).iter().all(|s| !s.starts_with("Usage")), "nothing from silence");
        assert_eq!(l.run(&a, r + 7 * DAY, &[2.0]).iter().filter(|s| *s == "초기화됨").count(), want, "{late} s late");
        assert_eq!(l.run(&a, r + 7 * DAY, &[95.0]), ["95%"], "and it goes on");
    }
}

#[test]
fn a_restart_in_the_middle_repeats_nothing() {
    let dir = std::env::temp_dir().join(format!("sw-hub-usage-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut l = Lab::new();
    let mut disk = crate::db::open(&dir).unwrap();
    std::mem::swap(&mut l.c, &mut disk);
    l.admin = people::setup(&l.c, "admin@x.test", "Admin", "h", 1).unwrap().id;
    let a = l.account("a", None);
    assert_eq!(l.run(&a, T0 + 5 * DAY, &[90.0, 96.0]), ["96%"]);
    l.c = crate::db::open(&dir).unwrap();
    started(&l.c, l.w.now).unwrap();
    assert_eq!(l.run(&a, T0 + 5 * DAY, &[96.0, 96.4, 97.0]), ["97%"]);
    drop((l, disk));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn switching_on_tells_what_is_there_once() {
    let mut l = Lab::new();
    let ids: Vec<String> = (0..5).map(|i| l.account(&format!("a{i}"), None)).collect();
    let r = Some(T0 + 5 * DAY);
    let mut p = plan(&l.c, SHARED).unwrap();
    p.usage.on = false;
    set_plan(&l.c, SHARED, &p).unwrap();
    for (i, id) in ids.iter().enumerate() {
        l.sample(id, W, 94.0 + i as f64, r);
    }
    l.round();
    assert!(l.news(&l.admin).is_empty());
    p.usage.on = true;
    set_plan(&l.c, SHARED, &p).unwrap();
    l.round();
    let n = l.news(&l.admin);
    assert_eq!((n.len(), n[0].lines().count(), n[0].starts_with("UsagePresent: a4")), (1, 4, true), "{n:?}");
    l.round();
    // A lower threshold: one summary again, not one message per step.
    l.rule(90, Repeat::Every1, None);
    l.round();
    assert_eq!(l.news(&l.admin).len(), 1);
    // One account has its own threshold, another is off.
    let own = Rules { weekly: Rule { on: true, threshold: 60, repeat: Repeat::Once, every: None }, ..Rules::default() };
    set_item(&l.c, &ids[0], &Item { off: false, windows: Some(own) }).unwrap();
    set_item(&l.c, &ids[4], &Item { off: true, windows: None }).unwrap();
    l.round();
    let n = l.news(&l.admin);
    assert_eq!((n.len(), n[0].lines().count()), (1, 1));
    assert!(l.run(&ids[0], T0 + 5 * DAY, &[99.0]).is_empty() && l.run(&ids[4], T0 + 5 * DAY, &[100.0]).is_empty());
}

#[test]
fn paused_and_logged_out_accounts_are_silent_and_go_on_where_they_were() {
    let mut l = Lab::new();
    let a = l.account("a", None);
    let r = T0 + 5 * DAY;
    l.run(&a, r, &[90.0, 96.0]);
    registry::update(&mut l.c, &a, None, Some(false)).unwrap();
    assert!(l.run(&a, r, &[98.0]).is_empty());
    registry::update(&mut l.c, &a, None, Some(true)).unwrap();
    assert_eq!(l.run(&a, r, &[98.0, 98.2]), ["98%"], "the step that was missed, once");
    l.w.now += 300;
    l.sample(&a, W, 99.0, Some(r));
    l.status(&a, "auth_error");
    l.round();
    assert!(l.news(&l.admin).is_empty());
}

#[test]
fn window_kinds_have_their_own_switch() {
    let l = Lab::new();
    let a = l.account("a", None);
    for k in ["five_hour", "weekly_model:fable", "extra:x:weekly"] {
        l.sample(&a, k, 99.0, None);
        l.round();
    }
    assert!(l.news(&l.admin).is_empty(), "off by default");
    let mut p = plan(&l.c, SHARED).unwrap();
    p.usage.windows.model_weekly.on = true;
    set_plan(&l.c, SHARED, &p).unwrap();
    l.sample(&a, "weekly_model:fable", 99.0, None);
    l.round();
    assert_eq!(l.news(&l.admin), ["UsagePresent: a Fable 주간 99% 사용"]);
}

#[test]
fn twenty_accounts_are_one_message_sorted_by_value() {
    let mut l = Lab::new();
    let ids: Vec<String> = (0..22).map(|i| l.account(&format!("n{i:02}"), None)).collect();
    for id in &ids {
        l.sample(id, W, 10.0, Some(T0 + 5 * DAY));
    }
    l.round();
    l.w.now += 300;
    for (i, id) in ids.iter().enumerate() {
        l.sample(id, W, 95.0 + (i as f64 * 7.0) % 5.0, Some(T0 + 5 * DAY));
    }
    l.round();
    let n = l.news(&l.admin);
    assert_eq!(n.len(), 1);
    let lines: Vec<&str> = n[0].lines().collect();
    assert_eq!((lines.len(), lines[20]), (21, "외 2개"));
    let v: Vec<f64> = lines[..20].iter().map(|s| short(s).trim_end_matches('%').parse().unwrap()).collect();
    assert!(v.windows(2).all(|p| p[0] >= p[1]), "{v:?}");
}

#[test]
fn quiet_hours_across_midnight_end_with_a_summary() {
    let q = Quiet { on: true, from: "22:00".into(), to: "08:00".into() };
    let at = |h: i64, m: i64| 1_797_260_400 + h * 3600 + m * 60; // 2026-12-15 00:00 +09:00
    for (h, m, want) in [(21, 59, false), (22, 0, true), (23, 59, true), (24, 0, true), (31, 59, true), (32, 0, false), (36, 0, false)] {
        assert_eq!(q.now(at(h, m), 540), want, "{h}:{m}");
    }
    let mut l = Lab::new();
    let (a, b) = (l.account("a", None), l.account("b", None));
    let mut p = plan(&l.c, SHARED).unwrap();
    p.quiet = q;
    set_plan(&l.c, SHARED, &p).unwrap();
    let r = at(0, 0) + 3 * DAY;
    l.w.now = at(21, 0);
    l.run(&a, r, &[90.0]);
    l.run(&b, at(26, 0), &[90.0]);
    l.w.now = at(23, 0);
    assert!(l.run(&a, r, &[95.0, 97.0]).is_empty() && l.run(&b, at(26, 0), &[99.0]).is_empty());
    l.w.now = at(27, 0);
    assert!(l.run(&b, at(26, 0) + 7 * DAY, &[0.0]).is_empty());
    // A login that expires at night is told at once all the same.
    l.status(&b, "auth_error");
    l.round();
    l.w.now += 700;
    l.status(&b, "auth_error");
    l.round();
    assert!(l.news(&l.admin)[0].starts_with("Problem"));
    l.w.now = at(32, 0);
    l.sample(&a, W, 97.0, Some(r));
    l.round();
    let n = l.news(&l.admin);
    assert_eq!(n.iter().filter(|s| s.starts_with("Usage")).collect::<Vec<_>>(), [&"UsageSummary: a 주간 97% 사용, 12/18 (금) 00:00 초기화\nb 주간 초기화됨, 다시 쓸 수 있습니다".to_string()]);
}

// ---- who is told -----------------------------------------------------------

#[test]
fn only_those_who_may_see_the_account_and_only_as_long_as_they_may() {
    let mut l = Lab::new();
    let (u, v) = (l.person("u@x.test"), l.person("v@x.test"));
    let (a, b) = (l.account("a", None), l.account("b", None));
    let g = people::add_group(&l.c, "Dev", 1).unwrap();
    people::group_person(&l.c, &g, &u, true).unwrap();
    people::group_item(&l.c, &g, "account", &a, true).unwrap();
    let smtp = Smtp { host: "h".into(), port: 25, security: Security::Tls, allow_plain: false, user: None, from: "h@x.test".into(), from_name: String::new() };
    settings::set(&l.c, "smtp", &smtp).unwrap();
    let ch = add_channel(&l.c, SHARED, "google_chat", "Ops", "https://x", false, 1).unwrap();
    let mut p = plan(&l.c, SHARED).unwrap();
    // Both are named, one through the group; only `u` sees account a, nobody b.
    p.usage.to = Target { channels: vec![ch.id.clone()], admins: true, people: vec![v.clone()], groups: vec![g.clone()], in_app: true, mail: true };
    set_plan(&l.c, SHARED, &p.clean(&l.c, SHARED).unwrap()).unwrap();
    l.sample(&a, W, 90.0, None);
    l.sample(&b, W, 90.0, None);
    l.round();
    l.w.now += 300;
    l.sample(&a, W, 96.0, None);
    l.sample(&b, W, 97.0, None);
    l.round();
    assert_eq!(l.texts(&l.admin), ["Usage: b 주간 97% 사용\na 주간 96% 사용"]);
    assert_eq!(l.texts(&u), ["Usage: a 주간 96% 사용"]);
    assert!(l.texts(&v).is_empty());
    let due1 = due(&l.c, l.w.now).unwrap();
    let mut mails: Vec<&str> = due1.iter().filter_map(|d| if let Way::Mail(m) = &d.way { Some(m.to.as_str()) } else { None }).collect();
    mails.sort();
    assert_eq!((due1.len(), mails), (3, vec!["admin@x.test", "u@x.test"]));
    // Access taken away: the mail on its way is dropped, the list is empty.
    people::group_item(&l.c, &g, "account", &a, false).unwrap();
    assert!(due(&l.c, l.w.now).unwrap().iter().all(|d| !matches!(&d.way, Way::Mail(m) if m.to == "u@x.test")));
    assert!(l.texts(&u).is_empty());
    // No mail copies, but still the list.
    people::group_item(&l.c, &g, "account", &a, true).unwrap();
    people::set_mail_notices(&l.c, &u, false).unwrap();
    l.c.execute("DELETE FROM outbox", []).unwrap();
    l.run(&a, 0, &[97.0]);
    assert_eq!(l.news(&u).len(), 2);
    assert_eq!(due(&l.c, l.w.now).unwrap().len(), 2, "the channel and the admin");
}

#[test]
fn own_accounts_are_their_owners_business() {
    let mut l = Lab::new();
    let (u, v) = (l.person("u@x.test"), l.person("v@x.test"));
    let a = l.account("mine", Some(&u));
    let shared = add_channel(&l.c, SHARED, "google_chat", "Ops", "https://x", false, 1).unwrap();
    let mut p = plan(&l.c, SHARED).unwrap();
    p.usage.to.channels = vec![shared.id.clone()];
    p.action.to.channels = vec![shared.id.clone()];
    set_plan(&l.c, SHARED, &p).unwrap();
    let own = add_channel(&l.c, &u, "google_chat", "Me", "https://y", false, 1).unwrap();
    let mut p = plan(&l.c, &u).unwrap();
    p.usage.to.channels = vec![own.id.clone()];
    set_plan(&l.c, &u, &p.clone().clean(&l.c, &u).unwrap()).unwrap();
    // Nobody names a channel or a person that is not theirs to name.
    for (f, code) in [
        (Box::new(|t: &mut Target| t.channels = vec![shared.id.clone()]) as Box<dyn Fn(&mut Target)>, "unknown_channel"),
        (Box::new(|t: &mut Target| t.people = vec![v.clone()]), "not_allowed"),
    ] {
        let mut q = p.clone();
        f(&mut q.usage.to);
        assert_eq!(q.clean(&l.c, &u).unwrap_err().code(), code);
    }
    l.run(&a, T0 + DAY, &[90.0, 96.0]);
    l.status(&a, "auth_error");
    l.round();
    l.w.now += 600;
    l.status(&a, "auth_error");
    l.round();
    assert_eq!(l.texts(&u).len(), 2);
    assert!(l.texts(&l.admin).is_empty() && l.texts(&v).is_empty());
    let d = due(&l.c, l.w.now).unwrap();
    assert!(d.iter().all(|d| matches!(&d.way, Way::Channel(c) if c.id == own.id)) && d.len() == 1);
    // New people start with the defaults of that moment.
    let mut d = defaults(&l.c).unwrap();
    d.usage.windows.weekly.threshold = 80;
    set_defaults(&l.c, &d).unwrap();
    let w = l.person("w@x.test");
    assert_eq!((plan(&l.c, &w).unwrap().usage.windows.weekly.threshold, plan(&l.c, &v).unwrap().usage.windows.weekly.threshold), (80, 95));
    // Suspended: silence. Removed: nothing stays.
    people::set_active(&l.c, &u, false).unwrap();
    assert!(due(&l.c, l.w.now).unwrap().is_empty());
    people::remove(&l.c, &u, false, 9).unwrap();
    assert!(channels(&l.c, &u).unwrap().is_empty());
}

#[test]
fn a_groups_accounts_are_its_managers_business() {
    let mut l = Lab::new();
    let (m, u, out) = (l.person("m@x.test"), l.person("u@x.test"), l.person("o@x.test"));
    let g = people::add_group(&l.c, "Dev", 1).unwrap();
    for p in [&m, &u] {
        people::group_person(&l.c, &g, p, true).unwrap();
    }
    people::set_manager(&l.c, &g, &m, true).unwrap();
    let a = registry::create_for_group(&l.c, &[("claude".into(), "team".into())], &g, 1, 500, 50).unwrap()[0].account_id.clone();
    l.c.execute("INSERT INTO accounts (account_id, provider, label, email, status, collected_at, updated_at) VALUES (?1, 'claude', 'team', 'secret@mail.test', 'ok', 1, ?2)", params![a, l.w.now]).unwrap();
    // Members on the page by default; not the admins, not people outside.
    assert_eq!(plan(&l.c, &g).unwrap(), Plan::for_group(&g));
    let ops = add_channel(&l.c, SHARED, "google_chat", "Ops", "https://x", false, 1).unwrap();
    let team = add_channel(&l.c, SHARED, "google_chat", "Team", "https://y", false, 1).unwrap();
    set_channel_groups(&l.c, &team.id, std::slice::from_ref(&g)).unwrap();
    assert_eq!(channels(&l.c, &g).unwrap().iter().map(|c| c.id.clone()).collect::<Vec<_>>(), vec![team.id.clone()]);
    let mut p = plan(&l.c, &g).unwrap();
    for (f, code) in [
        (Box::new(|t: &mut Target| t.channels = vec![ops.id.clone()]) as Box<dyn Fn(&mut Target)>, "unknown_channel"),
        (Box::new(|t: &mut Target| t.people = vec![out.clone()]), "unknown_person"),
        (Box::new(|t: &mut Target| t.admins = true), "not_allowed"),
        (Box::new(|t: &mut Target| t.groups = vec!["g-other".into()]), "not_allowed"),
    ] {
        let mut q = p.clone();
        f(&mut q.usage.to);
        assert_eq!(q.clean(&l.c, &g).unwrap_err().code(), code);
    }
    p.usage.to.channels = vec![team.id.clone()];
    set_plan(&l.c, &g, &p.clean(&l.c, &g).unwrap()).unwrap();
    l.run(&a, T0 + DAY, &[90.0, 96.0]);
    assert_eq!((l.texts(&m).len(), l.texts(&u).len()), (1, 1));
    assert!(l.texts(&l.admin).is_empty() && l.texts(&out).is_empty());
    let d = due(&l.c, l.w.now).unwrap();
    assert!(d.len() == 1 && matches!(&d[0].way, Way::Channel(c) if c.id == team.id));
    // The channel taken away: the plan stops naming it, and nothing more goes there.
    set_channel_groups(&l.c, &team.id, &[]).unwrap();
    assert!(plan(&l.c, &g).unwrap().usage.to.channels.is_empty() && due(&l.c, l.w.now).unwrap().is_empty());
    // A member who leaves gets nothing more.
    people::group_person(&l.c, &g, &u, false).unwrap();
    l.news(&m);
    l.run(&a, T0 + DAY, &[99.0]);
    assert_eq!((l.texts(&m).len(), l.texts(&u).len()), (1, 0), "who left sees nothing of it any more");
}

// ---- action notices --------------------------------------------------------

#[test]
fn a_problem_has_to_last_and_is_told_once() {
    let mut l = Lab::new();
    let a = l.account("lab (kim@x.test)", None);
    let new = l.account("new", None);
    l.round();
    l.w.now += 3600;
    l.status(&a, "auth_error");
    l.c.execute("UPDATE accounts SET updated_at = ?2 WHERE account_id = ?1", params![new, l.w.now]).unwrap();
    l.round();
    l.w.now += 599;
    l.round();
    assert!(l.news(&l.admin).is_empty());
    l.w.now += 1;
    l.round();
    assert_eq!(l.news(&l.admin), ["Problem: lab (•••): 로그인이 만료되었습니다. 화면에서 다시 로그인하세요."], "and nothing for the one never logged in");
    for _ in 0..5 {
        l.w.now += 600;
        l.status(&a, "auth_error");
        l.round();
    }
    assert!(l.news(&l.admin).is_empty(), "one notice per incident");
    // Another restart of the hub in between changes nothing either.
    started(&l.c, l.w.now).unwrap();
    l.round();
    l.sample(&a, W, 1.0, None);
    l.round();
    assert_eq!(l.news(&l.admin), ["Recovered: lab (•••): 다시 정상입니다."]);
    // Short trouble is not told at all.
    l.w.now += 60;
    l.status(&a, "error");
    l.round();
    l.w.now += 300;
    l.sample(&a, W, 1.0, None);
    l.round();
    l.w.now += 900;
    l.sample(&a, W, 1.0, None);
    l.round();
    assert!(l.news(&l.admin).is_empty());
}

#[test]
fn many_accounts_failing_together_are_one_message_and_one_recovery_in_its_thread() {
    let mut l = Lab::new();
    let ids: Vec<String> = (0..20).map(|i| l.account(&format!("a{i:02}"), None)).collect();
    let ch = add_channel(&l.c, SHARED, "generic", "Ops", "https://x", false, 1).unwrap();
    let mut p = plan(&l.c, SHARED).unwrap();
    p.action.to.channels = vec![ch.id];
    set_plan(&l.c, SHARED, &p).unwrap();
    for id in &ids {
        l.status(id, "ok");
    }
    // The collectors notice it one after the other, over five minutes.
    let mut n = vec![];
    for step in 0..60 {
        for (i, id) in ids.iter().enumerate() {
            let at = i as i64 * 15;
            l.status(id, if step * 30 >= at { "rate_limited" } else { "ok" });
        }
        l.round();
        n.extend(l.news(&l.admin));
        l.w.now += 30;
    }
    assert_eq!((n.len(), n[0].lines().count()), (1, 20), "{n:?}");
    for step in 0..30 {
        for (i, id) in ids.iter().enumerate() {
            l.status(id, if step * 30 >= i as i64 * 15 { "ok" } else { "rate_limited" });
        }
        l.round();
        n.extend(l.news(&l.admin));
        l.w.now += 30;
    }
    assert_eq!((n.len(), n[1].lines().count()), (2, 20), "{n:?}");
    let d = due(&l.c, l.w.now).unwrap();
    assert!(d.len() == 2 && d[0].body.thread.is_some() && d[0].body.thread == d[1].body.thread);
}

#[test]
fn the_worker_is_one_incident_and_pauses_are_none() {
    let mut l = Lab::new();
    let ids: Vec<String> = (0..3).map(|i| l.account(&format!("a{i}"), None)).collect();
    for id in &ids {
        l.status(id, "ok");
    }
    l.round();
    l.w.worker = "offline";
    let mut n = vec![];
    for _ in 0..60 {
        l.w.now += 60;
        l.round();
        n.extend(l.news(&l.admin));
    }
    assert_eq!(n.len(), 1, "stale accounts are not told on top of it: {n:?}");
    assert!(n[0].contains("worker"));
    // The hub restarts and has not heard from the worker yet: no recovery.
    l.w.worker = "unknown";
    started(&l.c, l.w.now).unwrap();
    l.round();
    assert!(l.news(&l.admin).is_empty());
    l.w.worker = "online";
    l.round();
    assert_eq!(l.news(&l.admin).len(), 1);
    // The first snapshots take a few minutes: not an incident.
    l.w.now += 300;
    for id in &ids {
        l.status(id, "ok");
    }
    l.round();
    // A collector that keeps crashing is one.
    l.w.broken.insert(ids[0].clone());
    l.round();
    l.w.now += 600;
    for id in &ids {
        l.status(id, "ok");
    }
    l.round();
    assert!(l.news(&l.admin)[0].contains("a0: 사용량 수집이 멈췄습니다"));
    // Exported: silence, also about what was open.
    registry::set_exported(&l.c, Some(5)).unwrap();
    l.w.worker = "offline";
    for _ in 0..30 {
        l.w.now += 60;
        l.round();
    }
    assert!(l.news(&l.admin).is_empty());
    registry::set_exported(&l.c, None).unwrap();
    registry::update(&mut l.c, &ids[0], None, Some(false)).unwrap();
    l.w.worker = "online";
    l.status(&ids[1], "auth_error");
    let mut p = plan(&l.c, SHARED).unwrap();
    p.action.login = false;
    set_plan(&l.c, SHARED, &p).unwrap();
    l.status(&ids[2], "ok");
    for _ in 0..12 {
        l.w.now += 60;
        l.round();
    }
    assert!(l.news(&l.admin).is_empty(), "paused, and a condition that is switched off");
}

#[test]
fn another_cause_and_the_daily_reminder() {
    let mut l = Lab::new();
    let a = l.account("a", None);
    let mut p = plan(&l.c, SHARED).unwrap();
    p.action.daily_reminder = true;
    set_plan(&l.c, SHARED, &p).unwrap();
    let go = |l: &mut Lab, status: &str, secs: i64| {
        let mut n = vec![];
        for _ in 0..secs / 300 {
            l.w.now += 300;
            l.status(&a, status);
            l.round();
            n.extend(l.news(&l.admin));
        }
        n
    };
    assert_eq!(go(&mut l, "error", 1500).len(), 1);
    let n = go(&mut l, "auth_error", 1500);
    assert!(n.len() == 1 && n[0].contains("로그인이 만료"), "what to do has changed: {n:?}");
    let n = go(&mut l, "auth_error", 2 * DAY);
    assert_eq!(n.iter().filter(|s| s.starts_with("Reminder")).count(), 2, "{n:?}");
    assert_eq!(n.len(), 2);
}

#[test]
fn failed_deliveries_are_tried_again_and_given_up() {
    let l = Lab::new();
    let ch = add_channel(&l.c, SHARED, "generic", "Ops", "https://x", false, 1).unwrap();
    let a = l.account("a", None);
    let to = Target { channels: vec![ch.id.clone()], admins: false, ..Target::default() };
    let body = Body { event: Event::Usage, at: String::new(), lines: vec![Line { account_id: Some(a), ..Line::default() }], thread: None };
    send(&l.c, SHARED, &to, &body, T0).unwrap();
    let (mut now, mut tries) = (T0, 0);
    while let Some(d) = due(&l.c, now).unwrap().pop() {
        tries += 1;
        delivered(&l.c, &d, &Err(("HTTP 503".into(), true)), now).unwrap();
        assert!(due(&l.c, now + 29).unwrap().is_empty(), "not at once");
        now += RETRY[4];
    }
    assert_eq!(tries, 6);
    assert_eq!(channel(&l.c, SHARED, &ch.id).unwrap().last_error.as_deref(), Some("HTTP 503"));
    send(&l.c, SHARED, &to, &body, now).unwrap();
    let d = due(&l.c, now).unwrap().pop().unwrap();
    delivered(&l.c, &d, &Err(("HTTP 404".into(), false)), now).unwrap();
    assert!(due(&l.c, now + DAY / 2).unwrap().is_empty(), "hopeless");
    send(&l.c, SHARED, &to, &body, now).unwrap();
    assert!(due(&l.c, now + DAY + 1).unwrap().is_empty(), "too old");
}

#[test]
fn what_is_queued_for_the_former_owner_is_not_sent() {
    let l = Lab::new();
    let (u, v) = (l.person("u@x.test"), l.person("v@x.test"));
    settings::set(&l.c, "smtp", &Smtp { host: "m".into(), port: 25, security: Security::None, allow_plain: true, user: None, from: "h@x.test".into(), from_name: String::new() }).unwrap();
    let by = crate::audit::Actor { id: l.admin.clone(), name: "Admin".into() };
    let (a, b) = (l.account("a", None), l.account("b", None));
    let queue = |owner: &str| {
        let ch = add_channel(&l.c, owner, "generic", "Ops", "https://x", false, 1).unwrap();
        let to = Target { channels: vec![ch.id], admins: true, mail: true, ..Target::default() };
        let lines = [&a, &b].map(|id| Line { account_id: Some(id.clone()), ..Line::default() }).to_vec();
        send(&l.c, owner, &to, &Body { event: Event::Usage, at: String::new(), lines, thread: None }, T0).unwrap();
    };
    let ids = || due(&l.c, T0).unwrap().iter().map(|d| d.body.lines.iter().map(|x| x.account_id.clone().unwrap()).collect::<Vec<_>>()).collect::<Vec<_>>();
    queue(SHARED);
    let d = due(&l.c, T0).unwrap();
    assert_eq!((ids(), d[0].body.lines[0].provider.as_deref()), (vec![vec![a.clone(), b.clone()]; 2], Some("claude")));
    // An admin still sees the account, but the message was about a shared one.
    crate::owner::change(&l.c, &a, Some(&u), None, &by, &l.w).unwrap();
    assert_eq!(ids(), vec![vec![b.clone()]; 2], "only what is still shared");
    crate::owner::change(&l.c, &b, Some(&l.admin), None, &by, &l.w).unwrap();
    assert!(ids().is_empty());
    assert_eq!(l.c.query_row("SELECT COUNT(*) FROM outbox", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    // From one person to another, and on to the shared ones.
    crate::owner::change(&l.c, &b, Some(&u), None, &by, &l.w).unwrap();
    queue(&u);
    assert_eq!(ids(), vec![vec![a.clone(), b.clone()]; 2]);
    crate::owner::change(&l.c, &b, Some(&v), None, &by, &l.w).unwrap();
    crate::owner::change(&l.c, &a, None, None, &by, &l.w).unwrap();
    assert!(ids().is_empty());
}

#[test]
fn a_new_owner_starts_from_the_present_state() {
    let mut l = Lab::new();
    let u = l.person("u@x.test");
    let (a, b) = (l.account("a", None), l.account("b", None));
    l.run(&a, T0 + DAY, &[97.0]);
    l.run(&b, T0 + DAY, &[10.0]);
    l.status(&b, "auth_error");
    l.round();
    l.news(&l.admin.clone());
    let by = crate::audit::Actor { id: l.admin.clone(), name: "Admin".into() };
    for id in [&a, &b] {
        crate::owner::change(&l.c, id, Some(&u), None, &by, &l.w).unwrap();
    }
    assert_eq!(l.news(&u).len(), 1, "that they are theirs now, and nothing else");
    // Neither the 97 % nor the expired login is news, however long it lasts.
    for _ in 0..10 {
        l.w.now += 300;
        l.sample(&a, W, 97.0, Some(T0 + DAY));
        l.status(&b, "auth_error");
        l.round();
    }
    assert!(l.news(&u).is_empty() && l.news(&l.admin.clone()).is_empty(), "no burst");
    // From here on the new owner hears what happens, and nobody else does.
    l.w.now += 300;
    l.sample(&a, W, 98.0, Some(T0 + DAY));
    l.sample(&b, W, 10.0, Some(T0 + DAY));
    l.round();
    l.w.now += 300;
    l.round();
    let n = l.news(&u);
    assert!(n.len() == 2 && n.iter().any(|t| t.contains("98%")) && n.iter().any(|t| t.starts_with("Recovered")), "{n:?}");
    assert!(l.news(&l.admin.clone()).is_empty());
    // Back again: the same, the other way round.
    crate::owner::change(&l.c, &a, None, None, &by, &l.w).unwrap();
    l.round();
    assert!(l.news(&l.admin.clone()).is_empty());
    let n = l.news(&u);
    assert!(n.len() == 1 && n[0].contains("팀 계정이 되었습니다"), "{n:?}");
}
