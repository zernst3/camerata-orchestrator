//! The delivered inspection a run continues from, written on the run once (#416).

use super::{RunStore, RunStoreError};
use crate::reinspection::earlier::EarlierInspection;

impl RunStore {
    /// Record the inspection this run continues from. Only on the run's first attempt and before
    /// its first model call: from then on the link is fixed, so a resume can't move the run to a
    /// newer inspection.
    ///
    /// A rescan takes none: it keeps rows of files it did not read, and such a row is no evidence
    /// about the code of today.
    ///
    /// # Errors
    /// [`RunStoreError::Refused`] when the run is a rescan, already has another link or has begun
    /// its work;
    /// [`RunStoreError::Io`] when the record can't be written (nothing is recorded then).
    pub fn record_earlier(&self, earlier: EarlierInspection) -> Result<(), RunStoreError> {
        {
            let mut state = self.lock_state();
            if state.record.earlier.as_ref() == Some(&earlier) {
                return Ok(());
            }
            if state.record.earlier.is_some() {
                return Err(RunStoreError::Refused(
                    "This run already continues from another inspection.".to_string(),
                ));
            }
            if state.record.rescan.is_some() {
                return Err(RunStoreError::Refused(
                    "This run is a rescan, which keeps results it did not check again, so it \
                     cannot continue from a delivered inspection."
                        .to_string(),
                ));
            }
            if state.record.attempt > 1 || !state.asked.is_empty() || !state.calls.is_empty() {
                return Err(RunStoreError::Refused(
                    "This run has already begun, so the inspection it continues from cannot be \
                     set."
                        .to_string(),
                ));
            }
            state.record.earlier = Some(earlier);
        }
        self.persist().inspect_err(|_| {
            self.lock_state().record.earlier = None;
        })
    }
}

#[cfg(test)]
#[path = "earlier_link_tests.rs"]
mod tests;
