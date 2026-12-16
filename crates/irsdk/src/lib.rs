//! iRacing telemetry memory map reader.
//!
//! Reads `SteeringWheelTorque_ST` (6 samples at 360 Hz per 60 Hz tick) and
//! `IsOnTrack` from iRacing's shared memory. The layout is parsed by
//! portable code over the [`Mem`] trait, so it is tested against fixtures;
//! the Windows module only opens the real memory map and event.
//!
//! Struct layouts follow `irsdk_defines.h` from the iRacing SDK
//! (Copyright (c) 2013, iRacing.com Motorsport Simulations, LLC,
//! BSD-3-Clause). The structs here are written from that description, not
//! copied from the header.

mod layout;
mod mem;
mod reader;
mod ticks;
#[cfg(windows)]
mod win;

#[cfg(test)]
mod testing;

pub use layout::{Header, Var, VarType};
pub use mem::Mem;
pub use reader::{Error, Frame, SAMPLES_PER_TICK, Session, read_float};
pub use ticks::{Tick, TickTracker};
#[cfg(windows)]
pub use win::Connection;

/// Name of iRacing's telemetry memory map.
pub const MEM_MAP_NAME: &str = r"Local\IRSDKMemMapFileName";
/// Name of the event iRacing signals after each telemetry update.
pub const DATA_VALID_EVENT_NAME: &str = r"Local\IRSDKDataValidEvent";
