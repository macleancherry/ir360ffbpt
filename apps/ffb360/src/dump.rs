//! `--dump-torque`: print each tick's torque samples to the console and to
//! `ffb360-dump.txt` next to the exe. The file is written directly (and
//! flushed every line) because redirecting a GUI-subsystem exe's output in
//! PowerShell is unreliable, and Ctrl+C there discards it.

use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::thread::sleep;
use std::time::Duration;
use std::time::Instant;

use irsdk::{Connection, Error, Frame, Header, Mem, Session, Tick, TickTracker, read_float};

/// iRacing's force feedback scaling, printed when it changes. iRacing may
/// not fill these while its own force feedback is off.
const SCALE_VARS: [&str; 2] = ["SteeringWheelMaxForceNm", "SteeringWheelPeakForceNm"];

static FILE: Mutex<Option<File>> = Mutex::new(None);
static START: OnceLock<Instant> = OnceLock::new();

/// Print a line to the console and the dump file.
macro_rules! say {
    ($($arg:tt)*) => {{
        let line = format!($($arg)*);
        println!("{line}");
        if let Some(f) = FILE.lock().unwrap().as_mut() {
            let _ = writeln!(f, "{line}");
            let _ = f.flush();
        }
    }};
}

const RETRY: Duration = Duration::from_secs(1);
const WAIT_MS: u32 = 200;

/// Runs until the process is killed (Ctrl+C).
pub fn run(mut capture: Option<PathBuf>) {
    START.get_or_init(Instant::now);
    let path = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("ffb360-dump.txt")))
        .unwrap_or_else(|| PathBuf::from("ffb360-dump.txt"));
    match File::create(&path) {
        Ok(f) => {
            *FILE.lock().unwrap() = Some(f);
            println!("Writing to {}", path.display());
        }
        Err(e) => println!("Cannot write {}: {e}", path.display()),
    }
    say!("Waiting for iRacing... (Ctrl+C to quit)");
    say!("     time      tick where   km/h  torque samples (N·m, oldest first)");
    loop {
        match Connection::open() {
            Ok(conn) => {
                say!("Connected to iRacing telemetry.");
                stream(&conn, &mut capture);
                say!("iRacing session ended. Waiting for iRacing...");
            }
            Err(_) => sleep(RETRY),
        }
    }
}

/// Stream until iRacing stops reporting a connected session.
fn stream(conn: &Connection, capture: &mut Option<PathBuf>) {
    let mut ticks = TickTracker::default();
    let mut scale: Vec<Option<Option<f32>>> = vec![None; SCALE_VARS.len()];
    let mut session: Option<Session> = None;
    let mut last_err: Option<Error> = None;
    let mut report = |e: Error| {
        if last_err.as_ref() != Some(&e) {
            say!("{e}");
            last_err = Some(e);
        }
    };
    loop {
        let s = match &session {
            Some(s) => s,
            None => match Session::attach(conn) {
                Ok(s) => {
                    ticks.reset();
                    session.insert(s)
                }
                Err(Error::NotConnected) => return,
                Err(e) => {
                    report(e);
                    sleep(RETRY);
                    continue;
                }
            },
        };
        if !conn.wait(WAIT_MS) {
            continue;
        }
        match s.read_latest(conn) {
            Ok(f) => match ticks.observe(f.tick) {
                Tick::Duplicate => {}
                Tick::Fresh { missed } => {
                    print_scale(conn, &mut scale);
                    print_frame(&f, missed);
                    save_capture(conn, &f, capture);
                }
                Tick::Restarted => print_frame(&f, 0),
            },
            Err(Error::NotConnected) => return,
            Err(Error::SessionChanged) => session = None,
            Err(e) => report(e),
        }
    }
}

fn print_scale(conn: &Connection, last: &mut [Option<Option<f32>>]) {
    for (name, last) in SCALE_VARS.iter().zip(last.iter_mut()) {
        let now = read_float(conn, name);
        if Some(now) != *last {
            match now {
                Some(v) => say!("{name} = {v:.2} N·m"),
                None => say!("{name} not available"),
            }
            *last = Some(now);
        }
    }
}

fn print_frame(f: &Frame, missed: u32) {
    let samples: Vec<String> = f.torque.iter().map(|t| format!("{t:+8.3}")).collect();
    let miss = if missed > 0 {
        format!("  missed {missed}")
    } else {
        String::new()
    };
    let t = START.get_or_init(Instant::now).elapsed().as_secs_f64();
    let speed = f
        .speed_ms
        .map_or("     -".to_string(), |v| format!("{:6.1}", v * 3.6));
    say!(
        "{t:9.3}s {:>9} {} {speed} {}{miss}",
        f.tick,
        if f.on_track { "track" } else { "off  " },
        samples.join(" ")
    );
}

/// Save one on-track snapshot with the session info (driver names) zeroed.
fn save_capture(conn: &Connection, f: &Frame, capture: &mut Option<PathBuf>) {
    if !f.on_track {
        return;
    }
    let Some(path) = capture.take() else { return };
    let mut img = vec![0u8; conn.len()];
    if !conn.read(0, &mut img) {
        say!("capture failed: could not read the memory map");
        return;
    }
    if let Some(h) = Header::read(&img) {
        let start = usize::try_from(h.session_info_offset).unwrap_or(0);
        let end = start
            .saturating_add(usize::try_from(h.session_info_len).unwrap_or(0))
            .min(img.len());
        if start < end {
            img[start..end].fill(0);
        }
    }
    match std::fs::write(&path, &img) {
        Ok(()) => say!("Saved snapshot ({} bytes) to {}", img.len(), path.display()),
        Err(e) => say!("capture failed: {e}"),
    }
}
