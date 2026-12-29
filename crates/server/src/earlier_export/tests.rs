//! The as-then filters read each record's own stamps and nothing else.

use super::AsOf;
use crate::edits::AddedFinding;
use crate::onboard::Finding;
use camerata_api_types::decisions::{Decision, DecisionState, Scope};
use camerata_api_types::edits::{Edit, EditField};
use chrono::DateTime;

fn as_of(cutoff: &str) -> AsOf {
    AsOf {
        cutoff: DateTime::parse_from_rfc3339(cutoff).expect("a date"),
    }
}

fn decision(id: &str, decided_at: &str, revoked_at: Option<&str>) -> Decision {
    Decision {
        id: id.to_string(),
        key: "k".to_string(),
        state: DecisionState::FalsePositive,
        reason: "r".to_string(),
        scope: Scope::Site,
        applies_to: Vec::new(),
        except: Vec::new(),
        inherited_from: None,
        decided_by: "reviewer".to_string(),
        decided_at: decided_at.to_string(),
        run_id: "insp".to_string(),
        engine_version: "t".to_string(),
        needed_me: None,
        sample_verdict: None,
        confirmed_by_client: None,
        revoked_at: revoked_at.map(str::to_string),
        ruling_scope: None,
        kept_own: Vec::new(),
        replaces: None,
    }
}

fn edit(id: &str, at: &str, discarded_at: Option<&str>) -> Edit {
    Edit {
        id: id.to_string(),
        key: "k".to_string(),
        field: EditField::Summary,
        old: "a".to_string(),
        new: "b".to_string(),
        reason: "r".to_string(),
        by: "reviewer".to_string(),
        at: at.to_string(),
        run_id: "insp".to_string(),
        fingerprint_at_edit: String::new(),
        stale: false,
        discarded_at: discarded_at.map(str::to_string),
        reapplied_from: None,
        group: None,
        group_node: None,
    }
}

#[test]
fn a_decision_made_after_the_cutoff_is_not_there_and_one_revoked_after_it_still_is() {
    let at = as_of("2026-12-02T10:00:00Z");
    let kept = at
        .decisions(vec![
            decision("before", "2026-12-01T10:00:00Z", None),
            decision("after", "2026-12-03T10:00:00Z", None),
            decision(
                "revoked-later",
                "2026-12-01T11:00:00Z",
                Some("2026-12-04T10:00:00Z"),
            ),
            decision(
                "revoked-before",
                "2026-12-01T12:00:00Z",
                Some("2026-12-01T13:00:00Z"),
            ),
        ])
        .expect("readable");
    let ids: Vec<&str> = kept.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(ids, ["before", "revoked-later", "revoked-before"]);
    let active: Vec<&str> = kept
        .iter()
        .filter(|d| d.is_active())
        .map(|d| d.id.as_str())
        .collect();
    assert_eq!(active, ["before", "revoked-later"]);
}

#[test]
fn an_edit_discarded_after_the_cutoff_still_applied_and_one_made_after_it_did_not_exist() {
    let at = as_of("2026-12-02T10:00:00Z");
    let kept = at
        .edits(vec![
            edit("before", "2026-12-01T10:00:00Z", None),
            edit(
                "discarded-later",
                "2026-12-01T11:00:00Z",
                Some("2026-12-05T10:00:00Z"),
            ),
            edit("after", "2026-12-03T10:00:00Z", None),
        ])
        .expect("readable");
    assert_eq!(
        kept.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
        ["before", "discarded-later"]
    );
    assert!(kept.iter().all(Edit::is_active));
}

#[test]
fn a_finding_added_after_the_cutoff_is_not_part_of_the_earlier_inspection() {
    let at = as_of("2026-12-02T10:00:00Z");
    let added = |at: &str| AddedFinding {
        finding: Finding::default(),
        reason: "r".to_string(),
        by: "reviewer".to_string(),
        at: at.to_string(),
        run_id: String::new(),
    };
    let kept = at
        .added(vec![
            added("2026-12-01T10:00:00Z"),
            added("2026-12-03T10:00:00Z"),
        ])
        .expect("readable");
    assert_eq!(kept.len(), 1);
}

#[test]
fn a_stamp_that_is_not_a_date_refuses_in_one_sentence() {
    let at = as_of("2026-12-02T10:00:00Z");
    let why = at
        .decisions(vec![decision("odd", "yesterday", None)])
        .expect_err("not a date");
    assert!(why.contains("\"yesterday\""), "{why}");
    assert!(
        why.starts_with("This earlier inspection cannot be exported again"),
        "{why}"
    );
    assert!(at
        .decisions(vec![decision("odd", "2026-12-01T10:00:00Z", Some("later"))])
        .is_err());
}
