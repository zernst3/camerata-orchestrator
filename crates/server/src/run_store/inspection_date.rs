//! The inspection date a report states (#780).
//!
//! A package carries one inspection date, fixed when the run starts and saved with the run
//! ([`super::RunRecord::inspection_started_at`]). A run resumed on a later day prints the same
//! date. The report version date (when a version was sealed) is separate and may differ.
//!
//! Every caller that finishes a scan (`camerata inspect` and the cockpit's scan job) stamps the
//! report with [`stamp_inspection_date`], next to the build it was scanned with. A recheck reads
//! the saved report, which keeps the stamp.
//!
//! A run saved before the date was recorded gets one the first time it is opened again
//! ([`fill_for_old_run`], from [`super::RunStore::open`], which a resume, a rerun and a recheck
//! all go through): the date its saved report states, else the record's `created_at`, else a
//! refusal. So a resume or a `--rerun-deterministic` of an old run never dates it by the day it
//! was opened.

use std::path::Path;

use chrono::{DateTime, Utc};

use crate::onboard::ScanReport;

use super::{RunRecord, RunStoreError};

/// Stamps `report`'s provenance with the instant its package dates the inspection by:
///
/// * a saved run: the start saved with it, which a resume and a rerun keep. A run saved before
///   #780 has one by now: it was filled when the run was opened again ([`fill_for_old_run`]);
/// * a saved run record that still has none (read back, never opened again): nothing. The report
///   keeps the date it always stated (its own finish time, else its start time), so a package
///   sealed before #780 is exported again with the same date;
/// * no saved run (an internal `camerata inspect` whose run folder could not be created, or an
///   app job on the API backend whose run could not be saved): this scan's own start. A scan
///   that saves no run cannot be resumed.
pub fn stamp_inspection_date(report: &mut ScanReport, record: Option<&RunRecord>) {
    report.provenance.inspection_started_at = match record {
        Some(record) => record.inspection_started_at.clone(),
        None => Some(report.provenance.started_at.clone()).filter(|s| !s.trim().is_empty()),
    };
}

/// The day the inspection in scope started, in UTC, for the finder's briefs: the one saved with
/// the run, so a run resumed on a later day has the day of its first start. A scan that saves no
/// run has the clock's day; it cannot be resumed. `None` when the run's record cannot be read or
/// states no start: no day is better than a wrong one.
pub(crate) fn start_day_in_scope() -> Option<chrono::NaiveDate> {
    let Some(dir) = crate::checkpoint::run_dir_in_scope() else {
        return Some(crate::run_clock::now().date_naive());
    };
    let record = super::load_record(&dir).ok()?;
    read_instant(record.inspection_started_at.as_deref()?).map(|t| t.date_naive())
}

/// Fills the inspection date of a run saved before #780 (no `inspection_started_at`), in the
/// run's folder `dir`, as it is opened again (round 2 ruling on #780). In order:
///
/// 1. the date its saved report (`report.json`) states, exactly as every package sealed before
///    #780 printed it ([`crate::report_export::scan_instant`]: its finish time, else its start
///    time). A report that is missing or does not read gives nothing here;
/// 2. the record's own `created_at`, when the run was created;
/// 3. neither reads: a plain refusal, and the record is left as it was. Never the clock.
///
/// A record that already has a date is not touched. The caller saves the record in the same
/// write that marks the run running.
pub(super) fn fill_for_old_run(record: &mut RunRecord, dir: &Path) -> Result<(), RunStoreError> {
    if record.inspection_started_at.is_some() {
        return Ok(());
    }
    let date = saved_report_date(dir)
        .or_else(|| read_instant(&record.created_at))
        .ok_or_else(|| {
            RunStoreError::Refused(format!(
                "Run {} was saved before Camerata recorded when an inspection started, and \
                 neither its saved report nor its record states a date and time this build can \
                 read, so it cannot be dated. The run was not opened and nothing in it was \
                 changed. Start the inspection again.",
                record.run_id
            ))
        })?;
    record.inspection_started_at = Some(date.to_rfc3339_opts(chrono::SecondsFormat::Secs, true));
    Ok(())
}

/// The date the run's saved report states, read the way its package was dated. `None` when the
/// run saved no report, or it does not read, or it states no time.
fn saved_report_date(dir: &Path) -> Option<DateTime<Utc>> {
    /// Only the times of the saved report: the rest of it is not needed and is not parsed.
    #[derive(serde::Deserialize)]
    struct SavedReport {
        #[serde(default)]
        provenance: SavedTimes,
    }
    #[derive(serde::Deserialize, Default)]
    struct SavedTimes {
        #[serde(default)]
        inspection_started_at: Option<String>,
        #[serde(default)]
        started_at: String,
        #[serde(default)]
        finished_at: String,
    }
    let bytes = std::fs::read(dir.join(super::REPORT_FILE)).ok()?;
    let saved: SavedReport = serde_json::from_slice(&bytes).ok()?;
    let provenance = crate::onboard::ScanProvenance {
        inspection_started_at: saved.provenance.inspection_started_at,
        started_at: saved.provenance.started_at,
        finished_at: saved.provenance.finished_at,
        ..Default::default()
    };
    crate::report_export::scan_instant(&provenance)
}

fn read_instant(raw: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(raw.trim())
        .ok()
        .map(|t| t.with_timezone(&Utc))
}

#[cfg(test)]
#[path = "inspection_date_tests.rs"]
mod tests;
