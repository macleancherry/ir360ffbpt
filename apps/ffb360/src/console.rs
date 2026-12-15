//! Console attach for CLI modes and Ctrl+C / window-close handling.

use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{FALSE, TRUE};
use windows::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AllocConsole, AttachConsole, CTRL_BREAK_EVENT, CTRL_C_EVENT,
    SetConsoleCtrlHandler,
};
use windows::core::BOOL;

use crate::shared::Shared;

static SHARED: OnceLock<Arc<Shared>> = OnceLock::new();

/// Use the terminal we were started from, or open a new console window.
pub fn attach_or_alloc() {
    // SAFETY: plain console API calls with no pointers.
    unsafe {
        if AttachConsole(ATTACH_PARENT_PROCESS).is_err() {
            let _ = AllocConsole();
        }
    }
}

/// Ctrl+C, Ctrl+Break, closing the console, logoff or shutdown: quit and
/// wait (up to 1 s) for the output thread to zero the wheel.
pub fn quit_on_ctrl(shared: Arc<Shared>) {
    let _ = SHARED.set(shared);
    // SAFETY: the handler is a plain function valid for the process lifetime.
    let _ = unsafe { SetConsoleCtrlHandler(Some(handler), true) };
}

unsafe extern "system" fn handler(event: u32) -> BOOL {
    let Some(shared) = SHARED.get() else {
        return FALSE;
    };
    shared.request_quit();
    if event == CTRL_C_EVENT || event == CTRL_BREAK_EVENT {
        return TRUE; // main loop shuts down normally
    }
    // Close/logoff/shutdown: Windows ends the process when we return.
    let end = Instant::now() + Duration::from_secs(1);
    while !shared.output_done.load(Ordering::SeqCst) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
    }
    TRUE
}
