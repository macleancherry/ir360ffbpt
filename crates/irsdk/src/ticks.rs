/// What a newly read tick means relative to the last one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tick {
    /// New data. `missed` ticks were skipped since the last one.
    Fresh { missed: u32 },
    /// Same tick as last time; drop it.
    Duplicate,
    /// Tick went backwards (sim restarted the counter); treat as new data.
    Restarted,
}

/// Drops duplicate ticks and counts skipped ones.
#[derive(Debug, Default)]
pub struct TickTracker {
    last: Option<i32>,
    missed: u64,
}

impl TickTracker {
    pub fn observe(&mut self, tick: i32) -> Tick {
        let result = match self.last {
            None => Tick::Fresh { missed: 0 },
            Some(last) if tick == last => return Tick::Duplicate,
            Some(last) if tick > last => {
                let missed =
                    u32::try_from(i64::from(tick) - i64::from(last) - 1).unwrap_or(u32::MAX);
                self.missed += u64::from(missed);
                Tick::Fresh { missed }
            }
            Some(_) => Tick::Restarted,
        };
        self.last = Some(tick);
        result
    }

    /// Total ticks skipped since creation.
    pub fn missed_total(&self) -> u64 {
        self.missed
    }

    /// Forget the last tick, e.g. after reattaching to a new session.
    pub fn reset(&mut self) {
        self.last = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_duplicate_missed_restart() {
        let mut t = TickTracker::default();
        assert_eq!(t.observe(100), Tick::Fresh { missed: 0 });
        assert_eq!(t.observe(100), Tick::Duplicate);
        assert_eq!(t.observe(101), Tick::Fresh { missed: 0 });
        assert_eq!(t.observe(104), Tick::Fresh { missed: 2 });
        assert_eq!(t.missed_total(), 2);
        assert_eq!(t.observe(5), Tick::Restarted);
        assert_eq!(t.observe(6), Tick::Fresh { missed: 0 });
        t.reset();
        assert_eq!(t.observe(1), Tick::Fresh { missed: 0 });
        assert_eq!(t.missed_total(), 2);
    }
}
