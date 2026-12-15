//! Shell, registry and message box helpers for the tray and setup window.

use std::path::PathBuf;

use windows::Win32::Foundation::{ERROR_SUCCESS, HWND};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, KF_FLAG_DEFAULT, SHGetKnownFolderPath, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    IDYES, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MB_YESNO, MESSAGEBOX_STYLE, MessageBoxW,
    SW_SHOWNORMAL,
};
use windows::core::{GUID, HSTRING, PCWSTR, w};

fn known_folder(id: &GUID) -> Option<PathBuf> {
    // SAFETY: id is a valid KNOWNFOLDERID; the returned string is freed below.
    let p = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }.ok()?;
    // SAFETY: p is a valid null-terminated string from the shell.
    let s = unsafe { p.to_string() }.ok();
    // SAFETY: allocated by SHGetKnownFolderPath with CoTaskMemAlloc.
    unsafe { CoTaskMemFree(Some(p.0 as *const _)) };
    s.map(PathBuf::from)
}

/// Desktop folder (follows OneDrive redirection).
pub fn desktop() -> Option<PathBuf> {
    known_folder(&FOLDERID_Desktop)
}

/// `Documents\iRacing\app.ini` (follows OneDrive redirection).
pub fn app_ini() -> Option<PathBuf> {
    known_folder(&FOLDERID_Documents).map(|d| d.join("iRacing").join("app.ini"))
}

/// Open a URL or file with its default handler.
pub fn open(target: &str) {
    // SAFETY: strings outlive the call; no parent window needed.
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(target),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

fn message(owner: Option<HWND>, text: &str, style: MESSAGEBOX_STYLE) -> bool {
    // SAFETY: strings outlive the call; owner is a live window or none.
    unsafe { MessageBoxW(owner, &HSTRING::from(text), w!("ffb360"), style) == IDYES }
}

pub fn info(owner: Option<HWND>, text: &str) {
    message(owner, text, MB_OK | MB_ICONINFORMATION);
}

pub fn ask(owner: Option<HWND>, text: &str) -> bool {
    message(owner, text, MB_YESNO | MB_ICONWARNING)
}

fn reg_string(value: &str) -> Option<String> {
    let key = w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    let name = HSTRING::from(value);
    let mut buf = [0u16; 128];
    let mut len = size_of_val(&buf) as u32;
    // SAFETY: buf and len describe a valid buffer for the call.
    let r = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key,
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

/// Message the tray window takes to open the setup window.
pub const WM_OPEN_SETUP: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 2;

/// Hold the single-instance mutex for the life of the process. False if
/// another copy already holds it.
pub fn claim_single_instance() -> bool {
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows::Win32::System::Threading::CreateMutexW;
    // SAFETY: a named mutex; the handle is kept open until the process exits.
    unsafe {
        match CreateMutexW(None, false, w!("Local\\ffb360-single-instance")) {
            // The handle is never closed, so the mutex lives until exit.
            Ok(_handle) => GetLastError() != ERROR_ALREADY_EXISTS,
            Err(_) => true,
        }
    }
}

/// Ask the running copy to show its setup window.
pub fn signal_running_instance() {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, HWND_MESSAGE, PostMessageW};
    // SAFETY: finds our own message-only tray window by class name.
    unsafe {
        if let Ok(h) = FindWindowExW(Some(HWND_MESSAGE), None, w!("ffb360_tray"), PCWSTR::null()) {
            let _ = PostMessageW(Some(h), WM_OPEN_SETUP, WPARAM(0), LPARAM(0));
        }
    }
}

/// e.g. "Windows 10 Pro 23H2 (build 22631)".
pub fn windows_version() -> String {
    format!(
        "{} {} (build {})",
        reg_string("ProductName").unwrap_or_else(|| "Windows".into()),
        reg_string("DisplayVersion").unwrap_or_default(),
        reg_string("CurrentBuild").unwrap_or_else(|| "?".into())
    )
}

/// `20261215-093000` in UTC, for file names.
pub fn stamp() -> String {
    crate::logging::timestamp(std::time::SystemTime::now())[..19]
        .replace(['-', ':'], "")
        .replace(' ', "-")
}
