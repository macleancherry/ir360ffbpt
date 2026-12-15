//! Collects the diagnostics bundle (TR6) and saves it to the Desktop.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use output::DinputOutput;

use crate::shared::Shared;
use crate::{appini, diagnostics, profiles, winutil};

/// Build the zip and write it to the Desktop. Returns its path.
pub fn save(shared: &Shared, exe_dir: &Path) -> Result<PathBuf, String> {
    let mut files: Vec<(&str, String)> = Vec::new();
    for name in ["ffb360.log", "ffb360.log.1", "ffb360.toml"] {
        if let Ok(text) = std::fs::read_to_string(exe_dir.join(name)) {
            files.push((name, text));
        }
    }
    files.push(("system.txt", system_summary(shared)));
    if let Some(hid) = hid_summary(exe_dir) {
        files.push(("hid.txt", hid));
    }
    let user = std::env::var("USERNAME").unwrap_or_default();
    let profile = std::env::var("USERPROFILE").unwrap_or_default();
    let zip = diagnostics::bundle(&files, &user, &profile);
    let dir = winutil::desktop().unwrap_or_else(|| exe_dir.to_path_buf());
    let path = dir.join(format!("ffb360-diagnostics-{}.zip", winutil::stamp()));
    std::fs::write(&path, zip).map_err(|e| format!("saving {}: {e}", path.display()))?;
    Ok(path)
}

fn system_summary(shared: &Shared) -> String {
    let mut s = format!(
        "ffb360 {}\n{}\nStatus: {}\n\n",
        env!("CARGO_PKG_VERSION"),
        winutil::windows_version(),
        shared
            .tooltip(env!("CARGO_PKG_VERSION"))
            .replace('\n', " | ")
    );
    s += "Force feedback devices:\n";
    match DinputOutput::list() {
        Ok(list) if list.is_empty() => s += "  (none)\n",
        Ok(list) => {
            for d in list {
                s += &format!("  {} [{}]\n", d.name, profiles::key(&d));
            }
        }
        Err(e) => s += &format!("  error: {e}\n"),
    }
    s += "\niRacing app.ini (relevant keys only):\n";
    match winutil::app_ini().and_then(|p| std::fs::read_to_string(p).ok()) {
        Some(ini) => {
            for r in appini::RULES {
                s += &format!(
                    "  {} = {}\n",
                    r.key,
                    appini::get(&ini, r.key).unwrap_or("(not set)")
                );
            }
        }
        None => s += "  (not found)\n",
    }
    s
}

/// Run the sibling ffb360-hid.exe and return its dump (5 s limit).
fn hid_summary(exe_dir: &Path) -> Option<String> {
    let exe = exe_dir.join("ffb360-hid.exe");
    let out = std::env::temp_dir().join(format!("ffb360-hid-{}.txt", std::process::id()));
    let mut child = Command::new(exe)
        .arg("--out")
        .arg(&out)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end {
        if let Ok(Some(_)) = child.try_wait() {
            let text = std::fs::read_to_string(&out).ok();
            let _ = std::fs::remove_file(&out);
            return text;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    None
}
