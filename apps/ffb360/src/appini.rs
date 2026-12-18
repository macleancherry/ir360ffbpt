//! TR5: check `Documents\iRacing\app.ini` for settings that would fight
//! ffb360. Warn only; the fix is a separate, explicit action that backs the
//! file up first.

use std::path::{Path, PathBuf};

use output::DeviceInfo;

use crate::profiles;

/// A setting that must have a given value when ffb360 drives this brand.
#[derive(Debug, Clone, Copy)]
pub struct Rule {
    pub key: &'static str,
    pub want: &'static str,
    pub why: &'static str,
    applies: fn(&DeviceInfo) -> bool,
}

/// Known conflicts. Add more from tester reports.
pub const RULES: &[Rule] = &[Rule {
    key: "loadMozaAPI",
    want: "0",
    why: "iRacing's own MOZA 360 Hz output would fight ffb360",
    applies: profiles::is_moza,
}];

#[derive(Debug, Clone, PartialEq)]
pub struct Issue {
    pub key: &'static str,
    pub found: String,
    pub want: &'static str,
    pub why: &'static str,
}

impl Issue {
    pub fn summary(&self) -> String {
        format!("app.ini has {}={}: {}", self.key, self.found, self.why)
    }
}

/// iRacing's parked force share, `steeringForceParkedPct` (0.0 to 1.0).
pub fn parked_pct(ini: &str) -> Option<f32> {
    get(ini, "steeringForceParkedPct")?
        .parse::<f32>()
        .ok()
        .filter(|v| (0.0..=1.0).contains(v))
}

/// Value of `key` (case-insensitive), ignoring comments and sections.
pub fn get<'a>(ini: &'a str, key: &str) -> Option<&'a str> {
    ini.lines().find_map(|line| {
        let (k, v) = split(line)?;
        k.eq_ignore_ascii_case(key).then(|| v.trim())
    })
}

fn split(line: &str) -> Option<(&str, &str)> {
    let t = line.trim_start();
    if t.starts_with(';') || t.starts_with('#') || t.starts_with('[') {
        return None;
    }
    let (k, v) = t.split_once('=')?;
    // Drop a trailing comment from the value.
    let v = v.split(';').next().unwrap_or(v);
    Some((k.trim(), v))
}

/// Settings in `ini` that conflict with ffb360 for this wheel.
pub fn check(ini: &str, wheel: &DeviceInfo) -> Vec<Issue> {
    RULES
        .iter()
        .filter(|r| (r.applies)(wheel))
        .filter_map(|r| {
            let found = get(ini, r.key)?;
            (found != r.want).then(|| Issue {
                key: r.key,
                found: found.into(),
                want: r.want,
                why: r.why,
            })
        })
        .collect()
}

/// `ini` with each issue's value set to what ffb360 needs; everything else,
/// including line endings, is unchanged.
pub fn fix(ini: &str, issues: &[Issue]) -> String {
    let mut out = String::with_capacity(ini.len());
    for line in ini.split_inclusive('\n') {
        let body = line.trim_end_matches(['\r', '\n']);
        let ending = &line[body.len()..];
        match split(body).and_then(|(k, _)| issues.iter().find(|i| k.eq_ignore_ascii_case(i.key))) {
            Some(i) => {
                let eq = body.find('=').unwrap();
                let comment = body[eq + 1..]
                    .find(';')
                    .map(|c| &body[eq + 1 + c..])
                    .unwrap_or("");
                out += &format!(
                    "{}{}{}{}",
                    &body[..=eq],
                    i.want,
                    if comment.is_empty() { "" } else { " " },
                    comment
                );
                out += ending;
            }
            None => out += line,
        }
    }
    out
}

/// Back up `path` to `app.ini.ffb360-backup-<stamp>` then write the fix.
/// Returns the backup path.
pub fn apply_fix(path: &Path, issues: &[Issue], stamp: &str) -> Result<PathBuf, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("reading app.ini: {e}"))?;
    let backup = path.with_file_name(format!("app.ini.ffb360-backup-{stamp}"));
    std::fs::copy(path, &backup).map_err(|e| format!("backing up app.ini: {e}"))?;
    std::fs::write(path, fix(&text, issues)).map_err(|e| format!("writing app.ini: {e}"))?;
    Ok(backup)
}

#[cfg(test)]
mod tests {
    use super::*;

    const INI: &str = "[Graphics]\r\nfoo=1\r\n[Misc]\r\n; loadMozaAPI=0 old\r\nloadMozaAPI=1 ; use MOZA SDK\r\nbar=2\r\n";

    fn moza() -> DeviceInfo {
        DeviceInfo {
            name: "MOZA R12".into(),
            vid: 0x346E,
            pid: 6,
        }
    }

    #[test]
    fn reads_parked_pct() {
        let ini = "[Force Feedback]\nsteeringForceParkedPct=0.330000      ; parked\n";
        assert_eq!(parked_pct(ini), Some(0.33));
        assert_eq!(parked_pct("steeringForceParkedPct=3\n"), None);
        assert_eq!(parked_pct(""), None);
    }

    #[test]
    fn reads_values_ignoring_comments() {
        assert_eq!(get(INI, "loadmozaapi"), Some("1"));
        assert_eq!(get(INI, "bar"), Some("2"));
        assert_eq!(get(INI, "missing"), None);
    }

    #[test]
    fn flags_moza_api_for_moza_only() {
        let issues = check(INI, &moza());
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].found, "1");
        assert!(issues[0].summary().contains("loadMozaAPI=1"));
        let logitech = DeviceInfo {
            name: "G29".into(),
            vid: 0x046D,
            pid: 1,
        };
        assert!(check(INI, &logitech).is_empty());
        assert!(check("loadMozaAPI=0\n", &moza()).is_empty());
        assert!(check("x=1\n", &moza()).is_empty());
    }

    #[test]
    fn fix_changes_only_that_value() {
        let fixed = fix(INI, &check(INI, &moza()));
        assert_eq!(
            fixed,
            "[Graphics]\r\nfoo=1\r\n[Misc]\r\n; loadMozaAPI=0 old\r\nloadMozaAPI=0 ; use MOZA SDK\r\nbar=2\r\n"
        );
        assert!(check(&fixed, &moza()).is_empty());
    }

    #[test]
    fn apply_fix_backs_up_first() {
        let dir = std::env::temp_dir().join(format!("ffb360-ini-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("app.ini");
        std::fs::write(&path, INI).unwrap();
        let backup = apply_fix(&path, &check(INI, &moza()), "20261215-0900").unwrap();
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), INI);
        assert_eq!(
            get(&std::fs::read_to_string(&path).unwrap(), "loadMozaAPI"),
            Some("0")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
