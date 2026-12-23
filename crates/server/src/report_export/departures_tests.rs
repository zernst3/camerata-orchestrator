use super::*;

use camerata_api_types::audit::DeviationKind;

use crate::conventions::CONVENTION_PLACE_CAPTURE;
use crate::onboard::MergedLocation;

const REPO: &str = "acme/api";
const RULE: &str = "ACME-CHOICE-1";
const OTHER: &str = "ACME-OTHER-1";

/// A departure at `line`, in a run that counted `declared` of them.
fn departure(line: usize, declared: usize) -> Finding {
    Finding {
        repo: REPO.to_string(),
        path: "src/a.ts".to_string(),
        line,
        rule_id: RULE.to_string(),
        snippet: format!("parse({line})"),
        kind: Some(FindingKind::Deviation(DeviationKind {
            deviating_sites: declared,
            assessed_sites: None,
            convention_option_id: None,
            convention_label: "One way".to_string(),
            standard_source: None,
            differs_from_default: None,
            following_sites: None,
        })),
        ..Finding::default()
    }
}

/// The number on every departure once the rows at `ruled` are ruled out.
fn counted(findings: Vec<Finding>, ruled: &[usize]) -> usize {
    let mut report = ScanReport::gated(&[REPO.to_string()]);
    report.findings = findings;
    count_the_open_ones(&mut report, |f| ruled.contains(&f.line));
    let mut numbers: Vec<usize> = report
        .findings
        .iter()
        .filter_map(|f| match &f.kind {
            Some(FindingKind::Deviation(d)) => Some(d.deviating_sites),
            _ => None,
        })
        .collect();
    numbers.dedup();
    assert_eq!(numbers.len(), 1, "one number for the rule: {numbers:?}");
    numbers[0]
}

#[test]
fn a_ruled_out_place_is_taken_off_and_a_place_counted_without_a_row_stays() {
    let three = |declared| {
        vec![
            departure(1, declared),
            departure(2, declared),
            departure(3, declared),
        ]
    };
    assert_eq!(counted(three(3), &[]), 3);
    assert_eq!(counted(three(3), &[2]), 2);
    // The run counted two more than it listed.
    assert_eq!(counted(three(5), &[2]), 4);
    // The run counted fewer than it listed.
    assert_eq!(counted(three(0), &[2]), 2);
}

#[test]
fn two_departures_on_one_line_are_one_place() {
    let second = Finding {
        snippet: "parse(again)".to_string(),
        ..departure(1, 3)
    };
    assert_eq!(
        counted(vec![departure(1, 3), second, departure(2, 3)], &[]),
        2
    );
}

/// "6 more places" is one row for six places: all of them go with it.
#[test]
fn a_row_that_stands_for_several_places_counts_for_all_of_them() {
    let mut more = departure(0, 7);
    more.path = String::new();
    more.captures
        .insert(CONVENTION_PLACE_CAPTURE.to_string(), "other~6".to_string());
    assert_eq!(counted(vec![departure(1, 7), more.clone()], &[]), 7);
    assert_eq!(counted(vec![departure(1, 7), more.clone()], &[1]), 6);
    assert_eq!(counted(vec![departure(1, 7), more], &[0]), 1);
}

/// The run counts an objective fault among the departures, and it is a defect of its own.
#[test]
fn a_fault_the_run_counted_is_taken_off_when_it_is_ruled_out() {
    let fault = Finding {
        kind: Some(FindingKind::Defect),
        ..departure(2, 2)
    };
    assert_eq!(counted(vec![departure(1, 2), fault.clone()], &[]), 2);
    assert_eq!(counted(vec![departure(1, 2), fault], &[2]), 1);
}

/// A ruling answers for the places of its own rule that were merged into the row, not for those of
/// another rule.
#[test]
fn a_ruling_leaves_the_merged_place_of_another_rule_open() {
    let with = |rule: &str, row: Finding| Finding {
        also_locations: vec![MergedLocation::site(REPO, "src/b.ts", 9, RULE, "x", false)],
        rule_id: rule.to_string(),
        ..row
    };
    assert_eq!(
        counted(vec![departure(1, 3), with(RULE, departure(2, 3))], &[2]),
        1
    );
    let other = Finding {
        kind: None,
        ..with(OTHER, departure(2, 0))
    };
    assert_eq!(counted(vec![departure(1, 2), other], &[2]), 2);
}
