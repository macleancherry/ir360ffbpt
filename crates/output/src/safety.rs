//! Zero force on panic.
//!
//! The release build uses `panic = "abort"`, so nothing unwinds and no
//! `Drop` runs. Instead the panic hook zeroes the wheel before the process
//! dies:
//! - If the panic is on the output thread, the hook calls that thread's
//!   emergency closure directly (registered by [`crate::Stream::start`]).
//! - Otherwise it raises a flag and waits briefly for the output thread,
//!   which checks the flag on every poll, to zero and acknowledge.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// How long a panicking thread waits for the output thread to zero.
pub const PANIC_WAIT: Duration = Duration::from_millis(50);

pub struct Safety {
    panicked: AtomicBool,
    acked: AtomicBool,
}

/// The process-wide flag used by the app and its panic hook.
pub static GLOBAL: Safety = Safety::new();

thread_local! {
    static EMERGENCY: RefCell<Option<Box<dyn Fn()>>> = const { RefCell::new(None) };
}

impl Safety {
    pub const fn new() -> Safety {
        Safety {
            panicked: AtomicBool::new(false),
            acked: AtomicBool::new(false),
        }
    }

    pub fn panicking(&self) -> bool {
        self.panicked.load(Ordering::SeqCst)
    }

    /// The output thread has zeroed the wheel after a panic.
    pub fn ack(&self) {
        self.acked.store(true, Ordering::SeqCst);
    }

    pub fn acked(&self) -> bool {
        self.acked.load(Ordering::SeqCst)
    }

    /// What the panic hook does: zero here if this is the output thread,
    /// else flag it and wait up to `wait` for the output thread to zero.
    pub fn trigger(&self, wait: Duration) {
        self.panicked.store(true, Ordering::SeqCst);
        if run_thread_emergency() {
            self.ack();
            return;
        }
        let end = Instant::now() + wait;
        while !self.acked() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

impl Default for Safety {
    fn default() -> Self {
        Safety::new()
    }
}

/// Register (or clear) the closure that zeroes the wheel from this thread.
pub fn set_thread_emergency(f: Option<Box<dyn Fn()>>) {
    let _ = EMERGENCY.try_with(|e| {
        if let Ok(mut e) = e.try_borrow_mut() {
            *e = f;
        }
    });
}

/// Run this thread's emergency closure. False if there is none.
fn run_thread_emergency() -> bool {
    EMERGENCY
        .try_with(|e| match e.try_borrow() {
            Ok(e) => e.as_ref().map(|f| f()).is_some(),
            Err(_) => false,
        })
        .unwrap_or(false)
}

/// Zero the wheel on any panic, then run the previous hook (which logs).
pub fn install_panic_hook(safety: &'static Safety) {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        safety.trigger(PANIC_WAIT);
        prev(info);
    }));
}
