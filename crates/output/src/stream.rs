//! Drives a [`ForceOutput`] from the pacer. Every way the stream can stop
//! ends in zero force; each has a test below.

use std::time::Duration;

use pacer::{Action, BATCH, Emit, Pacer, Stats};

use crate::safety::{self, Safety};
use crate::{Error, ForceOutput, Scaling};

/// After the wheel is (re)acquired, force fades in over this long instead
/// of arriving at full strength in one step.
pub const RAMP: Duration = Duration::from_secs(1);
/// After force was zeroed (car reset, leaving and rejoining the car, a
/// telemetry gap) it fades back in over this long, so it never resumes
/// with a click.
pub const RESUME_RAMP: Duration = Duration::from_millis(300);

pub struct Stream<B: ForceOutput> {
    out: B,
    pacer: Pacer,
    scaling: Scaling,
    safety: &'static Safety,
    panicked: bool,
    /// When the first force after start was sent; the fade-in runs from here.
    ramp_from: Option<Duration>,
    ramp: Duration,
    /// Force was zeroed after the first fade-in: the next one is short.
    resumed: bool,
    /// Samples sent and how many of them were clipped, since last taken.
    sent: u32,
    clipped: u32,
}

impl<B: ForceOutput> Stream<B> {
    pub fn new(out: B, scaling: Scaling, stale: Duration) -> Stream<B> {
        Stream::with_safety(out, scaling, stale, &safety::GLOBAL)
    }

    pub fn with_safety(
        out: B,
        scaling: Scaling,
        stale: Duration,
        safety: &'static Safety,
    ) -> Stream<B> {
        Stream {
            out,
            pacer: Pacer::new(stale),
            scaling,
            safety,
            panicked: false,
            ramp_from: None,
            ramp: RAMP,
            resumed: false,
            sent: 0,
            clipped: 0,
        }
    }

    /// Start the backend and register its emergency zero for the panic hook.
    /// Call on the thread that will poll.
    pub fn start(&mut self) -> Result<(), Error> {
        self.out.start()?;
        safety::set_thread_emergency(Some(self.out.emergency_zero()));
        Ok(())
    }

    pub fn output(&self) -> &B {
        &self.out
    }

    pub fn scaling(&self) -> Scaling {
        self.scaling
    }

    /// Takes effect from the next sample (hot reload).
    pub fn set_scaling(&mut self, s: Scaling) {
        self.scaling = s;
    }

    /// Fade-in length after start; zero for none.
    pub fn set_ramp(&mut self, ramp: Duration) {
        self.ramp = ramp;
    }

    pub fn set_stale(&mut self, stale: Duration) {
        self.pacer.set_stale(stale);
    }

    pub fn stats(&self) -> Stats {
        self.pacer.stats()
    }

    /// Share of samples since the last call that hit the output ceiling,
    /// or `None` if nothing was sent. Resets the count.
    pub fn take_clipping(&mut self) -> Option<f32> {
        let r = (self.sent > 0).then(|| self.clipped as f32 / self.sent as f32);
        (self.sent, self.clipped) = (0, 0);
        r
    }

    pub fn is_streaming(&self) -> bool {
        self.pacer.is_streaming()
    }

    /// A telemetry frame arrived. Off track zeroes on the next poll.
    pub fn on_frame(&mut self, now: Duration, torque: [f32; BATCH], on_track: bool) {
        if !self.panicked {
            self.pacer.push(now, torque, on_track);
        }
    }

    /// When to poll next; `None` while idle.
    pub fn next_deadline(&self) -> Option<Duration> {
        if self.panicked {
            return None;
        }
        self.pacer.next_deadline()
    }

    /// Send whatever is due. On a device error the wheel is zeroed (best
    /// effort) and the error returned; restart after a pause.
    pub fn poll(&mut self, now: Duration) -> Result<Option<Emit>, Error> {
        if self.safety.panicking() {
            if !self.panicked {
                self.out.zero();
                self.panicked = true;
                self.safety.ack();
            }
            return Ok(None);
        }
        let Some(e) = self.pacer.poll(now) else {
            return Ok(None);
        };
        match e.action {
            Action::Set(torque) => {
                let from = *self.ramp_from.get_or_insert(now);
                let since = now.saturating_sub(from);
                let ramp = if self.resumed {
                    self.ramp.min(RESUME_RAMP)
                } else {
                    self.ramp
                };
                let fade = if since >= ramp {
                    1.0
                } else {
                    since.as_secs_f32() / ramp.as_secs_f32()
                };
                self.sent += 1;
                self.clipped += u32::from(self.scaling.clips(torque));
                if let Err(err) = self.out.set(self.scaling.apply(torque) * fade) {
                    self.out.zero();
                    self.pacer.stop(now);
                    let _ = self.pacer.poll(now); // already zeroed above
                    return Err(err);
                }
            }
            Action::Zero => {
                self.out.zero();
                if self.ramp_from.take().is_some() {
                    self.resumed = true;
                }
            }
        }
        Ok(Some(e))
    }

    /// Stop streaming now (iRacing exit, quit, Ctrl+C): zero immediately.
    pub fn stop(&mut self, now: Duration) -> Result<Option<Emit>, Error> {
        self.pacer.stop(now);
        self.poll(now)
    }
}

impl<B: ForceOutput> Drop for Stream<B> {
    fn drop(&mut self) {
        self.out.zero();
        safety::set_thread_emergency(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{Call, FakeLog, FakeOutput};
    use crate::safety::{PANIC_WAIT, set_thread_emergency};

    const T: [f32; 6] = [6.0, 3.0, -3.0, -6.0, 12.0, 24.0];

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn leaked_safety() -> &'static Safety {
        Box::leak(Box::new(Safety::new()))
    }

    fn stream_with(fake: FakeOutput, safety: &'static Safety) -> Stream<FakeOutput> {
        let mut s = Stream::with_safety(fake, Scaling::default(), ms(50), safety);
        s.start().unwrap();
        s
    }

    fn stream() -> (Stream<FakeOutput>, FakeLog) {
        let (f, log) = FakeOutput::new();
        (stream_with(f, leaked_safety()), log)
    }

    fn drain(s: &mut Stream<FakeOutput>, until: Duration) {
        while let Some(d) = s.next_deadline() {
            if d > until {
                break;
            }
            s.poll(d).unwrap();
        }
    }

    fn sets(log: &FakeLog) -> Vec<f32> {
        log.calls()
            .into_iter()
            .filter_map(|c| if let Call::Set(f) = c { Some(f) } else { None })
            .collect()
    }

    fn zeros(log: &FakeLog) -> usize {
        log.calls().iter().filter(|c| **c == Call::Zero).count()
    }

    #[test]
    fn reader_to_output_end_to_end() {
        let (mut s, log) = stream();
        s.set_ramp(Duration::ZERO);
        s.on_frame(ms(0), T, true);
        drain(&mut s, ms(16));
        // 12 N·m max torque: 6 -> 0.5, 24 -> clamped 1.0
        assert_eq!(sets(&log), vec![0.5, 0.25, -0.25, -0.5, 1.0, 1.0]);
        assert_eq!(log.calls()[0], Call::Start);
        assert_eq!(zeros(&log), 0);
    }

    #[test]
    fn scaling_hot_reload_applies_to_next_sample() {
        let (mut s, log) = stream();
        s.set_ramp(Duration::ZERO);
        s.on_frame(ms(0), T, true);
        s.poll(ms(0)).unwrap();
        s.set_scaling(Scaling {
            invert: true,
            max_output: 0.2,
            ..Scaling::default()
        });
        drain(&mut s, ms(16));
        assert_eq!(sets(&log), vec![0.5, -0.2, 0.2, 0.2, -0.2, -0.2]);
    }

    #[test]
    fn force_fades_in_after_start() {
        let (mut s, log) = stream();
        let full = [12.0; 6]; // 100% once faded in
        let mut t = 0;
        while t <= 1200 {
            s.on_frame(ms(t), full, true);
            drain(&mut s, ms(t + 16));
            t += 16;
        }
        let out = sets(&log);
        assert_eq!(out[0], 0.0, "starts from zero");
        assert!(out.windows(2).all(|w| w[1] >= w[0]), "never jumps back");
        let half = out[(out.len() as f32 * 0.4) as usize];
        assert!(half > 0.2 && half < 0.8, "fading at {half}");
        assert_eq!(*out.last().unwrap(), 1.0, "full force after the ramp");
    }

    #[test]
    fn clipping_is_counted_per_sample() {
        let (mut s, _log) = stream();
        assert_eq!(s.take_clipping(), None);
        s.on_frame(ms(0), T, true); // 12 and 24 N·m reach 100% at 12 N·m
        drain(&mut s, ms(20));
        assert_eq!(s.take_clipping(), Some(2.0 / 6.0));
        assert_eq!(s.take_clipping(), None, "count resets");
    }

    #[test]
    fn force_fades_back_in_after_a_car_reset() {
        let (mut s, log) = stream();
        let full = [12.0; 6]; // 100% once faded in
        let mut t = 0;
        while t <= 1200 {
            s.on_frame(ms(t), full, true);
            drain(&mut s, ms(t + 16));
            t += 16;
        }
        assert_eq!(*sets(&log).last().unwrap(), 1.0);
        // Reset: off track for a moment, then back on with full torque.
        s.on_frame(ms(t), full, false);
        drain(&mut s, ms(t + 16));
        let before = sets(&log).len();
        t += 200;
        let back = t;
        while t <= back + 500 {
            s.on_frame(ms(t), full, true);
            drain(&mut s, ms(t + 16));
            t += 16;
        }
        let out = sets(&log)[before..].to_vec();
        assert_eq!(out[0], 0.0, "resumes from zero, no click");
        assert!(out.windows(2).all(|w| w[1] >= w[0]), "never jumps back");
        assert!(out[1] < 0.2, "first step is small: {}", out[1]);
        assert_eq!(*out.last().unwrap(), 1.0, "full force within 0.3 s");
    }

    #[test]
    fn a_new_stream_fades_in_again() {
        // Reacquiring after a lost device builds a new Stream: no full-force
        // step on reconnect.
        let (mut s, log) = stream();
        s.on_frame(ms(5000), [12.0; 6], true);
        s.poll(ms(5000)).unwrap();
        assert_eq!(sets(&log), vec![0.0]);
    }

    #[test]
    fn zero_on_telemetry_gap() {
        let (mut s, log) = stream();
        s.on_frame(ms(0), T, true);
        drain(&mut s, ms(49));
        assert_eq!(zeros(&log), 0);
        drain(&mut s, ms(50));
        assert_eq!(log.last(), Some(Call::Zero));
        drain(&mut s, ms(500));
        assert_eq!(zeros(&log), 1);
    }

    #[test]
    fn zero_when_leaving_the_car() {
        let (mut s, log) = stream();
        s.on_frame(ms(0), T, true);
        s.poll(ms(0)).unwrap();
        s.on_frame(ms(17), T, false);
        s.poll(ms(17)).unwrap();
        assert_eq!(log.last(), Some(Call::Zero));
        assert_eq!(s.next_deadline(), None);
    }

    #[test]
    fn zero_on_iracing_exit_or_quit() {
        let (mut s, log) = stream();
        s.on_frame(ms(0), T, true);
        s.poll(ms(0)).unwrap();
        s.stop(ms(3)).unwrap();
        assert_eq!(log.last(), Some(Call::Zero));
        assert_eq!(s.next_deadline(), None);
        assert_eq!(sets(&log).len(), 1);
    }

    #[test]
    fn zero_on_device_lost() {
        let (mut f, log) = FakeOutput::new();
        f.fail_after = Some(2);
        let mut s = stream_with(f, leaked_safety());
        s.on_frame(ms(0), T, true);
        s.poll(ms(0)).unwrap();
        s.poll(ms(3)).unwrap();
        let err = s.poll(ms(6)).unwrap_err();
        assert!(matches!(err, Error::DeviceLost(_)));
        assert_eq!(log.last(), Some(Call::Zero));
        assert_eq!(s.next_deadline(), None);
    }

    #[test]
    fn zero_on_drop() {
        let (mut s, log) = stream();
        s.on_frame(ms(0), T, true);
        s.poll(ms(0)).unwrap();
        drop(s);
        assert_eq!(log.last(), Some(Call::Zero));
    }

    #[test]
    fn zero_on_panic_in_output_thread() {
        let safety = leaked_safety();
        let (f, log) = FakeOutput::new();
        let mut s = stream_with(f, safety);
        s.on_frame(ms(0), T, true);
        s.poll(ms(0)).unwrap();
        // What the panic hook runs on this (the output) thread.
        safety.trigger(PANIC_WAIT);
        assert_eq!(log.last(), Some(Call::EmergencyZero));
        assert!(safety.acked());
        set_thread_emergency(None);
    }

    #[test]
    fn zero_on_panic_in_another_thread() {
        let safety = leaked_safety();
        let (f, log) = FakeOutput::new();
        let mut s = stream_with(f, safety);
        s.on_frame(ms(0), T, true);
        s.poll(ms(0)).unwrap();
        let other = std::thread::spawn(move || safety.trigger(Duration::from_secs(5)));
        while !safety.panicking() {
            std::thread::yield_now();
        }
        s.poll(ms(3)).unwrap();
        other.join().unwrap();
        assert!(safety.acked());
        assert_eq!(log.last(), Some(Call::Zero));
        // Nothing more is sent after a panic.
        s.on_frame(ms(17), T, true);
        drain(&mut s, ms(40));
        assert_eq!(sets(&log).len(), 1);
    }

    #[test]
    fn panic_hook_zeroes_before_the_process_dies() {
        let safety = leaked_safety();
        crate::safety::install_panic_hook(safety);
        let (f, log) = FakeOutput::new();
        let handle = std::thread::spawn(move || {
            let mut s = stream_with(f, safety);
            s.on_frame(ms(0), T, true);
            s.poll(ms(0)).unwrap();
            std::mem::forget(s); // like panic = "abort": no Drop runs
            panic!("boom");
        });
        assert!(handle.join().is_err());
        let _ = std::panic::take_hook(); // restore the default hook
        assert_eq!(log.last(), Some(Call::EmergencyZero));
        assert!(safety.acked());
    }
}
