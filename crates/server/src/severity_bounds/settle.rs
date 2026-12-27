//! The rules' severity bounds, settled on the rows of a report that is already saved or under
//! review.
//!
//! The scan bounds its rows before it saves them, but three kinds of row reach a screen without
//! it: a row an older build saved (its bounds were not today's), a row a ruling splits out of
//! another, and a row whose rule the reviewer changed. The exporters bound every row, so for these
//! the package named a severity the table never showed. They are settled here, where the report is
//! loaded and where the reviewer's work is laid over it, so the table, its filters and counts, the
//! release gate and the package all read one severity.

use super::apply_to_row;
use crate::onboard::{Finding, ScanReport};
use camerata_rules::severity_bounds::{normalize_severity, severity_rank};
use std::collections::HashMap;

/// The `Finding::captures` key holding when (RFC3339, UTC) a row became critical or high: because
/// its rule's bounds were applied when the saved report was loaded, because a later inspection
/// found it more severe ([`mark_raised_since`]), or through the reviewer's own work on it
/// (`report_export::overlay::raised`), whichever came last. A decision made on a group before that
/// moment was made while the row showed a lower severity, so it does not count as the row's own
/// (`release_gate::needs_decision`). Bookkeeping: no client file reads it.
pub const RAISED_ON_LOAD_CAPTURE: &str = "severity_raised_when_loaded";

/// How severe a severity is, however it is written: the lower the number, the more severe.
pub(crate) fn rank_of(severity: &str) -> u8 {
    severity_rank(&normalize_severity(severity))
}

/// Whether a severity is one the reviewer decides row by row.
pub(crate) fn is_major(severity: &str) -> bool {
    rank_of(severity) <= severity_rank("high")
}

/// Apply the bounds to every row, and say whether any row changed. A severity the reviewer set
/// is left alone. Without the rules nothing is settled: a rule may allow a departure more than the
/// usual ceiling, and what a missing rule allows is not known here.
pub(crate) fn settle_rows(
    findings: &mut [Finding],
    rules: Option<&camerata_rules::RuleSet>,
) -> bool {
    let Some(rules) = rules else {
        return false;
    };
    let mut changed = false;
    for f in findings {
        let before = f.clone();
        apply_to_row(f, rules);
        changed |= *f != before;
    }
    changed
}

/// Settle a saved report: [`settle_rows`] over its rows, each row that became critical or high
/// marked with `now` ([`RAISED_ON_LOAD_CAPTURE`]), and the tree rebuilt when a row changed.
///
/// `earlier` is the report this one replaces, if any. A row that already had the same severity
/// there keeps the mark it had (or its lack of one): the reviewer has seen it at that severity.
pub(crate) fn settle_saved_report(
    report: &mut ScanReport,
    rules: &camerata_rules::RuleSet,
    earlier: Option<&ScanReport>,
    now: &str,
) -> bool {
    let shown: HashMap<&str, &Finding> = earlier
        .into_iter()
        .flat_map(|r| r.findings.iter())
        .map(|f| (f.site_key.as_str(), f))
        .collect();
    let mut changed = false;
    for f in &mut report.findings {
        let before = f.clone();
        apply_to_row(f, rules);
        if *f == before {
            continue;
        }
        changed = true;
        let (from, to) = (
            normalize_severity(&before.severity),
            normalize_severity(&f.severity),
        );
        if !is_major(&to) || severity_rank(&to) >= severity_rank(&from) {
            continue;
        }
        let mark = match shown.get(f.site_key.as_str()) {
            Some(old) if normalize_severity(&old.severity) == to => {
                old.captures.get(RAISED_ON_LOAD_CAPTURE).cloned()
            }
            _ => Some(now.to_string()),
        };
        if let Some(mark) = mark {
            f.captures.insert(RAISED_ON_LOAD_CAPTURE.to_string(), mark);
        }
    }
    if changed {
        report.attach_tree();
    }
    changed
}

/// Mark with `now` every critical or high row of `report` that was less severe the last time an
/// inspection of the same project had it, and carry over the mark of one that was not. `earlier`
/// are those reports, the newest first. The decisions of a project outlive an inspection, so a
/// decision made on a group at medium would count for the same row at high otherwise.
///
/// Call it once the bounds are settled. A mark the row has already stands: it is from now.
pub(crate) fn mark_raised_since<'a>(
    report: &mut ScanReport,
    earlier: impl IntoIterator<Item = &'a ScanReport>,
    now: &str,
) {
    let mut open: HashMap<String, usize> = report
        .findings
        .iter()
        .enumerate()
        .filter(|(_, f)| is_major(&f.severity))
        .filter(|(_, f)| !f.captures.contains_key(RAISED_ON_LOAD_CAPTURE))
        .map(|(at, f)| (f.site_key.clone(), at))
        .collect();
    let rank = |f: &Finding| rank_of(&f.severity);
    for before in earlier {
        if open.is_empty() {
            return;
        }
        for old in &before.findings {
            let Some(at) = open.remove(old.site_key.as_str()) else {
                continue;
            };
            let f = &mut report.findings[at];
            let mark = if rank(f) < rank(old) {
                Some(now.to_string())
            } else {
                old.captures.get(RAISED_ON_LOAD_CAPTURE).cloned()
            };
            if let Some(mark) = mark {
                f.captures.insert(RAISED_ON_LOAD_CAPTURE.to_string(), mark);
            }
        }
    }
}

/// Give `report` the severities `saved` holds for the same rows, with their notes, holds and
/// marks. For the copy of a report kept in memory beside the saved one.
pub(crate) fn copy_settled(report: &mut ScanReport, saved: &ScanReport) {
    let by_key: HashMap<&str, &Finding> = saved
        .findings
        .iter()
        .map(|f| (f.site_key.as_str(), f))
        .collect();
    let mut changed = false;
    for f in &mut report.findings {
        let Some(s) = by_key.get(f.site_key.as_str()) else {
            continue;
        };
        if normalize_severity(&s.severity) == normalize_severity(&f.severity)
            && s.needs_review == f.needs_review
            && s.captures.get(RAISED_ON_LOAD_CAPTURE) == f.captures.get(RAISED_ON_LOAD_CAPTURE)
        {
            continue;
        }
        changed = true;
        f.severity = s.severity.clone();
        f.needs_review = s.needs_review;
        for key in [
            super::SEVERITY_ADJUSTMENTS_CAPTURE,
            RAISED_ON_LOAD_CAPTURE,
            crate::follow_reviewers::SEVERITY_HOLD_DETAIL_CAPTURE,
        ] {
            if let Some(v) = s.captures.get(key) {
                f.captures.insert(key.to_string(), v.clone());
            }
        }
    }
    if changed {
        report.attach_tree();
    }
}

/// Give the review a saved draft holds (the screen's own copy of a report, as JSON) the severities
/// `report` has for the same rows. Only a draft of the same inspection is touched.
pub(crate) fn refresh_draft(draft: &mut serde_json::Value, report: &ScanReport) {
    let Some(audit) = draft.get_mut("audit") else {
        return;
    };
    let finished_at = audit
        .pointer("/provenance/finished_at")
        .and_then(serde_json::Value::as_str);
    if finished_at != Some(report.provenance.finished_at.as_str()) {
        return;
    }
    let by_key: HashMap<&str, &Finding> = report
        .findings
        .iter()
        .map(|f| (f.site_key.as_str(), f))
        .collect();
    let rows = audit
        .get_mut("findings")
        .and_then(serde_json::Value::as_array_mut);
    for row in rows.into_iter().flatten() {
        let settled = row
            .get("site_key")
            .and_then(serde_json::Value::as_str)
            .and_then(|key| by_key.get(key));
        if let (Some(f), Some(row)) = (settled, row.as_object_mut()) {
            row.insert("severity".to_string(), f.severity.clone().into());
            row.insert("needs_review".to_string(), f.needs_review.into());
        }
    }
}

/// Whether a decision made on a group at `decided_at` came before `f` was raised to critical or
/// high, so whoever made it was shown a lower severity. A time that cannot be read counts as
/// before: the row is then asked about once more, never let through unseen.
pub(crate) fn raised_after(f: &Finding, decided_at: &str) -> bool {
    let Some(raised) = f.captures.get(RAISED_ON_LOAD_CAPTURE) else {
        return false;
    };
    let at = |s: &str| chrono::DateTime::parse_from_rfc3339(s).ok();
    match (at(raised), at(decided_at)) {
        (Some(raised), Some(decided)) => decided < raised,
        _ => true,
    }
}

#[cfg(test)]
#[path = "settle_tests.rs"]
mod tests;
