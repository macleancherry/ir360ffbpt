//! DirectInput 8 backend (v0.1): one infinite constant force effect, whose
//! magnitude is updated per sample with `SetParameters`.

use std::ffi::c_void;

use windows::Win32::Devices::HumanInterfaceDevice::{
    DI8DEVCLASS_GAMECTRL, DICONSTANTFORCE, DIDATAFORMAT, DIDEVICEINSTANCEW,
    DIDEVICEOBJECTINSTANCEW, DIDFT_ANYINSTANCE, DIDFT_AXIS, DIDFT_FFACTUATOR, DIEB_NOTRIGGER,
    DIEDFL_ATTACHEDONLY, DIEDFL_FORCEFEEDBACK, DIEFF_CARTESIAN, DIEFF_OBJECTIDS,
    DIEFF_OBJECTOFFSETS, DIEFFECT, DIENUM_CONTINUE, DIEP_TYPESPECIFICPARAMS, DIERR_INPUTLOST,
    DIERR_NOTACQUIRED, DIERR_NOTEXCLUSIVEACQUIRED, DIOBJECTDATAFORMAT, DIPH_DEVICE,
    DIPROPAUTOCENTER_OFF, DIPROPDWORD, DIPROPHEADER, DIRECTINPUT_VERSION, DISCL_BACKGROUND,
    DISCL_EXCLUSIVE, DirectInput8Create, GUID_ConstantForce, GUID_XAxis, IDirectInput8W,
    IDirectInputDevice8W, IDirectInputEffect,
};
use windows::Win32::Foundation::{HINSTANCE, HWND};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_POPUP,
};
use windows::core::{BOOL, GUID, Interface, w};

use crate::select::{DeviceInfo, Wanted, select};
use crate::{Error, ForceOutput};

const DI_MAX: f32 = 10_000.0;
const INFINITE: u32 = u32::MAX;
const DIDF_ABSAXIS: u32 = 1;
const DIDFT_OPTIONAL: u32 = 0x8000_0000;
/// `DIPROP_AUTOCENTER` is `MAKEDIPROP(9)`: the pointer value 9, not a GUID.
const DIPROP_AUTOCENTER: *const GUID = 9 as *const GUID;

/// DirectInput constant force output.
pub struct DinputOutput {
    wanted: Wanted,
    chosen: Option<(DeviceInfo, bool)>,
    live: Option<Live>,
}

struct Live {
    // Field order is drop order: effect, device, then DirectInput itself.
    effect: IDirectInputEffect,
    device: IDirectInputDevice8W,
    _di: IDirectInput8W,
    hwnd: HWND,
    axis: u32,
    axis_flag: u32,
}

impl DinputOutput {
    /// `device` is the config string: a product name or `vid:pid`.
    pub fn new(device: &str) -> DinputOutput {
        DinputOutput {
            wanted: Wanted::parse(device),
            chosen: None,
            live: None,
        }
    }

    /// The device chosen by the last `start`, and whether it matched the
    /// config (false means it fell back to the first FFB device).
    pub fn chosen(&self) -> Option<&(DeviceInfo, bool)> {
        self.chosen.as_ref()
    }

    /// Attached force feedback game controllers.
    pub fn list() -> Result<Vec<DeviceInfo>, Error> {
        let di = create_di()?;
        Ok(enum_ffb(&di)?.into_iter().map(|(_, d)| d).collect())
    }

    fn open(&mut self) -> Result<Live, Error> {
        let di = create_di()?;
        let devices = enum_ffb(&di)?;
        let infos: Vec<_> = devices.iter().map(|(_, d)| d.clone()).collect();
        let (i, matched) = select(&infos, &self.wanted).ok_or(Error::NoDevice)?;
        self.chosen = Some((infos[i].clone(), matched));

        let mut device = None;
        // SAFETY: the GUID outlives the call; `device` is a valid out slot.
        unsafe { di.CreateDevice(&devices[i].0, &mut device, None) }.map_err(failed)?;
        let device = device.ok_or(Error::NoDevice)?;

        set_data_format(&device)?;
        let hwnd = hidden_window()?;
        let live = configure(di, device, hwnd);
        if live.is_err() {
            destroy_window(hwnd);
        }
        live
    }

    fn write(&self, live: &Live, magnitude: i32) -> Result<(), Error> {
        set_magnitude(&live.effect, live.axis, live.axis_flag, magnitude)
    }
}

impl ForceOutput for DinputOutput {
    fn start(&mut self) -> Result<(), Error> {
        self.live = None;
        self.live = Some(self.open()?);
        Ok(())
    }

    fn set(&mut self, f: f32) -> Result<(), Error> {
        let live = self.live.as_ref().ok_or(Error::NoDevice)?;
        let magnitude = (f.clamp(-1.0, 1.0) * DI_MAX).round() as i32;
        self.write(live, magnitude)
    }

    fn zero(&mut self) {
        if let Some(live) = &self.live {
            let _ = self.write(live, 0);
        }
    }

    fn emergency_zero(&self) -> Box<dyn Fn()> {
        match &self.live {
            Some(live) => {
                let (effect, axis, flag) = (live.effect.clone(), live.axis, live.axis_flag);
                Box::new(move || {
                    let _ = set_magnitude(&effect, axis, flag, 0);
                })
            }
            None => Box::new(|| {}),
        }
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        let _ = set_magnitude(&self.effect, self.axis, self.axis_flag, 0);
        // SAFETY: the effect and device are live COM objects owned here.
        unsafe {
            let _ = self.effect.Stop();
            let _ = self.device.Unacquire();
        }
        destroy_window(self.hwnd);
    }
}

/// The Windows message plus its HRESULT, so logs can be looked up.
fn describe(e: &windows::core::Error) -> String {
    format!("{} (0x{:08X})", e.message(), e.code().0 as u32)
}

fn failed(e: windows::core::Error) -> Error {
    Error::Failed(describe(&e))
}

fn lost_or_failed(e: windows::core::Error) -> Error {
    let code = e.code();
    if code == DIERR_INPUTLOST || code == DIERR_NOTACQUIRED || code.0 == DIERR_NOTEXCLUSIVEACQUIRED
    {
        Error::DeviceLost(describe(&e))
    } else {
        Error::Failed(describe(&e))
    }
}

fn create_di() -> Result<IDirectInput8W, Error> {
    // SAFETY: a null module name returns this exe's handle.
    let module = unsafe { GetModuleHandleW(None) }.map_err(failed)?;
    let mut raw: *mut c_void = std::ptr::null_mut();
    // SAFETY: the IID matches the interface we wrap `raw` in below.
    unsafe {
        DirectInput8Create(
            HINSTANCE(module.0),
            DIRECTINPUT_VERSION,
            &IDirectInput8W::IID,
            &mut raw,
            None,
        )
    }
    .map_err(failed)?;
    // SAFETY: on success `raw` is an owned IDirectInput8W reference.
    Ok(unsafe { IDirectInput8W::from_raw(raw) })
}

/// Attached FFB game controllers: instance GUID and info.
fn enum_ffb(di: &IDirectInput8W) -> Result<Vec<(GUID, DeviceInfo)>, Error> {
    unsafe extern "system" fn callback(inst: *mut DIDEVICEINSTANCEW, ctx: *mut c_void) -> BOOL {
        // SAFETY: DirectInput passes a valid instance; ctx is our Vec below.
        let (inst, out) = unsafe { (&*inst, &mut *(ctx as *mut Vec<(GUID, DeviceInfo)>)) };
        let name = wide(&inst.tszProductName);
        // For HID devices guidProduct.data1 is MAKELONG(VID, PID).
        let d1 = inst.guidProduct.data1;
        let info = DeviceInfo {
            name,
            vid: (d1 & 0xFFFF) as u16,
            pid: (d1 >> 16) as u16,
        };
        out.push((inst.guidInstance, info));
        BOOL(DIENUM_CONTINUE as i32)
    }
    let mut out: Vec<(GUID, DeviceInfo)> = Vec::new();
    // SAFETY: the callback only runs during this call, while `out` is alive.
    unsafe {
        di.EnumDevices(
            DI8DEVCLASS_GAMECTRL,
            Some(callback),
            &mut out as *mut _ as *mut c_void,
            DIEDFL_ATTACHEDONLY | DIEDFL_FORCEFEEDBACK,
        )
    }
    .map_err(failed)?;
    Ok(out)
}

/// FFB actuator axes (object IDs), first is used for the effect.
fn actuator_axes(device: &IDirectInputDevice8W) -> Vec<u32> {
    unsafe extern "system" fn callback(
        obj: *mut DIDEVICEOBJECTINSTANCEW,
        ctx: *mut c_void,
    ) -> BOOL {
        // SAFETY: DirectInput passes a valid object; ctx is our Vec below.
        let (obj, out) = unsafe { (&*obj, &mut *(ctx as *mut Vec<u32>)) };
        out.push(obj.dwType);
        BOOL(DIENUM_CONTINUE as i32)
    }
    let mut out: Vec<u32> = Vec::new();
    // SAFETY: the callback only runs during this call, while `out` is alive.
    let _ = unsafe {
        device.EnumObjects(
            Some(callback),
            &mut out as *mut _ as *mut c_void,
            DIDFT_AXIS | DIDFT_FFACTUATOR,
        )
    };
    out
}

fn wide(s: &[u16]) -> String {
    let end = s.iter().position(|&c| c == 0).unwrap_or(s.len());
    String::from_utf16_lossy(&s[..end]).trim().to_string()
}

/// A minimal data format (one optional X axis): DirectInput requires one
/// before Acquire. We never read input.
fn set_data_format(device: &IDirectInputDevice8W) -> Result<(), Error> {
    let mut objects = [DIOBJECTDATAFORMAT {
        pguid: &GUID_XAxis,
        dwOfs: 0,
        dwType: DIDFT_AXIS | DIDFT_ANYINSTANCE | DIDFT_OPTIONAL,
        dwFlags: 0,
    }];
    let mut format = DIDATAFORMAT {
        dwSize: size_of::<DIDATAFORMAT>() as u32,
        dwObjSize: size_of::<DIOBJECTDATAFORMAT>() as u32,
        dwFlags: DIDF_ABSAXIS,
        dwDataSize: 4,
        dwNumObjs: objects.len() as u32,
        rgodf: objects.as_mut_ptr(),
    };
    // SAFETY: format and objects are valid for the call; DirectInput copies them.
    unsafe { device.SetDataFormat(&mut format) }.map_err(failed)
}

fn hidden_window() -> Result<HWND, Error> {
    // SAFETY: a never-shown popup of the built-in STATIC class, owned by us.
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            w!("ffb360"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )
    }
    .map_err(failed)
}

fn destroy_window(hwnd: HWND) {
    // SAFETY: hwnd was created by hidden_window and is destroyed once.
    let _ = unsafe { DestroyWindow(hwnd) };
}

fn configure(di: IDirectInput8W, device: IDirectInputDevice8W, hwnd: HWND) -> Result<Live, Error> {
    // SAFETY: hwnd is a live top-level window of this process.
    unsafe { device.SetCooperativeLevel(hwnd, DISCL_EXCLUSIVE | DISCL_BACKGROUND) }
        .map_err(failed)?;

    let mut autocenter = DIPROPDWORD {
        diph: DIPROPHEADER {
            dwSize: size_of::<DIPROPDWORD>() as u32,
            dwHeaderSize: size_of::<DIPROPHEADER>() as u32,
            dwObj: 0,
            dwHow: DIPH_DEVICE,
        },
        dwData: DIPROPAUTOCENTER_OFF,
    };
    // SAFETY: DIPROP_AUTOCENTER is the documented property id; the struct is
    // a valid DIPROPDWORD. Failure is fine: not every wheel has autocenter.
    let _ = unsafe { device.SetProperty(DIPROP_AUTOCENTER, &mut autocenter.diph) };

    // SAFETY: cooperative level and data format are set.
    unsafe { device.Acquire() }.map_err(lost_or_failed)?;

    let (axis, axis_flag) = match actuator_axes(&device).first() {
        Some(&id) => (id, DIEFF_OBJECTIDS),
        None => (0, DIEFF_OBJECTOFFSETS), // X axis at offset 0 in our format
    };
    let mut axes = [axis];
    let mut direction = [0i32];
    let mut force = DICONSTANTFORCE { lMagnitude: 0 };
    let mut params = DIEFFECT {
        dwSize: size_of::<DIEFFECT>() as u32,
        dwFlags: DIEFF_CARTESIAN | axis_flag,
        dwDuration: INFINITE,
        dwSamplePeriod: 0,
        dwGain: 10_000,
        dwTriggerButton: DIEB_NOTRIGGER,
        dwTriggerRepeatInterval: 0,
        cAxes: 1,
        rgdwAxes: axes.as_mut_ptr(),
        rglDirection: direction.as_mut_ptr(),
        lpEnvelope: std::ptr::null_mut(),
        cbTypeSpecificParams: size_of::<DICONSTANTFORCE>() as u32,
        lpvTypeSpecificParams: &mut force as *mut _ as *mut c_void,
        dwStartDelay: 0,
    };
    let mut effect = None;
    // SAFETY: params and the arrays it points to outlive the call.
    unsafe { device.CreateEffect(&GUID_ConstantForce, &mut params, &mut effect, None) }
        .map_err(lost_or_failed)?;
    let effect = effect.ok_or_else(|| Error::Failed("no effect created".into()))?;
    // SAFETY: effect is a live, downloaded constant force effect.
    unsafe { effect.Start(1, 0) }.map_err(lost_or_failed)?;

    Ok(Live {
        effect,
        device,
        _di: di,
        hwnd,
        axis,
        axis_flag,
    })
}

/// Update only the constant force magnitude (-10000..=10000).
fn set_magnitude(
    effect: &IDirectInputEffect,
    axis: u32,
    axis_flag: u32,
    magnitude: i32,
) -> Result<(), Error> {
    let mut axes = [axis];
    let mut direction = [0i32];
    let mut force = DICONSTANTFORCE {
        lMagnitude: magnitude,
    };
    let mut params = DIEFFECT {
        dwSize: size_of::<DIEFFECT>() as u32,
        dwFlags: DIEFF_CARTESIAN | axis_flag,
        cAxes: 1,
        rgdwAxes: axes.as_mut_ptr(),
        rglDirection: direction.as_mut_ptr(),
        cbTypeSpecificParams: size_of::<DICONSTANTFORCE>() as u32,
        lpvTypeSpecificParams: &mut force as *mut _ as *mut c_void,
        ..Default::default()
    };
    // SAFETY: params and the data it points to outlive the call; only the
    // type-specific block is read because of DIEP_TYPESPECIFICPARAMS.
    unsafe { effect.SetParameters(&mut params, DIEP_TYPESPECIFICPARAMS) }.map_err(lost_or_failed)
}
