//! "Start with Windows": a value under the user's own Run key, so no admin
//! rights or installer. It shows in Task Manager's Startup apps tab.

use std::path::Path;

/// Run key value name.
pub const NAME: &str = "ffb360";

/// The command Windows runs at sign-in.
pub fn command_for(exe: &Path) -> String {
    format!("\"{}\"", exe.display())
}

/// The stored command points at this exe (paths compare case-insensitively).
pub fn points_at(stored: &str, exe: &Path) -> bool {
    stored.trim().eq_ignore_ascii_case(&command_for(exe))
}

/// Running from Windows' temp folder, which is what happens when the exe
/// is opened straight from the zip. Settings saved there are lost.
pub fn in_temp(exe: &Path, temp: &Path) -> bool {
    let exe = exe.to_string_lossy().to_lowercase();
    let temp = temp.to_string_lossy().to_lowercase();
    !temp.is_empty() && exe.starts_with(temp.trim_end_matches(['\\', '/']))
}

pub const IN_TEMP: &str =
    "ffb360 is running from inside the zip: unzip it to a folder first, or settings won't be kept";

#[cfg(windows)]
pub use reg::{current, disable, enable, follow_move};

#[cfg(windows)]
mod reg {
    use std::path::Path;

    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
    };
    use windows::core::{HSTRING, w};

    use super::{NAME, command_for, points_at};

    const RUN: windows::core::PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");

    /// The stored command, if ffb360 is set to start with Windows.
    pub fn current() -> Option<String> {
        let name = HSTRING::from(NAME);
        let mut buf = vec![0u16; 1024];
        let mut len = (buf.len() * 2) as u32;
        // SAFETY: buf and len describe a valid buffer for the call.
        let r = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                RUN,
                &name,
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr().cast()),
                Some(&mut len),
            )
        };
        if r != ERROR_SUCCESS {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..end]))
    }

    pub fn enable(exe: &Path) -> Result<(), String> {
        let name = HSTRING::from(NAME);
        let value: Vec<u16> = command_for(exe).encode_utf16().chain([0]).collect();
        // SAFETY: value is a null-terminated UTF-16 string of the given size.
        let r = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                &name,
                REG_SZ.0,
                Some(value.as_ptr().cast()),
                (value.len() * 2) as u32,
            )
        };
        if r == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(format!("cannot add ffb360 to startup apps (error {})", r.0))
        }
    }

    pub fn disable() -> Result<(), String> {
        let name = HSTRING::from(NAME);
        // SAFETY: deleting one named value under the user's Run key.
        let r = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, &name) };
        if r == ERROR_SUCCESS || current().is_none() {
            Ok(())
        } else {
            Err(format!(
                "cannot remove ffb360 from startup apps (error {})",
                r.0
            ))
        }
    }

    /// If ffb360 starts with Windows but the exe has moved (a new version
    /// unzipped elsewhere), point the entry at this exe.
    pub fn follow_move(exe: &Path) {
        if let Some(stored) = current() {
            if !points_at(&stored, exe) {
                match enable(exe) {
                    Ok(()) => log::info!("startup entry moved to {}", exe.display()),
                    Err(e) => log::warn!("{e}"),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_and_compares_paths() {
        let exe = Path::new(r"C:\Games\ffb360\ffb360.exe");
        assert_eq!(command_for(exe), r#""C:\Games\ffb360\ffb360.exe""#);
        assert!(points_at(r#""c:\games\FFB360\ffb360.exe" "#, exe));
        assert!(!points_at(r#""C:\Old\ffb360.exe""#, exe));
    }

    #[test]
    fn spots_running_from_the_zip() {
        let temp = Path::new(r"C:\Users\x\AppData\Local\Temp\");
        let zipped = Path::new(r"C:\Users\x\AppData\Local\Temp\abc_ffb360.zip.338\ffb360.exe");
        assert!(in_temp(zipped, temp));
        assert!(!in_temp(Path::new(r"C:\Games\ffb360\ffb360.exe"), temp));
    }
}
