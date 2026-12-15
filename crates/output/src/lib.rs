//! Force output: the [`ForceOutput`] trait, scaling, the DirectInput
//! backend, a [`FakeOutput`] for tests, and [`Stream`], which drives a
//! backend from the pacer and owns every zero-force path.

#[cfg(windows)]
mod dinput;
mod fake;
pub mod safety;
mod scale;
mod select;
mod stream;

#[cfg(windows)]
pub use dinput::DinputOutput;
pub use fake::{Call, FakeLog, FakeOutput};
pub use scale::Scaling;
pub use select::{DeviceInfo, Wanted, select};
pub use stream::Stream;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// No force feedback device found.
    NoDevice,
    /// The device was unplugged or another app took exclusive access.
    /// Retry `start` after a pause; never in a tight loop.
    DeviceLost(String),
    Failed(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NoDevice => write!(f, "no force feedback wheel found"),
            Error::DeviceLost(e) => write!(f, "wheel lost: {e}"),
            Error::Failed(e) => write!(f, "wheel error: {e}"),
        }
    }
}

impl std::error::Error for Error {}

/// A wheel that takes a constant force between -1.0 and 1.0.
pub trait ForceOutput {
    /// Acquire the device and start a zero-force constant force effect.
    fn start(&mut self) -> Result<(), Error>;
    /// Set the force. `f` is already scaled and clamped to -1.0..=1.0.
    fn set(&mut self, f: f32) -> Result<(), Error>;
    /// Best-effort zero force. Never fails, never panics.
    fn zero(&mut self);
    /// A closure that zeroes the device from this thread without borrowing
    /// `self`, for the panic hook. Only valid after a successful `start`.
    fn emergency_zero(&self) -> Box<dyn Fn()>;
}
