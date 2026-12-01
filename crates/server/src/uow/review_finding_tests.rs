use super::*;
use crate::review_agent::{ReviewFinding, ReviewSeverity};

fn finding(sev: ReviewSeverity, title: &str) -> ReviewFinding {
    ReviewFinding {
        severity: sev,
        title: title.to_string(),
        scenario: format!("{title} fails"),
        rule: Some("RULE-1".to_string()),
        location: Some("a.rs:1".to_string()),
    }
}

fn titles(t: &[&str]) -> Vec<String> {
    t.iter().map(|s| s.to_string()).collect()
}

#[test]
fn review_findings_are_recorded_open_and_only_a_confirmed_fix_marks_one_fixed() {
    let store = UowStore::new();
    let high = finding(ReviewSeverity::High, "Token never expires");
    let low = finding(ReviewSeverity::Low, "nit");
    // Pass 0 reports a HIGH and a LOW.
    store.record_review_findings("S-1", "run-1", 0, &[high.clone(), low.clone()], &[]);
    let u = store.get_or_create("S-1");
    assert_eq!(u.review_findings.len(), 2);
    assert!(u
        .review_findings
        .iter()
        .all(|f| f.status == ReviewFindingStatus::Open && f.run_id == "run-1"));
    assert_eq!(u.open_blocking_review_findings(), 1, "only the HIGH blocks");

    // Pass 1 reports only the LOW again plus a new MEDIUM and says nothing about the HIGH:
    // the HIGH stays open (silence is not evidence), the LOW is not added twice.
    let medium = finding(ReviewSeverity::Medium, "No error path");
    let fixed = store.record_review_findings("S-1", "run-1", 1, &[low.clone(), medium], &[]);
    assert_eq!(fixed, 0);
    let u = store.get_or_create("S-1");
    assert_eq!(u.review_findings.len(), 3);
    assert_eq!(u.review_findings[0].status, ReviewFindingStatus::Open);
    assert_eq!(u.review_findings[2].title, "No error path");
    assert_eq!(u.open_blocking_review_findings(), 2);

    // Pass 2 confirms the HIGH gone (title matched ignoring case): now it is Fixed, naming
    // the run and pass that confirmed it. The MEDIUM, never confirmed, stays open.
    let fixed =
        store.record_review_findings("S-1", "run-2", 2, &[], &titles(&["token  NEVER expires"]));
    assert_eq!(fixed, 1);
    let u = store.get_or_create("S-1");
    assert_eq!(
        u.review_findings[0].status,
        ReviewFindingStatus::Fixed {
            run_id: "run-2".to_string(),
            iteration: 2
        }
    );
    assert_eq!(
        u.open_blocking_review_findings(),
        1,
        "only the MEDIUM blocks"
    );
}

#[test]
fn a_finding_confirmed_fixed_but_reported_again_in_the_same_review_stays_open() {
    let store = UowStore::new();
    let high = finding(ReviewSeverity::High, "h");
    store.record_review_findings("S-5", "run-1", 0, std::slice::from_ref(&high), &[]);
    let fixed = store.record_review_findings("S-5", "run-1", 1, &[high], &titles(&["h"]));
    assert_eq!(fixed, 0, "a contradictory reply closes nothing");
    assert_eq!(
        store.get_or_create("S-5").open_blocking_review_findings(),
        1
    );
}

#[test]
fn a_confirmed_fix_in_a_later_run_closes_the_earlier_runs_finding() {
    let store = UowStore::new();
    store.record_review_findings(
        "S-2",
        "run-1",
        0,
        &[finding(ReviewSeverity::High, "old bug")],
        &[],
    );
    // Run 2 reports nothing and does not confirm it: still open.
    store.record_review_findings("S-2", "run-2", 0, &[], &[]);
    assert_eq!(
        store.get_or_create("S-2").open_blocking_review_findings(),
        1
    );
    store.record_review_findings("S-2", "run-2", 1, &[], &titles(&["old bug"]));
    assert_eq!(
        store.get_or_create("S-2").open_blocking_review_findings(),
        0
    );
}

#[test]
fn open_review_findings_lists_only_open_ones_and_never_creates_a_unit() {
    let store = UowStore::new();
    assert!(store.open_review_findings("nope").is_empty());
    store.record_review_findings(
        "S-6",
        "run-1",
        0,
        &[
            finding(ReviewSeverity::High, "a"),
            finding(ReviewSeverity::Low, "b"),
        ],
        &[],
    );
    store.record_review_findings("S-6", "run-1", 1, &[], &titles(&["a"]));
    let open = store.open_review_findings("S-6");
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].title, "b");
}

#[test]
fn accept_sets_accepted_once_and_refuses_a_second_time_or_a_bad_index() {
    let store = UowStore::new();
    store.record_review_findings(
        "S-3",
        "run-1",
        0,
        &[finding(ReviewSeverity::High, "h")],
        &[],
    );
    let rec = store
        .accept_review_finding("S-3", 0, "architect", "tracked elsewhere")
        .unwrap();
    assert!(matches!(rec.status, ReviewFindingStatus::Accepted { .. }));
    assert_eq!(
        store.get_or_create("S-3").open_blocking_review_findings(),
        0
    );
    assert_eq!(
        store.accept_review_finding("S-3", 0, "architect", "again"),
        Err(AcceptReviewFindingError::NotOpen)
    );
    assert_eq!(
        store.accept_review_finding("S-3", 9, "architect", "x"),
        Err(AcceptReviewFindingError::NotFound)
    );
    assert_eq!(
        store.accept_review_finding("no-such", 0, "architect", "x"),
        Err(AcceptReviewFindingError::NotFound)
    );
}

#[test]
fn an_old_uow_json_without_review_findings_loads_empty() {
    let u: UnitOfWork = serde_json::from_str(r#"{"story_id":"S-4"}"#).unwrap();
    assert!(u.review_findings.is_empty());
}

// ── Findings source and retest evidence (roadmap 2c) ──────────────────────

fn findings_source(rules: &[&str]) -> camerata_api_types::uow::UowSource {
    camerata_api_types::uow::UowSource::Findings(camerata_api_types::uow::FindingsSource {
        inspection_id: "insp-1".into(),
        rule_ids: rules.iter().map(|r| r.to_string()).collect(),
        ..Default::default()
    })
}

#[test]
fn source_fields_default_so_an_old_uow_json_loads() {
    let u: UnitOfWork = serde_json::from_str(r#"{"story_id":"S-5"}"#).unwrap();
    assert!(u.source.is_none());
    assert!(u.retests.is_empty());
    assert!(u.findings_source().is_none());
    assert!(u.source_rule_ids().is_empty());
}

#[test]
fn set_source_stamps_the_unit_and_exposes_its_rule_ids() {
    let store = UowStore::new();
    let uow = store.create_native(Some("acme/api".into()), None).unwrap();
    store.set_source(&uow.story_id, Some(findings_source(&["A-1", "B-2"])));
    let got = store.get(&uow.story_id).unwrap();
    assert_eq!(got.source_rule_ids(), vec!["A-1".to_string(), "B-2".into()]);
    assert_eq!(got.findings_source().unwrap().inspection_id, "insp-1");
    store.set_source(&uow.story_id, None);
    assert!(store.get(&uow.story_id).unwrap().source.is_none());
}

#[test]
fn push_retest_appends_evidence_and_a_retest_history_entry() {
    let store = UowStore::new();
    let uow = store.create_native(Some("acme/api".into()), None).unwrap();
    let ev = camerata_api_types::uow::RetestEvidence {
        inspection_id: "insp-d".into(),
        to_sha: "abc1234".into(),
        resolved: vec!["fp-1".into()],
        ..Default::default()
    };
    store.push_retest(&uow.story_id, ev.clone(), "Delta retest done.");
    let got = store.get(&uow.story_id).unwrap();
    assert_eq!(got.retests, vec![ev]);
    let last = got.history.last().expect("a history entry");
    assert_eq!(last.kind, "retest");
    assert_eq!(last.text, "Delta retest done.");
}
