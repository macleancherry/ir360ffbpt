//! Warn when Pit House is running: it can hold the wheel and uses CPU in
//! the background. ffb360 only warns; it never closes other apps.

/// Process names that are MOZA Pit House, however the exe is spelled.
pub fn is_pit_house(exe_name: &str) -> bool {
    let squashed: String = exe_name
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect::<String>()
        .to_lowercase();
    squashed.contains("pithouse")
}

pub const WARNING: &str = "Pit House is running: exit it from its tray icon";

#[cfg(windows)]
pub use scan::running;

#[cfg(windows)]
mod scan {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };

    /// Whether any running process looks like Pit House.
    pub fn running() -> bool {
        // SAFETY: a process snapshot, walked and closed here.
        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                return false;
            };
            let mut entry = PROCESSENTRY32W {
                dwSize: size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            let mut found = false;
            let mut ok = Process32FirstW(snap, &mut entry).is_ok();
            while ok && !found {
                let end = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(260);
                found = super::is_pit_house(&String::from_utf16_lossy(&entry.szExeFile[..end]));
                ok = Process32NextW(snap, &mut entry).is_ok();
            }
            let _ = CloseHandle(snap);
            found
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_pit_house_names() {
        assert!(is_pit_house("MOZA Pit House.exe"));
        assert!(is_pit_house("PitHouse.exe"));
        assert!(is_pit_house("pit_house.exe"));
        assert!(!is_pit_house("iRacingSim64DX11.exe"));
        assert!(!is_pit_house("ffb360.exe"));
    }
}
