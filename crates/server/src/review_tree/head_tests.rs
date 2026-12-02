//! #333 round 3: `PlaceNode::head` and `PlaceNode::head_when`, the one meaning of a place's head.

use camerata_api_types::decisions::{Decision, DecisionState, RulingScope, Scope};

use super::PlaceNode;

fn place() -> PlaceNode {
    PlaceNode {
        id: "0123456789ab".to_string(),
        repo: "acme/app".to_string(),
        path: "src/a.rs".to_string(),
        line: 5,
        carrier: "a".to_string(),
        members: vec!["a".to_string(), "b".to_string(), "c".to_string()],
        rules: vec![
            "SEC-A".to_string(),
            "SEC-B".to_string(),
            "SEC-C".to_string(),
        ],
        fix_ids: Vec::new(),
    }
}

fn record(id: &str, key: &str, state: DecisionState, at: &str) -> Decision {
    Decision {
        id: id.to_string(),
        key: key.to_string(),
        state,
        reason: "r".to_string(),
        scope: Scope::Site,
        applies_to: Vec::new(),
        except: Vec::new(),
        inherited_from: None,
        decided_by: "auditor".to_string(),
        decided_at: at.to_string(),
        run_id: "insp-1".to_string(),
        engine_version: "0.0.0".to_string(),
        needed_me: None,
        sample_verdict: None,
        confirmed_by_client: None,
        revoked_at: None,
        ruling_scope: Some(RulingScope::ThisRule),
        kept_own: Vec::new(),
        replaces: None,
    }
}

/// The place ruling made at `at`, after the records before it.
fn ruling(at: &str) -> Decision {
    Decision {
        scope: Scope::Node("place:0123456789ab".to_string()),
        applies_to: vec!["b".to_string(), "c".to_string()],
        ruling_scope: Some(RulingScope::WholePlace),
        ..record(
            "dec-9",
            "place:0123456789ab",
            DecisionState::FalsePositive,
            at,
        )
    }
}

#[test]
fn the_head_is_the_stored_carrier_while_open_else_the_first_open_member() {
    let p = place();
    assert_eq!(p.head(&|_| false), "a");
    assert_eq!(p.head(&|m| m == "a"), "b");
    assert_eq!(p.head(&|m| m == "a" || m == "b"), "c");
    // A carried rule ruled out alone: the carrier still heads.
    assert_eq!(p.head(&|m| m == "b"), "a");
    // Every member closed: the stored carrier.
    assert_eq!(p.head(&|_| true), "a");
}

#[test]
fn head_under_reads_the_latest_live_record_of_each_member() {
    let p = place();
    let fp = record(
        "d-1",
        "a",
        DecisionState::FalsePositive,
        "2026-12-01T09:00:00Z",
    );
    assert_eq!(p.head_under(std::slice::from_ref(&fp)), "b");
    // Confirmed again after the ruling out: open, so it heads again.
    let again = record("d-2", "a", DecisionState::Confirmed, "2026-12-01T09:01:00Z");
    assert_eq!(p.head_under(&[fp.clone(), again]), "a");
    // An Ignored closes too.
    let ignored = record("d-3", "a", DecisionState::Ignored, "2026-12-01T09:02:00Z");
    assert_eq!(p.head_under(&[ignored]), "b");
    // A revoked record does not count.
    let revoked = Decision {
        revoked_at: Some("2026-12-01T09:03:00Z".to_string()),
        ..fp
    };
    assert_eq!(p.head_under(&[revoked]), "a");
}

/// The package records the head the ruling was made at: the records written before it, each as it
/// stood then. A record undone after the ruling was still live when it was made; one undone before
/// it was not; one undone in the same second is read as still live (an undo right after a ruling).
#[test]
fn head_when_reads_the_records_as_they_stood_when_the_ruling_was_made() {
    let p = place();
    let ruled_at = "2026-12-01T09:05:00Z";
    let a_out = |revoked: Option<&str>| Decision {
        revoked_at: revoked.map(str::to_string),
        ..record(
            "d-1",
            "a",
            DecisionState::FalsePositive,
            "2026-12-01T09:00:00Z",
        )
    };
    // Not undone: A was ruled out, B headed the place.
    let history = vec![a_out(None), ruling(ruled_at)];
    assert_eq!(p.head_when(&history, 1), "b");
    // Undone after the ruling: A was still ruled out when the ruling was made.
    let history = vec![a_out(Some("2026-12-01T09:06:00Z")), ruling(ruled_at)];
    assert_eq!(p.head_when(&history, 1), "b");
    assert_eq!(p.head_under(&history), "a", "today A is open again");
    // Undone in the same second as the ruling: read as still live then.
    let history = vec![a_out(Some(ruled_at)), ruling(ruled_at)];
    assert_eq!(p.head_when(&history, 1), "b");
    // Undone before the ruling: A headed the place again.
    let history = vec![a_out(Some("2026-12-01T09:04:00Z")), ruling(ruled_at)];
    assert_eq!(p.head_when(&history, 1), "a");
    // A record written after the ruling is not read.
    let history = vec![
        ruling(ruled_at),
        record(
            "d-2",
            "a",
            DecisionState::FalsePositive,
            "2026-12-01T09:07:00Z",
        ),
    ];
    assert_eq!(p.head_when(&history, 0), "a");
}
