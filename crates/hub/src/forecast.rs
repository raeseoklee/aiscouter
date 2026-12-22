//! When a limit runs out if its use goes on as it did lately. The one place
//! that decides it: the list, the cards, the detail and the wall only show it.

use aiscouter_core::{Account, STATUS_OK};
use rusqlite::{params, Connection};
use serde_json::Value;

const HOUR: i64 = 3600;
const DAY: i64 = 86_400;
/// How much further back the records are read than the pace needs: the record
/// that shows the window is old enough lies just outside.
const MARGIN: i64 = 2 * HOUR;
/// Fewer samples than this say nothing about the pace.
const MIN_SAMPLES: usize = 3;
/// A fall by more than this many points is a reset; less is rounding.
const FALL: f64 = 1.0;

/// `(unix_secs, used_percent)`, ordered by time.
pub type Sample = (i64, f64);

struct Rule {
    /// How far back the pace is measured.
    span: i64,
    /// How long the window has to be on record first. A burst right after a
    /// reset says nothing about the days that follow; a whole day has work and
    /// rest in it.
    need: i64,
    /// How long the window is, if its kind says so.
    length: Option<i64>,
}

/// `None`: no forecast for this kind (a single model's limit).
fn rule(kind: &str) -> Option<Rule> {
    match kind {
        "five_hour" => Some(Rule { span: HOUR, need: HOUR / 2, length: Some(5 * HOUR) }),
        "weekly" => Some(Rule { span: DAY, need: DAY, length: Some(7 * DAY) }),
        // An API key's limit: a day, a week, a month or something else.
        "budget" => Some(Rule { span: DAY, need: DAY, length: None }),
        _ => None,
    }
}

/// The moment the limit is reached, if that comes before the reset. `samples`
/// may reach back into earlier windows: only what follows the last fall counts,
/// it has to go back `need` seconds, and the pace is that of the last `span`.
pub fn runs_out(samples: &[Sample], now: i64, resets_at: i64, span: i64, need: i64) -> Option<i64> {
    if resets_at <= now {
        return None;
    }
    let start = samples.windows(2).rposition(|p| p[1].1 < p[0].1 - FALL).map_or(0, |i| i + 1);
    let s = &samples[start..];
    if s.first()?.0 > now - need {
        return None;
    }
    let s = &s[s.partition_point(|p| p.0 < now - span)..];
    let last = s.last()?;
    if s.len() < MIN_SAMPLES || last.1 >= 100.0 {
        return None;
    }
    // Least squares, with times counted from the last sample.
    let n = s.len() as f64;
    let x = |t: i64| (t - last.0) as f64;
    let mx = s.iter().map(|p| x(p.0)).sum::<f64>() / n;
    let my = s.iter().map(|p| p.1).sum::<f64>() / n;
    let (mut num, mut den) = (0.0, 0.0);
    for p in s {
        num += (x(p.0) - mx) * (p.1 - my);
        den += (x(p.0) - mx).powi(2);
    }
    let per_sec = if den > 0.0 { num / den } else { 0.0 };
    if per_sec <= 0.0 {
        return None;
    }
    let left = (100.0 - last.1) / per_sec;
    if left >= (resets_at - last.0) as f64 {
        return None;
    }
    // The limit may have been reached since the last answer: "any moment now".
    let at = (last.0 + left.round() as i64).max(now);
    (at < resets_at).then_some(at)
}

fn unix(s: &str) -> Option<i64> {
    time::OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339).ok().map(|d| d.unix_timestamp())
}

/// `(kind, moment)` for the windows of `a` that run out before their reset.
/// Nothing for an account that is paused, silent, in trouble or used up.
pub fn of(conn: &Connection, a: &Account, now: i64) -> rusqlite::Result<Vec<(String, i64)>> {
    let mut out = vec![];
    if !a.enabled || a.stale || a.snapshot.status != STATUS_OK {
        return Ok(out);
    }
    let spent = |w: &aiscouter_core::Window| rule(&w.kind).is_some() && w.used_percent >= 100.0 && w.resets_at.as_deref().and_then(unix).is_none_or(|t| t > now);
    if a.snapshot.windows.iter().any(spent) {
        return Ok(out);
    }
    let open: Vec<_> = a.snapshot.windows.iter().filter_map(|w| Some((w, rule(&w.kind)?, w.resets_at.as_deref().and_then(unix)?))).filter(|w| w.2 > now).collect();
    let mut st = conn.prepare_cached("SELECT t, used_percent FROM samples WHERE account_id = ?1 AND kind = ?2 AND t >= ?3 AND t <= ?4 ORDER BY t")?;
    for (w, Rule { span, need, length }, resets_at) in open {
        let from = (now - span.max(need) - MARGIN).max(length.map_or(i64::MIN, |l| resets_at - l));
        let s: Vec<Sample> = st.query_map(params![a.snapshot.account_id, w.kind, from, now], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        if let Some(t) = runs_out(&s, now, resets_at, span, need) {
            out.push((w.kind.clone(), t));
        }
    }
    Ok(out)
}

/// Write the forecasts into an account as the API returns it.
pub fn mark(account: &mut Value, found: &[(String, i64)]) {
    for w in account["windows"].as_array_mut().into_iter().flatten() {
        if let Some((_, t)) = found.iter().find(|f| w["kind"] == f.0.as_str()) {
            w["runs_out_at"] = crate::fmt_ts(*t).into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_000_000;

    /// The pace alone, whatever the age of the window.
    fn runs_out(s: &[Sample], now: i64, resets_at: i64) -> Option<i64> {
        super::runs_out(s, now, resets_at, DAY, 0)
    }

    #[test]
    fn a_window_has_to_be_on_record_for_a_while() {
        let of = |s: &[Sample]| super::runs_out(s, NOW, NOW + 6 * DAY, DAY, DAY);
        let every = |hours: i64, per_hour: f64| (0..=hours).map(|i| (NOW - (hours - i) * HOUR, i as f64 * per_hour)).collect::<Vec<_>>();
        assert_eq!(of(&every(23, 2.0)), None, "23 hours");
        assert_eq!(of(&every(24, 2.0)), Some(NOW + 26 * HOUR));
        // An older week does not count for the new one.
        let mut s: Vec<Sample> = every(30, 3.0);
        s.extend([(NOW - 600, 0.0), (NOW - 300, 6.0), (NOW, 12.0)]);
        s.sort_by_key(|p| p.0);
        s.retain(|p| p.0 < NOW - HOUR || p.0 >= NOW - 600);
        s.dedup_by_key(|p| p.0);
        assert_eq!(of(&s), None, "a burst after the reset");
        // The pace is that of the span, not of all that was read.
        let mut s = vec![(NOW - 25 * HOUR, 0.0)];
        s.extend([(NOW - 24 * HOUR, 40.0), (NOW - 12 * HOUR, 46.0), (NOW, 52.0)]);
        assert_eq!(of(&s), Some(NOW + 96 * HOUR));
    }

    #[test]
    fn a_steady_pace_is_carried_on() {
        // 10 points in 10 minutes, 50 left: 50 minutes.
        let s = [(NOW - 600, 40.0), (NOW - 300, 45.0), (NOW, 50.0)];
        assert_eq!(runs_out(&s, NOW, NOW + 2 * HOUR), Some(NOW + 3000));
        assert_eq!(runs_out(&s, NOW, NOW + 3000), None, "the reset comes first");
        assert_eq!(runs_out(&s, NOW, NOW - 1), None, "already reset");
        // Seen a little later the moment stays where it was.
        assert_eq!(runs_out(&s, NOW + 200, NOW + 2 * HOUR), Some(NOW + 3000));
        assert_eq!(runs_out(&s, NOW + 3300, NOW + 2 * HOUR), Some(NOW + 3300), "never in the past");
    }

    #[test]
    fn nothing_to_go_by() {
        assert_eq!(runs_out(&[], NOW, NOW + DAY), None);
        assert_eq!(runs_out(&[(NOW - 300, 1.0), (NOW, 90.0)], NOW, NOW + DAY), None, "two samples");
        assert_eq!(runs_out(&[(NOW - 600, 5.0), (NOW - 300, 5.0), (NOW, 5.0)], NOW, NOW + DAY), None, "flat");
        assert_eq!(runs_out(&[(NOW - 600, 5.0), (NOW - 300, 4.6), (NOW, 4.2)], NOW, NOW + DAY), None, "falling");
        assert_eq!(runs_out(&[(NOW, 1.0), (NOW, 2.0), (NOW, 3.0)], NOW, NOW + DAY), None, "no time between them");
        assert_eq!(runs_out(&[(NOW - 600, 80.0), (NOW - 300, 90.0), (NOW, 100.0)], NOW, NOW + DAY), None, "used up");
    }

    #[test]
    fn only_the_window_that_runs_now() {
        let mut s = vec![(NOW - 1800, 85.0), (NOW - 1500, 95.0), (NOW - 600, 0.0), (NOW - 300, 1.0)];
        assert_eq!(runs_out(&s, NOW, NOW + DAY), None, "two samples since the reset");
        s.push((NOW, 2.0));
        assert_eq!(runs_out(&s, NOW, NOW + DAY), Some(NOW + 29_400));
        // A rounding wobble is not a reset.
        let w = [(NOW - 900, 40.0), (NOW - 600, 50.0), (NOW - 300, 49.5), (NOW, 60.0)];
        assert!(runs_out(&w, NOW, NOW + DAY).is_some());
    }
}
