//! Real-time output thread: paces samples to the wheel at 360 Hz.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use output::{DeviceInfo, DinputOutput, Stream};

use crate::config::{Config, DEFAULT_PARKED_PCT, Profile, parked_factor, usable_strength};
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
    // iRacing's Strength from telemetry, if usable.
    let mut live: Option<f32> = None;
    let mut live_logged = false;
    // iRacing's parked force share while the profile reduces parked force.
    let mut parked: Option<f32> = None;

    while !shared.quitting() {
        // Messages from the reader.
        while let Ok(msg) = rx.try_recv() {
            match msg {
                Msg::Frame {
                    arrival,
                    torque,
                    on_track,
                    max_force_nm,
                    speed_ms,
                } => {
                    want_device = true;
                    let now_live = usable_strength(max_force_nm);
                    if now_live != live || !live_logged {
                        live = now_live;
                        live_logged = true;
                        match live {
                            Some(nm) => log::info!("iRacing reports Strength {nm} N·m"),
                            None => log::info!(
                                "iRacing Strength not in telemetry (raw {max_force_nm:?}); using setup value"
                            ),
                        }
                        if let (Some(s), Some(p)) =
                            (stream.as_mut(), active_profile(&config, &shared))
                        {
                            apply(s, &shared, &p, live);
                        }
                    }
                    if let Some(s) = stream.as_mut() {
                        let f = parked.map_or(1.0, |pct| parked_factor(pct, speed_ms));
                        s.on_frame(arrival, torque.map(|t| t * f), on_track);
                    }
                }
                Msg::Disconnected => {
                    want_device = false;
                    live = None;
                    live_logged = false;
                    *shared.strength.lock().unwrap() = None;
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
                match active_profile(&config, &shared) {
                    Some(p) => {
                        apply(s, &shared, &p, live);
                        parked = parked_pct(&p);
                        log::info!("profile applied: {}", p.describe());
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
            match acquire(&config, &shared, live) {
                Ok(s) => {
                    parked = active_profile(&config, &shared).and_then(|p| parked_pct(&p));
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
            let clipping = stream.as_mut().and_then(|s| s.take_clipping());
            shared.set_clipping(clipping);
            if s.sent > 0 {
                log::info!(
                    "stats: {:.1} Hz, late p50 {:.3} ms p99 {:.3} ms max {:.3} ms, missed ticks {}, CPU {:.2}% of one core ({:.2}% in Task Manager), clipping {:.1}%",
                    s.rate_hz,
                    s.p50_ms,
                    s.p99_ms,
                    s.max_ms,
                    shared.missed_ticks.load(Ordering::Relaxed),
                    cpu,
                    task_manager,
                    clipping.unwrap_or(0.0) * 100.0
                );
            }
        }

        win::pump_messages();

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

/// iRacing's parked force share if the profile reduces parked force:
/// `steeringForceParkedPct` from app.ini, or iRacing's default.
fn parked_pct(p: &Profile) -> Option<f32> {
    if !p.reduce_when_parked {
        return None;
    }
    let pct = crate::winutil::app_ini()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|ini| crate::appini::parked_pct(&ini))
        .unwrap_or(DEFAULT_PARKED_PCT);
    log::info!("parked force {:.0}% (steeringForceParkedPct)", pct * 100.0);
    Some(pct)
}

/// The profile of the wheel in use.
fn active_profile(config: &Config, shared: &Shared) -> Option<Profile> {
    let active = shared.active.lock().unwrap();
    active
        .as_ref()
        .and_then(|(d, _)| config.profile(d))
        .cloned()
}

/// Scale with the profile and iRacing's Strength, and show it.
fn apply(s: &mut Stream<DinputOutput>, shared: &Shared, p: &Profile, live: Option<f32>) {
    s.set_scaling(p.scaling_with(live));
    if let Some((_, limit)) = shared.active.lock().unwrap().as_mut() {
        *limit = p.limit();
    }
    *shared.strength.lock().unwrap() = Some(p.strength_nm(live));
}

fn set_active(shared: &Shared, d: Option<DeviceInfo>, limit: f32) {
    *shared.active.lock().unwrap() = d.map(|d| (d, limit));
}

/// Open the first attached wheel that has a profile (TR2: keyed by VID:PID).
fn acquire(
    config: &Config,
    shared: &Shared,
    live: Option<f32>,
) -> Result<Stream<DinputOutput>, String> {
    let mut devices = DinputOutput::list().map_err(|e| e.to_string())?;
    profiles::real_first(&mut devices);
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
        p.scaling_with(live),
        config.stale(),
    );
    s.start().map_err(|e| e.to_string())?;
    log::info!(
        "wheel acquired: {} [{}], {}",
        d.name,
        profiles::key(d),
        p.describe()
    );
    if let Some(brand) = profiles::native_360_brand(d) {
        log::info!("{brand} bases have native 360 Hz in iRacing; ffb360 adds little for them");
    }
    set_active(shared, Some(d.clone()), p.limit());
    *shared.strength.lock().unwrap() = Some(p.strength_nm(live));
    Ok(s)
}
