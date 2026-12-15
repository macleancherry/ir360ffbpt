//! ffb360: streams iRacing's 360 Hz steering torque to the wheel.

#![cfg_attr(windows, windows_subsystem = "windows")]
// Off Windows only the tests use the app modules.
#![cfg_attr(not(windows), allow(dead_code))]

mod appini;
mod config;
mod diagnostics;
mod icon;
mod logging;
mod pithouse;
mod profiles;
mod shared;
mod startup;
mod stats;
mod timing;
mod version;
mod zip;

#[cfg(windows)]
mod clock;
#[cfg(windows)]
mod console;
#[cfg(windows)]
mod diag_win;
#[cfg(windows)]
mod dump;
#[cfg(windows)]
mod output_thread;
#[cfg(windows)]
mod reader;
#[cfg(windows)]
mod setup;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod update;
#[cfg(windows)]
mod win;
#[cfg(windows)]
mod winutil;

const HELP: &str = "\
ffb360: iRacing 360 Hz force feedback pass-through.

Run with no arguments to start in the tray. Settings are in ffb360.toml next
to the exe; the log is ffb360.log.

  --console       run with a console window and live stats every second
  --dump-torque [--capture FILE]
                  print the 6 torque samples iRacing writes each tick; with
                  --capture, save one on-track memory map snapshot to FILE
                  (session info, which has driver names, is zeroed)
  --version       print the version";

#[derive(Debug, PartialEq)]
enum Mode {
    Tray { console: bool },
    DumpTorque(Option<std::path::PathBuf>),
    Version,
    Help,
    Bad(String),
}

fn parse(args: &[String]) -> Mode {
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => Mode::Tray { console: false },
        ["--console"] => Mode::Tray { console: true },
        ["--dump-torque"] => Mode::DumpTorque(None),
        ["--dump-torque", "--capture", file] => Mode::DumpTorque(Some(file.into())),
        ["--version"] => Mode::Version,
        ["--help"] | ["-h"] => Mode::Help,
        _ => Mode::Bad(args.join(" ")),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = parse(&args);
    #[cfg(windows)]
    if mode != (Mode::Tray { console: false }) {
        console::attach_or_alloc();
    }
    let version = env!("CARGO_PKG_VERSION");
    let code = match mode {
        Mode::Version => {
            println!("ffb360 {version}");
            0
        }
        Mode::Help => {
            println!("ffb360 {version}\n\n{HELP}");
            0
        }
        Mode::Bad(a) => {
            eprintln!("unknown arguments: {a}\n\n{HELP}");
            2
        }
        Mode::DumpTorque(capture) => dump_torque(capture),
        Mode::Tray { console } => run_app(console),
    };
    std::process::exit(code);
}

#[cfg(windows)]
fn dump_torque(capture: Option<std::path::PathBuf>) -> i32 {
    dump::run(capture);
    0
}

#[cfg(windows)]
fn run_app(console_mode: bool) -> i32 {
    use std::sync::Arc;
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    let dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(std::env::temp_dir);
    // One copy only: a second launch (say, double-clicking the exe while it
    // already runs from startup) opens the running copy's setup instead.
    if !winutil::claim_single_instance() {
        winutil::signal_running_instance();
        if console_mode {
            eprintln!("ffb360 is already running: opened its setup window instead");
        }
        return 0;
    }
    let config_path = dir.join("ffb360.toml");
    let (config, warnings, config_err) = match config::Config::load_or_create(&config_path) {
        Ok((c, w)) => (c, w, None),
        Err(e) => (config::Config::default(), Vec::new(), Some(e)),
    };
    if logging::init(&dir.join("ffb360.log"), console_mode, config.level()).is_err() {
        let _ = logging::init(
            &std::env::temp_dir().join("ffb360.log"),
            console_mode,
            config.level(),
        );
    }
    log::info!("ffb360 {} starting", env!("CARGO_PKG_VERSION"));
    for w in warnings {
        log::warn!("config: {w}");
    }
    if let Some(e) = config_err {
        log::error!("{e}; using defaults");
    }

    if let Ok(exe) = std::env::current_exe() {
        if startup::in_temp(&exe, &std::env::temp_dir()) {
            log::warn!("{}", startup::IN_TEMP);
        } else {
            startup::follow_move(&exe);
        }
    }

    // Panic: log it, then (hook installed second, runs first) zero the wheel.
    std::panic::set_hook(Box::new(|info| log::error!("panic: {info}")));
    output::safety::install_panic_hook(&output::safety::GLOBAL);

    let check_updates = config.check_updates;
    let shared = Arc::new(shared::Shared::new(config));
    console::quit_on_ctrl(shared.clone());
    startup_checks(&shared);
    if check_updates {
        update::spawn_check(shared.clone());
    }
    let wake = match win::Event::new() {
        Ok(e) => Arc::new(e),
        Err(e) => {
            log::error!("cannot create event: {e}");
            return 1;
        }
    };
    let (tx, rx) = std::sync::mpsc::sync_channel(64);
    let stats_every = Duration::from_secs(if console_mode { 1 } else { 10 });

    let out = {
        let (shared, wake) = (shared.clone(), wake.clone());
        std::thread::Builder::new()
            .name("output".into())
            .spawn(move || {
                output_thread::run(shared.clone(), rx, wake, stats_every);
                shared.output_done.store(true, Ordering::SeqCst);
            })
    };
    let rd = {
        let (shared, wake) = (shared.clone(), wake.clone());
        std::thread::Builder::new()
            .name("reader".into())
            .spawn(move || reader::run(shared, tx, wake))
    };
    let (Ok(out), Ok(rd)) = (out, rd) else {
        log::error!("cannot start threads");
        shared.request_quit();
        return 1;
    };

    if let Err(e) = tray::run(shared.clone(), config_path) {
        log::error!("tray: {e}");
        // Keep streaming without a tray in console mode; else quit.
        if console_mode {
            while !shared.quitting() {
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
    shared.request_quit();
    wake.set();
    let _ = out.join();
    let _ = rd.join();
    log::info!("ffb360 stopped");
    0
}

/// TR1/TR5 at start: open setup for a wheel with no profile, and flag
/// app.ini settings that would fight ffb360.
#[cfg(windows)]
fn startup_checks(shared: &shared::Shared) {
    use std::sync::atomic::Ordering;

    let zipped =
        std::env::current_exe().is_ok_and(|exe| startup::in_temp(&exe, &std::env::temp_dir()));
    if zipped {
        *shared.setup_issue.lock().unwrap() = Some(startup::IN_TEMP.into());
    }
    let mut devices = match output::DinputOutput::list() {
        Ok(d) => d,
        Err(e) => return log::warn!("cannot list wheels: {e}"),
    };
    profiles::real_first(&mut devices);
    let (config, _) = shared.config();
    if !devices.is_empty() && devices.iter().all(|d| config.profile(d).is_none()) {
        let d = &devices[0];
        log::info!("{} [{}] is not set up yet", d.name, profiles::key(d));
        shared.needs_setup.store(true, Ordering::SeqCst);
    }
    let Some(wheel) = devices.first() else { return };
    let Some(ini) = winutil::app_ini().and_then(|p| std::fs::read_to_string(p).ok()) else {
        return;
    };
    if let Some(issue) = appini::check(&ini, wheel).first() {
        log::warn!("app.ini: {}", issue.summary());
        shared
            .setup_issue
            .lock()
            .unwrap()
            .get_or_insert_with(|| issue.summary());
    }
}

#[cfg(not(windows))]
fn dump_torque(_: Option<std::path::PathBuf>) -> i32 {
    eprintln!("--dump-torque only runs on Windows");
    1
}

#[cfg(not(windows))]
fn run_app(_: bool) -> i32 {
    eprintln!("ffb360 only runs on Windows");
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(a: &[&str]) -> Mode {
        parse(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn modes() {
        assert_eq!(p(&[]), Mode::Tray { console: false });
        assert_eq!(p(&["--console"]), Mode::Tray { console: true });
        assert_eq!(p(&["--dump-torque"]), Mode::DumpTorque(None));
        assert_eq!(
            p(&["--dump-torque", "--capture", "x.bin"]),
            Mode::DumpTorque(Some("x.bin".into()))
        );
        assert_eq!(p(&["--version"]), Mode::Version);
        assert_eq!(p(&["-h"]), Mode::Help);
        assert_eq!(p(&["--nope"]), Mode::Bad("--nope".into()));
    }
}
