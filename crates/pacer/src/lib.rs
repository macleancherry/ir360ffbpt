//! Scheduling logic: turns a batch of 6 torque samples per 60 Hz tick into a
//! steady 360 Hz stream. Pure and clock-agnostic: the caller passes `now` as
//! a [`Duration`] since any fixed epoch (QPC in the app, a fake in tests).
//!
//! Rules (from the spec):
//! - Sample k of a batch is due at `arrival + k / 360 s`.
//! - A batch arriving before the previous one is finished flushes the old
//!   batch's remaining samples. We never fall behind.
//! - If the caller wakes late, the newest due sample is sent and the earlier
//!   ones are skipped.
//! - No batch for `stale` after the last one: send a single zero and go idle.
//! - An off-track batch or [`Pacer::stop`] sends a single zero and goes idle.
//!
//! The pacer never changes sample values; scaling happens in the output.

use std::time::Duration;

/// Samples per telemetry tick.
pub const BATCH: usize = 6;
/// Output rate.
pub const RATE_HZ: u64 = 360;
/// Default telemetry gap before force is zeroed.
pub const DEFAULT_STALE: Duration = Duration::from_millis(50);

/// What to send to the wheel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    /// Torque sample in N·m, unscaled.
    Set(f32),
    /// Zero force.
    Zero,
}

/// An action and when it was due, so the caller can measure jitter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Emit {
    pub action: Action,
    pub due: Duration,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Stats {
    /// Samples sent.
    pub sent: u64,
    /// Samples dropped because a new batch arrived first.
    pub flushed: u64,
    /// Samples skipped because the caller woke too late for them.
    pub skipped: u64,
    /// Zeros sent (stale, off track or stop).
    pub zeros: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Idle,
    Streaming,
}

#[derive(Debug, Clone)]
pub struct Pacer {
    stale: Duration,
    state: State,
    batch: [f32; BATCH],
    arrival: Duration,
    /// Index of the next sample to send; `BATCH` when the batch is done.
    next: usize,
    /// A zero is owed to the wheel, due at `zero_due`.
    zero_pending: bool,
    zero_due: Duration,
    /// The last thing sent (or the start state) was zero force.
    zeroed: bool,
    stats: Stats,
}

impl Default for Pacer {
    fn default() -> Self {
        Pacer::new(DEFAULT_STALE)
    }
}

/// Offset of sample `k` from its batch's arrival.
pub fn sample_offset(k: usize) -> Duration {
    Duration::from_nanos(k as u64 * 1_000_000_000 / RATE_HZ)
}

impl Pacer {
    pub fn new(stale: Duration) -> Pacer {
        Pacer {
            stale,
            state: State::Idle,
            batch: [0.0; BATCH],
            arrival: Duration::ZERO,
            next: BATCH,
            zero_pending: false,
            zero_due: Duration::ZERO,
            zeroed: true,
            stats: Stats::default(),
        }
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    pub fn set_stale(&mut self, stale: Duration) {
        self.stale = stale;
    }

    pub fn is_streaming(&self) -> bool {
        self.state == State::Streaming
    }

    /// A new telemetry batch arrived at `now`. Call [`Pacer::poll`] next.
    pub fn push(&mut self, now: Duration, samples: [f32; BATCH], on_track: bool) {
        if !on_track {
            self.stop(now);
            return;
        }
        if self.state == State::Streaming {
            self.stats.flushed += (BATCH - self.next) as u64;
        }
        self.state = State::Streaming;
        self.zero_pending = false;
        self.batch = samples;
        self.arrival = now;
        self.next = 0;
    }

    /// Stop streaming: a single zero is sent unless force is already zero.
    pub fn stop(&mut self, now: Duration) {
        self.state = State::Idle;
        self.next = BATCH;
        if !self.zeroed && !self.zero_pending {
            self.zero_pending = true;
            self.zero_due = now;
        }
    }

    /// When the caller should next call [`Pacer::poll`]; `None` when idle.
    pub fn next_deadline(&self) -> Option<Duration> {
        if self.zero_pending {
            return Some(self.zero_due);
        }
        match self.state {
            State::Idle => None,
            State::Streaming if self.next < BATCH => Some(self.due(self.next)),
            State::Streaming => Some(self.arrival + self.stale),
        }
    }

    /// Return the action due at `now`, if any.
    pub fn poll(&mut self, now: Duration) -> Option<Emit> {
        if self.zero_pending {
            return Some(self.send_zero(self.zero_due));
        }
        if self.state == State::Idle {
            return None;
        }
        if self.next < BATCH {
            if now < self.due(self.next) {
                return None;
            }
            // Newest sample that is due; skip any older ones we overslept.
            let k = (self.next..BATCH)
                .take_while(|&k| self.due(k) <= now)
                .last()
                .unwrap_or(self.next);
            self.stats.skipped += (k - self.next) as u64;
            self.next = k + 1;
            self.stats.sent += 1;
            self.zeroed = false;
            return Some(Emit {
                action: Action::Set(self.batch[k]),
                due: self.due(k),
            });
        }
        let stale_at = self.arrival + self.stale;
        if now >= stale_at {
            self.state = State::Idle;
            return (!self.zeroed).then(|| self.send_zero(stale_at));
        }
        None
    }

    fn due(&self, k: usize) -> Duration {
        self.arrival + sample_offset(k)
    }

    fn send_zero(&mut self, due: Duration) -> Emit {
        self.zero_pending = false;
        self.zeroed = true;
        self.stats.zeros += 1;
        Emit {
            action: Action::Zero,
            due,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: [f32; 6] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
    const B: [f32; 6] = [-1.0, -2.0, -3.0, -4.0, -5.0, -6.0];

    fn us(n: u64) -> Duration {
        Duration::from_micros(n)
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// Poll at every deadline up to `until`, like the output thread would.
    fn run_until(p: &mut Pacer, until: Duration) -> Vec<Emit> {
        let mut out = Vec::new();
        while let Some(d) = p.next_deadline() {
            if d > until {
                break;
            }
            out.extend(p.poll(d));
        }
        out
    }

    #[test]
    fn offsets_are_one_360th_of_a_second() {
        assert_eq!(sample_offset(0), Duration::ZERO);
        assert_eq!(sample_offset(1), Duration::from_nanos(2_777_777));
        assert_eq!(sample_offset(2), Duration::from_nanos(5_555_555));
        assert_eq!(sample_offset(5), Duration::from_nanos(13_888_888));
        assert_eq!(sample_offset(6), Duration::from_nanos(16_666_666));
    }

    #[test]
    fn batch_is_spread_at_360_hz() {
        let mut p = Pacer::default();
        let t0 = ms(100);
        p.push(t0, A, true);
        let out = run_until(&mut p, t0 + ms(20));
        assert_eq!(out.len(), 6);
        for (k, e) in out.iter().enumerate() {
            assert_eq!(e.action, Action::Set(A[k]));
            assert_eq!(e.due, t0 + sample_offset(k));
        }
        assert_eq!(p.stats().sent, 6);
    }

    #[test]
    fn nothing_before_due_time() {
        let mut p = Pacer::default();
        p.push(ms(0), A, true);
        assert!(p.poll(ms(0)).is_some());
        assert_eq!(p.poll(us(2_000)), None);
        assert_eq!(p.next_deadline(), Some(sample_offset(1)));
        assert_eq!(p.poll(us(2_778)).unwrap().action, Action::Set(2.0));
    }

    #[test]
    fn late_batch_flushes_old_one() {
        let mut p = Pacer::default();
        p.push(ms(0), A, true);
        let first = run_until(&mut p, us(5_600));
        assert_eq!(first.len(), 3); // A[0..3] at 0, 2.78, 5.56 ms
        p.push(ms(6), B, true);
        let rest = run_until(&mut p, ms(30));
        let values: Vec<_> = rest.iter().map(|e| e.action).collect();
        assert_eq!(values, B.map(Action::Set));
        assert_eq!(p.stats().flushed, 3);
    }

    #[test]
    fn oversleeping_sends_newest_due_sample() {
        let mut p = Pacer::default();
        p.push(ms(0), A, true);
        p.poll(ms(0));
        let e = p.poll(ms(6)).unwrap(); // samples 1 (2.78) and 2 (5.56) are due
        assert_eq!(e.action, Action::Set(3.0));
        assert_eq!(e.due, sample_offset(2));
        assert_eq!(p.stats().skipped, 1);
    }

    #[test]
    fn gap_of_50ms_sends_exactly_one_zero() {
        let mut p = Pacer::default();
        p.push(ms(0), A, true);
        run_until(&mut p, ms(14));
        assert_eq!(p.next_deadline(), Some(ms(50)));
        assert_eq!(p.poll(us(49_999)), None);
        let z = p.poll(ms(50)).unwrap();
        assert_eq!(
            z,
            Emit {
                action: Action::Zero,
                due: ms(50)
            }
        );
        assert_eq!(p.poll(ms(60)), None);
        assert_eq!(p.poll(ms(1_000)), None);
        assert_eq!(p.next_deadline(), None);
        assert_eq!(p.stats().zeros, 1);
        assert!(!p.is_streaming());
    }

    #[test]
    fn stale_time_follows_config() {
        let mut p = Pacer::new(ms(20));
        p.push(ms(0), A, true);
        run_until(&mut p, ms(14));
        assert_eq!(p.next_deadline(), Some(ms(20)));
        p.set_stale(ms(30));
        assert_eq!(p.next_deadline(), Some(ms(30)));
    }

    #[test]
    fn resumes_after_going_idle() {
        let mut p = Pacer::default();
        p.push(ms(0), A, true);
        run_until(&mut p, ms(100));
        p.push(ms(200), B, true);
        let out = run_until(&mut p, ms(215));
        assert_eq!(out.len(), 6);
        assert_eq!(out[0].action, Action::Set(-1.0));
        assert_eq!(p.stats().flushed, 0);
    }

    #[test]
    fn off_track_sends_one_zero() {
        let mut p = Pacer::default();
        p.push(ms(0), A, true);
        p.poll(ms(0));
        p.push(ms(5), A, false);
        assert_eq!(p.next_deadline(), Some(ms(5)));
        assert_eq!(p.poll(ms(5)).unwrap().action, Action::Zero);
        p.push(ms(21), A, false);
        assert_eq!(p.poll(ms(21)), None);
        assert_eq!(p.next_deadline(), None);
        assert_eq!(p.stats().zeros, 1);
        p.push(ms(40), B, true);
        assert_eq!(p.poll(ms(40)).unwrap().action, Action::Set(-1.0));
    }

    #[test]
    fn stop_sends_one_zero_only_if_needed() {
        let mut p = Pacer::default();
        p.stop(ms(0)); // never streamed: already zero
        assert_eq!(p.poll(ms(0)), None);
        p.push(ms(1), A, true);
        p.poll(ms(1));
        p.stop(ms(2));
        p.stop(ms(3));
        assert_eq!(
            p.poll(ms(3)).unwrap(),
            Emit {
                action: Action::Zero,
                due: ms(2)
            }
        );
        assert_eq!(p.poll(ms(4)), None);
        assert_eq!(p.stats().zeros, 1);
    }

    #[test]
    fn values_pass_through_untouched() {
        let mut p = Pacer::default();
        let odd = [f32::NAN, f32::INFINITY, -0.0, 1e9, f32::MIN_POSITIVE, -3.5];
        p.push(ms(0), odd, true);
        let out = run_until(&mut p, ms(14));
        let Action::Set(first) = out[0].action else {
            panic!()
        };
        assert!(first.is_nan());
        assert_eq!(out[1].action, Action::Set(f32::INFINITY));
        assert_eq!(out[3].action, Action::Set(1e9));
    }

    #[test]
    fn steady_60hz_stream_for_10s() {
        let mut p = Pacer::default();
        let tick = Duration::from_nanos(1_000_000_000 / 60);
        let mut sent = Vec::new();
        for n in 0..600u32 {
            let now = tick * n;
            p.push(now, A, true);
            sent.extend(run_until(&mut p, now + tick - Duration::from_nanos(1)));
        }
        assert_eq!(sent.len(), 3600);
        assert!(sent.iter().all(|e| matches!(e.action, Action::Set(_))));
        let gaps: Vec<_> = sent.windows(2).map(|w| w[1].due - w[0].due).collect();
        let (lo, hi) = (gaps.iter().min().unwrap(), gaps.iter().max().unwrap());
        assert!(*lo >= Duration::from_nanos(2_777_700), "{lo:?}");
        assert!(*hi <= Duration::from_nanos(2_777_800), "{hi:?}");
        assert_eq!(
            p.stats(),
            Stats {
                sent: 3600,
                ..Stats::default()
            }
        );
    }
}
