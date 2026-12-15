//! Windows HID enumeration. Every `unsafe` call lives in a small wrapper.
//!
//! Devices are opened with zero access rights (query only), so this never
//! takes or disturbs a device another app is using.

use std::ffi::c_void;

use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW,
    CM_Get_Device_Interface_ListW, CR_BUFFER_SMALL, CR_SUCCESS,
};
use windows::Win32::Devices::HumanInterfaceDevice::{
    HIDD_ATTRIBUTES, HIDP_BUTTON_CAPS, HIDP_CAPS, HIDP_LINK_COLLECTION_NODE, HIDP_REPORT_TYPE,
    HIDP_STATUS_SUCCESS, HIDP_VALUE_CAPS, HidD_FreePreparsedData, HidD_GetAttributes,
    HidD_GetHidGuid, HidD_GetManufacturerString, HidD_GetPreparsedData, HidD_GetProductString,
    HidP_Feature, HidP_GetButtonCaps, HidP_GetCaps, HidP_GetLinkCollectionNodes, HidP_GetValueCaps,
    HidP_Output, PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Console::GetConsoleProcessList;
use windows::core::{GUID, PCWSTR};

use crate::model::{Collection, Device, Field, FieldKind, interface_tokens};

/// Read every present HID interface.
pub fn enumerate() -> Result<Vec<Device>, String> {
    Ok(interface_paths()?.iter().map(|p| read_device(p)).collect())
}

/// True when this process owns its console, i.e. it was double-clicked
/// rather than run from a terminal, so the window would close at once.
pub fn owns_console() -> bool {
    let mut ids = [0u32; 2];
    // SAFETY: the buffer is valid for its length; the call only writes into it.
    unsafe { GetConsoleProcessList(&mut ids) == 1 }
}

fn hid_guid() -> GUID {
    // SAFETY: no arguments; returns the HID interface class GUID.
    unsafe { HidD_GetHidGuid() }
}

/// Null-terminated wide device paths of all present HID interfaces.
fn interface_paths() -> Result<Vec<Vec<u16>>, String> {
    let guid = hid_guid();
    // The list can grow between the size and list calls; retry a few times.
    for _ in 0..5 {
        let mut len = 0u32;
        // SAFETY: `len` and `guid` outlive the call; null device ID means all.
        let cr = unsafe {
            CM_Get_Device_Interface_List_SizeW(
                &mut len,
                &guid,
                PCWSTR::null(),
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
            )
        };
        if cr != CR_SUCCESS {
            return Err(format!(
                "CM_Get_Device_Interface_List_SizeW failed: {}",
                cr.0
            ));
        }
        let mut buf = vec![0u16; len as usize];
        // SAFETY: `buf` is valid for `buf.len()` u16s; `guid` outlives the call.
        let cr = unsafe {
            CM_Get_Device_Interface_ListW(
                &guid,
                PCWSTR::null(),
                &mut buf,
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
            )
        };
        if cr == CR_BUFFER_SMALL {
            continue;
        }
        if cr != CR_SUCCESS {
            return Err(format!("CM_Get_Device_Interface_ListW failed: {}", cr.0));
        }
        return Ok(buf
            .split(|&c| c == 0)
            .filter(|s| !s.is_empty())
            .map(|s| s.iter().copied().chain([0]).collect())
            .collect());
    }
    Err("HID device list kept changing; try again".into())
}

/// Owned file handle, closed on drop.
struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateFileW and is closed exactly once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn open_query_only(path: &[u16]) -> Result<Handle, String> {
    // SAFETY: `path` is null-terminated (see interface_paths) and outlives the
    // call. Access 0 asks for attributes only, never read or write.
    unsafe {
        CreateFileW(
            PCWSTR(path.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    }
    .map(Handle)
    .map_err(|e| format!("open failed: {e}"))
}

/// Preparsed report descriptor data, freed on drop.
struct Preparsed(PHIDP_PREPARSED_DATA);

impl Drop for Preparsed {
    fn drop(&mut self) {
        // SAFETY: allocated by HidD_GetPreparsedData and freed exactly once.
        unsafe { HidD_FreePreparsedData(self.0) };
    }
}

fn preparsed(h: &Handle) -> Result<Preparsed, String> {
    let mut p = PHIDP_PREPARSED_DATA::default();
    // SAFETY: `h` is an open HID handle; `p` is a valid out pointer.
    if unsafe { HidD_GetPreparsedData(h.0, &mut p) } == 0 {
        return Err("HidD_GetPreparsedData failed".into());
    }
    Ok(Preparsed(p))
}

fn attributes(h: &Handle) -> Option<HIDD_ATTRIBUTES> {
    let mut a = HIDD_ATTRIBUTES {
        Size: size_of::<HIDD_ATTRIBUTES>() as u32,
        ..Default::default()
    };
    // SAFETY: `h` is an open HID handle; `a` is a valid, sized out struct.
    (unsafe { HidD_GetAttributes(h.0, &mut a) } != 0).then_some(a)
}

type StringFn = unsafe fn(HANDLE, *mut c_void, u32) -> u8;

fn hid_string(h: &Handle, f: StringFn) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: `buf` is valid for its size in bytes, which is what we pass.
    let ok = unsafe { f(h.0, buf.as_mut_ptr().cast(), size_of_val(&buf) as u32) } != 0;
    if !ok {
        return String::new();
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_string()
}

fn caps(p: &Preparsed) -> Result<HIDP_CAPS, String> {
    let mut c = HIDP_CAPS::default();
    // SAFETY: `p` holds valid preparsed data; `c` is a valid out struct.
    if unsafe { HidP_GetCaps(p.0, &mut c) } != HIDP_STATUS_SUCCESS {
        return Err("HidP_GetCaps failed".into());
    }
    Ok(c)
}

fn collections(p: &Preparsed, count: u16) -> Vec<Collection> {
    let mut nodes = vec![HIDP_LINK_COLLECTION_NODE::default(); count as usize];
    let mut len = count as u32;
    // SAFETY: `nodes` holds `len` elements; the call writes at most `len`.
    if unsafe { HidP_GetLinkCollectionNodes(nodes.as_mut_ptr(), &mut len, p.0) }
        != HIDP_STATUS_SUCCESS
    {
        return Vec::new();
    }
    nodes.truncate(len as usize);
    nodes
        .iter()
        .map(|n| Collection {
            usage_page: n.LinkUsagePage,
            usage: n.LinkUsage,
            parent: n.Parent,
        })
        .collect()
}

fn value_fields(p: &Preparsed, kind: HIDP_REPORT_TYPE, count: u16) -> Vec<Field> {
    let mut vc = vec![HIDP_VALUE_CAPS::default(); count as usize];
    let mut len = count;
    // SAFETY: `vc` holds `len` elements; the call writes at most `len`.
    if count == 0
        || unsafe { HidP_GetValueCaps(kind, vc.as_mut_ptr(), &mut len, p.0) } != HIDP_STATUS_SUCCESS
    {
        return Vec::new();
    }
    vc.truncate(len as usize);
    vc.iter()
        .map(|c| {
            // SAFETY: both union arms are plain u16s; IsRange says which applies.
            let (min, max) = unsafe {
                if c.IsRange != 0 {
                    (c.Anonymous.Range.UsageMin, c.Anonymous.Range.UsageMax)
                } else {
                    (c.Anonymous.NotRange.Usage, c.Anonymous.NotRange.Usage)
                }
            };
            Field {
                kind: FieldKind::Value,
                report_id: c.ReportID,
                usage_page: c.UsagePage,
                usage_min: min,
                usage_max: max,
                link_collection: c.LinkCollection,
                link_usage_page: c.LinkUsagePage,
                link_usage: c.LinkUsage,
                bit_size: c.BitSize,
                report_count: c.ReportCount,
                logical_min: c.LogicalMin,
                logical_max: c.LogicalMax,
            }
        })
        .collect()
}

fn button_fields(p: &Preparsed, kind: HIDP_REPORT_TYPE, count: u16) -> Vec<Field> {
    let mut bc = vec![HIDP_BUTTON_CAPS::default(); count as usize];
    let mut len = count;
    // SAFETY: `bc` holds `len` elements; the call writes at most `len`.
    if count == 0
        || unsafe { HidP_GetButtonCaps(kind, bc.as_mut_ptr(), &mut len, p.0) }
            != HIDP_STATUS_SUCCESS
    {
        return Vec::new();
    }
    bc.truncate(len as usize);
    bc.iter()
        .map(|c| {
            // SAFETY: both union arms are plain u16s; IsRange says which applies.
            let (min, max) = unsafe {
                if c.IsRange != 0 {
                    (c.Anonymous.Range.UsageMin, c.Anonymous.Range.UsageMax)
                } else {
                    (c.Anonymous.NotRange.Usage, c.Anonymous.NotRange.Usage)
                }
            };
            Field {
                kind: FieldKind::Button,
                report_id: c.ReportID,
                usage_page: c.UsagePage,
                usage_min: min,
                usage_max: max,
                link_collection: c.LinkCollection,
                link_usage_page: c.LinkUsagePage,
                link_usage: c.LinkUsage,
                bit_size: 1,
                report_count: c.ReportCount,
                logical_min: 0,
                logical_max: 1,
            }
        })
        .collect()
}

fn read_device(path: &[u16]) -> Device {
    let path_str = String::from_utf16_lossy(&path[..path.len() - 1]);
    let mut d = Device {
        interface: interface_tokens(&path_str),
        ..Device::default()
    };
    if let Err(e) = fill(&mut d, path) {
        d.error = Some(e);
    }
    d
}

fn fill(d: &mut Device, path: &[u16]) -> Result<(), String> {
    let h = open_query_only(path)?;
    if let Some(a) = attributes(&h) {
        d.vid = a.VendorID;
        d.pid = a.ProductID;
        d.version = a.VersionNumber;
    }
    d.manufacturer = hid_string(&h, HidD_GetManufacturerString);
    d.product = hid_string(&h, HidD_GetProductString);

    let p = preparsed(&h)?;
    let c = caps(&p)?;
    d.usage_page = c.UsagePage;
    d.usage = c.Usage;
    d.input_len = c.InputReportByteLength;
    d.output_len = c.OutputReportByteLength;
    d.feature_len = c.FeatureReportByteLength;
    d.collections = collections(&p, c.NumberLinkCollectionNodes);
    d.output = value_fields(&p, HidP_Output, c.NumberOutputValueCaps);
    d.output
        .extend(button_fields(&p, HidP_Output, c.NumberOutputButtonCaps));
    d.feature = value_fields(&p, HidP_Feature, c.NumberFeatureValueCaps);
    d.feature
        .extend(button_fields(&p, HidP_Feature, c.NumberFeatureButtonCaps));
    Ok(())
}
