//! Pure weekly consumption statistics.

pub const DAY: i64 = 86_400;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Consumption {
    /// Percentage points consumed per local day (Monday first).
    pub daily: [f64; 7],
    /// Percentage points consumed per local day x local hour.
    pub hourly: [[f64; 24]; 7],
    /// Number of rising edges across `limit` per local day.
    pub limit_hits: [u32; 7],
}

/// Compute consumption of one window kind of one account.
///
/// `samples` are `(unix_secs, used_percent)` ordered by time. They may (and
/// should) include the last sample before `week_start` as a baseline so the
/// first in-week sample has a predecessor; only increments whose *later*
/// sample lies in `[week_start, week_start + 7 days)` are counted.
///
/// "Consumed" is the sum of positive differences between consecutive samples.
/// A drop means the window reset, and then the new value itself is counted
/// (usage since the reset) instead of a negative number. Gaps are ignored on
/// purpose: even if two consecutive samples are hours apart (agent down), the
/// increment is still counted and attributed to the later sample, because the
/// quota was consumed some time in between and we cannot know when.
///
/// `week_start` is the UTC instant of local Monday 00:00; since the local
/// offset is a fixed one, day and hour are plain offsets from it.
pub fn consumption(samples: &[(i64, f64, Option<i64>)], week_start: i64, limit: f64) -> Consumption {
    let mut out = Consumption::default();
    let week_end = week_start + 7 * DAY;
    let mut prev: Option<(i64, f64, Option<i64>)> = None;
    for &(t, v, r) in samples {
        let before = prev.map(|p| p.1);
        let prev_sample = prev;
        prev = Some((t, v, r));
        if t < week_start || t >= week_end {
            continue;
        }
        let rel = t - week_start;
        let day = (rel / DAY) as usize;
        let hour = ((rel % DAY) / 3600) as usize;
        let p = before.unwrap_or(v);
        let inc = if v < p || reset_by_schedule(prev_sample, t, r) { v } else { v - p };
        out.daily[day] += inc;
        out.hourly[day][hour] += inc;
        if before.unwrap_or(0.0) < limit && v >= limit {
            out.limit_hits[day] += 1;
        }
    }
    out
}

/// `resets_at` jitter below this many seconds is not a reset.
const RESET_JITTER_SECS: i64 = 120;

/// A reset detected from `resets_at`: the later sample reports a reset time
/// more than 120 s after the earlier one, and the earlier reset time had
/// already passed at the later sample's time (so the window rolled over even
/// if the value did not drop).
fn reset_by_schedule(prev: Option<(i64, f64, Option<i64>)>, t: i64, r: Option<i64>) -> bool {
    match (prev, r) {
        (Some((_, _, Some(pr))), Some(r)) => r - pr > RESET_JITTER_SECS && pr <= t,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: i64 = 3600;
    const WS: i64 = 1_000_000; // arbitrary "local Monday 00:00"

    fn n(s: &[(i64, f64)]) -> Vec<(i64, f64, Option<i64>)> {
        s.iter().map(|&(t, v)| (t, v, None)).collect()
    }

    #[test]
    fn plain_growth() {
        let s = [(WS + H, 10.0), (WS + 2 * H, 15.0), (WS + 3 * H, 30.0)];
        let c = consumption(&n(&s), WS, 100.0);
        assert_eq!(c.daily[0], 20.0); // 5 + 15; first sample has no predecessor
        assert_eq!(c.hourly[0][2], 5.0);
        assert_eq!(c.hourly[0][3], 15.0);
        assert_eq!(c.daily[1..].iter().sum::<f64>(), 0.0);
    }

    #[test]
    fn baseline_before_week_counts() {
        let s = [(WS - H, 10.0), (WS + H, 25.0)];
        let c = consumption(&n(&s), WS, 100.0);
        assert_eq!(c.daily[0], 15.0);
    }

    #[test]
    fn reset_mid_day() {
        let s = [
            (WS + H, 80.0),
            (WS + 2 * H, 95.0),
            (WS + 3 * H, 4.0), // reset: counts the new value
            (WS + 4 * H, 10.0),
        ];
        let c = consumption(&n(&s), WS, 100.0);
        assert_eq!(c.daily[0], 15.0 + 4.0 + 6.0);
        assert_eq!(c.hourly[0][3], 4.0);
    }

    #[test]
    fn crossing_local_midnight() {
        let s = [(WS + 23 * H + 1800, 10.0), (WS + 24 * H + 1800, 30.0)];
        let c = consumption(&n(&s), WS, 100.0);
        assert_eq!(c.daily[0], 0.0);
        assert_eq!(c.daily[1], 20.0); // attributed to the later sample's day
        assert_eq!(c.hourly[1][0], 20.0);
    }

    #[test]
    fn limit_hit_edges() {
        let s = [
            (WS + H, 90.0),
            (WS + 2 * H, 100.0), // edge 1
            (WS + 3 * H, 100.0), // still at limit, no new edge
            (WS + 4 * H, 20.0),  // reset
            (WS + 5 * H, 100.0), // edge 2
            (WS + DAY + H, 50.0),
            (WS + DAY + 2 * H, 120.0), // edge on day 1, above 100
        ];
        let c = consumption(&n(&s), WS, 100.0);
        assert_eq!(c.limit_hits, [2, 1, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn gaps_still_count() {
        let s = [(WS + H, 10.0), (WS + 10 * H, 40.0)];
        assert_eq!(consumption(&n(&s), WS, 100.0).daily[0], 30.0);
    }

    #[test]
    fn samples_outside_week_ignored() {
        let s = [(WS + 6 * DAY + 23 * H, 10.0), (WS + 7 * DAY + H, 50.0)];
        let c = consumption(&n(&s), WS, 100.0);
        assert_eq!(c, Consumption::default());
    }

    #[test]
    fn empty_input() {
        assert_eq!(consumption(&[], WS, 100.0), Consumption::default());
    }

    #[test]
    fn reset_detected_from_resets_at_without_drop() {
        // The window rolled over (old reset time passed, new one is 5 h later)
        // and usage already climbed back above the old value.
        let s = [
            (WS + H, 10.0, Some(WS + 2 * H)),
            (WS + 3 * H, 30.0, Some(WS + 2 * H + 5 * H)),
        ];
        let c = consumption(&s, WS, 100.0);
        assert_eq!(c.daily[0], 30.0); // new value, not 30 - 10
        assert_eq!(c.hourly[0][3], 30.0);
    }

    #[test]
    fn resets_at_jitter_is_not_a_reset() {
        let s = [
            (WS + H, 10.0, Some(WS + 2 * H)),
            (WS + 3 * H, 30.0, Some(WS + 2 * H + 7)), // a few seconds of jitter
        ];
        assert_eq!(consumption(&s, WS, 100.0).daily[0], 20.0);
        // A later reset time while the earlier one is still in the future is not a rollover either.
        let s = [(WS + H, 10.0, Some(WS + 9 * H)), (WS + 2 * H, 30.0, Some(WS + 20 * H))];
        assert_eq!(consumption(&s, WS, 100.0).daily[0], 20.0);
    }

    #[test]
    fn null_resets_at_falls_back_to_drop_rule() {
        let s = [(WS + H, 10.0, None), (WS + 2 * H, 30.0, None), (WS + 3 * H, 5.0, None)];
        assert_eq!(consumption(&s, WS, 100.0).daily[0], 20.0 + 5.0);
        // One side null: no schedule-based reset even when the other moves a lot.
        let s = [(WS + H, 10.0, Some(WS)), (WS + 2 * H, 30.0, None)];
        assert_eq!(consumption(&s, WS, 100.0).daily[0], 20.0);
    }
}
