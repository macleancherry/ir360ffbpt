//! `ffb360.toml`: global settings plus one profile per wheelbase, keyed by
//! USB VID:PID so swapping wheels just works (TR2). The setup window writes
//! it with [`Config::render`]; hand edits are still allowed and apply live.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use output::{DeviceInfo, Scaling};
use serde::Deserialize;

use crate::profiles;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct Profile {
    /// Product name, for humans.
    pub name: String,
    /// Preset model, or "Other".
    pub model: String,
    /// The base's peak torque; maps to 100%.
    pub max_torque_nm: f32,
    /// Use `gain` and `max_output`. Off means exact pass-through. `None`
    /// only while parsing a file written before this setting existed.
    #[serde(default)]
    pub adjust: Option<bool>,
    /// Strength: 1.0 = 100%, higher is stronger. Used only with `adjust`.
    pub gain: f32,
    /// Safety limit, 0.0 to 1.0. Used only with `adjust`.
    pub max_output: f32,
    pub invert: bool,
}

impl Default for Profile {
    fn default() -> Self {
        Profile {
            name: String::new(),
            model: profiles::OTHER.into(),
            max_torque_nm: profiles::UNKNOWN_PEAK_NM,
            adjust: Some(false),
            gain: 1.0,
            max_output: 1.0,
            invert: false,
        }
    }
}

impl Profile {
    /// An exact pass-through profile for a newly seen device.
    pub fn new_for(d: &DeviceInfo) -> Profile {
        let mut p = Profile {
            name: d.name.clone(),
            ..Profile::default()
        };
        if let Some(preset) = profiles::guess(d) {
            p.model = preset.model.into();
            p.max_torque_nm = preset.peak_nm;
        }
        p
    }

    /// Strength and safety limit are in use. Files from before `adjust`
    /// existed count as adjusted if they changed either from 100%.
    pub fn adjusting(&self) -> bool {
        self.adjust
            .unwrap_or(self.gain != 1.0 || self.max_output != 1.0)
    }

    /// Exact pass-through unless adjusting: iRacing's N·m mapped 1:1 onto
    /// the base's range, nothing else.
    pub fn scaling(&self) -> Scaling {
        let (gain, max_output) = if self.adjusting() {
            (self.gain, self.max_output)
        } else {
            (1.0, 1.0)
        };
        Scaling {
            gain,
            max_torque_nm: self.max_torque_nm,
            invert: self.invert,
            max_output,
        }
    }

    /// For the log.
    pub fn describe(&self) -> String {
        let s = self.scaling();
        let mode = if self.adjusting() {
            format!(
                "strength {:.0}%, limit {:.0}%",
                s.gain * 100.0,
                s.max_output * 100.0
            )
        } else {
            "exact pass-through".into()
        };
        format!(
            "{}, peak {} N·m, {mode}, invert {}",
            self.model, self.max_torque_nm, self.invert
        )
    }

    fn validate(&mut self, key: &str, warn: &mut Vec<String>) {
        self.adjust = Some(self.adjusting());
        let d = Profile::default();
        if !self.gain.is_finite() || self.gain < 0.0 {
            warn.push(format!(
                "{key}: gain {} invalid, using {}",
                self.gain, d.gain
            ));
            self.gain = d.gain;
        }
        if !self.max_torque_nm.is_finite() || self.max_torque_nm <= 0.0 {
            warn.push(format!(
                "{key}: max_torque_nm {} invalid, using {}",
                self.max_torque_nm, d.max_torque_nm
            ));
            self.max_torque_nm = d.max_torque_nm;
        }
        if !self.max_output.is_finite() || !(0.0..=1.0).contains(&self.max_output) {
            let fixed = if self.max_output.is_finite() {
                self.max_output.clamp(0.0, 1.0)
            } else {
                0.0
            };
            warn.push(format!(
                "{key}: max_output {} out of 0.0..1.0, using {fixed}",
                self.max_output
            ));
            self.max_output = fixed;
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct Config {
    pub backend: String,
    pub stale_ms: u64,
    pub log_level: String,
    pub spin_us: u64,
    pub check_updates: bool,
    pub wheels: BTreeMap<String, Profile>,
    // v0.1 kept one wheel's settings at the top level; read only to warn.
    #[serde(rename = "gain")]
    legacy_gain: Option<f32>,
    #[serde(rename = "device")]
    legacy_device: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            backend: "dinput".into(),
            stale_ms: 50,
            log_level: "info".into(),
            spin_us: 300,
            check_updates: true,
            wheels: BTreeMap::new(),
            legacy_gain: None,
            legacy_device: None,
        }
    }
}

impl Config {
    /// Parse and fix out-of-range values. Returns the config and warnings.
    pub fn parse(text: &str) -> Result<(Config, Vec<String>), String> {
        let mut c: Config = toml::from_str(text).map_err(|e| e.to_string())?;
        let mut warn = Vec::new();
        if c.legacy_gain.take().is_some() | c.legacy_device.take().is_some() {
            warn.push(
                "top-level gain/device settings are from v0.1 and are ignored; \
                 wheel settings now live in [wheels] profiles (tray > Set up wheel)"
                    .into(),
            );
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
        let keys: Vec<String> = c.wheels.keys().cloned().collect();
        for k in keys {
            let normal = k.to_ascii_uppercase();
            let mut p = c.wheels.remove(&k).unwrap();
            p.validate(&normal, &mut warn);
            c.wheels.insert(normal, p);
        }
        Ok((c, warn))
    }

    /// Load `path`, writing the default file first if it is missing.
    pub fn load_or_create(path: &Path) -> Result<(Config, Vec<String>), String> {
        if !path.exists() {
            Config::default().save(path)?;
        }
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("reading {}: {e}", path.display()))?;
        Config::parse(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        std::fs::write(path, self.render()).map_err(|e| format!("writing {}: {e}", path.display()))
    }

    /// The whole file, with comments.
    pub fn render(&self) -> String {
        let mut s = String::from(
            "# ffb360 config. The setup window (tray > Set up wheel) writes this file;\n\
             # hand edits are fine too and apply within a second of saving.\n",
        );
        s += &line(
            format!("backend = {}", quote(&self.backend)),
            "\"dinput\" (\"hid\" is not available yet)",
        );
        s += &line(
            format!("stale_ms = {}", self.stale_ms),
            "zero force after this long without telemetry",
        );
        s += &line(
            format!("log_level = {}", quote(&self.log_level)),
            "error, warn, info, debug",
        );
        s += &line(
            format!("spin_us = {}", self.spin_us),
            "timing precision, 0 to 300: lower saves CPU",
        );
        s += &line(
            format!("check_updates = {}", self.check_updates),
            "check GitHub for a newer release on start",
        );
        s += "\n# One profile per wheelbase, keyed by USB VID:PID.\n";
        for (k, p) in &self.wheels {
            s += &format!("\n[wheels.{}]\n", quote(k));
            s += &format!("name = {}\n", quote(&p.name));
            s += &format!("model = {}\n", quote(&p.model));
            s += &line(
                format!("max_torque_nm = {:?}", p.max_torque_nm),
                "base's peak torque (maps to 100%)",
            );
            s += &line(
                format!("adjust = {}", p.adjusting()),
                "false: exact pass-through (gain and max_output unused)",
            );
            s += &line(
                format!("gain = {:?}", p.gain),
                "strength: 1.0 = 100%, higher = stronger",
            );
            s += &line(
                format!("max_output = {:?}", p.max_output),
                "safety limit, 0.0 to 1.0",
            );
            s += &format!("invert = {}\n", p.invert);
        }
        s
    }

    pub fn profile(&self, d: &DeviceInfo) -> Option<&Profile> {
        self.wheels.get(&profiles::key(d))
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

/// A TOML basic string.
/// `key = value` with its comment lined up.
fn line(kv: String, comment: &str) -> String {
    format!("{kv:<24}# {comment}\n")
}

fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out += "\\\"",
            '\\' => out += "\\\\",
            c if c.is_control() => out += &format!("\\u{:04X}", c as u32),
            c => out.push(c),
        }
    }
    out + "\""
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

    fn r12() -> DeviceInfo {
        DeviceInfo {
            name: "MOZA R12 Base".into(),
            vid: 0x346E,
            pid: 6,
        }
    }

    #[test]
    #[ignore = "run by hand to regenerate ffb360.toml"]
    fn write_shipped_default() {
        std::fs::write("ffb360.toml", Config::default().render()).unwrap();
    }

    #[test]
    fn shipped_default_file_is_the_rendered_default() {
        // Git may check the file out with CRLF line endings on Windows.
        let shipped = include_str!("../ffb360.toml").replace("\r\n", "\n");
        assert_eq!(shipped, Config::default().render());
        let (c, warn) = Config::parse(&shipped).unwrap();
        assert_eq!(c, Config::default());
        assert!(warn.is_empty());
    }

    #[test]
    fn render_round_trips_profiles() {
        let mut c = Config::default();
        let mut p = Profile::new_for(&r12());
        p.name = "Odd \"name\" \\ here".into();
        p.gain = 0.85;
        c.wheels.insert(profiles::key(&r12()), p);
        c.spin_us = 0;
        let (back, warn) = Config::parse(&c.render()).unwrap();
        assert_eq!(back, c);
        assert!(warn.is_empty());
    }

    #[test]
    fn new_profiles_are_exact_pass_through() {
        let mut p = Profile::new_for(&r12());
        assert_eq!((p.model.as_str(), p.max_torque_nm), ("MOZA R12", 12.0));
        assert!(!p.adjusting());
        // Stored strength and limit are ignored until adjust is on.
        p.gain = 0.5;
        p.max_output = 0.25;
        assert_eq!(p.scaling().apply(6.0), 0.5);
        assert_eq!(p.scaling().apply(30.0), 1.0);
        p.adjust = Some(true);
        assert_eq!(p.scaling().apply(6.0), 0.25);
        let other = Profile::new_for(&DeviceInfo {
            name: "Mystery DD".into(),
            vid: 1,
            pid: 2,
        });
        assert_eq!((other.model.as_str(), other.max_torque_nm), ("Other", 10.0));
    }

    #[test]
    fn older_profiles_keep_their_adjustments() {
        let text = "[wheels.\"346E:0006\"]\nmax_torque_nm = 12.0\nmax_output = 0.25\n";
        let (c, _) = Config::parse(text).unwrap();
        let p = c.profile(&r12()).unwrap();
        assert_eq!(p.adjust, Some(true));
        assert_eq!(p.scaling().max_output, 0.25);
        let text = "[wheels.\"346E:0006\"]\nmax_torque_nm = 12.0\n";
        let (c, _) = Config::parse(text).unwrap();
        assert_eq!(c.profile(&r12()).unwrap().adjust, Some(false));
    }

    #[test]
    fn profile_lookup_by_vid_pid() {
        let text = "[wheels.\"346e:0006\"]\nmax_torque_nm = 12.0\ngain = 0.9\nmax_output = 1.0\n";
        let (c, _) = Config::parse(text).unwrap();
        let p = c.profile(&r12()).unwrap();
        assert_eq!((p.gain, p.max_output, p.invert), (0.9, 1.0, false));
        assert!(
            c.profile(&DeviceInfo {
                name: "x".into(),
                vid: 1,
                pid: 1
            })
            .is_none()
        );
    }

    #[test]
    fn bad_values_are_fixed_with_warnings() {
        let text = "stale_ms = 5\nbackend = \"hid\"\nlog_level = \"loud\"\nspin_us = 99999\n\
                    [wheels.\"346E:0006\"]\ngain = -2.0\nmax_torque_nm = 0.0\nmax_output = 3.0\n";
        let (c, warn) = Config::parse(text).unwrap();
        let p = &c.wheels["346E:0006"];
        assert_eq!((p.gain, p.max_torque_nm, p.max_output), (1.0, 10.0, 1.0));
        assert_eq!((c.stale_ms, c.spin_us), (10, 2000));
        assert_eq!(
            (c.backend.as_str(), c.log_level.as_str()),
            ("dinput", "info")
        );
        assert_eq!(warn.len(), 7);
    }

    #[test]
    fn v01_top_level_settings_warn() {
        let (c, warn) =
            Config::parse("gain = 1.0\ndevice = \"MOZA R12\"\nmax_output = 0.2").unwrap();
        assert!(c.wheels.is_empty());
        assert_eq!(warn.len(), 1);
        assert!(warn[0].contains("v0.1"));
    }

    #[test]
    fn syntax_errors_are_reported() {
        assert!(Config::parse("stale_ms = ").is_err());
        assert!(Config::parse("stale_ms = \"soon\"").is_err());
    }

    #[test]
    fn creates_file_when_missing() {
        let dir = std::env::temp_dir().join(format!("ffb360-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("ffb360.toml");
        let _ = std::fs::remove_file(&path);
        let (c, _) = Config::load_or_create(&path).unwrap();
        assert_eq!(c, Config::default());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
