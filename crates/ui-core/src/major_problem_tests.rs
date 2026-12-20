//! #1133: a major problem is one rated critical or high, and the release gate needs a decision on
//! each one made on the row itself or with its Fix. The app holds a high to the same rule as a
//! critical, and says "major" where it states the rule.

use camerata_api_types::review_view::HoldReason;

use crate::triage::{needs_decision_of_its_own, FindingView, TriageModel, TriageState};

fn row(line: usize, severity: &str) -> FindingView {
    let row: FindingView = serde_json::from_value(serde_json::json!({
        "repo": "acme/portal", "path": "p", "line": line,
        "rule_id": "R", "severity": severity, "snippet": "s", "detail": "", "status": "active"
    }))
    .expect("a FindingView fixture");
    row.keyed_by_line()
}

#[test]
fn a_high_needs_a_decision_of_its_own_and_a_medium_does_not() {
    assert!(needs_decision_of_its_own(&row(1, "high")));
    assert!(needs_decision_of_its_own(&row(1, "High")));
    assert!(needs_decision_of_its_own(&row(1, "critical")));
    assert!(!needs_decision_of_its_own(&row(1, "medium")));
}

#[test]
fn a_bulk_action_leaves_a_high_for_a_decision_of_its_own_and_says_major() {
    let mut m = TriageModel::new();
    let plain = row(1, "medium");
    let high = row(2, "high");
    let undo = m
        .dispose_with_undo(
            &[plain.clone(), high.clone()],
            TriageState::Confirmed,
            "",
            0,
        )
        .expect("the medium is decided");
    assert_eq!(m.state_of(&plain), TriageState::Confirmed);
    assert_eq!(m.state_of(&high), TriageState::Unresolved);
    assert_eq!(
        undo.message(),
        "Confirmed 1 finding. 1 major or unsure finding was left for a decision of their own."
    );
    // A bulk action over highs alone writes nothing.
    assert!(m
        .dispose_with_undo(&[high, row(3, "high")], TriageState::Confirmed, "", 0)
        .is_none());
}

#[test]
fn the_group_toast_says_major() {
    assert_eq!(
        crate::triage::GROUP_ALL_NEED_OWN_DECISION,
        "Each of these findings needs a decision of its own (it is a major problem, rated \
         critical or high, or it is marked unsure). Open one and decide it, or decide its Fix. \
         Nothing was decided."
    );
}

#[test]
fn a_held_high_reads_like_a_held_critical() {
    assert_eq!(
        HoldReason::HighWithoutDecision.phrase(),
        "high, no decision"
    );
    for reason in [
        HoldReason::CriticalWithoutDecision,
        HoldReason::HighWithoutDecision,
        HoldReason::UnsureWithoutDecision,
    ] {
        assert!(reason.needs_own_decision(), "{reason:?}");
        assert_eq!(
            crate::engine_check::card_state_text(&crate::engine_check::CardState::CorrectedHeld {
                error: None,
                hold: reason,
            }),
            "No: corrected, but held from export until you set its severity, confirm it or mark \
             it a false positive",
            "{reason:?}"
        );
    }
    assert!(!HoldReason::EvidenceUnverified.needs_own_decision());
}

#[test]
fn the_budget_note_says_every_reason_counts_at_high_or_critical() {
    assert_eq!(
        crate::review_settings::reasons_note(),
        "Evidence unverified counts at any severity. The rest count at high or critical, the \
         major problems."
    );
}
