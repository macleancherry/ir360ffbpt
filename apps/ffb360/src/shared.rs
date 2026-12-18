//! State shared between the reader, output, tray and setup threads.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use output::DeviceInfo;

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
    /// An attached wheel has no profile: the setup window should open.
    pub needs_setup: AtomicBool,
    /// The setup window is open: release the wheel so Test can use it.
    pub hold_off: AtomicBool,
    /// The output thread currently has the wheel acquired.
    pub wheel_held: AtomicBool,
    /// MOZA Pit House is running.
    pub pit_house: AtomicBool,
    pub missed_ticks: AtomicU64,
    rate_centihz: AtomicU64,
    /// Process CPU as Task Manager shows it (share of all cores), ×100.
    cpu_centipct: AtomicU64,
    /// Share of samples at the output ceiling, ×10000 plus one; 0 for none.
    clip: AtomicU64,
    error: Mutex<Option<String>>,
    pub last_error: Mutex<Option<String>>,
    /// The wheel in use and its safety limit.
    pub active: Mutex<Option<(DeviceInfo, f32)>>,
    /// iRacing Strength in use (N·m) and whether it came from telemetry.
    pub strength: Mutex<Option<(f32, bool)>>,
    /// app.ini problem found at start (TR5).
    pub setup_issue: Mutex<Option<String>>,
    /// Newer release tag, if the update check found one (TR7).
    pub update: Mutex<Option<String>>,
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

    pub fn set_cpu(&self, task_manager_pct: f64) {
        self.cpu_centipct
            .store((task_manager_pct * 100.0).round() as u64, Ordering::Relaxed);
    }

    pub fn set_clipping(&self, share: Option<f32>) {
        let v = share.map_or(0, |s| (s.clamp(0.0, 1.0) * 10000.0).round() as u64 + 1);
        self.clip.store(v, Ordering::Relaxed);
    }

    /// Share of samples clipped in the last stats window.
    pub fn clipping(&self) -> Option<f32> {
        match self.clip.load(Ordering::Relaxed) {
            0 => None,
            v => Some((v - 1) as f32 / 10000.0),
        }
    }

    pub fn cpu(&self) -> f64 {
        self.cpu_centipct.load(Ordering::Relaxed) as f64 / 100.0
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

    /// Tray tooltip, most important first, cut to the 127-character limit.
    pub fn tooltip(&self, version: &str) -> String {
        let status = self.status();
        let mut lines = vec![format!("ffb360 v{version}")];
        lines.push(match &status {
            Status::Streaming => {
                let clip = self
                    .clipping()
                    .map_or(String::new(), |c| format!(", clipping {:.0}%", c * 100.0));
                format!(
                    "Streaming at {:.0} Hz, CPU {:.1}%{clip}",
                    self.rate(),
                    self.cpu()
                )
            }
            Status::Error(e) => format!("Error: {e}"),
            s => s.label().to_string(),
        });
        if self.needs_setup.load(Ordering::Relaxed) {
            lines.push("Wheel not set up: right-click > Set up wheel".into());
        }
        if self.pit_house.load(Ordering::Relaxed) {
            lines.push(crate::pithouse::WARNING.into());
        }
        if let Some(issue) = self.setup_issue.lock().unwrap().as_ref() {
            lines.push(issue.clone());
        }
        if let Some((_, limit)) = self.active.lock().unwrap().as_ref() {
            if *limit < 1.0 {
                lines.push(format!("Output limited to {:.0}%", limit * 100.0));
            }
        }
        if let Some((nm, live)) = *self.strength.lock().unwrap() {
            let from = if live { "from iRacing" } else { "from setup" };
            lines.push(format!("Strength {nm:.1} N·m {from}"));
        }
        if let Some(tag) = self.update.lock().unwrap().as_ref() {
            lines.push(format!("Update available: {tag}"));
        }
        if !matches!(status, Status::Error(_)) {
            if let Some(e) = self.last_error.lock().unwrap().as_ref() {
                lines.push(format!("Last error: {e}"));
            }
        }
        lines.join("\n").chars().take(127).collect()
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
    fn tooltip_lines() {
        let s = Shared::default();
        assert_eq!(s.tooltip("0.3.0"), "ffb360 v0.3.0\nWaiting for iRacing");
        s.streaming.store(true, Ordering::Relaxed);
        s.set_rate(359.6);
        s.set_cpu(0.43);
        let d = DeviceInfo {
            name: "R12".into(),
            vid: 1,
            pid: 2,
        };
        *s.active.lock().unwrap() = Some((d, 0.25));
        *s.update.lock().unwrap() = Some("v0.3.1".into());
        assert_eq!(
            s.tooltip("0.3.0"),
            "ffb360 v0.3.0\nStreaming at 360 Hz, CPU 0.4%\nOutput limited to 25%\nUpdate available: v0.3.1"
        );
        s.set_clipping(Some(0.034));
        assert!(s.tooltip("0.3.0").contains("CPU 0.4%, clipping 3%\n"));
        s.set_clipping(Some(0.0));
        assert_eq!(s.clipping(), Some(0.0));
        s.set_clipping(None);
        assert_eq!(s.clipping(), None);
        s.set_error(Some("x".repeat(300)));
        assert_eq!(s.tooltip("0.3.0").chars().count(), 127);
    }

    #[test]
    fn config_generation_bumps() {
        let s = Shared::new(Config::default());
        let (_, g0) = s.config();
        let mut c = Config::default();
        c.spin_us = 0;
        s.set_config(c);
        let (c, g1) = s.config();
        assert_eq!((c.spin_us, g1), (0, g0 + 1));
    }
}
