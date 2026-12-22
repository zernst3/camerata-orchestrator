//! The limits that keep the map bounded on any input. They count steps and never time, so the same
//! code gives the same map on every machine. What lies past a limit is counted under "not
//! determined", never dropped.

/// Parts kept for one repository. The rest are counted.
pub const MAX_PARTS: usize = 20_000;
/// Different things that are not determined kept for one repository. The rest are counted in one
/// entry.
pub const MAX_GAPS: usize = 5_000;
/// Connections kept for one repository, each place counted. The rest are counted.
pub const MAX_LINKS: usize = 200_000;
/// Places looked at while the code of all parts of one repository is followed. A part whose code
/// was not followed to its end is counted with its name.
pub const MAX_WALK_STEPS: u64 = 30_000_000;
/// The longest name kept, in characters. A longer one is cut and ends with three dots.
pub const MAX_NAME_CHARS: usize = 200;

/// A counter of the work one map did, so a test can hold the work and not the time.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Work(pub u64);

impl Work {
    pub(super) fn add(&mut self, steps: usize) {
        self.add_steps(steps as u64);
    }

    pub(super) fn add_steps(&mut self, steps: u64) {
        self.0 = self.0.saturating_add(steps);
    }
}
