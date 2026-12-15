//! ffb360-hid: list HID devices and dump force feedback output report
//! layouts to a text file, so the raw HID backend (v0.2) can be built
//! against the real R12 descriptor.

// Off Windows only the tests use the report code.
#![cfg_attr(not(windows), allow(dead_code))]

mod model;
mod report;
mod usages;
#[cfg(windows)]
mod win;

use report::Filter;

const DEFAULT_OUT: &str = "ffb360-hid-dump.txt";

const HELP: &str = "\
ffb360-hid: list HID devices and dump force feedback report layouts.

Usage: ffb360-hid [VID:PID] [--all] [--out FILE]

  (no args)   list every HID interface, dump the force feedback ones
  VID:PID     dump only this device, e.g. 346e:0006 (hex)
  --all       dump every device
  --out FILE  where to save the dump (default: ffb360-hid-dump.txt)

Devices are opened read-only for attributes; nothing is sent to them.";

struct Args {
    filter: Filter,
    out: String,
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Option<Args>, String> {
    let mut a = Args {
        filter: Filter::Ffb,
        out: DEFAULT_OUT.into(),
    };
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--all" => a.filter = Filter::All,
            "--out" => a.out = it.next().ok_or("--out needs a file name")?,
            s => {
                let (v, p) =
                    report::parse_vid_pid(s).ok_or_else(|| format!("unknown argument: {s}"))?;
                a.filter = Filter::VidPid(v, p);
            }
        }
    }
    Ok(Some(a))
}

fn main() {
    let code = run();
    #[cfg(windows)]
    if win::owns_console() {
        println!("\nPress Enter to close.");
        let _ = std::io::stdin().read_line(&mut String::new());
    }
    std::process::exit(code);
}

fn run() -> i32 {
    let args = match parse_args(std::env::args().skip(1)) {
        Ok(Some(a)) => a,
        Ok(None) => {
            println!("{HELP}");
            return 0;
        }
        Err(e) => {
            eprintln!("{e}\n\n{HELP}");
            return 2;
        }
    };
    match dump(&args) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

#[cfg(windows)]
fn dump(args: &Args) -> Result<(), String> {
    let devices = win::enumerate()?;
    let text = report::render(env!("CARGO_PKG_VERSION"), &devices, args.filter);
    print!("{text}");
    std::fs::write(&args.out, &text).map_err(|e| format!("saving {}: {e}", args.out))?;
    println!("\nSaved to {}", args.out);
    Ok(())
}

#[cfg(not(windows))]
fn dump(_: &Args) -> Result<(), String> {
    Err("ffb360-hid only runs on Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(v: &[&str]) -> Result<Option<Args>, String> {
        parse_args(v.iter().map(|s| s.to_string()))
    }

    #[test]
    fn args() {
        let a = parse(&[]).unwrap().unwrap();
        assert_eq!(a.filter, Filter::Ffb);
        assert_eq!(a.out, DEFAULT_OUT);
        let a = parse(&["346e:0006", "--out", "x.txt"]).unwrap().unwrap();
        assert_eq!(a.filter, Filter::VidPid(0x346E, 6));
        assert_eq!(a.out, "x.txt");
        assert_eq!(parse(&["--all"]).unwrap().unwrap().filter, Filter::All);
        assert!(parse(&["--help"]).unwrap().is_none());
        assert!(parse(&["--out"]).is_err());
        assert!(parse(&["bogus"]).is_err());
    }
}
