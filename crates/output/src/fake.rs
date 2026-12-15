//! A backend that records every call, for tests without hardware.

use std::sync::{Arc, Mutex};

use crate::{Error, ForceOutput};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Call {
    Start,
    Set(f32),
    Zero,
    /// Zero sent by the panic hook's emergency closure.
    EmergencyZero,
}

/// Shared view of a [`FakeOutput`]'s calls, usable after the fake is moved.
#[derive(Debug, Clone, Default)]
pub struct FakeLog(Arc<Mutex<Vec<Call>>>);

impl FakeLog {
    pub fn calls(&self) -> Vec<Call> {
        self.0.lock().unwrap().clone()
    }

    pub fn last(&self) -> Option<Call> {
        self.0.lock().unwrap().last().copied()
    }

    fn push(&self, c: Call) {
        self.0.lock().unwrap().push(c);
    }
}

#[derive(Debug, Default)]
pub struct FakeOutput {
    log: FakeLog,
    /// `set` fails with DeviceLost once this many sets have succeeded.
    pub fail_after: Option<usize>,
    sets: usize,
}

impl FakeOutput {
    pub fn new() -> (FakeOutput, FakeLog) {
        let f = FakeOutput::default();
        let log = f.log.clone();
        (f, log)
    }
}

impl ForceOutput for FakeOutput {
    fn start(&mut self) -> Result<(), Error> {
        self.log.push(Call::Start);
        Ok(())
    }

    fn set(&mut self, f: f32) -> Result<(), Error> {
        if self.fail_after.is_some_and(|n| self.sets >= n) {
            return Err(Error::DeviceLost("fake unplugged".into()));
        }
        self.sets += 1;
        self.log.push(Call::Set(f));
        Ok(())
    }

    fn zero(&mut self) {
        self.log.push(Call::Zero);
    }

    fn emergency_zero(&self) -> Box<dyn Fn()> {
        let log = self.log.clone();
        Box::new(move || log.push(Call::EmergencyZero))
    }
}
