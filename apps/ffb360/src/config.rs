//! `ffb360.toml`: load, validate, write defaults.

use std::path::Path;
use std::time::Duration;

use output::Scaling;
use serde::Deserialize;

/// The commented default file written on first run.
pub const DEFAULT_TOML: &str = include_str!("../ffb360.toml");

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct Config {
    pub gain: f32,
    pub max_torque_nm: f32,
    pub invert: bool,
    pub max_output: f32,
    pub device: String,
    pub backend: String,
    pub stale_ms: u64,
    pub log_level: String,
    pub spin_us: u64,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            gain: 1.0,
            max_torque_nm: 12.0,
            invert: false,
            max_output: 1.0,
            device: "MOZA R12".into(),
            backend: "dinput".into(),
            stale_ms: 50,
            log_level: "info".into(),
            spin_us: 300,
        }
    }
}

impl Config {
    /// Parse and fix out-of-range values. Returns the config and warnings.
    pub fn parse(text: &str) -> Result<(Config, Vec<String>), String> {
        let mut c: Config = toml::from_str(text).map_err(|e| e.to_string())?;
        let mut warn = Vec::new();
        let d = Config::default();
        if !c.gain.is_finite() || c.gain < 0.0 {
            warn.push(format!("gain {} invalid, using {}", c.gain, d.gain));
            c.gain = d.gain;
        }
        if !c.max_torque_nm.is_finite() || c.max_torque_nm <= 0.0 {
            warn.push(format!(
                "max_torque_nm {} invalid, using {}",
                c.max_torque_nm, d.max_torque_nm
            ));
            c.max_torque_nm = d.max_torque_nm;
        }
        if !c.max_output.is_finite() || !(0.0..=1.0).contains(&c.max_output) {
            let fixed = if c.max_output.is_finite() {
                c.max_output.clamp(0.0, 1.0)
            } else {
                0.0
            };
            warn.push(format!(
                "max_output {} out of 0.0..1.0, using {fixed}",
                c.max_output
            ));
            c.max_output = fixed;
        }
        if !(10..=1000).contains(&c.stale_ms) {
            let fixed = c.stale_ms.clamp(10, 1000);
            warn.push(format!(
                "stale_ms {} out of 10..1000, using {fixed}",
                c.stale_ms
            ));
            c.stale_ms = fixed;
        }
        if c.spin_us > 2000 {
            warn.push(format!("spin_us {} over 2000, using 2000", c.spin_us));
            c.spin_us = 2000;
        }
        if c.backend != "dinput" {
            warn.push(format!(
                "backend \"{}\" not available, using \"dinput\"",
                c.backend
            ));
            c.backend = "dinput".into();
        }
        if level_filter(&c.log_level).is_none() {
            warn.push(format!(
                "log_level \"{}\" unknown, using \"info\"",
                c.log_level
            ));
            c.log_level = "info".into();
        }
        Ok((c, warn))
    }

    /// Load `path`, writing the default file first if it is missing.
    pub fn load_or_create(path: &Path) -> Result<(Config, Vec<String>), String> {
        if !path.exists() {
            std::fs::write(path, DEFAULT_TOML)
                .map_err(|e| format!("writing {}: {e}", path.display()))?;
        }
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("reading {}: {e}", path.display()))?;
        Config::parse(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn scaling(&self) -> Scaling {
        Scaling {
            gain: self.gain,
            max_torque_nm: self.max_torque_nm,
            invert: self.invert,
            max_output: self.max_output,
        }
    }

    pub fn stale(&self) -> Duration {
        Duration::from_millis(self.stale_ms)
    }

    pub fn spin(&self) -> Duration {
        Duration::from_micros(self.spin_us)
    }

    pub fn level(&self) -> log::LevelFilter {
        level_filter(&self.log_level).unwrap_or(log::LevelFilter::Info)
    }
}

fn level_filter(s: &str) -> Option<log::LevelFilter> {
    Some(match s.to_ascii_lowercase().as_str() {
        "error" => log::LevelFilter::Error,
        "warn" => log::LevelFilter::Warn,
        "info" => log::LevelFilter::Info,
        "debug" => log::LevelFilter::Debug,
        "trace" => log::LevelFilter::Trace,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_file_matches_defaults() {
        let (c, warn) = Config::parse(DEFAULT_TOML).unwrap();
        assert_eq!(c, Config::default());
        assert!(warn.is_empty());
    }

    #[test]
    fn missing_keys_use_defaults() {
        let (c, warn) = Config::parse("gain = 0.5\ninvert = true").unwrap();
        assert_eq!(c.gain, 0.5);
        assert!(c.invert);
        assert_eq!(c.max_torque_nm, 12.0);
        assert!(warn.is_empty());
    }

    #[test]
    fn bad_values_are_fixed_with_warnings() {
        let text = "gain = -2.0\nmax_torque_nm = 0.0\nmax_output = 3.0\nstale_ms = 5\n\
                    backend = \"hid\"\nlog_level = \"loud\"\nspin_us = 99999";
        let (c, warn) = Config::parse(text).unwrap();
        assert_eq!(c.gain, 1.0);
        assert_eq!(c.max_torque_nm, 12.0);
        assert_eq!(c.max_output, 1.0);
        assert_eq!(c.stale_ms, 10);
        assert_eq!(c.backend, "dinput");
        assert_eq!(c.log_level, "info");
        assert_eq!(c.spin_us, 2000);
        assert_eq!(warn.len(), 7);
    }

    #[test]
    fn syntax_errors_are_reported() {
        assert!(Config::parse("gain = ").is_err());
        assert!(Config::parse("gain = \"loud\"").is_err());
    }

    #[test]
    fn scaling_and_durations() {
        let (c, _) = Config::parse("gain = 0.8\nmax_output = 0.25\nstale_ms = 40").unwrap();
        let s = c.scaling();
        assert_eq!(
            (s.gain, s.max_output, s.max_torque_nm, s.invert),
            (0.8, 0.25, 12.0, false)
        );
        assert_eq!(c.stale(), Duration::from_millis(40));
        assert_eq!(c.level(), log::LevelFilter::Info);
    }

    #[test]
    fn creates_file_when_missing() {
        let dir = std::env::temp_dir().join(format!("ffb360-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("ffb360.toml");
        let _ = std::fs::remove_file(&path);
        let (c, _) = Config::load_or_create(&path).unwrap();
        assert_eq!(c, Config::default());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), DEFAULT_TOML);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
