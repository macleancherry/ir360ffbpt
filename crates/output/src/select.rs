//! Choosing the wheel from the config's `device` string (FR2).

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    pub name: String,
    pub vid: u16,
    pub pid: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wanted {
    /// Case-insensitive substring of the product name.
    Name(String),
    VidPid(u16, u16),
}

impl Wanted {
    /// `"346e:0006"` (hex) is a VID:PID, anything else a product name.
    pub fn parse(s: &str) -> Wanted {
        let hex = |x: &str| u16::from_str_radix(x.trim().trim_start_matches("0x"), 16).ok();
        match s.split_once(':') {
            Some((v, p)) => match (hex(v), hex(p)) {
                (Some(v), Some(p)) => Wanted::VidPid(v, p),
                _ => Wanted::Name(s.trim().to_string()),
            },
            None => Wanted::Name(s.trim().to_string()),
        }
    }

    pub fn matches(&self, d: &DeviceInfo) -> bool {
        match self {
            Wanted::Name(n) => !n.is_empty() && d.name.to_lowercase().contains(&n.to_lowercase()),
            Wanted::VidPid(v, p) => d.vid == *v && d.pid == *p,
        }
    }
}

/// The device to use: the first match, else the first device. The bool says
/// whether it matched, so the caller can log a fallback.
pub fn select(devices: &[DeviceInfo], wanted: &Wanted) -> Option<(usize, bool)> {
    match devices.iter().position(|d| wanted.matches(d)) {
        Some(i) => Some((i, true)),
        None if devices.is_empty() => None,
        None => Some((0, false)),
    }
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
    fn parses_name_or_vid_pid() {
        assert_eq!(Wanted::parse("MOZA R12"), Wanted::Name("MOZA R12".into()));
        assert_eq!(Wanted::parse("346e:0006"), Wanted::VidPid(0x346E, 6));
        assert_eq!(Wanted::parse("0x346E:0x0006"), Wanted::VidPid(0x346E, 6));
        assert_eq!(Wanted::parse("Wheel: v2"), Wanted::Name("Wheel: v2".into()));
    }

    #[test]
    fn picks_match_or_falls_back_to_first() {
        let devs = [
            d("Logitech G29", 0x046D, 0xC24F),
            d("MOZA R12 Base", 0x346E, 6),
        ];
        assert_eq!(select(&devs, &Wanted::parse("moza r12")), Some((1, true)));
        assert_eq!(select(&devs, &Wanted::parse("346e:0006")), Some((1, true)));
        assert_eq!(select(&devs, &Wanted::parse("Fanatec")), Some((0, false)));
        assert_eq!(select(&devs, &Wanted::parse("")), Some((0, false)));
        assert_eq!(select(&[], &Wanted::parse("MOZA")), None);
    }
}
