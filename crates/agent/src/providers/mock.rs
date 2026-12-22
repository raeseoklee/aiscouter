//! Synthetic provider: usage ramps inside each window and resets on a
//! schedule derived from the account id, so many mock agents produce varied
//! but time-consistent data.

use super::{hash64, mix64, Collected, Provider, ProviderError};
use crate::fmt_ts;
use aiscouter_core::Window;

const FIVE_H: i64 = 5 * 3600;
const WEEK: i64 = 7 * 86_400;

pub struct Mock {
    seed: u64,
}

impl Mock {
    pub fn new() -> Self {
        let id = aiscouter_core::env::var("AISCOUTER_ACCOUNT_ID").unwrap_or_default();
        Mock { seed: hash64(&id) }
    }

    /// Ramping window of `period` seconds at time `now`.
    /// `peak_lo..peak_hi` is the percentage reached at the end of the window.
    fn window(&self, tag: u64, now: i64, period: i64, peak_lo: u64, peak_hi: u64) -> (f64, i64) {
        let phase = (mix64(self.seed ^ tag) % period as u64) as i64;
        let shifted = now + phase;
        let index = shifted.div_euclid(period);
        let pos = shifted.rem_euclid(period);
        let start = now - pos;
        let r = mix64(self.seed ^ tag ^ mix64(index as u64));
        let peak = (peak_lo + r % (peak_hi - peak_lo + 1)) as f64;
        // Slightly concave ramp; some windows are idle (peak close to 0).
        let frac = (pos as f64 / period as f64).powf(0.85);
        let idle = (r >> 40).is_multiple_of(5);
        let used = if idle { peak * 0.1 * frac } else { peak * frac };
        ((used.min(100.0) * 10.0).round() / 10.0, start + period)
    }
}

impl Provider for Mock {
    fn collect(&mut self) -> Result<Collected, ProviderError> {
        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        let (five, five_reset) = self.window(1, now, FIVE_H, 20, 120);
        let (week, week_reset) = self.window(2, now, WEEK, 30, 100);
        let plan = ["pro", "max_5x", "max_20x"][(self.seed % 3) as usize];
        Ok(Collected {
            email: None,
            org: None,
            reset_credits: None,
            spend: None,
            plan: Some(plan.to_string()),
            windows: vec![
                Window {
                    kind: "five_hour".into(),
                    label: "5h".into(),
                    used_percent: five,
                    resets_at: Some(fmt_ts(five_reset)),
                },
                Window {
                    kind: "weekly".into(),
                    label: "7d".into(),
                    used_percent: week,
                    resets_at: Some(fmt_ts(week_reset)),
                },
            ],
        })
    }

    fn login(&mut self) -> Result<(), ProviderError> {
        println!("mock provider needs no login");
        Ok(())
    }
}
