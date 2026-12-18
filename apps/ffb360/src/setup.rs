//! First-run and "Set up wheel" window (TR1-TR5): pick the wheel and base
//! model, set strength and the safety limit, test the direction, check
//! app.ini, and optimise timing. Plain Win32 controls, no GUI framework.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use output::{DeviceInfo, DinputOutput, ForceOutput};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{COLOR_BTNFACE, DEFAULT_GUI_FONT, GetStockObject, HBRUSH};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{
    ICC_BAR_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx, TBM_SETPOS, TBM_SETRANGE,
    TBS_NOTICKS, TRACKBAR_CLASSW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, BS_AUTOCHECKBOX, BS_DEFPUSHBUTTON, BS_PUSHBUTTON, BringWindowToTop,
    CBS_DROPDOWNLIST, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow,
    ES_AUTOHSCROLL, GetDlgItem, GetWindowTextW, HMENU, IDC_ARROW, LoadCursorW, PostMessageW,
    RegisterClassW, SW_SHOW, SendMessageW, SetForegroundWindow, SetWindowTextW, ShowWindow,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_HSCROLL,
    WM_SETFONT, WNDCLASSW, WS_CAPTION, WS_CHILD, WS_EX_CLIENTEDGE, WS_MINIMIZEBOX, WS_SYSMENU,
    WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::appini::{self, Issue};
use crate::config::Profile;
use crate::shared::Shared;
use crate::{profiles, startup, timing, winutil};

// Control IDs.
const ID_SAVE: i32 = 1; // IDOK
const ID_CANCEL: i32 = 2; // IDCANCEL
const ID_WHEEL: i32 = 101;
const ID_REFRESH: i32 = 102;
const ID_MODEL: i32 = 103;
const ID_PEAK: i32 = 104;
const ID_STRENGTH: i32 = 105;
const ID_STRENGTH_LBL: i32 = 106;
const ID_LIMIT: i32 = 107;
const ID_LIMIT_LBL: i32 = 108;
const ID_INVERT: i32 = 109;
const ID_NOTE: i32 = 110;
const ID_INI: i32 = 111;
const ID_FIX: i32 = 112;
const ID_TEST: i32 = 113;
const ID_TEST_LBL: i32 = 114;
const ID_SPIN: i32 = 115;
const ID_SPIN_LBL: i32 = 116;
const ID_SPIN_CPU: i32 = 117;
const ID_OPTIMISE: i32 = 118;
const ID_ADJUST: i32 = 119;
const ID_STARTUP: i32 = 120;
const ID_FIRST: i32 = 121;
const ID_IRACING: i32 = 122;
const ID_AUTO: i32 = 123;
const ID_PARKED: i32 = 124;

// Messages from worker threads.
const WM_TEST_DONE: u32 = WM_APP + 10;
const WM_OPTIMISE_DONE: u32 = WM_APP + 11;

// Win32 control messages not worth a feature flag.
const CB_ADDSTRING: u32 = 0x0143;
const CB_GETCURSEL: u32 = 0x0147;
const CB_RESETCONTENT: u32 = 0x014B;
const CB_SETCURSEL: u32 = 0x014E;
const CBN_SELCHANGE: u32 = 1;
const BM_GETCHECK: u32 = 0x00F0;
const BM_SETCHECK: u32 = 0x00F1;
const TBM_GETPOS: u32 = 0x0400;

const STRENGTH_MAX: i32 = 200; // %
const SPIN_STEP_US: i32 = 10;

struct Setup {
    hwnd: HWND,
    shared: Arc<Shared>,
    config_path: PathBuf,
    devices: Vec<DeviceInfo>,
    ini_issues: Vec<Issue>,
    /// Strength and limit slider positions while pass-through shows 100%.
    kept: (i32, i32),
    /// Test has run for the selected wheel.
    tested: bool,
}

thread_local! {
    static SETUP: RefCell<Option<Setup>> = const { RefCell::new(None) };
}

/// Results handed back from worker threads.
static TEST_RESULT: Mutex<Option<String>> = Mutex::new(None);
static OPTIMISE_RESULT: Mutex<Option<Result<Vec<timing::Trial>, String>>> = Mutex::new(None);

/// The open setup window, for IsDialogMessage in the tray's message loop.
pub fn hwnd() -> Option<HWND> {
    SETUP.with(|s| s.try_borrow().ok().and_then(|s| s.as_ref().map(|s| s.hwnd)))
}

pub fn is_open() -> bool {
    hwnd().is_some()
}

/// Open the window, or bring it to the front if already open.
pub fn open(shared: Arc<Shared>, config_path: PathBuf) {
    if let Some(h) = hwnd() {
        // SAFETY: h is our live window.
        unsafe {
            let _ = SetForegroundWindow(h);
            let _ = BringWindowToTop(h);
        }
        return;
    }
    match create() {
        Ok(hwnd) => {
            // Release the wheel so Test can use it; restored on close.
            shared.hold_off.store(true, Ordering::SeqCst);
            SETUP.with(|s| {
                *s.borrow_mut() = Some(Setup {
                    hwnd,
                    shared,
                    config_path,
                    devices: Vec::new(),
                    ini_issues: Vec::new(),
                    kept: (100, 100),
                    tested: false,
                })
            });
            refresh_wheels();
            // SAFETY: hwnd is our live window.
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = SetForegroundWindow(hwnd);
            }
        }
        Err(e) => log::error!("setup window: {e}"),
    }
}

fn create() -> Result<HWND, String> {
    // SAFETY: plain Win32 setup with static strings and valid structs.
    unsafe {
        let icc = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_BAR_CLASSES,
        };
        let _ = InitCommonControlsEx(&icc);
        let hinst = GetModuleHandleW(None).map_err(|e| e.message())?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            lpszClassName: w!("ffb360_setup"),
            hbrBackground: HBRUSH((COLOR_BTNFACE.0 + 1) as usize as *mut _),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: crate::icon::for_look(crate::icon::Look::Streaming, 32),
            ..Default::default()
        };
        RegisterClassW(&class); // fails harmlessly if already registered

        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 460,
            bottom: 572,
        };
        let _ = AdjustWindowRectEx(&mut rect, style, false, WINDOW_EX_STYLE(0));
        let title = HSTRING::from(format!(
            "ffb360 {}: Set up wheel",
            env!("CARGO_PKG_VERSION")
        ));
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("ffb360_setup"),
            &title,
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            rect.right - rect.left,
            rect.bottom - rect.top,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .map_err(|e| e.message())?;
        build_controls(hwnd);
        Ok(hwnd)
    }
}

fn control(parent: HWND, class: PCWSTR, text: &str, style: i32, id: i32, r: (i32, i32, i32, i32)) {
    let ex = if class == w!("EDIT") {
        WS_EX_CLIENTEDGE
    } else {
        WINDOW_EX_STYLE(0)
    };
    // SAFETY: a child control of our window; strings outlive the call.
    unsafe {
        if let Ok(h) = CreateWindowExW(
            ex,
            class,
            &HSTRING::from(text),
            WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style as u32),
            r.0,
            r.1,
            r.2,
            r.3,
            Some(parent),
            Some(HMENU(id as usize as *mut _)),
            None,
            None,
        ) {
            let font = GetStockObject(DEFAULT_GUI_FONT);
            SendMessageW(
                h,
                WM_SETFONT,
                Some(WPARAM(font.0 as usize)),
                Some(LPARAM(1)),
            );
        }
    }
}

fn label(parent: HWND, text: &str, id: i32, r: (i32, i32, i32, i32)) {
    control(parent, w!("STATIC"), text, 0, id, r);
}

fn build_controls(h: HWND) {
    let tab = WS_TABSTOP.0 as i32;
    let button =
        |text: &str, id: i32, r| control(h, w!("BUTTON"), text, tab | BS_PUSHBUTTON, id, r);
    let slider = |id: i32, r| control(h, TRACKBAR_CLASSW, "", tab | TBS_NOTICKS as i32, id, r);

    label(h, "Wheel", 0, (12, 15, 100, 20));
    control(
        h,
        w!("COMBOBOX"),
        "",
        tab | CBS_DROPDOWNLIST | WS_VSCROLL.0 as i32,
        ID_WHEEL,
        (120, 12, 250, 200),
    );
    button("Refresh", ID_REFRESH, (378, 11, 70, 24));

    label(h, "Base model", 0, (12, 47, 100, 20));
    control(
        h,
        w!("COMBOBOX"),
        "",
        tab | CBS_DROPDOWNLIST | WS_VSCROLL.0 as i32,
        ID_MODEL,
        (120, 44, 170, 240),
    );
    control(
        h,
        w!("EDIT"),
        "",
        tab | ES_AUTOHSCROLL,
        ID_PEAK,
        (298, 44, 50, 22),
    );
    label(h, "N·m peak", 0, (356, 47, 92, 20));

    label(h, "iRacing strength", 0, (12, 79, 104, 20));
    control(
        h,
        w!("EDIT"),
        "",
        tab | ES_AUTOHSCROLL,
        ID_IRACING,
        (120, 76, 60, 22),
    );
    label(h, "N·m", 0, (188, 79, 30, 20));
    control(
        h,
        w!("BUTTON"),
        "Follow iRacing's Strength automatically",
        tab | BS_AUTOCHECKBOX,
        ID_AUTO,
        (222, 77, 228, 20),
    );

    control(
        h,
        w!("BUTTON"),
        "Adjust strength and safety limit (off = exact pass-through)",
        tab | BS_AUTOCHECKBOX,
        ID_ADJUST,
        (120, 108, 330, 20),
    );
    label(h, "Strength", 0, (12, 141, 100, 20));
    slider(ID_STRENGTH, (114, 136, 260, 30));
    label(h, "", ID_STRENGTH_LBL, (380, 141, 70, 20));

    label(h, "Safety limit", 0, (12, 177, 100, 20));
    slider(ID_LIMIT, (114, 172, 260, 30));
    label(h, "", ID_LIMIT_LBL, (380, 177, 70, 20));

    control(
        h,
        w!("BUTTON"),
        "Invert direction",
        tab | BS_AUTOCHECKBOX,
        ID_INVERT,
        (120, 208, 140, 20),
    );
    control(
        h,
        w!("BUTTON"),
        "First drive: 25% strength",
        tab | BS_AUTOCHECKBOX,
        ID_FIRST,
        (270, 208, 180, 20),
    );
    control(
        h,
        w!("BUTTON"),
        "Reduce force when parked (like iRacing)",
        tab | BS_AUTOCHECKBOX,
        ID_PARKED,
        (120, 232, 330, 20),
    );
    label(h, "", ID_NOTE, (12, 258, 436, 54));

    label(h, "iRacing", 0, (12, 320, 100, 20));
    label(h, "", ID_INI, (120, 320, 250, 44));
    button("Fix app.ini", ID_FIX, (378, 316, 70, 24));

    button("Test", ID_TEST, (12, 370, 96, 26));
    label(
        h,
        "Sends a gentle pulse: the wheel should turn left, then right.",
        ID_TEST_LBL,
        (120, 368, 328, 34),
    );

    label(h, "Advanced", 0, (12, 414, 100, 20));
    label(h, "Timing precision", 0, (12, 441, 100, 20));
    slider(ID_SPIN, (114, 436, 260, 30));
    label(h, "", ID_SPIN_LBL, (380, 441, 70, 20));
    label(h, "", ID_SPIN_CPU, (120, 468, 328, 20));
    button("Optimise timing", ID_OPTIMISE, (120, 492, 120, 26));

    control(
        h,
        w!("BUTTON"),
        "Save",
        tab | BS_DEFPUSHBUTTON,
        ID_SAVE,
        (268, 534, 86, 28),
    );
    control(
        h,
        w!("BUTTON"),
        "Start ffb360 with Windows",
        tab | BS_AUTOCHECKBOX,
        ID_STARTUP,
        (12, 538, 240, 20),
    );
    button("Cancel", ID_CANCEL, (362, 534, 86, 28));

    send(h, ID_STRENGTH, TBM_SETRANGE, 1, STRENGTH_MAX as isize);
    send(h, ID_LIMIT, TBM_SETRANGE, 1, 100);
    send(
        h,
        ID_SPIN,
        TBM_SETRANGE,
        1,
        (timing::DEFAULT_SPIN_US as i32 / SPIN_STEP_US) as isize,
    );
    for p in profiles::PRESETS {
        add_string(h, ID_MODEL, p.model);
    }
    add_string(h, ID_MODEL, profiles::OTHER);
}

fn item(h: HWND, id: i32) -> HWND {
    // SAFETY: h is our window; a missing id yields a null HWND.
    unsafe { GetDlgItem(Some(h), id) }.unwrap_or_default()
}

fn send(h: HWND, id: i32, msg: u32, wp: usize, lp: isize) -> isize {
    // SAFETY: a message to one of our child controls.
    unsafe { SendMessageW(item(h, id), msg, Some(WPARAM(wp)), Some(LPARAM(lp))) }.0
}

fn add_string(h: HWND, id: i32, text: &str) {
    let s = HSTRING::from(text);
    send(h, id, CB_ADDSTRING, 0, s.as_ptr() as isize);
}

fn set_text(h: HWND, id: i32, text: &str) {
    // SAFETY: a child control of our window.
    let _ = unsafe { SetWindowTextW(item(h, id), &HSTRING::from(text)) };
}

fn text(h: HWND, id: i32) -> String {
    let mut buf = [0u16; 64];
    // SAFETY: buf is valid for its length.
    let n = unsafe { GetWindowTextW(item(h, id), &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn enable(h: HWND, id: i32, on: bool) {
    // SAFETY: a child control of our window.
    let _ = unsafe { EnableWindow(item(h, id), on) };
}

fn slider_pos(h: HWND, id: i32) -> i32 {
    send(h, id, TBM_GETPOS, 0, 0) as i32
}

fn set_slider(h: HWND, id: i32, pos: i32) {
    send(h, id, TBM_SETPOS, 1, pos as isize);
}

fn with<R>(f: impl FnOnce(&mut Setup) -> R) -> Option<R> {
    SETUP.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f)))
}

/// Reload the attached wheels and select the active one, or the first.
fn refresh_wheels() {
    with(|s| {
        let h = s.hwnd;
        let (config, _) = s.shared.config();
        s.devices = DinputOutput::list().unwrap_or_default();
        profiles::real_first(&mut s.devices);
        send(h, ID_WHEEL, CB_RESETCONTENT, 0, 0);
        for d in &s.devices {
            let done = if config.profile(d).is_some() {
                ""
            } else {
                "  (new)"
            };
            add_string(
                h,
                ID_WHEEL,
                &format!("{} [{}]{done}", d.name, profiles::key(d)),
            );
        }
        let none = s.devices.is_empty();
        if none {
            add_string(
                h,
                ID_WHEEL,
                "No force feedback wheel found: plug it in, then Refresh",
            );
        }
        send(h, ID_WHEEL, CB_SETCURSEL, 0, 0);
        for id in [
            ID_MODEL, ID_PEAK, ID_IRACING, ID_AUTO, ID_PARKED, ID_ADJUST, ID_INVERT, ID_FIRST,
            ID_TEST, ID_SAVE,
        ] {
            enable(h, id, !none);
        }
        if none {
            enable(h, ID_STRENGTH, false);
            enable(h, ID_LIMIT, false);
        }
        set_slider(h, ID_SPIN, config.spin_us as i32 / SPIN_STEP_US);
        // Ticked by default on first setup; afterwards it shows the truth.
        let start = startup::current().is_some() || config.wheels.is_empty();
        send(h, ID_STARTUP, BM_SETCHECK, usize::from(start), 0);
    });
    load_profile();
    update_labels();
}

fn selected(s: &Setup) -> Option<DeviceInfo> {
    let i = send(s.hwnd, ID_WHEEL, CB_GETCURSEL, 0, 0);
    usize::try_from(i)
        .ok()
        .and_then(|i| s.devices.get(i).cloned())
}

/// Show the selected wheel's profile, or a pass-through profile if new.
fn load_profile() {
    with(|s| {
        let h = s.hwnd;
        let Some(d) = selected(s) else {
            set_text(h, ID_NOTE, "");
            set_text(h, ID_INI, "");
            enable(h, ID_FIX, false);
            return;
        };
        let (config, _) = s.shared.config();
        let is_new = config.profile(&d).is_none();
        let p = config
            .profile(&d)
            .cloned()
            .unwrap_or_else(|| Profile::new_for(&d));
        let model = profiles::PRESETS
            .iter()
            .position(|m| m.model == p.model)
            .unwrap_or(profiles::PRESETS.len());
        send(h, ID_MODEL, CB_SETCURSEL, model, 0);
        set_text(h, ID_PEAK, &format!("{}", p.max_torque_nm));
        enable(h, ID_PEAK, profiles::preset(&p.model).is_none());
        set_text(h, ID_IRACING, &format!("{}", p.iracing_nm));
        send(h, ID_AUTO, BM_SETCHECK, usize::from(p.auto_strength), 0);
        send(
            h,
            ID_PARKED,
            BM_SETCHECK,
            usize::from(p.reduce_when_parked),
            0,
        );
        s.kept = (
            (p.gain * 100.0).round() as i32,
            (p.max_output * 100.0).round() as i32,
        );
        s.tested = false;
        send(h, ID_ADJUST, BM_SETCHECK, usize::from(p.adjusting()), 0);
        show_adjust(s);
        send(h, ID_INVERT, BM_SETCHECK, usize::from(p.invert), 0);
        send(h, ID_FIRST, BM_SETCHECK, usize::from(p.first_drive), 0);

        let mut note = Vec::new();
        if let Some(brand) = profiles::native_360_brand(&d) {
            note.push(format!(
                "{brand} bases already get 360 Hz in iRacing natively, so ffb360 adds little. You can still use it."
            ));
        }
        if is_new {
            note.push(
                "New wheel: press Test, then drive slowly at 25% first-drive strength. \
                 Untick it once the wheel pulls back towards the centre."
                    .into(),
            );
        }
        note.push(match *s.shared.strength.lock().unwrap() {
            Some((nm, true)) => format!("iRacing reports Strength {nm:.1} N·m: ffb360 is following it."),
            _ => "Strength: if iRacing doesn't report it, ffb360 uses the N·m above (the figure beside Strength in iRacing).".into(),
        });
        if std::env::current_exe().is_ok_and(|exe| startup::in_temp(&exe, &std::env::temp_dir())) {
            note.push(format!("{}.", startup::IN_TEMP));
        }
        if crate::pithouse::running() {
            note.push(format!("{}.", crate::pithouse::WARNING));
        }
        note.push(
            "In iRacing untick \"Enable force feedback\", and fully exit Pit House (tray icon too) while driving."
                .into(),
        );
        set_text(h, ID_NOTE, &note.join("\n"));

        s.ini_issues.clear();
        let ini_text = match winutil::app_ini().map(|p| (std::fs::read_to_string(&p), p)) {
            None => "Documents folder not found.".to_string(),
            Some((Err(_), _)) => "app.ini not found (has iRacing run on this PC yet?)".to_string(),
            Some((Ok(ini), _)) => {
                s.ini_issues = appini::check(&ini, &d);
                match s.ini_issues.first() {
                    Some(i) => i.summary(),
                    None => "app.ini settings OK.".to_string(),
                }
            }
        };
        set_text(h, ID_INI, &ini_text);
        enable(h, ID_FIX, !s.ini_issues.is_empty());
    });
    update_labels();
}

fn adjusting(h: HWND) -> bool {
    send(h, ID_ADJUST, BM_GETCHECK, 0, 0) == 1
}

/// Pass-through shows 100%/100% greyed out; adjusting restores the
/// wheel's own strength and limit.
fn show_adjust(s: &Setup) {
    let h = s.hwnd;
    let on = adjusting(h);
    let (strength, limit) = if on { s.kept } else { (100, 100) };
    set_slider(h, ID_STRENGTH, strength);
    set_slider(h, ID_LIMIT, limit);
    enable(h, ID_STRENGTH, on);
    enable(h, ID_LIMIT, on);
}

fn on_adjust() {
    with(|s| show_adjust(s));
    update_labels();
}

fn update_labels() {
    with(|s| {
        let h = s.hwnd;
        set_text(
            h,
            ID_STRENGTH_LBL,
            &format!("{}%", slider_pos(h, ID_STRENGTH)),
        );
        set_text(h, ID_LIMIT_LBL, &format!("{}%", slider_pos(h, ID_LIMIT)));
        let spin = slider_pos(h, ID_SPIN) as u64 * SPIN_STEP_US as u64;
        set_text(h, ID_SPIN_LBL, &format!("{spin} µs"));
        set_text(h, ID_SPIN_CPU, &timing::describe(spin));
    });
}

fn on_model_change() {
    with(|s| {
        let h = s.hwnd;
        let i = send(h, ID_MODEL, CB_GETCURSEL, 0, 0);
        match usize::try_from(i)
            .ok()
            .and_then(|i| profiles::PRESETS.get(i))
        {
            Some(p) => {
                set_text(h, ID_PEAK, &format!("{}", p.peak_nm));
                enable(h, ID_PEAK, false);
            }
            None => enable(h, ID_PEAK, true),
        }
    });
}

/// The profile as shown in the window.
fn read_profile(s: &Setup, d: &DeviceInfo) -> Result<Profile, String> {
    let h = s.hwnd;
    let i = send(h, ID_MODEL, CB_GETCURSEL, 0, 0);
    let model = usize::try_from(i)
        .ok()
        .and_then(|i| profiles::PRESETS.get(i))
        .map_or(profiles::OTHER, |p| p.model);
    let peak: f32 = text(h, ID_PEAK)
        .trim()
        .replace(',', ".")
        .parse()
        .map_err(|_| "Enter the base's peak torque in N·m, e.g. 12".to_string())?;
    if !(0.5..=100.0).contains(&peak) {
        return Err("Peak torque should be between 0.5 and 100 N·m".into());
    }
    let iracing_nm: f32 = text(h, ID_IRACING)
        .trim()
        .replace(',', ".")
        .parse()
        .map_err(|_| {
            "Enter iRacing's Strength in N·m, e.g. 39.6 (Options > Controls > \
             Wheel force feedback)"
                .to_string()
        })?;
    if !(1.0..=200.0).contains(&iracing_nm) {
        return Err("iRacing strength should be between 1 and 200 N·m".into());
    }
    Ok(Profile {
        name: d.name.clone(),
        model: model.into(),
        max_torque_nm: peak,
        iracing_nm,
        auto_strength: send(h, ID_AUTO, BM_GETCHECK, 0, 0) == 1,
        reduce_when_parked: send(h, ID_PARKED, BM_GETCHECK, 0, 0) == 1,
        adjust: Some(adjusting(h)),
        gain: s.kept.0 as f32 / 100.0,
        max_output: s.kept.1 as f32 / 100.0,
        invert: send(h, ID_INVERT, BM_GETCHECK, 0, 0) == 1,
        first_drive: send(h, ID_FIRST, BM_GETCHECK, 0, 0) == 1,
        test_version: crate::config::TEST_VERSION,
    })
}

fn on_save() {
    let untested_new = with(|s| {
        let (config, _) = s.shared.config();
        !s.tested && selected(s).is_some_and(|d| config.profile(&d).is_none())
    });
    if untested_new == Some(true)
        && !winutil::ask(
            hwnd(),
            "You haven't pressed Test yet. If the direction is wrong the wheel \
             will push away from centre on track.\n\nSave anyway?",
        )
    {
        return;
    }
    let result = with(|s| {
        let d = selected(s).ok_or("No wheel selected")?;
        let p = read_profile(s, &d)?;
        let (mut config, _) = s.shared.config();
        config.wheels.insert(profiles::key(&d), p.clone());
        config.spin_us = slider_pos(s.hwnd, ID_SPIN) as u64 * SPIN_STEP_US as u64;
        config.save(&s.config_path)?;
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        if startup::in_temp(&exe, &std::env::temp_dir()) {
            // Windows clears this folder: don't start from it at sign-in.
        } else if send(s.hwnd, ID_STARTUP, BM_GETCHECK, 0, 0) == 1 {
            startup::enable(&exe)?;
        } else {
            startup::disable()?;
        }
        s.shared.set_config(config);
        s.shared.needs_setup.store(false, Ordering::SeqCst);
        log::info!(
            "saved profile for {} [{}]: {}",
            d.name,
            profiles::key(&d),
            p.describe()
        );
        Ok::<HWND, String>(s.hwnd)
    });
    match result {
        Some(Ok(h)) => {
            // SAFETY: our live window.
            let _ = unsafe { DestroyWindow(h) };
        }
        Some(Err(e)) => winutil::info(hwnd(), &e),
        None => {}
    }
}

fn on_fix() {
    let Some((h, issues)) = with(|s| (s.hwnd, s.ini_issues.clone())) else {
        return;
    };
    if issues.is_empty() {
        return;
    }
    if irsdk::Connection::open().is_ok() {
        winutil::info(
            Some(h),
            "Close iRacing first: it rewrites app.ini when it exits.",
        );
        return;
    }
    let Some(path) = winutil::app_ini() else {
        return;
    };
    let changes: Vec<String> = issues
        .iter()
        .map(|i| format!("{} = {}", i.key, i.want))
        .collect();
    let ask = format!(
        "Change {} in app.ini?\n\nA backup copy is saved next to it first.",
        changes.join(", ")
    );
    if !winutil::ask(Some(h), &ask) {
        return;
    }
    match appini::apply_fix(&path, &issues, &winutil::stamp()) {
        Ok(backup) => {
            log::info!(
                "fixed app.ini ({}); backup at {}",
                changes.join(", "),
                backup.display()
            );
            winutil::info(
                Some(h),
                &format!("Done. Backup saved as\n{}", backup.display()),
            );
        }
        Err(e) => winutil::info(Some(h), &e),
    }
    load_profile();
}

fn on_test() {
    let Some(job) = with(|s| {
        let d = selected(s)?;
        let p = read_profile(s, &d).ok()?;
        Some((s.hwnd, s.shared.clone(), d, p))
    }) else {
        return;
    };
    let Some((h, shared, d, p)) = job else { return };
    enable(h, ID_TEST, false);
    set_text(
        h,
        ID_TEST_LBL,
        "Pulsing: the wheel should turn left, then right...",
    );
    let target = h.0 as usize;
    let _ = std::thread::Builder::new()
        .name("test".into())
        .spawn(move || {
            let msg = pulse(&shared, &d, &p);
            *TEST_RESULT.lock().unwrap() = Some(msg);
            // SAFETY: posting to a window handle; harmless if it has closed.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(target as *mut _)),
                    WM_TEST_DONE,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        });
}

/// TR4: a gentle left-then-right pulse, 0.5 s each, then zero.
fn pulse(shared: &Shared, d: &DeviceInfo, p: &Profile) -> String {
    // Wait for the output thread to release the wheel.
    let end = Instant::now() + Duration::from_secs(2);
    while shared.wheel_held.load(Ordering::SeqCst) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    let mut out = DinputOutput::new(&profiles::key(d));
    if let Err(e) = out.start() {
        return format!(
            "Test failed: {e}. Is another app (Pit House, iRacing FFB) holding the wheel?"
        );
    }
    // Same Scaling type as streaming, so Invert is honoured identically,
    // but a fixed gentle output whatever the strength settings.
    let scaling = output::Scaling {
        gain: 1.0,
        max_torque_nm: 1.0,
        invert: p.invert,
        max_output: profiles::PULSE_PEAK,
    };
    // In iRacing a positive SteeringWheelTorque_ST turns the wheel left
    // (anticlockwise), so the pulse starts positive. Up to 0.3.0-beta.4
    // this was backwards, which led to Invert being set wrong.
    let start = Instant::now();
    let mut ok = true;
    while ok && start.elapsed() < profiles::PULSE_LEN {
        ok = out
            .set(scaling.apply(profiles::pulse_at(start.elapsed())))
            .is_ok();
        std::thread::sleep(Duration::from_millis(10));
    }
    out.zero();
    if ok {
        "Done. If it turned right first, tick Invert direction and test again.".into()
    } else {
        "Test failed: the wheel stopped responding.".into()
    }
}

fn on_optimise() {
    let Some(h) = hwnd() else { return };
    enable(h, ID_OPTIMISE, false);
    set_text(h, ID_SPIN_CPU, "Measuring timing (about 5 seconds)...");
    let target = h.0 as usize;
    let _ = std::thread::Builder::new()
        .name("optimise".into())
        .spawn(move || {
            *OPTIMISE_RESULT.lock().unwrap() = Some(timing::run());
            // SAFETY: posting to a window handle; harmless if it has closed.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(target as *mut _)),
                    WM_OPTIMISE_DONE,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        });
}

fn on_optimise_done(h: HWND) {
    enable(h, ID_OPTIMISE, true);
    let result = OPTIMISE_RESULT.lock().unwrap().take();
    let trials = match result {
        Some(Ok(t)) => t,
        Some(Err(e)) => {
            update_labels();
            return winutil::info(Some(h), &format!("Timing test failed: {e}"));
        }
        None => return,
    };
    let best = timing::choose(&trials);
    set_slider(h, ID_SPIN, best.spin_us as i32 / SPIN_STEP_US);
    update_labels();
    let (_, total) = timing::cpu_estimate(best.spin_us, timing::cores());
    let msg = if best.spin_us < timing::DEFAULT_SPIN_US {
        format!(
            "Timing optimised: {} µs gives the same timing as {} µs on this PC (99% of samples within {:.2} ms), \
             using about {total:.1}% CPU in Task Manager while driving.\n\n\
             You can raise Timing precision up to {} µs as long as you notice no performance issues.\n\n\
             Click Save to keep it.",
            best.spin_us,
            timing::DEFAULT_SPIN_US,
            best.p99_ms,
            timing::DEFAULT_SPIN_US
        )
    } else {
        format!(
            "This PC needs the full {} µs for accurate timing (99% of samples within {:.2} ms). \
             That uses about {total:.1}% CPU in Task Manager while driving, still far less than Pit House.\n\n\
             Click Save to keep it.",
            best.spin_us, best.p99_ms
        )
    };
    winutil::info(Some(h), &msg);
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let id = (wp.0 & 0xFFFF) as i32;
            let code = ((wp.0 >> 16) & 0xFFFF) as u32;
            match (id, code) {
                (ID_SAVE, _) => on_save(),
                (ID_CANCEL, _) => {
                    // SAFETY: our live window.
                    let _ = unsafe { DestroyWindow(h) };
                }
                (ID_REFRESH, _) => refresh_wheels(),
                (ID_WHEEL, CBN_SELCHANGE) => load_profile(),
                (ID_MODEL, CBN_SELCHANGE) => on_model_change(),
                (ID_FIX, _) => on_fix(),
                (ID_ADJUST, _) => on_adjust(),
                (ID_TEST, _) => on_test(),
                (ID_OPTIMISE, _) => on_optimise(),
                _ => {}
            }
            LRESULT(0)
        }
        WM_HSCROLL => {
            with(|s| {
                if adjusting(s.hwnd) {
                    s.kept = (
                        slider_pos(s.hwnd, ID_STRENGTH),
                        slider_pos(s.hwnd, ID_LIMIT),
                    );
                }
            });
            update_labels();
            LRESULT(0)
        }
        WM_TEST_DONE => {
            enable(h, ID_TEST, true);
            if let Some(m) = TEST_RESULT.lock().unwrap().take() {
                if m.starts_with("Done") {
                    with(|s| s.tested = true);
                }
                set_text(h, ID_TEST_LBL, &m);
            }
            LRESULT(0)
        }
        WM_OPTIMISE_DONE => {
            on_optimise_done(h);
            LRESULT(0)
        }
        WM_CLOSE => {
            // SAFETY: our live window.
            let _ = unsafe { DestroyWindow(h) };
            LRESULT(0)
        }
        WM_DESTROY => {
            SETUP.with(|s| {
                if let Ok(mut s) = s.try_borrow_mut() {
                    if let Some(s) = s.take() {
                        s.shared.hold_off.store(false, Ordering::SeqCst);
                    }
                }
            });
            LRESULT(0)
        }
        // SAFETY: default handling for everything else.
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}
