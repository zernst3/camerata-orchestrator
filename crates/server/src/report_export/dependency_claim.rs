//! What a package may say about dependencies when it lists no open advisory. The PDF, its healthy
//! list and the workbook's Dependencies sheet all read this one answer, so an audit that failed or
//! never started cannot read as "none found" on one of them.

use crate::dep_audit::{note_proves_clean, DEP_AUDIT_RULE_ID};
use crate::onboard::ScanReport;
use crate::vuln_intel::FeedStamp;

/// The workbook's sentence for an audit that checked everything and found nothing.
pub(crate) const NONE_FOUND: &str = "No known vulnerable dependencies were found.";

const NOT_FULLY_CHECKED: &str = "Dependencies were not fully checked in this inspection, so this \
     report cannot say that none are vulnerable.";

/// Whether osv-scanner audited at least one repo. The pinned version alone does not prove it: it
/// is stamped whenever the deterministic checks were asked for, also when the audit was turned off
/// or failed in every repo. The vulnerability data stamp says that.
pub(crate) fn audit_ran(report: &ScanReport) -> bool {
    report.provenance.osv_scanner_version.is_some()
        && !report
            .provenance
            .vulnerability_data
            .as_ref()
            .is_some_and(|s| matches!(s.osv, FeedStamp::NotChecked { .. }))
}

/// Whether the audit ran and no coverage note says it left something out (M11).
fn fully_checked(report: &ScanReport) -> bool {
    audit_ran(report)
        && report
            .coverage_notes
            .iter()
            .filter(|n| n.tool == "osv-scanner")
            .all(note_proves_clean)
}

/// Whether the record says that the audit did not run or left something out. A report that records
/// nothing about it says neither.
pub(crate) fn audit_left_out(report: &ScanReport) -> bool {
    let turned_off = matches!(
        report
            .provenance
            .vulnerability_data
            .as_ref()
            .map(|s| &s.osv),
        Some(FeedStamp::NotChecked { .. })
    );
    let mut notes = report.coverage_notes.iter();
    turned_off || notes.any(|n| n.tool == "osv-scanner" && !note_proves_clean(n))
}

/// "Clean" means checked in full and nothing found, not "nothing left after the review": a report
/// whose only advisories were ruled out had some.
pub(crate) fn none_found(report: &ScanReport) -> bool {
    fully_checked(report) && !has_advisory(report)
}

fn has_advisory(report: &ScanReport) -> bool {
    report
        .findings
        .iter()
        .any(|f| f.rule_id == DEP_AUDIT_RULE_ID)
}

/// The sentence of a package with no open advisory that cannot say none was found; `where_noted`
/// says where the reader finds what was not checked.
pub(crate) fn no_open_advisory(report: &ScanReport, where_noted: &str) -> String {
    let mut out = Vec::new();
    if has_advisory(report) {
        out.push(format!(
            "Every known vulnerability found in the dependencies was ruled out; the {} sheet gives \
             the reasons.",
            crate::xlsx_export::vocabulary::RULED_OUT
        ));
    }
    if !fully_checked(report) {
        out.push(format!("{NOT_FULLY_CHECKED} {where_noted}"));
    }
    out.join(" ")
}

/// What the workbook's Dependencies sheet says when it has no row.
pub(crate) fn empty_sheet_note(report: &ScanReport) -> String {
    if none_found(report) {
        return NONE_FOUND.to_string();
    }
    no_open_advisory(
        report,
        &format!(
            "The {} sheet says what was not checked.",
            crate::xlsx_export::vocabulary::NOT_CHECKED
        ),
    )
}
