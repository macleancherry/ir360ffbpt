//! Builds synthetic telemetry memory images for tests.

use std::cell::{Cell, RefCell};

use crate::layout::{HEADER_SIZE, MAX_BUFS, VAR_BUF_OFFSET, VAR_BUF_SIZE, VAR_HEADER_SIZE};
use crate::mem::Mem;

pub const FIXTURE_TICK: i32 = 987_654;
pub const FIXTURE_TORQUE: [f32; 6] = [4.75, 4.8125, 4.875, 4.9375, 5.0, -5.0625];

/// The committed fixture: 3 buffers, decoy vars around the ones we read.
pub fn fixture() -> Vec<u8> {
    ImageBuilder::new()
        .extra_vars(5)
        .num_buf(3)
        .buffer(0, FIXTURE_TICK - 2, [1.0; 6], true)
        .buffer(1, FIXTURE_TICK - 1, [2.0; 6], true)
        .buffer(2, FIXTURE_TICK, FIXTURE_TORQUE, true)
        .build()
}

struct VarDef {
    name: &'static str,
    ty: i32,
    count: usize,
}

pub struct ImageBuilder {
    version: i32,
    status: i32,
    num_buf: usize,
    extra_vars: usize,
    torque: bool,
    torque_count: usize,
    max_force: Option<f32>,
    speed: Option<f32>,
    bufs: [(i32, [f32; 6], bool); MAX_BUFS],
}

impl ImageBuilder {
    pub fn new() -> Self {
        ImageBuilder {
            version: 2,
            status: 1,
            num_buf: 1,
            extra_vars: 0,
            torque: true,
            torque_count: 6,
            max_force: None,
            speed: None,
            bufs: [(1, [0.0; 6], true); MAX_BUFS],
        }
    }
    pub fn version(mut self, v: i32) -> Self {
        self.version = v;
        self
    }
    pub fn status(mut self, s: i32) -> Self {
        self.status = s;
        self
    }
    pub fn num_buf(mut self, n: usize) -> Self {
        self.num_buf = n;
        self
    }
    pub fn extra_vars(mut self, n: usize) -> Self {
        self.extra_vars = n;
        self
    }
    pub fn without_torque(mut self) -> Self {
        self.torque = false;
        self
    }
    pub fn torque_count(mut self, n: usize) -> Self {
        self.torque_count = n;
        self
    }
    /// Publish SteeringWheelMaxForceNm with this value in every buffer.
    pub fn max_force(mut self, nm: f32) -> Self {
        self.max_force = Some(nm);
        self
    }
    /// Publish Speed (m/s) with this value in every buffer.
    pub fn speed(mut self, ms: f32) -> Self {
        self.speed = Some(ms);
        self
    }
    pub fn tick(mut self, t: i32) -> Self {
        self.bufs[0].0 = t;
        self
    }
    pub fn torque(mut self, t: [f32; 6]) -> Self {
        self.bufs[0].1 = t;
        self
    }
    pub fn on_track(mut self, o: bool) -> Self {
        self.bufs[0].2 = o;
        self
    }
    pub fn buffer(mut self, i: usize, tick: i32, t: [f32; 6], on: bool) -> Self {
        self.bufs[i] = (tick, t, on);
        self
    }

    pub fn build(self) -> Vec<u8> {
        let mut vars = vec![VarDef {
            name: "SessionTime",
            ty: 5,
            count: 1,
        }];
        let decoys = [
            "Speed", "RPM", "Gear", "Throttle", "Brake", "Clutch", "LapDist",
        ];
        for name in decoys.iter().take(self.extra_vars) {
            vars.push(VarDef {
                name,
                ty: 4,
                count: 1,
            });
        }
        if self.torque {
            vars.push(VarDef {
                name: "SteeringWheelTorque_ST",
                ty: 4,
                count: self.torque_count,
            });
        }
        vars.push(VarDef {
            name: "IsOnTrack",
            ty: 1,
            count: 1,
        });
        vars.push(VarDef {
            name: "SteeringWheelTorque",
            ty: 4,
            count: 1,
        });
        let optional = [
            ("SteeringWheelMaxForceNm", self.max_force),
            ("Speed", self.speed),
        ];
        for (name, v) in optional {
            if v.is_some() {
                vars.push(VarDef {
                    name,
                    ty: 4,
                    count: 1,
                });
            }
        }

        // Row layout: each var packed in order, 4-byte aligned.
        let mut offsets = Vec::new();
        let mut row_len = 0usize;
        for v in &vars {
            offsets.push(row_len);
            let size = match v.ty {
                5 => 8,
                1 => 1,
                _ => 4,
            } * v.count;
            row_len += size.div_ceil(4) * 4;
        }

        let var_header_offset = HEADER_SIZE;
        let first_row = var_header_offset + vars.len() * VAR_HEADER_SIZE;
        let mut img = vec![0u8; first_row + MAX_BUFS * row_len];
        let put = |img: &mut Vec<u8>, at: usize, v: i32| {
            img[at..at + 4].copy_from_slice(&v.to_le_bytes())
        };

        put(&mut img, 0, self.version);
        put(&mut img, 4, self.status);
        put(&mut img, 8, 60);
        put(&mut img, 24, vars.len() as i32);
        put(&mut img, 28, var_header_offset as i32);
        put(&mut img, 32, self.num_buf as i32);
        put(&mut img, 36, row_len as i32);

        for (k, v) in vars.iter().enumerate() {
            let at = var_header_offset + k * VAR_HEADER_SIZE;
            put(&mut img, at, v.ty);
            put(&mut img, at + 4, offsets[k] as i32);
            put(&mut img, at + 8, v.count as i32);
            img[at + 16..at + 16 + v.name.len()].copy_from_slice(v.name.as_bytes());
        }

        let torque_idx = vars.iter().position(|v| v.name == "SteeringWheelTorque_ST");
        let on_idx = vars.iter().position(|v| v.name == "IsOnTrack").unwrap();
        for (b, (tick, t, on)) in self.bufs.iter().enumerate().take(self.num_buf) {
            let row = first_row + b * row_len;
            put(&mut img, VAR_BUF_OFFSET + b * VAR_BUF_SIZE, *tick);
            put(&mut img, VAR_BUF_OFFSET + b * VAR_BUF_SIZE + 4, row as i32);
            if let Some(ti) = torque_idx {
                for (s, val) in t.iter().take(vars[ti].count).enumerate() {
                    let at = row + offsets[ti] + s * 4;
                    img[at..at + 4].copy_from_slice(&val.to_le_bytes());
                }
            }
            img[row + offsets[on_idx]] = u8::from(*on);
            for (name, v) in optional {
                let Some(v) = v else { continue };
                let k = vars.iter().position(|d| d.name == name).unwrap();
                let at = row + offsets[k];
                img[at..at + 4].copy_from_slice(&v.to_le_bytes());
            }
        }
        img
    }
}

/// A memory image that calls a hook before every read, to simulate iRacing
/// writing while we read.
pub struct HookMem<F: Fn(usize, &mut Vec<u8>)> {
    img: RefCell<Vec<u8>>,
    reads: Cell<usize>,
    hook: F,
}

impl<F: Fn(usize, &mut Vec<u8>)> HookMem<F> {
    pub fn new(img: Vec<u8>, hook: F) -> Self {
        HookMem {
            img: RefCell::new(img),
            reads: Cell::new(0),
            hook,
        }
    }
}

impl<F: Fn(usize, &mut Vec<u8>)> Mem for HookMem<F> {
    fn len(&self) -> usize {
        self.img.borrow().len()
    }

    fn read(&self, offset: usize, buf: &mut [u8]) -> bool {
        self.reads.set(self.reads.get() + 1);
        (self.hook)(self.reads.get(), &mut self.img.borrow_mut());
        self.img.borrow().read(offset, buf)
    }
}
