//! Telemetry reader thread: waits on iRacing's data-valid event and sends
//! each new tick to the output thread.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::SyncSender;
use std::thread::sleep;
use std::time::Duration;

use irsdk::{Connection, Error, Session, Tick, TickTracker};

use crate::clock;
use crate::shared::Shared;
use crate::win::Event;

const RETRY: Duration = Duration::from_secs(1);
const WAIT_MS: u32 = 100;

pub enum Msg {
    /// A telemetry tick, stamped when the data-valid event fired.
    Frame {
        arrival: Duration,
        torque: [f32; 6],
        on_track: bool,
        /// iRacing's Strength in N·m, if telemetry publishes it.
        max_force_nm: Option<f32>,
        /// Car speed in m/s, if published.
        speed_ms: Option<f32>,
    },
    /// iRacing session ended or went away.
    Disconnected,
}

pub fn run(shared: Arc<Shared>, tx: SyncSender<Msg>, wake: Arc<Event>) {
    let send = |m: Msg| {
        let _ = tx.try_send(m); // never block on a stuck output thread
        wake.set();
    };
    while !shared.quitting() {
        let Ok(conn) = Connection::open() else {
            sleep_unless_quit(&shared, RETRY);
            continue;
        };
        // The memory map can exist before iRacing has a session (or after
        // it closes). Only log a session that actually attached, and wait
        // before looking again so this never spins.
        if stream(&shared, &conn, &send) {
            shared.iracing.store(false, Ordering::Relaxed);
            send(Msg::Disconnected);
            log::info!("iRacing session ended");
        }
        drop(conn);
        sleep_unless_quit(&shared, RETRY);
    }
}

/// Stream until iRacing goes away. True if a session was ever attached.
fn stream(shared: &Shared, conn: &Connection, send: &impl Fn(Msg)) -> bool {
    let mut attached = false;
    let mut ticks = TickTracker::default();
    let mut session: Option<Session> = None;
    let mut last_err: Option<Error> = None;
    let mut report = |e: Error| {
        if last_err.as_ref() != Some(&e) {
            log::warn!("telemetry: {e}");
            last_err = Some(e);
        }
    };
    while !shared.quitting() {
        let s = match &session {
            Some(s) => s,
            None => match Session::attach(conn) {
                Ok(s) => {
                    log::info!("attached to iRacing session");
                    attached = true;
                    ticks.reset();
                    shared.iracing.store(true, Ordering::Relaxed);
                    session.insert(s)
                }
                Err(Error::NotConnected) => return attached,
                Err(e) => {
                    // e.g. a replay without SteeringWheelTorque_ST: no data.
                    shared.iracing.store(false, Ordering::Relaxed);
                    report(e);
                    sleep_unless_quit(shared, RETRY);
                    continue;
                }
            },
        };
        if !conn.wait(WAIT_MS) {
            continue;
        }
        let arrival = clock::now();
        match s.read_latest(conn) {
            Ok(f) => match ticks.observe(f.tick) {
                Tick::Duplicate => {}
                Tick::Fresh { missed } => {
                    if missed > 0 {
                        shared
                            .missed_ticks
                            .fetch_add(u64::from(missed), Ordering::Relaxed);
                        log::debug!("missed {missed} telemetry ticks");
                    }
                    send(Msg::Frame {
                        arrival,
                        torque: f.torque,
                        on_track: f.on_track,
                        max_force_nm: f.max_force_nm,
                        speed_ms: f.speed_ms,
                    });
                }
                Tick::Restarted => send(Msg::Frame {
                    arrival,
                    torque: f.torque,
                    on_track: f.on_track,
                    max_force_nm: f.max_force_nm,
                    speed_ms: f.speed_ms,
                }),
            },
            Err(Error::NotConnected) => return attached,
            Err(Error::SessionChanged) => session = None,
            Err(e) => report(e),
        }
    }
    attached
}

fn sleep_unless_quit(shared: &Shared, total: Duration) {
    let step = Duration::from_millis(50);
    let mut left = total;
    while !shared.quitting() && !left.is_zero() {
        sleep(step.min(left));
        left = left.saturating_sub(step);
    }
}
