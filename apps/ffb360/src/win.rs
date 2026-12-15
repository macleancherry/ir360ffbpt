//! Small Win32 wrappers for the app threads.

use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{
    AvSetMmThreadCharacteristicsW, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateEventW,
    CreateWaitableTimerExW, GetCurrentProcess, GetCurrentThread, GetProcessTimes, INFINITE,
    SetEvent, SetThreadPriority, SetWaitableTimer, THREAD_PRIORITY_TIME_CRITICAL, TIMER_ALL_ACCESS,
    WaitForMultipleObjects,
};
use windows::core::w;

/// An owned auto-reset event.
pub struct Event(HANDLE);

// SAFETY: event handles may be used from any thread.
unsafe impl Send for Event {}
// SAFETY: SetEvent and waits are thread-safe.
unsafe impl Sync for Event {}

impl Event {
    pub fn new() -> windows::core::Result<Event> {
        // SAFETY: unnamed auto-reset event, default security.
        unsafe { CreateEventW(None, false, false, None) }.map(Event)
    }

    pub fn set(&self) {
        // SAFETY: self.0 is a live event handle.
        let _ = unsafe { SetEvent(self.0) };
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: closed exactly once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// A waitable timer, high resolution where Windows supports it.
pub struct Timer {
    handle: HANDLE,
    pub high_resolution: bool,
}

impl Timer {
    pub fn new() -> windows::core::Result<Timer> {
        // SAFETY: unnamed timer; the high-resolution flag needs Windows 10 1803+.
        let hi = unsafe {
            CreateWaitableTimerExW(
                None,
                None,
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ALL_ACCESS.0,
            )
        };
        match hi {
            Ok(handle) => Ok(Timer {
                handle,
                high_resolution: true,
            }),
            // SAFETY: as above, without the flag.
            Err(_) => {
                unsafe { CreateWaitableTimerExW(None, None, 0, TIMER_ALL_ACCESS.0) }.map(|handle| {
                    Timer {
                        handle,
                        high_resolution: false,
                    }
                })
            }
        }
    }

    /// Wait until `after` elapses or `event` is set. True if the event woke us.
    pub fn wait(&self, after: Duration, event: &Event) -> bool {
        // Negative due time is relative, in 100 ns units.
        let due = -i64::try_from(after.as_nanos() / 100)
            .unwrap_or(i64::MAX)
            .max(1);
        // SAFETY: the handle is a live timer; `due` outlives the call.
        if unsafe { SetWaitableTimer(self.handle, &due, 0, None, None, false) }.is_err() {
            std::thread::sleep(after);
            return false;
        }
        // SAFETY: both handles are live for the duration of the wait.
        let r = unsafe { WaitForMultipleObjects(&[self.handle, event.0], false, INFINITE) };
        r.0 == WAIT_OBJECT_0.0 + 1
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        // SAFETY: closed exactly once.
        let _ = unsafe { CloseHandle(self.handle) };
    }
}

/// MMCSS "Games" plus time-critical priority for the calling thread.
pub fn boost_current_thread() -> Result<(), String> {
    let mut task = 0u32;
    // SAFETY: the task name is a static wide string; `task` is a valid out.
    let mmcss = unsafe { AvSetMmThreadCharacteristicsW(w!("Games"), &mut task) };
    // SAFETY: pseudo-handle for this thread.
    let prio = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) };
    match (mmcss, prio) {
        (Ok(_), Ok(())) => Ok(()),
        (m, p) => Err(format!(
            "thread boost incomplete (MMCSS: {}, priority: {})",
            m.map(|_| "ok".to_string()).unwrap_or_else(|e| e.message()),
            p.map(|_| "ok".to_string()).unwrap_or_else(|e| e.message())
        )),
    }
}

/// Total user + kernel CPU time used by this process.
pub fn process_cpu_time() -> Duration {
    let (mut c, mut e, mut k, mut u) = Default::default();
    // SAFETY: pseudo-handle for this process; all outs are valid FILETIMEs.
    if unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u) }.is_err() {
        return Duration::ZERO;
    }
    let ft = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
    Duration::from_nanos((ft(k) + ft(u)) * 100)
}

/// Handle any window messages queued for this thread. DirectInput's hidden
/// cooperative-level window lives on the output thread; keeping its queue
/// empty stops Windows treating it as not responding.
pub fn pump_messages() {
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage,
    };
    let mut msg = MSG::default();
    // SAFETY: standard non-blocking message pump on the calling thread.
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
