use super::*;
use crate::test_support::review_fixtures::dataset_base;
use camerata_api_types::review_view::{DecisionView, EditView, Marker};

const FIX: &str = "sub:X/1";
const RULE: &str = "rule:X";

fn row(key: &str, severity: &str) -> SiteRow {
    let mut row = dataset_base().rows[0].clone();
    row.site_key = key.to_string();
    row.path = format!("src/{key}.rs");
    row.line = 4;
    row.severity = severity.to_string();
    row.headline = format!("Headline of {key}");
    row.kind = Some(camerata_api_types::audit::FindingKind::Defect);
    row.markers = Vec::new();
    row.stage2 = None;
    row.held = None;
    row.decision = None;
    row.edits = Vec::new();
    row.needs_own_decision = matches!(severity, "critical" | "high");
    row.decided_alone = false;
    row
}

fn edited(mut row: SiteRow, id: &str, stale: bool) -> SiteRow {
    row.edits.push(EditView {
        id: id.to_string(),
        field: EditField::Severity,
        old: "low".into(),
        new: row.severity.clone(),
        reason: "looked".into(),
        by: "reviewer".into(),
        at: String::new(),
        stale,
        current_value: String::new(),
        reapplied_from: None,
    });
    row.decided_alone = !stale;
    row
}

fn decided(mut row: SiteRow, state: DecisionState) -> SiteRow {
    let mut d: DecisionView = dataset_base()
        .rows
        .iter()
        .find_map(|r| r.decision.clone())
        .expect("a decided row in the base set");
    d.state = state;
    row.decision = Some(d);
    row
}

fn outlier(mut row: SiteRow) -> SiteRow {
    row.markers = vec![Marker::Outlier];
    row
}

fn plan(node: &str, rows: &[SiteRow], ticked: &[&str]) -> SeverityPlan {
    let ticked = ticked.iter().map(|k| k.to_string()).collect();
    severity_plan(node, rows, &ticked, &ViewState::default())
}

fn keys(rows: &[SeverityRow]) -> Vec<&str> {
    rows.iter().map(|r| r.key.as_str()).collect()
}

fn form(plan: SeverityPlan, severity: &str) -> SeverityForm {
    SeverityForm {
        severity: severity.to_string(),
        reason: " one cause ".to_string(),
        ..SeverityForm::new(plan)
    }
}

/// The owner's example: one cause with rows of several severities. Every row is named, the ones
/// that change are counted, and the one that has the value already is not sent.
#[test]
fn a_group_of_mixed_severities_names_each_row_and_counts_what_changes() {
    let rows = [
        row("a", "high"),
        row("b", "high"),
        row("c", "high"),
        row("d", "medium"),
    ];
    let mut f = SeverityForm::new(plan(FIX, &rows, &[]));
    assert_eq!(f.counts(), "It covers 4 rows. Choose the severity.");
    let first = &f.plan.rows[0];
    assert_eq!(
        (first.place.as_str(), first.headline.as_str()),
        ("src/a.rs:4", "Headline of a")
    );
    f.severity = "medium".into();
    assert_eq!(f.counts(), "3 high to medium, 1 is medium already.");
    assert_eq!(f.request("r"), Err(SeverityRefusal::ReasonRequired));
    f.reason = " one cause ".into();
    let req = f.request("insp-1").unwrap();
    assert_eq!(
        (
            req.node.as_str(),
            req.severity.as_str(),
            req.reason.as_str()
        ),
        (FIX, "medium", "one cause")
    );
    let sent: Vec<&str> = req.rows.iter().map(|r| r.key.as_str()).collect();
    assert_eq!(sent, ["a", "b", "c"]);
    assert!(req.rows.iter().all(|r| r.severity == "high"));
}

#[test]
fn nothing_is_sent_without_a_severity_or_when_nothing_changes() {
    let p = plan(FIX, &[row("a", "low")], &[]);
    assert_eq!(
        form(p.clone(), "").request("r"),
        Err(SeverityRefusal::NoSeverity)
    );
    assert_eq!(
        form(p, "low").request("r"),
        Err(SeverityRefusal::NothingChanges)
    );
    let none = plan(RULE, &[row("a", "high")], &[]);
    assert_eq!(
        SeverityForm::new(none).counts(),
        "There is no row here that it covers."
    );
}

/// A row whose severity a person set keeps it, is named, and goes along with one press. A stale
/// edit is not on the row any more.
#[test]
fn a_row_with_a_severity_of_its_own_keeps_it_until_the_reviewer_says_otherwise() {
    let rows = [
        row("a", "medium"),
        edited(row("b", "high"), "edit-000007", false),
        edited(row("c", "medium"), "edit-000008", true),
    ];
    let mut f = form(plan(FIX, &rows, &[]), "low");
    assert_eq!(keys(&f.plan.rows), ["a", "c"]);
    assert_eq!(keys(&f.plan.own), ["b"]);
    assert_eq!(f.counts(), "2 medium to low.");
    assert_eq!(
        f.own_sentence().as_deref(),
        Some("1 row has a severity that a person set. It keeps it.")
    );
    assert_eq!(f.request("r").unwrap().rows.len(), 2);
    f.with_own = true;
    assert_eq!(f.counts(), "1 high to low, 2 medium to low.");
    let req = f.request("r").unwrap();
    assert_eq!(req.rows[2].key, "b");
    assert_eq!(req.rows[2].edit, "edit-000007", "the one it showed");
    assert!(req.rows[0].edit.is_empty() && req.rows[1].edit.is_empty());
}

/// A decided row is covered and an outlier only when it is ticked. A merged, a held and a major
/// outlier are not, each with its reason.
#[test]
fn it_covers_the_rows_a_group_decision_does_and_decided_ones_too() {
    let mut held = row("held", "medium");
    held.held = Some(HoldReason::EvidenceUnverified);
    let merged = DecisionState::MergedInto("a".into());
    let rows = [
        decided(row("a", "high"), DecisionState::Confirmed),
        outlier(row("ticked", "medium")),
        outlier(row("left", "medium")),
        outlier(row("major", "high")),
        decided(row("merged", "low"), merged),
        held,
    ];
    let p = plan(FIX, &rows, &["ticked", "major"]);
    assert_eq!(keys(&p.rows), ["a", "ticked"]);
    let left: Vec<(&str, LeftOut)> = p.left_out.iter().map(|(r, w)| (&*r.key, *w)).collect();
    assert_eq!(
        left,
        [
            ("left", LeftOut::Outlier),
            ("major", LeftOut::MajorOutlier),
            ("merged", LeftOut::Merged),
            ("held", LeftOut::Held(HoldReason::EvidenceUnverified)),
        ]
    );
    for (_, why) in &p.left_out {
        assert!(why.words().starts_with("it is "), "{}", why.words());
    }
}

/// A rule or an area never changes a critical, high or unsure row, and never makes one.
#[test]
fn a_rule_leaves_major_rows_out_and_makes_none() {
    let mut unsure = row("unsure", "low");
    unsure.held = Some(HoldReason::UnsureWithoutDecision);
    let rows = [row("a", "medium"), row("b", "high"), unsure];
    for node in [RULE, "cat:sign-in"] {
        let p = plan(node, &rows, &[]);
        assert_eq!(keys(&p.rows), ["a"], "{node}");
        assert!(p.left_out.iter().all(|(_, why)| *why == LeftOut::Major));
        assert_eq!(severities_for(node), ["medium", "low"]);
    }
    let own_group = plan(FIX, &rows, &[]);
    assert_eq!(keys(&own_group.rows), ["a", "b", "unsure"]);
    assert_eq!(severities_for(FIX), crate::edits::SEVERITIES);
}

#[test]
fn a_form_with_something_in_it_is_not_closed_unasked() {
    let p = plan(FIX, &[row("a", "high")], &[]);
    assert!(SeverityForm::new(p.clone()).is_untouched());
    assert!(!form(p, "").is_untouched());
    assert_eq!(saved_message(1, "low"), "1 row set to low.");
    assert_eq!(saved_message(3, "medium"), "3 rows set to medium.");
}
