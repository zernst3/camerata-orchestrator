use super::*;
use camerata_api_types::audit::{ConventionObservedKind, NoConventionKind, ObservedOptionUsage};

const NOTES: &str = "ACME-PAGES-1";

fn notes() -> HashSet<String> {
    HashSet::from([NOTES.to_string()])
}

fn row(rule: &str, also: &[&str]) -> Finding {
    Finding {
        repo: "acme/app".into(),
        path: "src/a.ts".into(),
        line: 4,
        rule_id: rule.into(),
        severity: "high".into(),
        also_matches: also.iter().map(|r| (*r).to_string()).collect(),
        ..Finding::default()
    }
}

#[test]
fn a_fault_with_no_other_rule_gets_an_id_of_its_own_and_is_held() {
    let mut rows = vec![row(NOTES, &[]), row("acme-pages-1", &[NOTES])];
    assert_eq!(move_faults_off(&mut rows, &notes()), 2);
    for f in &rows {
        assert_eq!(f.rule_id, "AI-ACME-PAGES-1");
        assert_eq!(f.severity, "high", "the severity is the fault's own");
        assert!(f.needs_review);
        assert_eq!(f.captures[FINDER_UNSURE_WHY_CAPTURE], HELD);
        assert!(f.also_matches.is_empty());
    }
}

#[test]
fn a_fault_with_another_rule_moves_there_and_no_list_names_the_note_only_rule() {
    let mut other = row("SEC-ONE-1", &[NOTES, "SEC-TWO-1"]);
    other.also_locations = vec![crate::onboard::MergedLocation {
        repo: "acme/app".into(),
        path: "src/b.ts".into(),
        line: 9,
        rule_id: NOTES.into(),
        snippet: "x".into(),
        consequence: false,
        severity: String::new(),
        headline: String::new(),
    }];
    let mut rows = vec![row(NOTES, &["SEC-ONE-1", "SEC-TWO-1"]), other];
    assert_eq!(move_faults_off(&mut rows, &notes()), 1);
    assert_eq!(rows[0].rule_id, "SEC-ONE-1");
    assert_eq!(rows[0].also_matches, ["SEC-TWO-1"]);
    assert!(!rows[0].needs_review);
    assert_eq!(rows[1].also_matches, ["SEC-TWO-1"]);
    assert_eq!(rows[1].also_locations[0].rule_id, "SEC-ONE-1");
}

#[test]
fn the_note_and_a_thrown_out_row_stay_where_they_are() {
    let mut note = row(NOTES, &[]);
    note.kind = Some(FindingKind::NoConvention(NoConventionKind {
        observed_options: Vec::new(),
        left_to_client: false,
    }));
    let mut thrown = row(NOTES, &[]);
    crate::engine_discard::mark(&mut thrown, crate::engine_discard::ACCEPTED_WAY);
    let mut rows = vec![note, thrown];
    assert_eq!(move_faults_off(&mut rows, &notes()), 0);
    assert!(rows.iter().all(|f| f.rule_id == NOTES));
}

#[test]
fn the_note_asks_for_no_decision_and_announces_no_departures() {
    let used = |label: &str, sites| ObservedOptionUsage {
        option_id: label.into(),
        label: label.into(),
        sites: Some(sites),
    };
    let mut mixed = row(NOTES, &[]);
    mixed.detail = "adopting one option is the decision to make".into();
    mixed.kind = Some(FindingKind::NoConvention(NoConventionKind {
        observed_options: vec![used("By cursor", 1), used("By page", 2), used("Whole", 0)],
        left_to_client: false,
    }));
    let observed = |others, checked| {
        let mut f = row(NOTES, &[]);
        f.kind = Some(FindingKind::ConventionObserved(ConventionObservedKind {
            convention_option_id: "cursor".into(),
            convention_label: "By cursor".into(),
            standard_source: None,
            differs_from_default: None,
            other_places: others,
            open_places: 0,
            checked_places: checked,
        }));
        f
    };
    let mut rows = vec![mixed, observed(1, Some(6)), observed(0, Some(6))];
    word_notes(&mut rows, &notes());
    let texts: Vec<&str> = rows.iter().map(|f| f.detail.as_str()).collect();
    assert_eq!(
        texts,
        [
            format!(
                "The app uses more than one way: \"By cursor\" (1 place), \"By page\" (2 places). {NOTE}"
            ),
            format!("5 of the 6 places checked use \"By cursor\". {NOTE}"),
            format!("The app uses \"By cursor\". {NOTE}"),
        ]
    );
}
