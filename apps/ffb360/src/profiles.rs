//! Built-in wheelbase presets (TR2) and brand checks.

use output::DeviceInfo;

/// A base model with its peak torque.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Preset {
    pub model: &'static str,
    pub peak_nm: f32,
}

/// Presets shown in the setup window. Add bases here from tester reports.
pub const PRESETS: &[Preset] = &[
    Preset {
        model: "MOZA R3",
        peak_nm: 3.9,
    },
    Preset {
        model: "MOZA R5",
        peak_nm: 5.5,
    },
    Preset {
        model: "MOZA R9",
        peak_nm: 9.0,
    },
    Preset {
        model: "MOZA R12",
        peak_nm: 12.0,
    },
    Preset {
        model: "MOZA R16",
        peak_nm: 16.0,
    },
    Preset {
        model: "MOZA R21",
        peak_nm: 21.0,
    },
];

/// Model name used for bases without a preset.
pub const OTHER: &str = "Other";
/// Peak torque suggested for an unknown base (larger is gentler).
pub const UNKNOWN_PEAK_NM: f32 = 10.0;

const MOZA_VID: u16 = 0x346E;
const FANATEC_VID: u16 = 0x0EB7;

/// Profile key for a device: `"346E:0006"`.
pub fn key(d: &DeviceInfo) -> String {
    format!("{:04X}:{:04X}", d.vid, d.pid)
}

pub fn preset(model: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.model == model)
}

/// Best guess at the model from the product name, e.g. "MOZA R12 Base".
pub fn guess(d: &DeviceInfo) -> Option<&'static Preset> {
    let name = format!(" {} ", d.name.to_uppercase().replace(['-', '_'], " "));
    PRESETS.iter().find(|p| {
        let token = p.model.rsplit(' ').next().unwrap_or(p.model);
        name.contains(&format!(" {token} ")) && (is_moza(d) || name.contains(" MOZA "))
    })
}

pub fn is_moza(d: &DeviceInfo) -> bool {
    d.vid == MOZA_VID || d.name.to_lowercase().contains("moza")
}

/// Bases iRacing already drives at 360 Hz natively: ffb360 adds little.
/// Virtual controllers such as vJoy, which list as force feedback devices
/// but are not wheels.
pub fn is_virtual(d: &DeviceInfo) -> bool {
    (d.vid == 0x1234 && d.pid == 0xBEAD) || d.name.to_lowercase().contains("vjoy")
}

/// Real wheels first, virtual devices last, otherwise in Windows' order.
pub fn real_first(devices: &mut [DeviceInfo]) {
    devices.sort_by_key(is_virtual);
}

pub fn native_360_brand(d: &DeviceInfo) -> Option<&'static str> {
    let n = d.name.to_lowercase();
    if d.vid == FANATEC_VID || n.contains("fanatec") {
        return Some("Fanatec");
    }
    [
        ("simucube", "Simucube"),
        ("asetek", "Asetek"),
        ("vrs", "VRS"),
        ("conspit", "Conspit"),
    ]
    .into_iter()
    .find(|(needle, _)| n.contains(needle))
    .map(|(_, brand)| brand)
}

/// Peak output of the Test pulse: 5%, a soft nudge each way. 1% did not
/// get past a MOZA base's damping and friction.
pub const PULSE_PEAK: f32 = 0.05;
/// Length of the whole Test pulse.
pub const PULSE_LEN: std::time::Duration = std::time::Duration::from_millis(1600);

/// The Test pulse at `t`: one smooth sine wave, left (positive) then right,
/// starting and ending at zero so there is no jolt. Zero outside it.
pub fn pulse_at(t: std::time::Duration) -> f32 {
    if t >= PULSE_LEN {
        return 0.0;
    }
    let phase = t.as_secs_f32() / PULSE_LEN.as_secs_f32();
    PULSE_PEAK * (std::f32::consts::TAU * phase).sin()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(name: &str, vid: u16, pid: u16) -> DeviceInfo {
        DeviceInfo {
            name: name.into(),
            vid,
            pid,
        }
    }

    #[test]
    fn keys_are_upper_hex() {
        assert_eq!(key(&d("x", 0x346e, 6)), "346E:0006");
    }

    #[test]
    fn guesses_moza_models_from_names() {
        assert_eq!(
            guess(&d("MOZA R12 Base", MOZA_VID, 6)).unwrap().peak_nm,
            12.0
        );
        assert_eq!(
            guess(&d("Gudsen MOZA R5", 0x1234, 1)).unwrap().model,
            "MOZA R5"
        );
        assert_eq!(
            guess(&d("MOZA R21-Base", MOZA_VID, 9)).unwrap().model,
            "MOZA R21"
        );
        assert_eq!(guess(&d("MOZA Racing Base", MOZA_VID, 1)), None);
        assert_eq!(guess(&d("Logitech G29 R3", 0x046D, 1)), None);
        assert_eq!(guess(&d("MOZA R120", MOZA_VID, 1)), None);
    }

    #[test]
    fn native_brands() {
        assert_eq!(
            native_360_brand(&d("FANATEC CSL DD", FANATEC_VID, 1)),
            Some("Fanatec")
        );
        assert_eq!(
            native_360_brand(&d("Simucube 2 Pro", 0x16D0, 1)),
            Some("Simucube")
        );
        assert_eq!(native_360_brand(&d("MOZA R12", MOZA_VID, 1)), None);
    }

    #[test]
    fn preset_lookup() {
        assert_eq!(preset("MOZA R9").unwrap().peak_nm, 9.0);
        assert!(preset(OTHER).is_none());
        assert!(is_moza(&d("Gudsen", MOZA_VID, 1)));
    }

    #[test]
    fn vjoy_sorts_after_real_wheels() {
        let vjoy = DeviceInfo {
            name: "vJoy Device".into(),
            vid: 0x1234,
            pid: 0xBEAD,
        };
        let r12 = DeviceInfo {
            name: "MOZA R12 Base".into(),
            vid: 0x346E,
            pid: 0x0006,
        };
        let mut list = vec![vjoy.clone(), r12.clone()];
        real_first(&mut list);
        assert_eq!(list, vec![r12.clone(), vjoy.clone()]);
        assert!(is_virtual(&vjoy) && !is_virtual(&r12));
    }

    #[test]
    fn test_pulse_is_gentle_and_smooth() {
        use std::time::Duration;
        let ms = |m| pulse_at(Duration::from_millis(m));
        assert_eq!(ms(0), 0.0);
        assert!((ms(400) - PULSE_PEAK).abs() < 1e-6); // left first
        assert!((ms(1200) + PULSE_PEAK).abs() < 1e-6); // then right
        assert_eq!(ms(1600), 0.0);
        let mut prev = 0.0;
        for m in (0..=1600).step_by(10) {
            let v = ms(m);
            assert!(v.abs() <= PULSE_PEAK);
            assert!((v - prev).abs() < 0.003, "jump at {m} ms");
            prev = v;
        }
    }
}
