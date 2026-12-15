//! "Optimise timing": measure how accurately this PC paces 360 Hz at each
//! spin setting, then pick the lowest spin that keeps the timing of the
//! default (300 µs). Spinning costs CPU almost exactly in proportion to the
//! spin, so only the timing needs measuring.

/// Spin settings tried, in µs. The last is the default and the reference.
pub const TRIALS_US: [u64; 4] = [0, 100, 200, 300];
pub const DEFAULT_SPIN_US: u64 = 300;
/// A lower spin is "the same timing" if its p99 is within this of 300 µs's.
const SAME_MS: f64 = 0.05;
/// Below this p99 timing is effectively perfect either way.
const PERFECT_MS: f64 = 0.1;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Trial {
    pub spin_us: u64,
    pub p99_ms: f64,
}

/// The lowest spin whose timing matches the default's, else the default.
pub fn choose(trials: &[Trial]) -> Trial {
    let reference = trials
        .iter()
        .copied()
        .max_by_key(|t| t.spin_us)
        .unwrap_or(Trial {
            spin_us: DEFAULT_SPIN_US,
            p99_ms: f64::MAX,
        });
    let mut sorted = trials.to_vec();
    sorted.sort_by_key(|t| t.spin_us);
    sorted
        .into_iter()
        .find(|t| t.p99_ms <= reference.p99_ms + SAME_MS || t.p99_ms <= PERFECT_MS)
        .unwrap_or(reference)
}

/// Expected CPU while streaming: (% of one core, % as Task Manager shows it).
pub fn cpu_estimate(spin_us: u64, cores: usize) -> (f64, f64) {
    // Spin time per second plus a small base cost for the rest of the loop.
    let per_core = spin_us as f64 * 360.0 / 1e6 * 100.0 + 0.3;
    (per_core, per_core / cores.max(1) as f64)
}

pub fn cores() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

/// One-line description of a spin setting's CPU cost.
pub fn describe(spin_us: u64) -> String {
    let (core, total) = cpu_estimate(spin_us, cores());
    format!("About {core:.1}% of one CPU core ({total:.1}% in Task Manager) while driving")
}

#[cfg(windows)]
pub use run::run;

#[cfg(windows)]
mod run {
    use std::time::Duration;

    use super::{TRIALS_US, Trial};
    use crate::clock;
    use crate::stats::Window;
    use crate::win::{self, Event, Timer};

    const PER_TRIAL: Duration = Duration::from_millis(1200);

    /// Pace a dummy 360 Hz stream for about a second per spin setting, the
    /// same way the output thread does, without touching the wheel.
    pub fn run() -> Result<Vec<Trial>, String> {
        let _ = win::boost_current_thread();
        let timer = Timer::new().map_err(|e| e.message())?;
        let never = Event::new().map_err(|e| e.message())?;
        let interval = pacer::sample_offset(1);
        let mut out = Vec::new();
        for spin_us in TRIALS_US {
            let spin = Duration::from_micros(spin_us);
            let start = clock::now();
            let mut window = Window::new(start);
            let mut due = start + interval;
            while clock::now() < start + PER_TRIAL {
                let sleep = due.saturating_sub(clock::now()).saturating_sub(spin);
                if !sleep.is_zero() {
                    timer.wait(sleep, &never);
                }
                while clock::now() < due {
                    std::hint::spin_loop();
                }
                window.record(due, clock::now());
                due += interval;
                // Never fall behind, like the pacer.
                while due < clock::now() {
                    due += interval;
                }
            }
            let s = window.take(clock::now());
            log::info!(
                "timing trial: spin {spin_us} µs, late p99 {:.3} ms, max {:.3} ms",
                s.p99_ms,
                s.max_ms
            );
            out.push(Trial {
                spin_us,
                p99_ms: s.p99_ms,
            });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(spin_us: u64, p99_ms: f64) -> Trial {
        Trial { spin_us, p99_ms }
    }

    #[test]
    fn picks_zero_when_timer_is_already_accurate() {
        let r = [t(0, 0.08), t(100, 0.03), t(200, 0.02), t(300, 0.02)];
        assert_eq!(choose(&r).spin_us, 0);
    }

    #[test]
    fn picks_lowest_spin_that_matches_default() {
        let r = [t(0, 0.9), t(100, 0.6), t(200, 0.06), t(300, 0.02)];
        assert_eq!(choose(&r).spin_us, 200);
        let r = [t(0, 0.9), t(100, 0.3), t(200, 0.27), t(300, 0.26)];
        assert_eq!(choose(&r).spin_us, 100);
    }

    #[test]
    fn keeps_default_when_nothing_lower_matches() {
        let r = [t(0, 1.2), t(100, 0.8), t(200, 0.5), t(300, 0.2)];
        assert_eq!(choose(&r).spin_us, 300);
        assert_eq!(choose(&[]).spin_us, 300);
    }

    #[test]
    fn cpu_estimates() {
        let (core, total) = cpu_estimate(300, 8);
        assert!((core - 11.1).abs() < 0.01, "{core}");
        assert!((total - 1.39).abs() < 0.01, "{total}");
        assert!((cpu_estimate(0, 16).0 - 0.3).abs() < 1e-9);
        assert!(describe(100).starts_with("About 3.9% of one CPU core"));
    }
}
