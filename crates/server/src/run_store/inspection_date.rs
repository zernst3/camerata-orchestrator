//! The inspection date a report states (#780).
//!
//! A package carries one inspection date, fixed when the run starts and saved with the run
//! ([`super::RunRecord::inspection_started_at`]). A run resumed on a later day prints the same
//! date. The report version date (when a version was sealed) is separate and may differ.
//!
//! Every caller that finishes a scan (`camerata inspect`, the cockpit's scan job and the
//! synchronous audit route) stamps the report with [`stamp_inspection_date`], next to the build
//! it was scanned with. A recheck reads the saved report, which keeps the stamp.

use crate::onboard::ScanReport;

use super::RunRecord;

/// Stamps `report`'s provenance with the instant its package dates the inspection by:
///
/// * a saved run that recorded its start: that start, which a resume keeps;
/// * a saved run from before the start was recorded: nothing. The report keeps the date it always
///   stated (its own finish time, else its start time), so a package sealed before #780 is
///   exported again with the same date. Such a run cannot be resumed by this build (its engine
///   pin names an older one), so the case is a report read back, never a new scan;
/// * no saved run (an internal `camerata inspect` whose run folder could not be created, the
///   synchronous route): this scan's own start. A scan that saves no run cannot be resumed.
pub fn stamp_inspection_date(report: &mut ScanReport, record: Option<&RunRecord>) {
    report.provenance.inspection_started_at = match record {
        Some(record) => record.inspection_started_at.clone(),
        None => Some(report.provenance.started_at.clone()).filter(|s| !s.trim().is_empty()),
    };
}

#[cfg(test)]
#[path = "inspection_date_tests.rs"]
mod tests;
