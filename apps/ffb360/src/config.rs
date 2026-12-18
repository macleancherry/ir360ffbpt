//! `ffb360.toml`: global settings plus one profile per wheelbase, keyed by
//! USB VID:PID so swapping wheels just works (TR2). The setup window writes
//! it with [`Config::render`]; hand edits are still allowed and apply live.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use output::{DeviceInfo, Scaling};
use serde::Deserialize;

use crate::profiles;

/// Strength while `first_drive` is on: a quarter of normal.
pub const FIRST_DRIVE_LIMIT: f32 = 0.25;
/// iRacing Strength used until the user enters theirs. Higher is weaker,
/// so a guess on the high side is the safe one.
pub const DEFAULT_IRACING_NM: f32 = 40.0;
/// Plausible iRacing Strength values; anything else is ignored.
pub const STRENGTH_RANGE: std::ops::RangeInclusive<f32> = 1.0..=200.0;

/// iRacing's default `steeringForceParkedPct`.
pub const DEFAULT_PARKED_PCT: f32 = 0.33;
/// Parked force blends back to full by this speed (m/s, about 7 km/h), so
/// pulling away never gives a jolt.
pub const PARKED_BLEND_MS: f32 = 2.0;

/// Force multiplier for "Reduce force when parked": `parked_pct` at a
/// standstill, rising linearly to 1.0 at [`PARKED_BLEND_MS`]. Unknown
/// speed means no reduction.
pub fn parked_factor(parked_pct: f32, speed_ms: Option<f32>) -> f32 {
    let Some(v) = speed_ms.filter(|v| v.is_finite()) else {
        return 1.0;
    };
    let pct = if parked_pct.is_finite() {
        parked_pct.clamp(0.0, 1.0)
    } else {
        DEFAULT_PARKED_PCT
    };
    let moving = (v.abs() / PARKED_BLEND_MS).min(1.0);
    pct + (1.0 - pct) * moving
}

/// A Strength value from telemetry, if it is usable.
pub fn usable_strength(nm: Option<f32>) -> Option<f32> {
    nm.filter(|v| v.is_finite() && STRENGTH_RANGE.contains(v))
}
/// The Test button's direction convention. Version 1 (up to 0.3.0-beta.4)
/// had it backwards, so Invert set from that test is the wrong way round.
pub const TEST_VERSION: u32 = 2;

fn old_test_version() -> u32 {
    1
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct Profile {
    /// Product name, for humans.
    pub name: String,
    /// Preset model, or "Other".
    pub model: String,
    /// The base's peak torque, for reference.
    pub max_torque_nm: f32,
    /// iRacing's Strength (Max force) in N·m: this much torque is 100%
    /// output, exactly as when iRacing drives the wheel itself.
    pub iracing_nm: f32,
    /// Follow iRacing's Strength from telemetry when it is published, so
    /// per-car changes and the F9 auto button carry over. `iracing_nm` is
    /// the fallback.
    pub auto_strength: bool,
    /// Reduce force when parked, like iRacing's setting of that name.
    pub reduce_when_parked: bool,
    /// Use `gain` and `max_output`. Off means exact pass-through. `None`
    /// only while parsing a file written before this setting existed.
    #[serde(default)]
    pub adjust: Option<bool>,
    /// Strength: 1.0 = 100%, higher is stronger. Used only with `adjust`.
    pub gain: f32,
    /// Safety limit, 0.0 to 1.0. Used only with `adjust`.
    pub max_output: f32,
    pub invert: bool,
    /// Cap output at 25% until the direction is confirmed on track.
    pub first_drive: bool,
    /// Which Test convention `invert` was chosen with.
    #[serde(default = "old_test_version")]
    pub test_version: u32,
}

impl Default for Profile {
    fn default() -> Self {
        Profile {
            name: String::new(),
            model: profiles::OTHER.into(),
            max_torque_nm: profiles::UNKNOWN_PEAK_NM,
            iracing_nm: DEFAULT_IRACING_NM,
            auto_strength: true,
            reduce_when_parked: true,
            adjust: Some(false),
            gain: 1.0,
            max_output: 1.0,
            invert: false,
            first_drive: true,
            test_version: TEST_VERSION,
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

    /// Exact pass-through unless adjusting: torque / iRacing Strength, the
    /// same mapping iRacing uses when it drives the wheel. First drive
    /// scales everything to a quarter rather than clipping, so the feel is
    /// the same, only weaker.
    pub fn scaling(&self) -> Scaling {
        self.scaling_with(None)
    }

    /// The Strength in use and whether it came from iRacing.
    pub fn strength_nm(&self, live: Option<f32>) -> (f32, bool) {
        match usable_strength(live) {
            Some(nm) if self.auto_strength => (nm, true),
            _ => (self.iracing_nm, false),
        }
    }

    /// [`Profile::scaling`] with iRacing's live Strength, if any.
    pub fn scaling_with(&self, live: Option<f32>) -> Scaling {
        let (mut gain, max_output) = if self.adjusting() {
            (self.gain, self.max_output)
        } else {
            (1.0, 1.0)
        };
        if self.first_drive {
            gain *= FIRST_DRIVE_LIMIT;
        }
        Scaling {
            gain,
            max_torque_nm: self.strength_nm(live).0,
            invert: self.invert,
            max_output,
        }
    }

    /// Fraction of iRacing's own output, for the tooltip.
    pub fn limit(&self) -> f32 {
        let s = self.scaling();
        s.gain.min(1.0).min(s.max_output)
    }

    /// For the log.
    pub fn describe(&self) -> String {
        let s = self.scaling();
        let mode = if self.first_drive {
            format!("first drive ({:.0}% strength)", s.gain * 100.0)
        } else if self.adjusting() {
            format!(
                "strength {:.0}%, limit {:.0}%",
                s.gain * 100.0,
                s.max_output * 100.0
            )
        } else {
            "exact pass-through".into()
        };
        format!(
            "{}, iRacing strength {} N·m{}, {mode}, invert {}",
            self.model,
            self.iracing_nm,
            if self.auto_strength {
                " (or iRacing's own when published)"
            } else {
                ""
            },
            self.invert
        )
    }

    fn validate(&mut self, key: &str, warn: &mut Vec<String>) {
        self.adjust = Some(self.adjusting());
        if self.test_version < TEST_VERSION {
            self.invert = !self.invert;
            self.first_drive = true;
            self.test_version = TEST_VERSION;
            warn.push(format!(
                "{key}: the Test button in 0.3.0-beta.4 and earlier showed the direction \
                 backwards, so invert is now {} and output is at 25% strength for a first \
                 drive; check the direction on track, then untick First drive in setup",
                self.invert
            ));
        }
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
        if usable_strength(Some(self.iracing_nm)).is_none() {
            warn.push(format!(
                "{key}: iracing_nm {} out of 1..200, using {}",
                self.iracing_nm, d.iracing_nm
            ));
            self.iracing_nm = d.iracing_nm;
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
                "base's peak torque, for reference",
            );
            s += &line(
                format!("iracing_nm = {:?}", p.iracing_nm),
                "iRacing's Strength in N·m: this torque = 100% output",
            );
            s += &line(
                format!("auto_strength = {}", p.auto_strength),
                "follow iRacing's Strength when telemetry has it",
            );
            s += &line(
                format!("reduce_when_parked = {}", p.reduce_when_parked),
                "less force at a standstill, like iRacing",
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
            s += &line(
                format!("first_drive = {}", p.first_drive),
                "25% strength until the direction is confirmed on track",
            );
            s += &format!("test_version = {}\n", p.test_version);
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
        // Scaled like iRacing: torque / iRacing Strength, not base peak.
        assert_eq!(p.iracing_nm, DEFAULT_IRACING_NM);
        // A new wheel starts at a quarter strength, scaled, not clipped.
        assert!(p.first_drive);
        assert_eq!(p.scaling().apply(20.0), 0.125);
        assert_eq!(p.scaling().apply(40.0), FIRST_DRIVE_LIMIT);
        assert_eq!(p.limit(), FIRST_DRIVE_LIMIT);
        p.first_drive = false;
        assert_eq!(p.scaling().apply(20.0), 0.5);
        assert_eq!(p.limit(), 1.0);
        // iRacing's own Strength wins when published and sensible.
        assert!(p.auto_strength);
        assert_eq!(p.strength_nm(Some(10.0)), (10.0, true));
        assert_eq!(p.scaling_with(Some(10.0)).apply(5.0), 0.5);
        for junk in [None, Some(0.0), Some(-5.0), Some(500.0), Some(f32::NAN)] {
            assert_eq!(p.strength_nm(junk), (DEFAULT_IRACING_NM, false));
        }
        p.auto_strength = false;
        assert_eq!(p.strength_nm(Some(10.0)), (DEFAULT_IRACING_NM, false));
        p.auto_strength = true;
        // Stored strength and limit are ignored until adjust is on.
        p.gain = 0.5;
        p.max_output = 0.25;
        assert_eq!(p.scaling().apply(20.0), 0.5);
        assert_eq!(p.scaling().apply(80.0), 1.0);
        p.adjust = Some(true);
        assert_eq!(p.scaling().apply(20.0), 0.25);
        assert_eq!(p.scaling().apply(80.0), 0.25);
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
    fn beta4_profiles_get_invert_flipped_and_capped() {
        // The exact profile that went wrong on track: invert chosen with the
        // old, backwards Test button, full pass-through.
        let text = "[wheels.\"346E:0006\"]\nname = \"MOZA R12 Base\"\nmodel = \"MOZA R12\"\n\
                    max_torque_nm = 12.0\nadjust = false\ngain = 1.0\nmax_output = 1.0\n\
                    invert = true\n";
        let (c, warn) = Config::parse(text).unwrap();
        let p = c.profile(&r12()).unwrap();
        assert!(!p.invert);
        assert!(p.first_drive);
        assert_eq!(p.test_version, TEST_VERSION);
        // Files from before iracing_nm existed get the safe default.
        assert_eq!(p.iracing_nm, DEFAULT_IRACING_NM);
        assert_eq!(p.scaling().apply(40.0), FIRST_DRIVE_LIMIT);
        assert_eq!(warn.len(), 1);
        // Saved and read back, it is not flipped a second time.
        let (again, warn) = Config::parse(&c.render()).unwrap();
        assert!(!again.profile(&r12()).unwrap().invert);
        assert!(warn.is_empty());
    }

    #[test]
    fn profile_lookup_by_vid_pid() {
        let text = "[wheels.\"346e:0006\"]\nmax_torque_nm = 12.0\ngain = 0.9\nmax_output = 1.0\n\
                    test_version = 2\n";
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
                    [wheels.\"346E:0006\"]\ngain = -2.0\nmax_torque_nm = 0.0\nmax_output = 3.0\n\
                    iracing_nm = 0.0\ntest_version = 2\n";
        let (c, warn) = Config::parse(text).unwrap();
        let p = &c.wheels["346E:0006"];
        assert_eq!((p.gain, p.max_torque_nm, p.max_output), (1.0, 10.0, 1.0));
        assert_eq!(p.iracing_nm, DEFAULT_IRACING_NM);
        assert_eq!((c.stale_ms, c.spin_us), (10, 2000));
        assert_eq!(
            (c.backend.as_str(), c.log_level.as_str()),
            ("dinput", "info")
        );
        assert_eq!(warn.len(), 8);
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

    #[test]
    fn parked_force_blends_back_smoothly() {
        assert_eq!(parked_factor(0.33, Some(0.0)), 0.33);
        assert_eq!(parked_factor(0.33, Some(-0.0)), 0.33);
        assert!((parked_factor(0.5, Some(1.0)) - 0.75).abs() < 1e-6);
        assert_eq!(parked_factor(0.33, Some(PARKED_BLEND_MS)), 1.0);
        assert_eq!(parked_factor(0.33, Some(80.0)), 1.0);
        assert_eq!(
            parked_factor(0.33, Some(-1.0)),
            parked_factor(0.33, Some(1.0))
        );
        assert_eq!(parked_factor(0.33, None), 1.0);
        assert_eq!(parked_factor(0.33, Some(f32::NAN)), 1.0);
        assert_eq!(parked_factor(f32::NAN, Some(0.0)), DEFAULT_PARKED_PCT);
        assert_eq!(parked_factor(7.0, Some(0.0)), 1.0);
        let mut prev = 0.33;
        for k in 0..=40 {
            let f = parked_factor(0.33, Some(k as f32 * 0.1));
            assert!(f >= prev && f - prev < 0.05, "smooth at {k}");
            prev = f;
        }
    }
}
