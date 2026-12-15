//! Memory map layout (`irsdk_header`, `irsdk_varBuf`, `irsdk_varHeader`).

use crate::mem::Mem;

pub const SDK_VERSION: i32 = 2;
pub const MAX_BUFS: usize = 4;
pub const STATUS_CONNECTED: i32 = 1;

pub const HEADER_SIZE: usize = 48 + MAX_BUFS * VAR_BUF_SIZE;
pub const VAR_BUF_SIZE: usize = 16;
/// Offset of `varBuf[0]` in the header.
pub const VAR_BUF_OFFSET: usize = 48;
pub const VAR_HEADER_SIZE: usize = 144;
const VAR_NAME_OFFSET: usize = 16;
const MAX_STRING: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VarType {
    Char,
    Bool,
    Int,
    BitField,
    Float,
    Double,
    Unknown(i32),
}

impl From<i32> for VarType {
    fn from(v: i32) -> Self {
        match v {
            0 => Self::Char,
            1 => Self::Bool,
            2 => Self::Int,
            3 => Self::BitField,
            4 => Self::Float,
            5 => Self::Double,
            n => Self::Unknown(n),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VarBuf {
    pub tick_count: i32,
    pub buf_offset: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Header {
    pub ver: i32,
    pub status: i32,
    pub tick_rate: i32,
    pub session_info_update: i32,
    pub session_info_len: i32,
    pub session_info_offset: i32,
    pub num_vars: i32,
    pub var_header_offset: i32,
    pub num_buf: i32,
    pub buf_len: i32,
    pub bufs: [VarBuf; MAX_BUFS],
}

impl Header {
    pub fn read(mem: &(impl Mem + ?Sized)) -> Option<Header> {
        let mut b = [0u8; HEADER_SIZE];
        if !mem.read(0, &mut b) {
            return None;
        }
        let i = |n: usize| i32::from_le_bytes(b[n * 4..n * 4 + 4].try_into().unwrap());
        let mut bufs = [VarBuf::default(); MAX_BUFS];
        for (k, vb) in bufs.iter_mut().enumerate() {
            let base = (VAR_BUF_OFFSET + k * VAR_BUF_SIZE) / 4;
            *vb = VarBuf {
                tick_count: i(base),
                buf_offset: i(base + 1),
            };
        }
        Some(Header {
            ver: i(0),
            status: i(1),
            tick_rate: i(2),
            session_info_update: i(3),
            session_info_len: i(4),
            session_info_offset: i(5),
            num_vars: i(6),
            var_header_offset: i(7),
            num_buf: i(8),
            buf_len: i(9),
            bufs,
        })
    }

    pub fn connected(&self) -> bool {
        self.status & STATUS_CONNECTED != 0
    }

    /// The buffers iRacing is using (`num_buf`, clamped to 1..=4).
    pub fn active_bufs(&self) -> &[VarBuf] {
        &self.bufs[..(self.num_buf.clamp(1, MAX_BUFS as i32) as usize)]
    }

    /// Index of the buffer with the newest tick.
    pub fn latest_buf(&self) -> usize {
        self.active_bufs()
            .iter()
            .enumerate()
            .max_by_key(|(_, b)| b.tick_count)
            .map_or(0, |(i, _)| i)
    }

    /// Offset of `varBuf[i].tickCount` in the map, for the double-read check.
    pub fn tick_offset(i: usize) -> usize {
        VAR_BUF_OFFSET + i * VAR_BUF_SIZE
    }
}

/// Where a variable lives within a buffer row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Var {
    pub ty: VarType,
    pub offset: usize,
    pub count: usize,
}

/// Find a variable by name in the var header table.
pub fn find_var(mem: &(impl Mem + ?Sized), h: &Header, name: &str) -> Option<Var> {
    let base = usize::try_from(h.var_header_offset).ok()?;
    for k in 0..usize::try_from(h.num_vars).ok()? {
        let mut v = [0u8; VAR_HEADER_SIZE];
        if !mem.read(base + k * VAR_HEADER_SIZE, &mut v) {
            return None;
        }
        let raw = &v[VAR_NAME_OFFSET..VAR_NAME_OFFSET + MAX_STRING];
        let end = raw.iter().position(|&c| c == 0).unwrap_or(MAX_STRING);
        if &raw[..end] == name.as_bytes() {
            let i = |n: usize| i32::from_le_bytes(v[n * 4..n * 4 + 4].try_into().unwrap());
            return Some(Var {
                ty: VarType::from(i(0)),
                offset: usize::try_from(i(1)).ok()?,
                count: usize::try_from(i(2)).ok()?,
            });
        }
    }
    None
}
