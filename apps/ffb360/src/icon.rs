//! ffb360's icons, drawn in code at whatever size Windows asks for: a
//! steering wheel coloured by state. No image files or resource compiler.
//!
//! - Waiting for iRacing: grey rim only
//! - Connected: blue wheel
//! - Streaming: green wheel
//! - Error: red rim with a slash (a "no" sign)

use crate::shared::Status;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Look {
    Waiting,
    Connected,
    Streaming,
    Error,
}

impl Look {
    pub fn of(status: &Status) -> Look {
        match status {
            Status::WaitingForIracing => Look::Waiting,
            Status::Connected => Look::Connected,
            Status::Streaming => Look::Streaming,
            Status::Error(_) => Look::Error,
        }
    }

    fn colour(self) -> [u8; 3] {
        match self {
            Look::Waiting => [0x9A, 0xA0, 0xA6],
            Look::Connected => [0x3B, 0x82, 0xF6],
            Look::Streaming => [0x22, 0xC5, 0x5E],
            Look::Error => [0xEF, 0x44, 0x44],
        }
    }
}

/// Supersampling per axis, for smooth edges at 16 px.
const SS: u32 = 4;

/// Is the point (x, y), in -1..1 with y down, inside the shape?
fn inside(look: Look, x: f32, y: f32) -> bool {
    let r = (x * x + y * y).sqrt();
    let rim = (0.70..=0.96).contains(&r);
    match look {
        Look::Waiting => return rim,
        Look::Error => {
            return rim || ((x - y).abs() <= 0.16 * std::f32::consts::SQRT_2 && r < 0.96);
        }
        _ => {}
    }
    let hub = r <= 0.26;
    // Spokes left, right and down, from the hub to the rim.
    let spoke = r < 0.8 && ((y.abs() <= 0.1 && x.abs() >= 0.1) || (x.abs() <= 0.1 && y >= 0.1));
    rim || hub || spoke
}

/// `size`×`size` pixels, top row first, as premultiplied BGRA `u32`s
/// (0xAARRGGBB), the layout a 32-bit Windows DIB wants.
pub fn render(look: Look, size: u32) -> Vec<u32> {
    let [r, g, b] = look.colour();
    let n = size * SS;
    let mut out = Vec::with_capacity((size * size) as usize);
    for py in 0..size {
        for px in 0..size {
            let mut hits = 0;
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = ((px * SS + sx) as f32 + 0.5) / n as f32 * 2.0 - 1.0;
                    let y = ((py * SS + sy) as f32 + 0.5) / n as f32 * 2.0 - 1.0;
                    hits += u32::from(inside(look, x, y));
                }
            }
            let a = hits * 255 / (SS * SS);
            let pre = |c: u8| c as u32 * a / 255;
            out.push(a << 24 | pre(r) << 16 | pre(g) << 8 | pre(b));
        }
    }
    out
}

#[cfg(windows)]
pub use win::{for_look, small_size};

#[cfg(windows)]
mod win {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
        DeleteObject,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateIconIndirect, GetSystemMetrics, HICON, ICONINFO, SM_CXSMICON,
    };

    use super::{Look, render};

    thread_local! {
        static CACHE: RefCell<HashMap<(Look, u32), HICON>> = RefCell::new(HashMap::new());
    }

    /// The tray's icon size (16 px at 100% scaling).
    pub fn small_size() -> u32 {
        // SAFETY: a plain metrics query.
        let s = unsafe { GetSystemMetrics(SM_CXSMICON) };
        if s > 0 { s as u32 } else { 16 }
    }

    /// The icon for `look` at `size` px, made once per thread and kept for
    /// the life of the process.
    pub fn for_look(look: Look, size: u32) -> HICON {
        CACHE.with(|c| {
            *c.borrow_mut()
                .entry((look, size))
                .or_insert_with(|| make(&render(look, size), size).unwrap_or_default())
        })
    }

    fn make(pixels: &[u32], size: u32) -> Option<HICON> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size as i32,
                biHeight: -(size as i32), // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        // SAFETY: a 32-bit top-down DIB of size×size; `bits` receives its
        // pixel memory, which we fill with exactly size×size u32s. Both
        // bitmaps are copied by CreateIconIndirect and deleted after.
        unsafe {
            let color = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u32>(), pixels.len());
            let mask = CreateBitmap(size as i32, size as i32, 1, 1, None);
            let icon = CreateIconIndirect(&ICONINFO {
                fIcon: true.into(),
                hbmMask: mask,
                hbmColor: color,
                ..Default::default()
            });
            let _ = DeleteObject(color.into());
            let _ = DeleteObject(mask.into());
            icon.ok()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Look; 4] = [Look::Waiting, Look::Connected, Look::Streaming, Look::Error];

    fn alpha(p: u32) -> u32 {
        p >> 24
    }

    #[test]
    fn sizes_and_transparent_corners() {
        for look in ALL {
            for size in [16, 20, 24, 32] {
                let px = render(look, size);
                assert_eq!(px.len(), (size * size) as usize);
                assert_eq!(alpha(px[0]), 0, "{look:?} {size}");
                assert_eq!(alpha(px[px.len() - 1]), 0);
            }
        }
    }

    #[test]
    fn looks_differ_in_shape_not_just_colour() {
        let at = |look, x: u32, y: u32| alpha(render(look, 32)[(y * 32 + x) as usize]);
        // Centre: hub on a wheel, empty in the waiting rim.
        assert_eq!(at(Look::Waiting, 16, 16), 0);
        assert_eq!(at(Look::Connected, 16, 16), 255);
        // Top-left, between rim and hub: only the error slash is there.
        assert_eq!(at(Look::Connected, 10, 10), 0);
        assert_eq!(at(Look::Error, 10, 10), 255);
        // The error sign has no hub.
        assert_eq!(at(Look::Error, 16, 16), 255);
        assert_eq!(at(Look::Error, 8, 16), 0);
        // Left spoke.
        assert_eq!(at(Look::Streaming, 8, 16), 255);
    }

    #[test]
    fn colour_is_premultiplied() {
        let px = render(Look::Streaming, 32);
        for p in px {
            let a = alpha(p);
            assert!((p >> 16 & 0xFF) <= a && (p >> 8 & 0xFF) <= a && (p & 0xFF) <= a);
        }
        assert_eq!(Look::of(&Status::Streaming), Look::Streaming);
    }

    #[test]
    #[ignore = "run by hand: writes raw RGBA previews for docs"]
    fn write_previews() {
        let dir = std::env::var("ICON_PREVIEW_DIR").unwrap();
        for (i, look) in ALL.into_iter().enumerate() {
            for size in [16u32, 32] {
                let bytes: Vec<u8> = render(look, size)
                    .into_iter()
                    .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, p as u8, (p >> 24) as u8])
                    .collect();
                std::fs::write(format!("{dir}/{i}-{size}.rgba"), bytes).unwrap();
            }
        }
    }
}
