//! Semver comparison for the update check (TR7).

use std::cmp::Ordering;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    nums: [u64; 3],
    pre: Vec<String>,
}

impl Version {
    /// `"v0.3.0-beta.2"` or `"0.3.0"`.
    pub fn parse(s: &str) -> Option<Version> {
        let s = s.trim().trim_start_matches('v');
        let s = s.split('+').next()?;
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, p.split('.').map(String::from).collect()),
            None => (s, Vec::new()),
        };
        let mut nums = [0u64; 3];
        let mut parts = core.split('.');
        for n in &mut nums {
            *n = parts.next()?.parse().ok()?;
        }
        parts.next().is_none().then_some(Version { nums, pre })
    }

    pub fn is_prerelease(&self) -> bool {
        !self.pre.is_empty()
    }
}

impl Ord for Version {
    fn cmp(&self, o: &Self) -> Ordering {
        self.nums
            .cmp(&o.nums)
            .then_with(|| match (self.pre.is_empty(), o.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => {
                    for (a, b) in self.pre.iter().zip(&o.pre) {
                        let c = match (a.parse::<u64>(), b.parse::<u64>()) {
                            (Ok(x), Ok(y)) => x.cmp(&y),
                            (Ok(_), Err(_)) => Ordering::Less,
                            (Err(_), Ok(_)) => Ordering::Greater,
                            (Err(_), Err(_)) => a.cmp(b),
                        };
                        if c != Ordering::Equal {
                            return c;
                        }
                    }
                    self.pre.len().cmp(&o.pre.len())
                }
            })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

/// Every `"tag_name": "..."` value in a GitHub releases JSON response.
pub fn tag_names(json: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = json;
    while let Some(i) = rest.find("\"tag_name\"") {
        rest = &rest[i + 10..];
        let after = rest.trim_start().strip_prefix(':').map(str::trim_start);
        if let Some(v) = after.and_then(|a| a.strip_prefix('"')) {
            if let Some(end) = v.find('"') {
                out.push(&v[..end]);
            }
        }
    }
    out
}

/// The newest tag in `json` that is newer than `current`, if any.
pub fn newer(current: &str, json: &str) -> Option<String> {
    let cur = Version::parse(current)?;
    tag_names(json)
        .into_iter()
        .filter_map(|t| Some((Version::parse(t)?, t)))
        .filter(|(v, _)| *v > cur)
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, t)| t.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn semver_order() {
        assert!(v("0.3.0") > v("0.3.0-beta.2"));
        assert!(v("0.3.0-beta.10") > v("0.3.0-beta.2"));
        assert!(v("0.3.0-beta.1") > v("0.2.9"));
        assert!(v("0.3.0-beta") < v("0.3.0-beta.1"));
        assert!(v("0.3.0-alpha.1") < v("0.3.0-beta.1"));
        assert!(v("v1.0.0") > v("0.99.99"));
        assert_eq!(v("v0.1.0"), v("0.1.0"));
        assert!(Version::parse("0.1").is_none());
        assert!(Version::parse("0.1.0.1").is_none());
        assert!(v("0.1.0-beta.1").is_prerelease());
    }

    #[test]
    fn finds_newer_tag_in_json() {
        let json =
            r#"[{"tag_name":"v0.3.0-beta.1","x":1},{"tag_name": "v0.2.0"},{"tag_name":"v0.1.0"}]"#;
        assert_eq!(tag_names(json), vec!["v0.3.0-beta.1", "v0.2.0", "v0.1.0"]);
        assert_eq!(newer("0.1.0", json), Some("v0.3.0-beta.1".into()));
        assert_eq!(newer("0.3.0-beta.1", json), None);
        assert_eq!(newer("0.3.0", json), None);
        assert_eq!(newer("0.1.0", "{}"), None);
    }
}
