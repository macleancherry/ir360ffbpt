//! ffb360 tray app. Wired together in M5; for now only debug modes.

#[cfg(windows)]
mod dump;

const HELP: &str = "\
ffb360: iRacing 360 Hz force feedback pass-through.

The tray app arrives in v0.1.0. Debug modes:

  --dump-torque [--capture FILE]
      Print the 6 torque samples iRacing writes each tick. With --capture,
      also save one on-track memory map snapshot to FILE for test fixtures
      (session info, which has driver names, is zeroed).";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--dump-torque"] => dump_torque(None),
        ["--dump-torque", "--capture", file] => dump_torque(Some(file.into())),
        ["--version"] => {
            println!("ffb360 {}", env!("CARGO_PKG_VERSION"));
            0
        }
        [] | ["--help"] | ["-h"] => {
            println!("ffb360 {}\n\n{HELP}", env!("CARGO_PKG_VERSION"));
            0
        }
        _ => {
            eprintln!("unknown arguments: {}\n\n{HELP}", args.join(" "));
            2
        }
    };
    std::process::exit(code);
}

#[cfg(windows)]
fn dump_torque(capture: Option<std::path::PathBuf>) -> i32 {
    dump::run(capture);
    0
}

#[cfg(not(windows))]
fn dump_torque(_: Option<std::path::PathBuf>) -> i32 {
    eprintln!("--dump-torque only runs on Windows");
    1
}
