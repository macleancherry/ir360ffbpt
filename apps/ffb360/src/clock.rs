//! Monotonic time as a Duration since process start. `Instant` is backed by
//! QueryPerformanceCounter on Windows.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

static EPOCH: OnceLock<Instant> = OnceLock::new();

pub fn now() -> Duration {
    EPOCH.get_or_init(Instant::now).elapsed()
}
