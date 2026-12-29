//! A made-up inspection at the size an export was slow at (#1715): 8,356 findings in 13
//! repositories, every one decided. Nothing in it is a client's.

use std::collections::HashMap;

use camerata_api_types::decisions::{DecisionState, NewDecisionReq, Scope};

use crate::onboard::ScanReport;
use crate::report_export::{ReportOptions, ReviewedReport};
use crate::review_view::saved_inspection_tests::saved::{Saved, REPOS};

/// How many findings the slow export had.
pub(crate) const FINDINGS: usize = 8_356;

/// A reviewed inspection, and what an export of it is made with.
pub(crate) struct Decided {
    pub reviewed: ReviewedReport,
    pub rules: camerata_rules::RuleSet,
    pub options: ReportOptions,
}

/// The made-up inspection of `findings` findings with a decision on every row: most confirmed,
/// some put off, some accepted as they are and some ruled out.
pub(crate) fn decided(findings: usize) -> Decided {
    decided_after(findings, &[], |_| {})
}

/// [`decided`] with the report changed by `change` before the review reads it, and no decision on
/// the `undecided` rows.
pub(crate) fn decided_after(
    findings: usize,
    undecided: &[usize],
    change: impl FnOnce(&mut ScanReport),
) -> Decided {
    let saved = Saved::in_memory(findings);
    decide(&saved, undecided);
    let mut report = saved
        .state
        .get_last_scan(&saved.project_id)
        .expect("an inspection");
    change(&mut report);
    let report = report.seal();
    let reviewed =
        crate::reviewed_for_export(&saved.state, &saved.project_id, &report, &HashMap::new())
            .expect("a reviewed report");
    assert_eq!(reviewed.report().repos.len(), REPOS);
    Decided {
        reviewed,
        rules: crate::export_rules::test_support::bundled_rules().clone(),
        options: super::tests::client_options(),
    }
}

/// A decision on every row of the latest inspection but the `undecided` ones.
pub(crate) fn decide(saved: &Saved, undecided: &[usize]) {
    let latest = saved
        .state
        .inspections
        .latest(&saved.project_id)
        .expect("an inspection");
    let now = "2026-11-03T09:00:00Z";
    let of_row = |i: usize, key: String| {
        let (state, reason) = match i % 20 {
            7 => (DecisionState::FalsePositive, "The caller checks the value."),
            11 => (DecisionState::Ignored, "The team accepts this risk."),
            3 | 13 => (DecisionState::TechDebtLater, ""),
            _ => (DecisionState::Confirmed, ""),
        };
        NewDecisionReq {
            seen_severity: None,
            scope: Scope::Site,
            key,
            state,
            reason: reason.to_string(),
            decided_by: String::new(),
            needed_me: None,
            sample_verdict: None,
            except: Vec::new(),
            run_id: String::new(),
            decided_at: now.to_string(),
            ruling_scope: None,
            replaces: None,
            seen_members: None,
            seen_decision: None,
        }
    };
    for (i, row) in latest.report.findings.iter().enumerate() {
        if undecided.contains(&i) {
            continue;
        }
        let ctx = crate::decisions::DecisionCtx {
            run_id: &latest.id,
            engine_version: "0.0.0-test",
            now,
        };
        saved
            .state
            .decisions
            .record_site(&saved.project_id, &of_row(i, row.site_key.clone()), ctx)
            .expect("a decision");
    }
}
