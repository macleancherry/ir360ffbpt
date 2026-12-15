//! Text report: a device list, then a detailed dump of the chosen devices.

use std::fmt::Write;

use crate::model::{Device, Field, FieldKind, PID_PAGE};
use crate::usages::{page_name, usage_name};

const SET_CONSTANT_FORCE: u16 = 0x73;
const EFFECT_BLOCK_INDEX: u16 = 0x22;
const MAGNITUDE: u16 = 0x70;

/// Which devices get a detailed dump.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    /// Devices with any PID (force feedback) usage.
    Ffb,
    All,
    VidPid(u16, u16),
}

impl Filter {
    pub fn matches(self, d: &Device) -> bool {
        match self {
            Filter::Ffb => d.has_pid(),
            Filter::All => true,
            Filter::VidPid(v, p) => d.vid == v && d.pid == p,
        }
    }
}

/// Parse `346e:0006` (hex, optional `0x`).
pub fn parse_vid_pid(s: &str) -> Option<(u16, u16)> {
    let (v, p) = s.split_once(':')?;
    let hex = |x: &str| u16::from_str_radix(x.trim_start_matches("0x"), 16).ok();
    Some((hex(v)?, hex(p)?))
}

pub fn render(version: &str, devices: &[Device], filter: Filter) -> String {
    let mut out = String::new();
    let o = &mut out;
    let _ = writeln!(o, "ffb360-hid {version}: HID device dump");
    let _ = writeln!(o, "{} HID interfaces found.", devices.len());
    let _ = writeln!(o);
    for (i, d) in devices.iter().enumerate() {
        let _ = writeln!(o, "{}", list_line(i, d));
    }

    let chosen: Vec<_> = devices
        .iter()
        .enumerate()
        .filter(|(_, d)| filter.matches(d))
        .collect();
    let _ = writeln!(o);
    if chosen.is_empty() {
        let _ = writeln!(
            o,
            "No devices matched {filter:?}. Run with --all to dump every device."
        );
    }
    for (i, d) in chosen {
        detail(o, i, d);
    }
    out
}

fn list_line(i: usize, d: &Device) -> String {
    let ffb = if d.has_pid() { "  [FFB]" } else { "" };
    format!(
        "[{i:>2}] {:04X}:{:04X}  {:<32} {:<12} top-level {:04X}:{:04X} {}{ffb}",
        d.vid,
        d.pid,
        name(d),
        d.interface,
        d.usage_page,
        d.usage,
        usage_label(d.usage_page, d.usage),
    )
}

fn name(d: &Device) -> String {
    match (d.manufacturer.is_empty(), d.product.is_empty()) {
        (_, true) => "(no product string)".into(),
        (true, false) => d.product.clone(),
        (false, false) => format!("{} {}", d.manufacturer, d.product),
    }
}

fn usage_label(page: u16, usage: u16) -> String {
    match usage_name(page, usage) {
        Some(n) => n.to_string(),
        None => page_name(page).to_string(),
    }
}

fn detail(o: &mut String, i: usize, d: &Device) {
    let _ = writeln!(o);
    let _ = writeln!(o, "== [{i}] {:04X}:{:04X} {} ==", d.vid, d.pid, name(d));
    let _ = writeln!(o, "Version:     0x{:04X}", d.version);
    let _ = writeln!(o, "Interface:   {}", d.interface);
    let _ = writeln!(
        o,
        "Top-level:   {:04X}:{:04X} {}",
        d.usage_page,
        d.usage,
        usage_label(d.usage_page, d.usage)
    );
    let _ = writeln!(
        o,
        "Report bytes (incl. report ID): input {}, output {}, feature {}",
        d.input_len, d.output_len, d.feature_len
    );
    if let Some(e) = &d.error {
        let _ = writeln!(o, "Error:       {e}");
    }

    if !d.collections.is_empty() {
        let _ = writeln!(o, "\nCollections:");
        for (n, c) in d.collections.iter().enumerate() {
            let _ = writeln!(
                o,
                "  #{n:<3} {:04X}:{:04X} {:<32} parent #{}",
                c.usage_page,
                c.usage,
                usage_label(c.usage_page, c.usage),
                c.parent
            );
        }
    }

    fields(o, "Output reports", &d.output);
    fields(o, "Feature reports", &d.feature);
    findings(o, d);
}

fn fields(o: &mut String, title: &str, fields: &[Field]) {
    let _ = writeln!(o, "\n{title}:");
    if fields.is_empty() {
        let _ = writeln!(o, "  (none)");
        return;
    }
    let _ = writeln!(
        o,
        "  {:<4} {:<34} {:<36} {:>4} x {:<5} logical",
        "ID", "in collection", "usage", "bits", "count"
    );
    let mut sorted = fields.to_vec();
    sorted.sort_by_key(|f| (f.report_id, f.link_collection));
    for f in sorted {
        let coll = format!(
            "#{} {}",
            f.link_collection,
            usage_label(f.link_usage_page, f.link_usage)
        );
        let usage = if f.usage_min == f.usage_max {
            format!(
                "{:04X}:{:04X} {}",
                f.usage_page,
                f.usage_min,
                usage_label(f.usage_page, f.usage_min)
            )
        } else {
            format!(
                "{:04X}:{:04X}-{:04X} {}",
                f.usage_page,
                f.usage_min,
                f.usage_max,
                page_name(f.usage_page)
            )
        };
        let kind = match f.kind {
            FieldKind::Value => "",
            FieldKind::Button => " (button)",
        };
        let _ = writeln!(
            o,
            "  0x{:02X} {:<34} {:<36} {:>4} x {:<5} {}..{}{kind}",
            f.report_id, coll, usage, f.bit_size, f.report_count, f.logical_min, f.logical_max
        );
    }
}

/// Spell out what v0.2 needs: the Set Constant Force report layout.
fn findings(o: &mut String, d: &Device) {
    let in_scf = |f: &&Field| f.link_usage_page == PID_PAGE && f.link_usage == SET_CONSTANT_FORCE;
    let _ = writeln!(o, "\nFindings:");
    for (kind, list) in [("output", &d.output), ("feature", &d.feature)] {
        let scf: Vec<_> = list.iter().filter(in_scf).collect();
        let Some(first) = scf.first() else { continue };
        let _ = writeln!(
            o,
            "  Set Constant Force Report: {kind} report ID 0x{:02X}",
            first.report_id
        );
        for f in &scf {
            let what = match (f.usage_page, f.usage_min) {
                (PID_PAGE, EFFECT_BLOCK_INDEX) => "Effect Block Index",
                (PID_PAGE, MAGNITUDE) => "Magnitude",
                _ => "other field",
            };
            let _ = writeln!(
                o,
                "    {what}: {} bits x {}, logical {}..{}",
                f.bit_size, f.report_count, f.logical_min, f.logical_max
            );
        }
        return;
    }
    let _ = writeln!(o, "  No Set Constant Force Report on this interface.");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Collection;

    fn field(report_id: u8, link_usage: u16, usage: u16, bits: u16, min: i32, max: i32) -> Field {
        Field {
            kind: FieldKind::Value,
            report_id,
            usage_page: PID_PAGE,
            usage_min: usage,
            usage_max: usage,
            link_collection: 1,
            link_usage_page: PID_PAGE,
            link_usage,
            bit_size: bits,
            report_count: 1,
            logical_min: min,
            logical_max: max,
        }
    }

    fn wheel() -> Device {
        Device {
            vid: 0x346E,
            pid: 0x0006,
            manufacturer: "Gudsen".into(),
            product: "MOZA R12 Base".into(),
            interface: "mi_02".into(),
            usage_page: 0x01,
            usage: 0x04,
            output_len: 64,
            collections: vec![
                Collection {
                    usage_page: 0x01,
                    usage: 0x04,
                    parent: 0,
                },
                Collection {
                    usage_page: PID_PAGE,
                    usage: SET_CONSTANT_FORCE,
                    parent: 0,
                },
            ],
            output: vec![
                field(0x05, SET_CONSTANT_FORCE, MAGNITUDE, 16, -10000, 10000),
                field(0x05, SET_CONSTANT_FORCE, EFFECT_BLOCK_INDEX, 8, 1, 40),
            ],
            ..Device::default()
        }
    }

    fn keyboard() -> Device {
        Device {
            vid: 0x046D,
            pid: 0xC31C,
            product: "Keyboard".into(),
            usage_page: 0x01,
            usage: 0x06,
            ..Device::default()
        }
    }

    #[test]
    fn parses_vid_pid() {
        assert_eq!(parse_vid_pid("346e:0006"), Some((0x346E, 0x0006)));
        assert_eq!(parse_vid_pid("0x346E:0x6"), Some((0x346E, 0x0006)));
        assert_eq!(parse_vid_pid("346e"), None);
        assert_eq!(parse_vid_pid("zz:01"), None);
    }

    #[test]
    fn ffb_filter_picks_pid_devices_only() {
        assert!(Filter::Ffb.matches(&wheel()));
        assert!(!Filter::Ffb.matches(&keyboard()));
        assert!(Filter::All.matches(&keyboard()));
        assert!(Filter::VidPid(0x346E, 0x0006).matches(&wheel()));
        assert!(!Filter::VidPid(0x346E, 0x0007).matches(&wheel()));
    }

    #[test]
    fn report_lists_all_and_details_chosen() {
        let r = render("0.1.0", &[keyboard(), wheel()], Filter::Ffb);
        assert!(r.contains("2 HID interfaces found."));
        assert!(r.contains("046D:C31C"));
        assert!(r.contains("346E:0006  Gudsen MOZA R12 Base"));
        assert!(r.contains("[FFB]"));
        assert!(r.contains("== [1] 346E:0006 Gudsen MOZA R12 Base =="));
        assert!(!r.contains("== [0]"));
        assert!(r.contains("Set Constant Force Report: output report ID 0x05"));
        assert!(r.contains("Magnitude: 16 bits x 1, logical -10000..10000"));
        assert!(r.contains("Effect Block Index: 8 bits x 1, logical 1..40"));
    }

    #[test]
    fn report_says_when_nothing_matches() {
        let r = render("0.1.0", &[keyboard()], Filter::Ffb);
        assert!(r.contains("No devices matched"));
    }

    #[test]
    fn report_says_when_no_constant_force() {
        let mut d = wheel();
        d.output.clear();
        let r = render("0.1.0", &[d], Filter::All);
        assert!(r.contains("No Set Constant Force Report on this interface."));
        assert!(r.contains("Output reports:\n  (none)"));
    }
}
