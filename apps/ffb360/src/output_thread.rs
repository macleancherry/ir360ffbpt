//! Real-time output thread: paces samples to the wheel at 360 Hz.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use output::{DinputOutput, Stream};

use crate::clock;
use crate::reader::Msg;
use crate::shared::Shared;
use crate::stats::Window;
use crate::win::{self, Event, Timer};

const RETRY: Duration = Duration::from_secs(2);
/// Longest sleep, so quit, retries, config and the panic flag are noticed.
const MAX_SLEEP: Duration = Duration::from_millis(5);

pub fn run(shared: Arc<Shared>, rx: Receiver<Msg>, wake: Arc<Event>, stats_every: Duration) {
    if let Err(e) = win::boost_current_thread() {
        log::warn!("{e}");
    }
    let timer = match Timer::new() {
        Ok(t) => t,
        Err(e) => {
            log::error!("cannot create timer: {e}");
            shared.set_error(Some("cannot create timer".into()));
            return;
        }
    };
    if !timer.high_resolution {
        log::warn!("high-resolution timer unavailable; expect more jitter");
    }

    let (mut config, mut cfg_gen) = shared.config();
    let mut stream: Option<Stream<DinputOutput>> = None;
    let mut want_device = false;
    let mut next_retry = Duration::ZERO;
    let mut last_open_err = String::new();
    let mut window = Window::new(clock::now());
    let mut cpu_mark = (clock::now(), win::process_cpu_time());

    while !shared.quitting() {
        // Messages from the reader.
        while let Ok(msg) = rx.try_recv() {
            match msg {
                Msg::Frame {
                    arrival,
                    torque,
                    on_track,
                } => {
                    want_device = true;
                    if let Some(s) = stream.as_mut() {
                        s.on_frame(arrival, torque, on_track);
                    }
                }
                Msg::Disconnected => {
                    want_device = false;
                    if let Some(mut s) = stream.take() {
                        let _ = s.stop(clock::now());
                        log::info!("released wheel");
                    }
                    shared.set_error(None);
                }
            }
        }

        // Hot reload.
        if shared.config_gen() != cfg_gen {
            (config, cfg_gen) = shared.config();
            if let Some(s) = stream.as_mut() {
                s.set_scaling(config.scaling());
                s.set_stale(config.stale());
            }
            log::info!(
                "config applied: gain {} max_torque_nm {} invert {} max_output {}",
                config.gain,
                config.max_torque_nm,
                config.invert,
                config.max_output
            );
        }

        // Acquire the wheel while iRacing is running; retry every 2 s.
        let now = clock::now();
        if want_device && stream.is_none() && now >= next_retry {
            let mut s = Stream::new(
                DinputOutput::new(&config.device),
                config.scaling(),
                config.stale(),
            );
            match s.start() {
                Ok(()) => {
                    if let Some((d, matched)) = s.output().chosen() {
                        let how = if *matched {
                            ""
                        } else {
                            " (no match for config device; using first FFB device)"
                        };
                        log::info!(
                            "wheel acquired: {} [{:04X}:{:04X}]{how}",
                            d.name,
                            d.vid,
                            d.pid
                        );
                    }
                    shared.set_error(None);
                    last_open_err.clear();
                    stream = Some(s);
                }
                Err(e) => {
                    let msg = e.to_string();
                    if msg != last_open_err {
                        log::warn!("{msg}; retrying every 2 s");
                        last_open_err = msg.clone();
                    }
                    shared.set_error(Some(msg));
                    next_retry = now + RETRY;
                }
            }
        }

        // Send whatever is due.
        if let Some(s) = stream.as_mut() {
            let now = clock::now();
            match s.poll(now) {
                Ok(Some(e)) => window.record(e.due, now),
                Ok(None) => {}
                Err(e) => {
                    log::warn!("{e}; will retry");
                    shared.set_error(Some(e.to_string()));
                    stream = None;
                    next_retry = now + RETRY;
                }
            }
        }
        let streaming = stream.as_ref().is_some_and(|s| s.is_streaming());
        shared.streaming.store(streaming, Ordering::Relaxed);

        // Stats.
        let now = clock::now();
        if window.elapsed(now) >= stats_every {
            let s = window.take(now);
            let cpu_now = win::process_cpu_time();
            let cpu =
                (cpu_now - cpu_mark.1).as_secs_f64() / (now - cpu_mark.0).as_secs_f64() * 100.0;
            cpu_mark = (now, cpu_now);
            shared.set_rate(s.rate_hz);
            if s.sent > 0 {
                log::info!(
                    "stats: {:.1} Hz, late p50 {:.3} ms p99 {:.3} ms max {:.3} ms, missed ticks {}, CPU {:.2}%",
                    s.rate_hz,
                    s.p50_ms,
                    s.p99_ms,
                    s.max_ms,
                    shared.missed_ticks.load(Ordering::Relaxed),
                    cpu
                );
            }
        }

        // Sleep until the next deadline: timer (or new data), then spin.
        let deadline = stream.as_ref().and_then(|s| s.next_deadline());
        let now = clock::now();
        let wake_at = deadline.map_or(now + MAX_SLEEP, |d| d.min(now + MAX_SLEEP));
        let spin = if deadline.is_some_and(|d| d <= wake_at) {
            config.spin()
        } else {
            Duration::ZERO
        };
        let sleep_for = wake_at.saturating_sub(now).saturating_sub(spin);
        if !sleep_for.is_zero() && timer.wait(sleep_for, &wake) {
            continue; // new telemetry: handle it now
        }
        while clock::now() < wake_at {
            std::hint::spin_loop();
        }
    }

    if let Some(mut s) = stream.take() {
        let _ = s.stop(clock::now());
    }
    shared.streaming.store(false, Ordering::Relaxed);
    log::info!("output stopped, force zeroed");
}
