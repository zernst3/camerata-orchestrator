//! "Places departing" is what stands under "Where", and the places a row names beyond its own
//! (#1772). The number the run wrote on its rows is not read.

use super::*;
use camerata_api_types::audit::{DeviationKind, FindingKind};

const RULE: &str = "ACME-CHOICE-1";

/// A departure at `line`, in a run that counted nine of them.
fn departure(line: usize) -> Finding {
    kinded(
        finding(RULE, "src/a.ts", line, "low"),
        FindingKind::Deviation(DeviationKind {
            deviating_sites: 9,
            assessed_sites: Some(5),
            convention_option_id: None,
            convention_label: "One way".to_string(),
            standard_source: None,
            differs_from_default: None,
            following_sites: None,
        }),
    )
}

/// The Departures row once the rows at `ruled` are ruled out, after the number on every departure of
/// the machine files was held against it.
fn departing(findings: Vec<Finding>, ruled: &[usize]) -> (usize, Vec<String>) {
    let ruled: HashMap<String, DispositionWire> = findings
        .iter()
        .filter(|f| ruled.contains(&f.line))
        .map(|f| {
            let wire = DispositionWire {
                state: "FalsePositive".to_string(),
                reason: "It follows the way".to_string(),
                ..DispositionWire::default()
            };
            (finding_key(f), wire)
        })
        .collect();
    let report = report_with(findings, vec![RULE]).seal();
    let reviewed = ReviewedReport::unreviewed(&report, &ruled);
    let (rows, _) = partition_rows(&reviewed, None, &HashMap::new());
    let live: Vec<&FindingRow> = rows.iter().filter(|r| !r.is_fp).collect();
    let mut groups = build_deviation_groups(&live, None, None);
    assert_eq!(groups.len(), 1);
    let group = groups.remove(0);
    for row in &rows {
        if let Some(FindingKind::Deviation(d)) = &row.kind.0 {
            assert_eq!(d.deviating_sites, group.deviating_sites, "{}", row.line);
        }
    }
    (group.deviating_sites, group.locations)
}

#[test]
fn the_number_is_the_length_of_the_list_whatever_the_run_counted() {
    let again = Finding {
        snippet: "a second one on the line".to_string(),
        ..departure(2)
    };
    let all = vec![departure(1), departure(2), again, departure(3)];
    let (n, places) = departing(all.clone(), &[]);
    assert_eq!((n, places.len()), (3, 3), "{places:?}");
    let (n, places) = departing(all, &[3]);
    assert_eq!((n, places.len()), (2, 2), "{places:?}");
}

/// A row of a fixed check, or of the finder, that departs from nothing is not under "Where".
#[test]
fn a_problem_of_the_rule_that_departs_from_nothing_is_no_departure() {
    let defect = kinded(finding(RULE, "src/a.ts", 8, "medium"), FindingKind::Defect);
    let (n, places) = departing(vec![departure(1), departure(2), defect], &[]);
    assert_eq!((n, places.len()), (2, 2), "{places:?}");
}

/// "6 more places" is one row with no place of its own: the six are added to the list, and go with
/// the row when it is ruled out.
#[test]
fn the_places_a_row_names_beyond_its_own_are_added() {
    let mut more = departure(0);
    more.path = String::new();
    more.captures.insert(
        crate::conventions::CONVENTION_PLACE_CAPTURE.to_string(),
        "other~6".to_string(),
    );
    let all = vec![departure(1), more];
    let (n, places) = departing(all.clone(), &[]);
    assert_eq!((n, places.len()), (7, 1), "{places:?}");
    assert_eq!(departing(all.clone(), &[1]).0, 6);
    assert_eq!(departing(all, &[0]).0, 1);
}

/// A place that uses another way the rule accepts has no row when only the rule's default speaks
/// against it. The sentence on the convention still says that it is there, and counts nothing else:
/// not a place whose row a reviewer ruled out, not one that could not be checked or is always wrong,
/// and not one that is listed under the default too.
#[test]
fn the_note_on_a_default_counts_the_places_that_use_another_accepted_way() {
    use camerata_api_types::audit::{
        CensusPlace, OptionCensus, RuleConvention, StandardSource, StandardState,
    };
    let place = |line: usize, checked: bool| CensusPlace {
        path: "src/a.ts".into(),
        line,
        checked,
        ..CensusPlace::default()
    };
    let way = |id: &str, violates: bool, count: usize, places: Vec<CensusPlace>| OptionCensus {
        option_id: id.into(),
        label: id.into(),
        violates,
        count: Some(count),
        places,
    };
    let record = |source, others: usize| RuleConvention {
        repo: "acme/web".into(),
        rule_id: RULE.into(),
        options: vec![
            way("default", false, 3, vec![place(1, true)]),
            // One of the listed places could not be checked and has a row that says so, one has a
            // row of its own, and one is listed under the default as well.
            way(
                "other",
                false,
                others + 3,
                (others > 0)
                    .then(|| place(2, true))
                    .into_iter()
                    .chain([place(3, false), place(9, true), place(1, true)])
                    .collect(),
            ),
            // One place that is always wrong has its row, the other could not be checked.
            way("none", true, 2, vec![place(4, true), place(5, false)]),
        ],
        standard: StandardState {
            option_id: Some("default".into()),
            source,
            ..StandardState::default()
        },
        ..RuleConvention::default()
    };
    let row = |line: usize| {
        let mut f = departure(line);
        if let Some(FindingKind::Deviation(d)) = &mut f.kind {
            d.standard_source = Some(StandardSource::RuleDefault);
        }
        f
    };
    let note = |source, others: usize, ruled: &[usize]| {
        let findings = vec![row(4), row(9)];
        let ruled: HashMap<String, DispositionWire> = (findings.iter())
            .filter(|f| ruled.contains(&f.line))
            .map(|f| {
                let wire = DispositionWire {
                    state: "FalsePositive".to_string(),
                    reason: "It follows the way".to_string(),
                    ..DispositionWire::default()
                };
                (finding_key(f), wire)
            })
            .collect();
        let mut report = report_with(findings, vec![RULE]);
        let mut c = record(source, others);
        c.repo = report.findings[0].repo.clone();
        report.conventions = vec![c];
        let report = report.seal();
        let reviewed = ReviewedReport::unreviewed(&report, &ruled);
        let (rows, _) = partition_rows(&reviewed, None, &HashMap::new());
        let live: Vec<&FindingRow> = rows.iter().filter(|r| !r.is_fp).collect();
        let mut groups = build_deviation_groups(&live, Some(reviewed.report()), None);
        groups.remove(0).standard_note
    };
    let start = "Convention taken from the rule's default: One way.";
    for (others, ruled, rest) in [
        (0, &[][..], "2 places depart."),
        (1, &[], "2 places depart. 1 more place does it another way."),
        (3, &[], "2 places depart. 3 more places do it another way."),
        // A ruled out row is no departure and no other way either.
        (
            1,
            &[9],
            "1 place departs. 1 more place does it another way.",
        ),
        (0, &[4], "1 place departs."),
    ] {
        let text = note(StandardSource::RuleDefault, others, ruled);
        assert_eq!(text, format!("{start} {rest}"), "{others}, {ruled:?}");
    }
}

/// Every place that does not follow a chosen way has its row, so nothing is added there.
#[test]
fn the_note_on_a_chosen_way_adds_nothing() {
    use camerata_api_types::audit::StandardSource;
    let text = super::standard_note(
        false,
        Some(StandardSource::EarlierChoice),
        "One way",
        3,
        2,
        Some(6),
        Some(3),
        None,
    );
    assert!(text.ends_with("3 places depart."), "{text}");
}
