//! State shared between the reader, output and tray threads.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::config::Config;

#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    WaitingForIracing,
    Connected,
    Streaming,
    Error(String),
}

impl Status {
    pub fn label(&self) -> &str {
        match self {
            Status::WaitingForIracing => "Waiting for iRacing",
            Status::Connected => "Connected (idle)",
            Status::Streaming => "Streaming",
            Status::Error(_) => "Error",
        }
    }
}

#[derive(Default)]
pub struct Shared {
    pub quit: AtomicBool,
    /// iRacing has a session with torque data.
    pub iracing: AtomicBool,
    pub streaming: AtomicBool,
    /// The output thread has exited and zeroed the wheel.
    pub output_done: AtomicBool,
    pub missed_ticks: AtomicU64,
    /// Output rate from the last stats window, in centi-Hz.
    rate_centihz: AtomicU64,
    error: Mutex<Option<String>>,
    pub last_error: Mutex<Option<String>>,
    config: Mutex<Config>,
    config_gen: AtomicU64,
}

impl Shared {
    pub fn new(config: Config) -> Shared {
        Shared {
            config: Mutex::new(config),
            ..Shared::default()
        }
    }

    pub fn quitting(&self) -> bool {
        self.quit.load(Ordering::SeqCst)
    }

    pub fn request_quit(&self) {
        self.quit.store(true, Ordering::SeqCst);
    }

    pub fn status(&self) -> Status {
        if let Some(e) = self.error.lock().unwrap().clone() {
            return Status::Error(e);
        }
        if self.streaming.load(Ordering::Relaxed) {
            Status::Streaming
        } else if self.iracing.load(Ordering::Relaxed) {
            Status::Connected
        } else {
            Status::WaitingForIracing
        }
    }

    /// Set or clear the current error; the last one is kept for the tooltip.
    pub fn set_error(&self, e: Option<String>) {
        if let Some(msg) = &e {
            *self.last_error.lock().unwrap() = Some(msg.clone());
        }
        *self.error.lock().unwrap() = e;
    }

    pub fn set_rate(&self, hz: f64) {
        self.rate_centihz
            .store((hz * 100.0).round() as u64, Ordering::Relaxed);
    }

    pub fn rate(&self) -> f64 {
        self.rate_centihz.load(Ordering::Relaxed) as f64 / 100.0
    }

    pub fn config(&self) -> (Config, u64) {
        let c = self.config.lock().unwrap().clone();
        (c, self.config_gen.load(Ordering::SeqCst))
    }

    pub fn config_gen(&self) -> u64 {
        self.config_gen.load(Ordering::SeqCst)
    }

    pub fn set_config(&self, c: Config) {
        *self.config.lock().unwrap() = c;
        self.config_gen.fetch_add(1, Ordering::SeqCst);
    }

    /// Tray tooltip: version, state, rate while streaming, last error.
    pub fn tooltip(&self, version: &str) -> String {
        let status = self.status();
        let mut t = format!("ffb360 v{version}\n{}", status.label());
        if status == Status::Streaming {
            t += &format!(" at {:.0} Hz", self.rate());
        }
        if let Some(e) = self.last_error.lock().unwrap().as_ref() {
            t += &format!("\nLast error: {e}");
        }
        // Tray tooltips hold 127 UTF-16 units.
        t.chars().take(127).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_precedence() {
        let s = Shared::default();
        assert_eq!(s.status(), Status::WaitingForIracing);
        s.iracing.store(true, Ordering::Relaxed);
        assert_eq!(s.status(), Status::Connected);
        s.streaming.store(true, Ordering::Relaxed);
        assert_eq!(s.status(), Status::Streaming);
        s.set_error(Some("wheel lost".into()));
        assert_eq!(s.status(), Status::Error("wheel lost".into()));
        s.set_error(None);
        assert_eq!(s.status(), Status::Streaming);
    }

    #[test]
    fn tooltip_shows_rate_and_last_error() {
        let s = Shared::default();
        assert_eq!(s.tooltip("0.1.0"), "ffb360 v0.1.0\nWaiting for iRacing");
        s.streaming.store(true, Ordering::Relaxed);
        s.set_rate(359.6);
        assert_eq!(s.tooltip("0.1.0"), "ffb360 v0.1.0\nStreaming at 360 Hz");
        s.set_error(Some("wheel lost".into()));
        s.set_error(None);
        assert!(s.tooltip("0.1.0").ends_with("\nLast error: wheel lost"));
        s.set_error(Some("x".repeat(300)));
        assert_eq!(s.tooltip("0.1.0").chars().count(), 127);
    }

    #[test]
    fn config_generation_bumps() {
        let s = Shared::new(Config::default());
        let (_, g0) = s.config();
        s.set_config(Config {
            gain: 0.5,
            ..Config::default()
        });
        let (c, g1) = s.config();
        assert_eq!((c.gain, g1), (0.5, g0 + 1));
    }
}
