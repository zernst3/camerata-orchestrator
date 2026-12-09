//! What the runner's tests share: a fake engine's answers and a removal that has already ended.

use super::policy::ProbeAnswer;
use super::process::PendingRemoval;

/// What a real engine prints for its server version.
pub(super) fn engine_ok() -> ProbeAnswer {
    ProbeAnswer::Exited {
        success: true,
        output: "27.3.1\n".to_string(),
    }
}

/// A removal that ended at once with `result`.
pub(super) struct DoneRemoval(pub Result<(), String>);

impl PendingRemoval for DoneRemoval {
    fn wait(self: Box<Self>) -> Result<(), String> {
        self.0
    }
}
