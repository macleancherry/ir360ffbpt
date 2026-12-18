//! Attach to a telemetry session and read the latest frame.

use crate::layout::{Header, SDK_VERSION, Var, VarType, find_var};
use crate::mem::Mem;

pub const SAMPLES_PER_TICK: usize = 6;
const TORQUE_VAR: &str = "SteeringWheelTorque_ST";
const ON_TRACK_VAR: &str = "IsOnTrack";
/// iRacing's Strength (Max force) slider in N·m. Optional: not every
/// session or build may publish it.
const MAX_FORCE_VAR: &str = "SteeringWheelMaxForceNm";
/// Car speed in m/s. Optional too.
const SPEED_VAR: &str = "Speed";
const MAX_READ_TRIES: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The map is too small to hold a header or the data it points at.
    Truncated,
    UnsupportedVersion(i32),
    /// iRacing is not running a session (status not connected).
    NotConnected,
    /// A required variable is missing (e.g. replay or spectating).
    MissingVar(&'static str),
    /// A variable has an unexpected type or count.
    BadVar(&'static str),
    /// The var table moved; call [`Session::attach`] again.
    SessionChanged,
    /// iRacing kept overwriting the buffer while we copied it.
    Torn,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Truncated => write!(f, "telemetry map truncated"),
            Error::UnsupportedVersion(v) => write!(f, "unsupported iRacing SDK version {v}"),
            Error::NotConnected => write!(f, "iRacing not in a session"),
            Error::MissingVar(n) => write!(f, "telemetry variable {n} missing"),
            Error::BadVar(n) => write!(f, "telemetry variable {n} has unexpected type or size"),
            Error::SessionChanged => write!(f, "telemetry layout changed"),
            Error::Torn => write!(f, "telemetry kept changing during read"),
        }
    }
}

impl std::error::Error for Error {}

/// One 60 Hz telemetry tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub tick: i32,
    /// Steering torque in N·m, oldest first, 1/360 s apart.
    pub torque: [f32; SAMPLES_PER_TICK],
    pub on_track: bool,
    /// iRacing's Strength in N·m, if published.
    pub max_force_nm: Option<f32>,
    /// Car speed in m/s, if published.
    pub speed_ms: Option<f32>,
}

/// Variable locations for one session, parsed once on attach.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    torque: Var,
    on_track: Var,
    max_force: Option<Var>,
    speed: Option<Var>,
    num_vars: i32,
    var_header_offset: i32,
    buf_len: i32,
}

impl Session {
    pub fn attach(mem: &(impl Mem + ?Sized)) -> Result<Session, Error> {
        let h = Header::read(mem).ok_or(Error::Truncated)?;
        check_header(&h)?;
        let torque = find_var(mem, &h, TORQUE_VAR).ok_or(Error::MissingVar(TORQUE_VAR))?;
        if torque.ty != VarType::Float || torque.count != SAMPLES_PER_TICK {
            return Err(Error::BadVar(TORQUE_VAR));
        }
        let on_track = find_var(mem, &h, ON_TRACK_VAR).ok_or(Error::MissingVar(ON_TRACK_VAR))?;
        if on_track.ty != VarType::Bool || on_track.count < 1 {
            return Err(Error::BadVar(ON_TRACK_VAR));
        }
        let row_len = usize::try_from(h.buf_len).map_err(|_| Error::Truncated)?;
        for (v, name) in [(torque, TORQUE_VAR), (on_track, ON_TRACK_VAR)] {
            let size = if v.ty == VarType::Float { 4 } else { 1 } * v.count;
            if v.offset + size > row_len {
                return Err(Error::BadVar(name));
            }
        }
        let optional = |name| {
            find_var(mem, &h, name)
                .filter(|v| v.ty == VarType::Float && v.count >= 1 && v.offset + 4 <= row_len)
        };
        let max_force = optional(MAX_FORCE_VAR);
        let speed = optional(SPEED_VAR);
        Ok(Session {
            torque,
            on_track,
            max_force,
            speed,
            num_vars: h.num_vars,
            var_header_offset: h.var_header_offset,
            buf_len: h.buf_len,
        })
    }

    /// Read the newest tick with a double-read check against torn reads.
    pub fn read_latest(&self, mem: &(impl Mem + ?Sized)) -> Result<Frame, Error> {
        for _ in 0..MAX_READ_TRIES {
            let h = Header::read(mem).ok_or(Error::Truncated)?;
            check_header(&h)?;
            if h.num_vars != self.num_vars
                || h.var_header_offset != self.var_header_offset
                || h.buf_len != self.buf_len
            {
                return Err(Error::SessionChanged);
            }
            let i = h.latest_buf();
            let buf = h.bufs[i];
            let row = usize::try_from(buf.buf_offset).map_err(|_| Error::Truncated)?;

            let mut t = [0u8; 4 * SAMPLES_PER_TICK];
            let mut on = [0u8; 1];
            if !mem.read(row + self.torque.offset, &mut t)
                || !mem.read(row + self.on_track.offset, &mut on)
            {
                return Err(Error::Truncated);
            }
            let max_force_nm = read_opt(mem, row, self.max_force);
            let speed_ms = read_opt(mem, row, self.speed);
            if mem.read_i32(Header::tick_offset(i)) != Some(buf.tick_count) {
                continue; // iRacing rewrote this buffer while we copied it
            }
            let mut torque = [0f32; SAMPLES_PER_TICK];
            for (k, s) in torque.iter_mut().enumerate() {
                *s = f32::from_le_bytes(t[k * 4..k * 4 + 4].try_into().unwrap());
            }
            return Ok(Frame {
                tick: buf.tick_count,
                torque,
                on_track: on[0] != 0,
                max_force_nm,
                speed_ms,
            });
        }
        Err(Error::Torn)
    }
}

fn read_opt(mem: &(impl Mem + ?Sized), row: usize, var: Option<Var>) -> Option<f32> {
    let v = var?;
    let mut b = [0u8; 4];
    mem.read(row + v.offset, &mut b)
        .then(|| f32::from_le_bytes(b))
}

/// The newest value of a single-float variable, if iRacing publishes it.
/// For diagnostics only: no torn-read check.
pub fn read_float(mem: &(impl Mem + ?Sized), name: &str) -> Option<f32> {
    let h = Header::read(mem)?;
    check_header(&h).ok()?;
    let v = find_var(mem, &h, name)?;
    if v.ty != VarType::Float || v.count < 1 {
        return None;
    }
    let row = usize::try_from(h.bufs[h.latest_buf()].buf_offset).ok()?;
    let mut b = [0u8; 4];
    mem.read(row + v.offset, &mut b)
        .then(|| f32::from_le_bytes(b))
}

fn check_header(h: &Header) -> Result<(), Error> {
    if h.ver != SDK_VERSION {
        return Err(Error::UnsupportedVersion(h.ver));
    }
    if !h.connected() {
        return Err(Error::NotConnected);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{HookMem, ImageBuilder};

    const T: [f32; 6] = [1.0, -2.5, 3.25, 0.0, -0.125, 11.5];

    fn image() -> Vec<u8> {
        ImageBuilder::new()
            .torque(T)
            .on_track(true)
            .tick(1234)
            .build()
    }

    #[test]
    fn reads_torque_tick_and_on_track() {
        let img = image();
        let s = Session::attach(&img).unwrap();
        let f = s.read_latest(&img).unwrap();
        assert_eq!(f.tick, 1234);
        assert_eq!(f.torque, T);
        assert!(f.on_track);
    }

    #[test]
    fn picks_newest_of_several_buffers() {
        let img = ImageBuilder::new()
            .num_buf(3)
            .buffer(0, 10, [0.0; 6], false)
            .buffer(1, 12, T, true)
            .buffer(2, 11, [9.0; 6], false)
            .build();
        let f = Session::attach(&img).unwrap().read_latest(&img).unwrap();
        assert_eq!((f.tick, f.torque, f.on_track), (12, T, true));
    }

    #[test]
    fn reads_a_single_float_by_name() {
        let img = image();
        assert_eq!(read_float(&img, "SteeringWheelTorque"), Some(0.0));
        assert_eq!(read_float(&img, "IsOnTrack"), None); // not a float
        assert_eq!(read_float(&img, "SteeringWheelMaxForceNm"), None);
        let img = ImageBuilder::new().status(0).build();
        assert_eq!(read_float(&img, "SteeringWheelTorque"), None);
    }

    #[test]
    fn reads_max_force_when_published() {
        let img = ImageBuilder::new().max_force(39.6).build();
        let f = Session::attach(&img).unwrap().read_latest(&img).unwrap();
        assert_eq!(f.max_force_nm, Some(39.6));
        assert_eq!(f.speed_ms, None);
        let f = Session::attach(&image())
            .unwrap()
            .read_latest(&image())
            .unwrap();
        assert_eq!(f.max_force_nm, None);
    }

    #[test]
    fn reads_speed_when_published() {
        let img = ImageBuilder::new().speed(12.5).build();
        let f = Session::attach(&img).unwrap().read_latest(&img).unwrap();
        assert_eq!((f.speed_ms, f.max_force_nm), (Some(12.5), None));
    }

    #[test]
    fn off_track() {
        let img = ImageBuilder::new().on_track(false).build();
        assert!(
            !Session::attach(&img)
                .unwrap()
                .read_latest(&img)
                .unwrap()
                .on_track
        );
    }

    #[test]
    fn not_connected_and_bad_version() {
        let img = ImageBuilder::new().status(0).build();
        assert_eq!(Session::attach(&img), Err(Error::NotConnected));
        let img = ImageBuilder::new().version(1).build();
        assert_eq!(Session::attach(&img), Err(Error::UnsupportedVersion(1)));
    }

    #[test]
    fn session_ending_after_attach_is_not_connected() {
        let mut img = image();
        let s = Session::attach(&img).unwrap();
        img[4..8].copy_from_slice(&0i32.to_le_bytes());
        assert_eq!(s.read_latest(&img), Err(Error::NotConnected));
    }

    #[test]
    fn missing_or_wrong_torque_var() {
        let img = ImageBuilder::new().without_torque().build();
        assert_eq!(
            Session::attach(&img),
            Err(Error::MissingVar("SteeringWheelTorque_ST"))
        );
        let img = ImageBuilder::new().torque_count(1).build();
        assert_eq!(
            Session::attach(&img),
            Err(Error::BadVar("SteeringWheelTorque_ST"))
        );
    }

    #[test]
    fn truncated_map() {
        let img = image();
        assert_eq!(Session::attach(&img[..50]), Err(Error::Truncated));
        let s = Session::attach(&img).unwrap();
        let row0 = i32::from_le_bytes(img[52..56].try_into().unwrap()) as usize;
        assert_eq!(s.read_latest(&img[..row0 + 4]), Err(Error::Truncated));
    }

    #[test]
    fn layout_change_needs_reattach() {
        let s = Session::attach(&image()).unwrap();
        let other = ImageBuilder::new().extra_vars(3).build();
        assert_eq!(s.read_latest(&other), Err(Error::SessionChanged));
    }

    #[test]
    fn torn_read_is_retried() {
        // Old data in the buffer; iRacing finishes writing new data and bumps
        // the tick between our copy and the re-read. Retry gets the new data.
        let old = ImageBuilder::new().torque([0.5; 6]).tick(1).build();
        let new = ImageBuilder::new().torque(T).tick(2).build();
        let s = Session::attach(&old).unwrap();
        let mem = HookMem::new(old, move |reads, img| {
            if reads == 3 {
                *img = new.clone();
            }
        });
        let f = s.read_latest(&mem).unwrap();
        assert_eq!((f.tick, f.torque), (2, T));
    }

    #[test]
    fn always_torn_gives_up() {
        let img = image();
        let s = Session::attach(&img).unwrap();
        let mem = HookMem::new(img, |_, img| {
            // Bump buffer 0's tick on every read.
            let t = i32::from_le_bytes(img[48..52].try_into().unwrap()) + 1;
            img[48..52].copy_from_slice(&t.to_le_bytes());
        });
        assert_eq!(s.read_latest(&mem), Err(Error::Torn));
    }

    #[test]
    fn fixture_snapshot() {
        let img = include_bytes!("../tests/fixtures/synthetic.bin");
        let s = Session::attach(&img[..]).unwrap();
        let f = s.read_latest(&img[..]).unwrap();
        assert_eq!(f.tick, crate::testing::FIXTURE_TICK);
        assert_eq!(f.torque, crate::testing::FIXTURE_TORQUE);
        assert!(f.on_track);
    }

    /// Regenerate with `cargo test -p irsdk -- --ignored write_fixture`.
    #[test]
    #[ignore]
    fn write_fixture() {
        std::fs::write(
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/synthetic.bin"),
            crate::testing::fixture(),
        )
        .unwrap();
    }
}
