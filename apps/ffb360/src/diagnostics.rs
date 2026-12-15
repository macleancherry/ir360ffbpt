//! TR6: a zip of log, config, stats and HID summary, without personal data.

use crate::zip;

/// Replace the user's name and profile path wherever they appear.
pub fn redact(text: &str, user: &str, profile_dir: &str) -> String {
    let mut t = text.to_string();
    for (needle, with) in [(profile_dir, "%USERPROFILE%"), (user, "<user>")] {
        if needle.len() < 2 {
            continue;
        }
        // Case-insensitive replace: Windows paths and names vary in case.
        let lower = t.to_lowercase();
        let n = needle.to_lowercase();
        let mut out = String::with_capacity(t.len());
        let mut last = 0;
        for (i, _) in lower.match_indices(&n) {
            if i >= last && t.is_char_boundary(i) && t.is_char_boundary(i + n.len()) {
                out += &t[last..i];
                out += with;
                last = i + n.len();
            }
        }
        out += &t[last..];
        t = out;
    }
    t
}

/// Zip `(name, text)` files after redacting each.
pub fn bundle(files: &[(&str, String)], user: &str, profile_dir: &str) -> Vec<u8> {
    let redacted: Vec<(String, Vec<u8>)> = files
        .iter()
        .map(|(n, t)| {
            (
                format!("ffb360-diagnostics/{n}"),
                redact(t, user, profile_dir).into_bytes(),
            )
        })
        .collect();
    zip::build(&redacted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_user_and_profile_path() {
        let t = "writing C:\\Users\\Mac\\Desktop\\x.zip for mac; MACHINE ok";
        let r = redact(t, "Mac", "C:\\Users\\Mac");
        assert_eq!(
            r,
            "writing %USERPROFILE%\\Desktop\\x.zip for <user>; <user>HINE ok"
        );
        assert_eq!(redact("abc", "", ""), "abc");
    }

    #[test]
    fn bundle_redacts_inside_zip() {
        let z = bundle(&[("log.txt", "user Jo here".into())], "Jo", "C:\\Users\\Jo");
        let s = String::from_utf8_lossy(&z);
        assert!(s.contains("ffb360-diagnostics/log.txt"));
        assert!(s.contains("user <user> here"));
        assert!(!s.contains(" Jo "));
    }
}
