//! #1716: a rule that was not assessed is nothing to decide. Review counts what the Queue counts,
//! names the other rows apart and says nothing is left when the Queue is empty; the package asks
//! for no decision on them either.

use camerata_api_types::audit::{FindingKind, NotAssessedKind, NotAssessedReason};
use camerata_api_types::decisions::{Decision, DecisionState};

use super::test_support::{compose, row, sealed, Stores};
use crate::onboard::{Finding, SealedReport};
use crate::report_export::apply_overlay;

const NOT_ASSESSED: &str = "ARCH-NO-TOOL-1";

fn not_assessed(line: usize) -> Finding {
    Finding {
        kind: Some(FindingKind::NotAssessed(NotAssessedKind {
            reason: NotAssessedReason::ToolFailed,
            reason_detail: "the tool did not start".to_string(),
        })),
        ..row(NOT_ASSESSED, "src/lib.rs", line, "info")
    }
}

/// Two problems and three rules that were not assessed.
fn report() -> SealedReport {
    sealed(
        vec![
            row("SEC-A-1", "src/a.rs", 3, "medium"),
            row("SEC-A-1", "src/b.rs", 9, "medium"),
            not_assessed(1),
            not_assessed(2),
            not_assessed(3),
        ],
        |_| {},
    )
}

/// A decision on every row of `report` that the Queue lists.
fn the_queue_decided(report: &SealedReport) -> Vec<Decision> {
    report
        .findings
        .iter()
        .filter(|f| matches!(f.kind, Some(FindingKind::Defect)))
        .enumerate()
        .map(|(i, f)| {
            super::tests::decision(
                &format!("d{i}"),
                &f.site_key,
                DecisionState::Confirmed,
                super::test_support::RUN,
            )
        })
        .collect()
}

#[test]
fn review_counts_only_the_rows_that_need_a_decision() {
    let report = report();
    let reviewed = apply_overlay(&report, &[], &[], &[]);
    let shell = compose(&reviewed, &Stores::default(), |c| c.shell());
    assert_eq!((shell.counts.unresolved, shell.counts.total), (2, 2));
    assert_eq!(shell.counts.no_decision, 3);
    assert_eq!(shell.lanes.tree_undecided, 2, "the tab says the same");
    assert_eq!(shell.lanes.flat_rows, 2, "and so does the Queue's");
}

#[test]
fn when_the_queue_is_empty_nothing_is_left_in_review_or_in_the_package() {
    let report = report();
    let decisions = the_queue_decided(&report);
    let reviewed = apply_overlay(&report, &decisions, &[], &[]);
    let (shell, tree) = compose(&reviewed, &Stores::default(), |c| (c.shell(), c.tree()));
    assert_eq!((shell.counts.unresolved, shell.counts.confirmed), (0, 2));
    assert_eq!(shell.counts.held, 0, "the release gate asks for nothing");
    for node in &tree.nodes {
        let c = node.counts;
        assert_eq!(c.decided + c.no_decision, c.sites, "{}: {c:?}", node.id);
    }

    let options = crate::report_export::ReportOptions::default();
    let json = crate::report_export::build_report_json(&reviewed, None, &options);
    let export = crate::xlsx_export::build_findings_export(
        &reviewed,
        None,
        &json,
        &std::collections::HashMap::new(),
    );
    let rows = serde_json::to_value(&export.findings).expect("the exported rows");
    let not_assessed: Vec<String> = rows
        .as_array()
        .expect("rows")
        .iter()
        .filter(|r| r["rule_id"] == NOT_ASSESSED)
        .map(ToString::to_string)
        .collect();
    assert_eq!(not_assessed.len(), 3);
    for row in not_assessed {
        assert!(row.contains("Not checked (needs no decision)"), "{row}");
        assert!(!row.contains("Convention to consider"), "{row}");
    }
}

/// A group decision that reached such a row (the whole category confirmed) moves no count.
#[test]
fn a_decision_on_a_row_that_needs_none_changes_no_count() {
    let report = report();
    let key = report
        .findings
        .iter()
        .find(|f| f.rule_id == NOT_ASSESSED)
        .expect("a rule not assessed")
        .site_key
        .clone();
    let decisions = [super::tests::decision(
        "d1",
        &key,
        DecisionState::Confirmed,
        super::test_support::RUN,
    )];
    let reviewed = apply_overlay(&report, &decisions, &[], &[]);
    let counts = compose(&reviewed, &Stores::default(), |c| c.shell()).counts;
    assert_eq!(
        (counts.unresolved, counts.confirmed, counts.total),
        (2, 0, 2)
    );
    assert_eq!(counts.no_decision, 3);
}
