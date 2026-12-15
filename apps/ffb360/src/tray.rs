//! Tray icon: status tooltip and icon, the menu (Set up wheel, Save
//! diagnostics, update link, Quit), and config hot reload.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::SystemTime;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_WARNING, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DispatchMessageW,
    GetCursorPos, GetMessageW, HICON, HWND_MESSAGE, IDI_APPLICATION, IDI_ERROR, IDI_INFORMATION,
    IDI_SHIELD, IsDialogMessageW, LoadIconW, MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG,
    PostQuitMessage, RegisterClassW, SetForegroundWindow, SetTimer, TPM_BOTTOMALIGN,
    TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP,
    WM_COMMAND, WM_CONTEXTMENU, WM_LBUTTONUP, WM_RBUTTONUP, WM_TIMER, WNDCLASSW,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::config::Config;
use crate::shared::{Shared, Status};
use crate::{diag_win, pithouse, setup, update, winutil};

const WM_TRAY: u32 = WM_APP + 1;
const ID_QUIT: usize = 1;
const ID_SETUP: usize = 2;
const ID_DIAG: usize = 3;
const ID_UPDATE: usize = 4;
const TIMER_ID: usize = 1;
const TIMER_MS: u32 = 500;
/// Look for Pit House every this many timer ticks (5 s).
const PIT_HOUSE_EVERY: u32 = 10;

struct Tray {
    shared: Arc<Shared>,
    config_path: PathBuf,
    config_mtime: Option<SystemTime>,
    tip: String,
    icon_status: String,
    /// The setup window opened by itself once for an unknown wheel.
    auto_opened: bool,
    ticks: u32,
    /// The Pit House pop-up has shown during this iRacing session.
    pit_house_warned: bool,
}

thread_local! {
    static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) };
}

/// Run the tray on this thread until Quit (or `shared.quit` is set).
pub fn run(shared: Arc<Shared>, config_path: PathBuf) -> Result<(), String> {
    // SAFETY: a null module name returns this exe's handle.
    let hinst = unsafe { GetModuleHandleW(None) }.map_err(|e| e.message())?;
    let class = WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: hinst.into(),
        lpszClassName: w!("ffb360_tray"),
        ..Default::default()
    };
    // SAFETY: the class struct and its static strings outlive the call.
    if unsafe { RegisterClassW(&class) } == 0 {
        return Err("cannot register tray window class".into());
    }
    // SAFETY: a message-only window of the class registered above.
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("ffb360_tray"),
            w!("ffb360"),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(hinst.into()),
            None,
        )
    }
    .map_err(|e| e.message())?;

    let config_mtime = mtime(&config_path);
    TRAY.with(|t| {
        *t.borrow_mut() = Some(Tray {
            shared,
            config_path,
            config_mtime,
            tip: String::new(),
            icon_status: String::new(),
            auto_opened: false,
            ticks: 0,
            pit_house_warned: false,
        })
    });
    notify(hwnd, NIM_ADD, "ffb360", &Status::WaitingForIracing);
    refresh(hwnd);
    // SAFETY: hwnd is our live window; no callback, WM_TIMER is posted.
    unsafe { SetTimer(Some(hwnd), TIMER_ID, TIMER_MS, None) };

    let mut msg = MSG::default();
    // SAFETY: standard message loop on the thread that owns the window.
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
        // Tab and Enter navigation in the setup window.
        if let Some(dlg) = setup::hwnd() {
            // SAFETY: msg was filled by GetMessageW; dlg is our live window.
            if unsafe { IsDialogMessageW(dlg, &msg) }.as_bool() {
                continue;
            }
        }
        // SAFETY: msg was filled by GetMessageW.
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    remove_icon(hwnd);
    Ok(())
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            on_timer(hwnd);
            LRESULT(0)
        }
        winutil::WM_OPEN_SETUP => {
            open_setup();
            LRESULT(0)
        }
        WM_TRAY => {
            let event = (lp.0 & 0xFFFF) as u32;
            if event == WM_RBUTTONUP || event == WM_LBUTTONUP || event == WM_CONTEXTMENU {
                show_menu(hwnd);
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            match wp.0 & 0xFFFF {
                ID_QUIT => {
                    with_tray(|t| t.shared.request_quit());
                    // SAFETY: called on the message loop thread.
                    unsafe { PostQuitMessage(0) };
                }
                ID_SETUP => open_setup(),
                ID_DIAG => save_diagnostics(),
                ID_UPDATE => {
                    if let Some(Some(tag)) = with_tray(|t| t.shared.update.lock().unwrap().clone())
                    {
                        winutil::open(&update::release_url(&tag));
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        // SAFETY: default handling for everything else.
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

fn with_tray<R>(f: impl FnOnce(&mut Tray) -> R) -> Option<R> {
    TRAY.with(|t| t.try_borrow_mut().ok().and_then(|mut t| t.as_mut().map(f)))
}

fn on_timer(hwnd: HWND) {
    if with_tray(|t| t.shared.quitting()).unwrap_or(true) {
        // SAFETY: called on the message loop thread.
        unsafe { PostQuitMessage(0) };
        return;
    }
    reload_config_if_changed();
    // TR1: open setup by itself, once, when a wheel has no profile.
    let auto = with_tray(|t| {
        let want = t.shared.needs_setup.load(Ordering::Relaxed) && !t.auto_opened;
        t.auto_opened |= want;
        want
    });
    if auto == Some(true) && !setup::is_open() {
        open_setup();
    }
    check_pit_house(hwnd);
    refresh(hwnd);
}

/// Flag Pit House in the tooltip, and pop up a warning once per iRacing
/// session if it is running while iRacing is.
fn check_pit_house(hwnd: HWND) {
    let warn = with_tray(|t| {
        if t.ticks % PIT_HOUSE_EVERY == 0 {
            let running = pithouse::running();
            if running != t.shared.pit_house.swap(running, Ordering::Relaxed) && running {
                log::warn!("{}", pithouse::WARNING);
            }
        }
        t.ticks = t.ticks.wrapping_add(1);
        let iracing = t.shared.iracing.load(Ordering::Relaxed);
        if !iracing {
            t.pit_house_warned = false;
            return false;
        }
        let warn = t.shared.pit_house.load(Ordering::Relaxed) && !t.pit_house_warned;
        t.pit_house_warned |= warn;
        warn
    });
    if warn == Some(true) {
        balloon(
            hwnd,
            "Pit House is running",
            "It can hold the wheel and use CPU while you drive. Right-click its tray icon and choose Exit.",
        );
    }
}

fn balloon(hwnd: HWND, title: &str, text: &str) {
    let mut nid = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_INFO,
        dwInfoFlags: NIIF_WARNING,
        ..Default::default()
    };
    for (dst, src) in nid
        .szInfoTitle
        .iter_mut()
        .zip(title.encode_utf16().take(63))
    {
        *dst = src;
    }
    for (dst, src) in nid.szInfo.iter_mut().zip(text.encode_utf16().take(255)) {
        *dst = src;
    }
    // SAFETY: nid is fully initialised for this call.
    let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) };
}

fn open_setup() {
    if let Some((shared, path)) = with_tray(|t| (t.shared.clone(), t.config_path.clone())) {
        setup::open(shared, path);
    }
}

fn save_diagnostics() {
    let Some((shared, path)) = with_tray(|t| (t.shared.clone(), t.config_path.clone())) else {
        return;
    };
    let dir = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    match diag_win::save(&shared, &dir) {
        Ok(zip) => {
            log::info!("diagnostics saved to {}", zip.display());
            winutil::info(
                None,
                &format!(
                    "Diagnostics saved to\n{}\n\nYour Windows user name is removed. Attach the file to a GitHub issue or send it to whoever is helping you.",
                    zip.display()
                ),
            );
        }
        Err(e) => winutil::info(None, &format!("Could not save diagnostics: {e}")),
    }
}

fn refresh(hwnd: HWND) {
    let update = with_tray(|t| {
        let status = t.shared.status();
        let tip = t.shared.tooltip(env!("CARGO_PKG_VERSION"));
        let label = status.label().to_string();
        let changed = tip != t.tip || label != t.icon_status;
        t.tip = tip.clone();
        t.icon_status = label;
        changed.then_some((tip, status))
    });
    if let Some(Some((tip, status))) = update {
        notify(hwnd, NIM_MODIFY, &tip, &status);
    }
}

fn icon(status: &Status) -> HICON {
    let id = match status {
        Status::WaitingForIracing => IDI_APPLICATION,
        Status::Connected => IDI_INFORMATION,
        Status::Streaming => IDI_SHIELD,
        Status::Error(_) => IDI_ERROR,
    };
    // SAFETY: loading a stock system icon.
    unsafe { LoadIconW(None, id) }.unwrap_or_default()
}

fn notify(
    hwnd: HWND,
    action: windows::Win32::UI::Shell::NOTIFY_ICON_MESSAGE,
    tip: &str,
    status: &Status,
) {
    let mut nid = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
        uCallbackMessage: WM_TRAY,
        hIcon: icon(status),
        ..Default::default()
    };
    for (dst, src) in nid.szTip.iter_mut().zip(tip.encode_utf16().take(127)) {
        *dst = src;
    }
    // SAFETY: nid is fully initialised for this call.
    let _ = unsafe { Shell_NotifyIconW(action, &nid) };
}

fn remove_icon(hwnd: HWND) {
    let nid = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    };
    // SAFETY: nid identifies the icon added in run().
    let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };
}

fn show_menu(hwnd: HWND) {
    let label = with_tray(|t| t.shared.tooltip(env!("CARGO_PKG_VERSION")))
        .unwrap_or_default()
        .lines()
        .nth(1)
        .unwrap_or_default()
        .to_string();
    let label = HSTRING::from(label);
    let update = with_tray(|t| t.shared.update.lock().unwrap().clone())
        .flatten()
        .map(|tag| HSTRING::from(format!("Update available: {tag}")));
    // SAFETY: the menu is created, shown and destroyed here; strings outlive
    // the calls; hwnd is our window.
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, &label);
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, ID_SETUP, w!("Set up wheel..."));
        let _ = AppendMenuW(menu, MF_STRING, ID_DIAG, w!("Save diagnostics"));
        if let Some(u) = &update {
            let _ = AppendMenuW(menu, MF_STRING, ID_UPDATE, u);
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, ID_QUIT, w!("Quit"));
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            pt.x,
            pt.y,
            None,
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);
    }
}

fn mtime(path: &PathBuf) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// FR6: apply `ffb360.toml` edits without restarting.
fn reload_config_if_changed() {
    with_tray(|t| {
        let now = mtime(&t.config_path);
        if now == t.config_mtime {
            return;
        }
        t.config_mtime = now;
        let text = match std::fs::read_to_string(&t.config_path) {
            Ok(s) => s,
            Err(e) => return log::warn!("config not reloaded: {e}"),
        };
        match Config::parse(&text) {
            Ok((c, warnings)) => {
                for w in warnings {
                    log::warn!("config: {w}");
                }
                log::set_max_level(c.level());
                t.shared.set_config(c);
            }
            Err(e) => log::warn!("config not reloaded, keeping previous: {e}"),
        }
    });
}
