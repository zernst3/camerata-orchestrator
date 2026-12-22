//! The limits that keep the map bounded on any input. They count steps and never time, so the same
//! code gives the same map on every machine. What lies past a limit is counted under "not
//! determined", never dropped.

/// Parts kept for one repository. The rest are counted.
pub const MAX_PARTS: usize = 20_000;
/// Different things that are not determined kept for one repository. The rest are counted in one
/// entry.
pub const MAX_GAPS: usize = 5_000;
/// The longest name kept, in characters. A longer one is cut and ends with three dots.
pub const MAX_NAME_CHARS: usize = 200;

/// A counter of the work one map did, so a test can hold the work and not the time.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Work(pub u64);

impl Work {
    pub(super) fn add(&mut self, steps: usize) {
        self.0 = self.0.saturating_add(steps as u64);
    }
}
