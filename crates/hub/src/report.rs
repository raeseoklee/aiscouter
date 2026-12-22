//! How well subscriptions are used: per account and per group, over whole
//! weeks. The vendors only say how much of a limit is used, never how many
//! tokens or by whom, so there is nothing here about single people.

use crate::Did;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub const WEEK: i64 = 7 * 86_400;
/// How many finished weeks can be asked for.
pub const SPANS: [i64; 3] = [4, 8, 12];

const ROOM_BELOW: f64 = 40.0;
const SHORT_FROM: f64 = 90.0;
const MIN_WEEKS: usize = 2;

pub fn init(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("CREATE TABLE IF NOT EXISTS plan_prices (account_id TEXT PRIMARY KEY, amount REAL NOT NULL, currency TEXT NOT NULL);")
}

/// Paid by use, not by the month: such an account has no share of a plan that
/// goes unused. The one place where these part from the subscriptions.
pub fn is_metered(provider: &str) -> bool {
    aiscouter_core::provider::metered(provider)
}

// ---- prices ----------------------------------------------------------------

/// What an account costs a month, as an admin typed it in. Never guessed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Price {
    pub amount: f64,
    pub currency: String,
}

impl Price {
    /// Two decimals, a currency of three capital letters.
    pub fn clean(self) -> Did<Price> {
        let currency = self.currency.trim().to_ascii_uppercase();
        if !(self.amount.is_finite() && (0.0..=1e9).contains(&self.amount)) || currency.len() != 3 || !currency.bytes().all(|b| b.is_ascii_uppercase()) {
            return Err("invalid_price".into());
        }
        Ok(Price { amount: cents(self.amount), currency })
    }
}

pub fn prices(conn: &Connection) -> rusqlite::Result<BTreeMap<String, Price>> {
    conn.prepare("SELECT account_id, amount, currency FROM plan_prices")?.query_map([], |r| Ok((r.get(0)?, Price { amount: r.get(1)?, currency: r.get(2)? })))?.collect()
}

pub fn price(conn: &Connection, id: &str) -> rusqlite::Result<Option<Price>> {
    conn.query_row("SELECT amount, currency FROM plan_prices WHERE account_id = ?1", [id], |r| Ok(Price { amount: r.get(0)?, currency: r.get(1)? })).optional()
}

pub fn set_price(conn: &Connection, id: &str, p: Option<&Price>) -> rusqlite::Result<()> {
    match p {
        Some(p) => conn.execute("INSERT OR REPLACE INTO plan_prices (account_id, amount, currency) VALUES (?1, ?2, ?3)", params![id, p.amount, p.currency]),
        None => conn.execute("DELETE FROM plan_prices WHERE account_id = ?1", [id]),
    }
    .map(|_| ())
}

// ---- weeks -----------------------------------------------------------------

/// One finished week of one account.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Week {
    pub start: i64,
    /// Highest use of the weekly limit; `None`: nothing was recorded.
    pub peak: Option<f64>,
    /// How often the 5-hour limit was reached.
    pub hits: u32,
}

/// Of `want` finished weeks before `this_week` those that records reach back to.
pub fn weeks_kept(conn: &Connection, this_week: i64, want: i64) -> rusqlite::Result<i64> {
    let oldest: Option<i64> = conn.query_row("SELECT MIN(t) FROM samples", [], |r| r.get(0))?;
    Ok(oldest.map_or(0, |t| (this_week - t + WEEK - 1).div_euclid(WEEK)).clamp(0, want))
}

/// The `n` weeks of one account before `this_week`, oldest first.
pub fn weeks(conn: &Connection, id: &str, this_week: i64, n: i64) -> rusqlite::Result<Vec<Week>> {
    let from = this_week - n * WEEK;
    let mut out: Vec<Week> = (0..n).map(|i| Week { start: from + i * WEEK, peak: None, hits: 0 }).collect();
    let mut st = conn.prepare_cached("SELECT (t - ?2) / ?4, MAX(used_percent) FROM samples WHERE account_id = ?1 AND kind = 'weekly' AND t >= ?2 AND t < ?3 GROUP BY 1")?;
    for r in st.query_map(params![id, from, this_week, WEEK], |r| Ok((r.get::<_, i64>(0)? as usize, r.get(1)?)))? {
        let (i, peak) = r?;
        out[i].peak = Some(peak);
    }
    // Reached: at the limit, and the record before was not (as in the weekly statistics).
    let mut st = conn.prepare_cached(
        "SELECT (s.t - ?2) / ?4, COUNT(*) FROM samples s
         WHERE s.account_id = ?1 AND s.kind = 'five_hour' AND s.t >= ?2 AND s.t < ?3 AND s.used_percent >= 100
           AND COALESCE((SELECT p.used_percent FROM samples p WHERE p.account_id = s.account_id AND p.kind = s.kind AND p.t < s.t ORDER BY p.t DESC LIMIT 1), 0) < 100
         GROUP BY 1",
    )?;
    for r in st.query_map(params![id, from, this_week, WEEK], |r| Ok((r.get::<_, i64>(0)? as usize, r.get(1)?)))? {
        let (i, hits) = r?;
        out[i].hits = hits;
    }
    Ok(out)
}

/// What the weeks of an account come to.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Use {
    /// Mean of the weekly peaks.
    pub average: Option<f64>,
    /// The highest week: use and start.
    pub highest: Option<(f64, i64)>,
    pub hits: u32,
    /// Weeks with records.
    pub weeks: usize,
}

pub fn sum_up(weeks: &[Week]) -> Use {
    let peaks: Vec<(f64, i64)> = weeks.iter().filter_map(|w| Some((w.peak?, w.start))).collect();
    Use {
        average: mean(peaks.iter().map(|p| p.0)),
        highest: peaks.iter().copied().reduce(|a, b| if b.0 > a.0 { b } else { a }),
        hits: weeks.iter().map(|w| w.hits).sum(),
        weeks: peaks.len(),
    }
}

fn mean(v: impl Iterator<Item = f64>) -> Option<f64> {
    let (n, sum) = v.fold((0u32, 0.0), |(n, s), x| (n + 1, s + x));
    (n > 0).then(|| sum / f64::from(n))
}

impl Use {
    /// `room`, `fit` or `short`; `hold` when there is too little to judge by.
    pub fn class(&self) -> &'static str {
        let Some(avg) = self.average.filter(|_| self.weeks >= MIN_WEEKS) else { return "hold" };
        if self.hits > 0 || avg >= SHORT_FROM || self.highest.is_some_and(|h| h.0 >= 100.0) {
            "short"
        } else if avg < ROOM_BELOW {
            "room"
        } else {
            "fit"
        }
    }
}

// ---- the report ------------------------------------------------------------

/// A subscription in the report.
#[derive(Debug, Clone)]
pub struct Line {
    pub id: String,
    pub provider: String,
    pub label: String,
    /// The person it belongs to.
    pub owner: Option<String>,
    /// Groups that see it.
    pub groups: Vec<String>,
    pub used: Use,
    pub price: Option<Price>,
}

impl Line {
    /// The part of the price that stands for the unused part of the limit.
    /// For orientation only: a plan cannot be bought by the percent.
    pub fn unused(&self) -> Option<Price> {
        let (p, avg) = (self.price.as_ref()?, self.used.average?);
        Some(Price { amount: cents(p.amount * (1.0 - avg / 100.0).clamp(0.0, 1.0)), currency: p.currency.clone() })
    }
}

fn cents(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn tenth(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// One sum per currency: they are never added up.
fn sums(prices: impl Iterator<Item = Price>) -> Vec<Price> {
    let mut by: BTreeMap<String, f64> = BTreeMap::new();
    for p in prices {
        *by.entry(p.currency).or_default() += p.amount;
    }
    by.into_iter().map(|(currency, amount)| Price { amount: cents(amount), currency }).collect()
}

/// A set of accounts: a group, or all of them.
#[derive(Debug, Clone, PartialEq)]
pub struct Total {
    pub accounts: usize,
    pub average: Option<f64>,
    pub prices: Vec<Price>,
    pub unused: Vec<Price>,
}

pub fn total<'a>(lines: impl Iterator<Item = &'a Line> + Clone) -> Total {
    Total {
        accounts: lines.clone().count(),
        average: mean(lines.clone().filter_map(|l| l.used.average)),
        prices: sums(lines.clone().filter_map(|l| l.price.clone())),
        unused: sums(lines.filter_map(Line::unused)),
    }
}

impl Total {
    fn json(&self) -> Value {
        json!({ "accounts": self.accounts, "average_peak": self.average.map(tenth), "prices": self.prices, "unused": self.unused })
    }
}

/// A report: which weeks, the subscriptions, the groups to compare and the
/// accounts paid by use.
pub struct Report {
    pub asked: i64,
    pub weeks: i64,
    /// First day of the first week and last day of the last one.
    pub from: String,
    pub to: String,
    /// The local day a week starts on.
    pub day: fn(i64, i64) -> String,
    pub offset: i64,
    pub lines: Vec<Line>,
    /// `(id, name)`.
    pub groups: Vec<(String, String)>,
    pub metered: Vec<Value>,
}

impl Report {
    fn group(&self, id: &str) -> Total {
        total(self.lines.iter().filter(|l| l.groups.iter().any(|g| g == id)))
    }

    pub fn json(&self) -> Value {
        let accounts: Vec<Value> = self
            .lines
            .iter()
            .map(|l| {
                json!({
                    "account_id": l.id, "provider": l.provider, "label": l.label, "owner": l.owner, "groups": l.groups,
                    "average_peak": l.used.average.map(tenth),
                    "highest": l.used.highest.map(|(v, t)| json!({ "used": tenth(v), "week": (self.day)(t, self.offset) })),
                    "limit_hits": l.used.hits, "weeks": l.used.weeks, "class": l.used.class(),
                    "price": l.price, "unused": l.unused(),
                })
            })
            .collect();
        let groups: Vec<Value> = self
            .groups
            .iter()
            .map(|(id, name)| {
                let mut v = self.group(id).json();
                v["id"] = json!(id);
                v["name"] = json!(name);
                v
            })
            .collect();
        json!({ "weeks_asked": self.asked, "weeks": self.weeks, "from": self.from, "to": self.to, "accounts": accounts, "groups": groups, "total": total(self.lines.iter()).json(), "metered": self.metered })
    }

    /// One table with a line per account, group and sum. A second currency
    /// takes a line of its own.
    pub fn csv(&self, ko: bool) -> String {
        let t = |k: &str, e: &str| if ko { k.to_string() } else { e.to_string() };
        let num = |v: Option<f64>| v.map(|v| tenth(v).to_string()).unwrap_or_default();
        let mut rows = vec![vec![
            t("구분", "Type"), t("이름", "Name"), t("서비스", "Service"), t("그룹", "Groups"), t("계정 수", "Accounts"),
            t("평균 최고 사용률(%)", "Average weekly peak (%)"), t("가장 높은 사용률(%)", "Highest week (%)"), t("가장 높았던 주", "Highest week (first day)"),
            t("5시간 한도 도달", "5-hour limit reached"), t("기록이 있는 주", "Weeks with records"), t("분류", "Result"),
            t("월 요금", "Monthly price"), t("통화", "Currency"), t("덜 쓴 금액(참고값)", "Unused share (for reference)"),
            t("이번 달 사용액", "Spent this month"), t("전체 사용액", "Spent in total"), t("한도 기간 사용액", "Spent in the budget period"),
        ]];
        for l in &self.lines {
            let names: Vec<&str> = self.groups.iter().filter(|g| l.groups.contains(&g.0)).map(|g| g.1.as_str()).collect();
            let class = match l.used.class() {
                "room" => t("여유", "Room to spare"),
                "short" => t("부족", "Too little"),
                "fit" => t("적정", "About right"),
                _ => t("판단 보류", "Too early to say"),
            };
            rows.push(vec![
                t("계정", "Account"), l.label.clone(), l.provider.clone(), names.join(", "), String::new(),
                num(l.used.average), num(l.used.highest.map(|h| h.0)), l.used.highest.map(|h| (self.day)(h.1, self.offset)).unwrap_or_default(),
                l.used.hits.to_string(), l.used.weeks.to_string(), class,
                l.price.as_ref().map(|p| p.amount.to_string()).unwrap_or_default(), l.price.as_ref().map(|p| p.currency.clone()).unwrap_or_default(),
                l.unused().map(|p| p.amount.to_string()).unwrap_or_default(),
            ]);
        }
        let all = self.groups.iter().map(|(id, name)| (t("그룹", "Group"), name.clone(), self.group(id)));
        for (kind, name, s) in all.chain([(t("전체", "All"), String::new(), total(self.lines.iter()))]) {
            for i in 0..s.prices.len().max(1) {
                let p = s.prices.get(i);
                let unused = p.and_then(|p| s.unused.iter().find(|u| u.currency == p.currency));
                let first = |v: String| if i == 0 { v } else { String::new() };
                rows.push(vec![
                    kind.clone(), name.clone(), String::new(), String::new(), first(s.accounts.to_string()), first(num(s.average)),
                    String::new(), String::new(), String::new(), String::new(), String::new(),
                    p.map(|p| p.amount.to_string()).unwrap_or_default(), p.map(|p| p.currency.clone()).unwrap_or_default(), unused.map(|p| p.amount.to_string()).unwrap_or_default(),
                ]);
            }
        }
        for m in &self.metered {
            let mut r = vec![String::new(); rows[0].len()];
            r[0] = t("API 키 계정", "Paid by use");
            r[1] = m["label"].as_str().unwrap_or("").into();
            r[2] = m["provider"].as_str().unwrap_or("").into();
            r[12] = m["spend"]["currency"].as_str().unwrap_or("").into();
            for (i, k) in ["month", "total", "period"].iter().enumerate() {
                r[14 + i] = m["spend"][k].as_f64().map(|v| v.to_string()).unwrap_or_default();
            }
            rows.push(r);
        }
        // The mark tells spreadsheet programs that this is UTF-8.
        let mut out = String::from("\u{feff}");
        let width = rows[0].len();
        for mut r in rows {
            r.resize(width, String::new());
            out += &r.iter().map(|c| csv_cell(c)).collect::<Vec<_>>().join(",");
            out += "\r\n";
        }
        out
    }
}

/// One cell. A text that a spreadsheet would run as a formula gets a quote in
/// front, which makes it a text.
pub fn csv_cell(s: &str) -> String {
    let runs = s.trim_start().starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠']) || s.starts_with(['\t', '\r', '\n']);
    let s = if runs { format!("'{s}") } else { s.to_string() };
    if s.contains(['"', ',', ';', '\n', '\r', '\t']) || runs { format!("\"{}\"", s.replace('"', "\"\"")) } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W0: i64 = 100 * WEEK;

    fn week(i: i64, peak: Option<f64>, hits: u32) -> Week {
        Week { start: W0 + i * WEEK, peak, hits }
    }
    fn used(peaks: &[f64], hits: u32) -> Use {
        let mut w: Vec<Week> = peaks.iter().enumerate().map(|(i, p)| week(i as i64, Some(*p), 0)).collect();
        if let Some(w) = w.first_mut() {
            w.hits = hits;
        }
        sum_up(&w)
    }
    fn line(id: &str, groups: &[&str], peaks: &[f64], price: Option<(f64, &str)>) -> Line {
        Line { id: id.into(), provider: "claude".into(), label: id.into(), owner: None, groups: groups.iter().map(|g| g.to_string()).collect(), used: used(peaks, 0), price: price.map(|(amount, c)| Price { amount, currency: c.into() }) }
    }
    fn usd(amount: f64) -> Price {
        Price { amount, currency: "USD".into() }
    }

    #[test]
    fn weeks_are_summed_up() {
        let u = sum_up(&[week(0, Some(20.0), 0), week(1, None, 1), week(2, Some(60.0), 2), week(3, Some(40.0), 0)]);
        assert_eq!(u, Use { average: Some(40.0), highest: Some((60.0, W0 + 2 * WEEK)), hits: 3, weeks: 3 });
        assert_eq!(sum_up(&[]), Use::default());
    }

    #[test]
    fn classes_and_their_edges() {
        for (peaks, hits, class) in [
            (&[39.9, 39.9][..], 0, "room"),
            (&[40.0, 40.0], 0, "fit"),
            (&[89.9, 89.9], 0, "fit"),
            (&[90.0, 90.0], 0, "short"),
            (&[10.0, 10.0], 1, "short"),
            (&[10.0, 100.0], 0, "short"),
            (&[95.0], 3, "hold"),
            (&[], 0, "hold"),
        ] {
            assert_eq!(used(peaks, hits).class(), class, "{peaks:?} {hits}");
        }
    }

    #[test]
    fn money_only_where_a_price_was_typed_in() {
        assert_eq!(line("a", &[], &[25.0, 35.0], Some((200.0, "USD"))).unused(), Some(usd(140.0)));
        assert_eq!(line("a", &[], &[25.0], None).unused(), None);
        assert_eq!(line("a", &[], &[], Some((200.0, "USD"))).unused(), None, "nothing recorded, nothing said");
        assert_eq!(Price { amount: 20.005, currency: " usd ".into() }.clean().unwrap().currency, "USD");
        for (amount, c) in [(-1.0, "USD"), (f64::NAN, "USD"), (1.0, "US"), (1.0, "=1+"), (1.0, "원")] {
            assert!(Price { amount, currency: c.into() }.clean().is_err(), "{amount} {c}");
        }
    }

    #[test]
    fn groups_share_accounts_and_the_total_counts_them_once() {
        let lines = [line("a", &["g", "h"], &[20.0, 20.0], Some((100.0, "USD"))), line("b", &["g"], &[60.0, 60.0], Some((30000.0, "KRW"))), line("c", &[], &[], None)];
        let g = total(lines.iter().filter(|l| l.groups.iter().any(|x| x == "g")));
        assert_eq!((g.accounts, g.average), (2, Some(40.0)));
        assert_eq!(g.prices, [Price { amount: 30000.0, currency: "KRW".into() }, usd(100.0)], "currencies stay apart");
        assert_eq!(total(lines.iter().filter(|l| l.groups.iter().any(|x| x == "h"))).prices, [usd(100.0)]);
        let all = total(lines.iter());
        assert_eq!((all.accounts, all.prices[1].amount, all.average), (3, 100.0, Some(40.0)));
        assert_eq!(all.unused, [Price { amount: 12000.0, currency: "KRW".into() }, usd(80.0)]);
    }

    #[test]
    fn weeks_from_the_records() {
        let c = Connection::open_in_memory().unwrap();
        crate::db::init(&c).unwrap();
        let add = |kind: &str, t: i64, v: f64| c.execute("INSERT INTO samples VALUES ('a', ?1, ?2, ?3, NULL)", params![kind, t, v]).unwrap();
        let now = W0 + 4 * WEEK;
        assert_eq!(weeks_kept(&c, now, 4).unwrap(), 0);
        for (t, v) in [(W0 + WEEK, 10.0), (W0 + 2 * WEEK - 1, 70.0), (W0 + 3 * WEEK, 30.0), (now, 99.0)] {
            add("weekly", t, v);
        }
        // Reached twice; staying at the limit over the turn of the week is once.
        for (t, v) in [(W0 + 2 * WEEK - 10, 100.0), (W0 + 2 * WEEK + 10, 100.0), (W0 + 2 * WEEK + 20, 0.0), (W0 + 2 * WEEK + 30, 100.0)] {
            add("five_hour", t, v);
        }
        assert_eq!((weeks_kept(&c, now, 4).unwrap(), weeks_kept(&c, now, 2).unwrap()), (3, 2));
        assert_eq!(weeks(&c, "a", now, 3).unwrap(), [week(1, Some(70.0), 1), week(2, None, 1), week(3, Some(30.0), 0)]);
        assert!(weeks(&c, "b", now, 3).unwrap().iter().all(|w| w.peak.is_none() && w.hits == 0));
    }

    #[test]
    fn cells_never_run() {
        assert_eq!(csv_cell("Team, \"A\""), "\"Team, \"\"A\"\"\"");
        assert_eq!(csv_cell("plain"), "plain");
        for bad in ["=1+1", "+1", "-1", "@SUM(A1)", " =1", "\t=1", "＝1"] {
            assert!(csv_cell(bad).starts_with("\"'"), "{bad}");
        }
    }
}
