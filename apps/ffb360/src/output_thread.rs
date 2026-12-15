//! Real-time output thread: paces samples to the wheel at 360 Hz.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use output::{DeviceInfo, DinputOutput, Stream};

use crate::config::Config;
use crate::profiles;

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
                    set_active(&shared, None, 1.0);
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
                s.set_stale(config.stale());
                let active = shared
                    .active
                    .lock()
                    .unwrap()
                    .as_ref()
                    .map(|(d, _)| d.clone());
                match active.as_ref().and_then(|d| config.profile(d)) {
                    Some(p) => {
                        s.set_scaling(p.scaling());
                        set_active(&shared, active, p.max_output);
                        log::info!(
                            "profile applied: strength {:.0}%, peak {} N·m, limit {:.0}%, invert {}",
                            p.gain * 100.0,
                            p.max_torque_nm,
                            p.max_output * 100.0,
                            p.invert
                        );
                    }
                    None => {
                        let _ = s.stop(clock::now());
                        stream = None;
                        log::info!("wheel profile removed; released wheel");
                    }
                }
            }
        }

        // The setup window wants the wheel (for its Test button).
        let hold_off = shared.hold_off.load(Ordering::SeqCst);
        if hold_off {
            if let Some(mut s) = stream.take() {
                let _ = s.stop(clock::now());
                log::info!("released wheel for setup");
            }
        }

        // Acquire the wheel while iRacing is running; retry every 2 s.
        let now = clock::now();
        if want_device && !hold_off && stream.is_none() && now >= next_retry {
            match acquire(&config, &shared) {
                Ok(s) => {
                    shared.set_error(None);
                    last_open_err.clear();
                    stream = Some(s);
                }
                Err(msg) => {
                    if msg != last_open_err {
                        log::warn!("{msg}; retrying every 2 s");
                        last_open_err = msg.clone();
                    }
                    shared.set_error(Some(msg));
                    next_retry = now + RETRY;
                }
            }
        }
        shared.wheel_held.store(stream.is_some(), Ordering::SeqCst);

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
            let task_manager = cpu / crate::timing::cores() as f64;
            shared.set_rate(s.rate_hz);
            shared.set_cpu(task_manager);
            if s.sent > 0 {
                log::info!(
                    "stats: {:.1} Hz, late p50 {:.3} ms p99 {:.3} ms max {:.3} ms, missed ticks {}, CPU {:.2}% of one core ({:.2}% in Task Manager)",
                    s.rate_hz,
                    s.p50_ms,
                    s.p99_ms,
                    s.max_ms,
                    shared.missed_ticks.load(Ordering::Relaxed),
                    cpu,
                    task_manager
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
    shared.wheel_held.store(false, Ordering::SeqCst);
    shared.streaming.store(false, Ordering::Relaxed);
    log::info!("output stopped, force zeroed");
}

fn set_active(shared: &Shared, d: Option<DeviceInfo>, limit: f32) {
    *shared.active.lock().unwrap() = d.map(|d| (d, limit));
}

/// Open the first attached wheel that has a profile (TR2: keyed by VID:PID).
fn acquire(config: &Config, shared: &Shared) -> Result<Stream<DinputOutput>, String> {
    let devices = DinputOutput::list().map_err(|e| e.to_string())?;
    if devices.is_empty() {
        return Err(output::Error::NoDevice.to_string());
    }
    let Some((d, p)) = devices
        .iter()
        .find_map(|d| config.profile(d).map(|p| (d, p)))
    else {
        shared.needs_setup.store(true, Ordering::SeqCst);
        return Err(format!("{} is not set up", devices[0].name));
    };
    shared.needs_setup.store(false, Ordering::SeqCst);
    let mut s = Stream::new(
        DinputOutput::new(&profiles::key(d)),
        p.scaling(),
        config.stale(),
    );
    s.start().map_err(|e| e.to_string())?;
    log::info!(
        "wheel acquired: {} [{}], {}, strength {:.0}%, limit {:.0}%",
        d.name,
        profiles::key(d),
        p.model,
        p.gain * 100.0,
        p.max_output * 100.0
    );
    if let Some(brand) = profiles::native_360_brand(d) {
        log::info!("{brand} bases have native 360 Hz in iRacing; ffb360 adds little for them");
    }
    set_active(shared, Some(d.clone()), p.max_output);
    Ok(s)
}
