//! Output timing stats: rate and lateness percentiles per window.

use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Summary {
    pub rate_hz: f64,
    pub p50_ms: f64,
    pub p99_ms: f64,
    pub max_ms: f64,
    pub sent: u64,
}

/// Collects how late each sample went out versus its due time.
#[derive(Debug, Default)]
pub struct Window {
    late_us: Vec<u32>,
    start: Duration,
}

impl Window {
    pub fn new(start: Duration) -> Window {
        Window {
            late_us: Vec::with_capacity(4096),
            start,
        }
    }

    pub fn record(&mut self, due: Duration, sent_at: Duration) {
        let late = sent_at.saturating_sub(due).as_micros();
        self.late_us.push(u32::try_from(late).unwrap_or(u32::MAX));
    }

    pub fn elapsed(&self, now: Duration) -> Duration {
        now.saturating_sub(self.start)
    }

    /// Summarise and start a new window at `now`.
    pub fn take(&mut self, now: Duration) -> Summary {
        let secs = self.elapsed(now).as_secs_f64();
        let mut v = std::mem::take(&mut self.late_us);
        v.sort_unstable();
        let pct = |p: f64| -> f64 {
            if v.is_empty() {
                return 0.0;
            }
            let i = ((v.len() as f64 * p).ceil() as usize).clamp(1, v.len()) - 1;
            f64::from(v[i]) / 1000.0
        };
        let s = Summary {
            rate_hz: if secs > 0.0 {
                v.len() as f64 / secs
            } else {
                0.0
            },
            p50_ms: pct(0.50),
            p99_ms: pct(0.99),
            max_ms: v.last().map_or(0.0, |&m| f64::from(m) / 1000.0),
            sent: v.len() as u64,
        };
        v.clear();
        self.late_us = v;
        self.start = now;
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_and_percentiles() {
        let mut w = Window::new(Duration::ZERO);
        for i in 0..100u64 {
            let due = Duration::from_micros(i * 2778);
            w.record(due, due + Duration::from_micros(i)); // 0..99 us late
        }
        let s = w.take(Duration::from_micros(277_800));
        assert_eq!(s.sent, 100);
        assert!((s.rate_hz - 360.0).abs() < 1.0, "{}", s.rate_hz);
        assert_eq!(s.p50_ms, 0.049);
        assert_eq!(s.p99_ms, 0.098);
        assert_eq!(s.max_ms, 0.099);
    }

    #[test]
    fn early_counts_as_on_time_and_window_resets() {
        let mut w = Window::new(Duration::ZERO);
        w.record(Duration::from_millis(5), Duration::from_millis(4));
        let s = w.take(Duration::from_secs(1));
        assert_eq!((s.sent, s.max_ms), (1, 0.0));
        let s = w.take(Duration::from_secs(2));
        assert_eq!((s.sent, s.rate_hz, s.p99_ms), (0, 0.0, 0.0));
    }
}
