//! Plain data describing HID devices. Filled in by the Windows layer,
//! formatted by `report`, and constructed directly in tests.

/// HID usage page for Physical Interface Devices (force feedback).
pub const PID_PAGE: u16 = 0x0F;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Device {
    pub vid: u16,
    pub pid: u16,
    pub version: u16,
    pub manufacturer: String,
    pub product: String,
    /// Interface and collection tokens from the device path (`mi_02 col01`).
    /// The full path is not kept because it can contain a serial number.
    pub interface: String,
    pub usage_page: u16,
    pub usage: u16,
    pub input_len: u16,
    pub output_len: u16,
    pub feature_len: u16,
    pub collections: Vec<Collection>,
    pub output: Vec<Field>,
    pub feature: Vec<Field>,
    /// Set when the device could be listed but not fully read.
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Collection {
    pub usage_page: u16,
    pub usage: u16,
    pub parent: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    Value,
    Button,
}

/// One value or button cap from an output or feature report.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Field {
    pub kind: FieldKind,
    pub report_id: u8,
    pub usage_page: u16,
    pub usage_min: u16,
    pub usage_max: u16,
    pub link_collection: u16,
    pub link_usage_page: u16,
    pub link_usage: u16,
    pub bit_size: u16,
    pub report_count: u16,
    pub logical_min: i32,
    pub logical_max: i32,
}

impl Device {
    /// True if any collection or output/feature field is on the PID page.
    pub fn has_pid(&self) -> bool {
        self.usage_page == PID_PAGE
            || self.collections.iter().any(|c| c.usage_page == PID_PAGE)
            || self
                .output
                .iter()
                .chain(&self.feature)
                .any(|f| f.usage_page == PID_PAGE || f.link_usage_page == PID_PAGE)
    }
}

/// `mi_02 col01` style tokens from a device path, dropping everything else
/// (the instance part can contain a serial number).
pub fn interface_tokens(path: &str) -> String {
    path.to_ascii_lowercase()
        .split(['#', '&', '\\'])
        .filter(|t| t.starts_with("mi_") || t.starts_with("col"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interface_tokens_keep_mi_and_col_only() {
        let p = r"\\?\HID#VID_346E&PID_0006&MI_02&Col01#8&1a2b3c4d&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        assert_eq!(interface_tokens(p), "mi_02 col01");
        assert_eq!(
            interface_tokens(r"\\?\HID#VID_046D&PID_C31C#7&abc&0&0000#{x}"),
            ""
        );
    }

    #[test]
    fn has_pid_from_collections_or_fields() {
        let mut d = Device::default();
        assert!(!d.has_pid());
        d.collections.push(Collection {
            usage_page: PID_PAGE,
            usage: 0x73,
            parent: 0,
        });
        assert!(d.has_pid());
    }
}
