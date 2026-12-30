//! What two rows at one place, and the rules of one Fix, come to together.

use super::*;
use crate::report_export::ReviewedReport;
use crate::review_view::test_support::{row, sealed};
use camerata_api_types::audit::{FindingKind, KindOnWire};

/// Two rows at two places, as the plan holds them.
fn sites() -> Vec<SiteFact> {
    let rows = vec![
        row("ACME-ONE-1", "src/a.ts", 3, "low"),
        row("ACME-ONE-1", "src/a.ts", 9, "high"),
    ];
    let report = sealed(rows, |report| {
        let findings = report.findings.clone();
        report.tree.as_mut().unwrap().refresh_fixes(&findings);
    });
    let reviewed = ReviewedReport::unreviewed(&report, &HashMap::new());
    let (rows, deps) = super::super::partition_rows_for(&reviewed, None, &HashMap::new(), false);
    let mut all: Vec<SiteFact> = plan_facts(&reviewed, &rows, &deps, None)
        .into_iter()
        .flat_map(|fix| fix.to_do)
        .collect();
    all.sort_by_key(|s| s.line);
    assert_eq!(all.len(), 2);
    all
}

/// One place that two rules flag stays escalated, keeps the earlier turn of the two and shows the
/// worse severity, whichever row comes first.
#[test]
fn a_place_two_rows_name_keeps_the_most_pressing_of_both() {
    let all = sites();
    let mut low = SiteFact {
        escalated: true,
        ..all[0].clone()
    };
    let mut high = SiteFact {
        line: low.line,
        escalated: false,
        ..all[1].clone()
    };
    assert_eq!(low.place(), high.place(), "the premise");
    assert!(high.urgency < low.urgency, "the premise");
    let pressing = high.urgency;
    let union = |a: &SiteFact, b: &SiteFact| {
        let (a, b) = ([a.clone()], [b.clone()]);
        let mut one = union_places([&a[..], &b[..]].into_iter());
        assert_eq!(one.len(), 1);
        one.remove(0)
    };
    for (a, b) in [(&low, &high), (&high, &low)] {
        let one = union(a, b);
        assert!(one.escalated);
        assert_eq!(one.severity, high.severity);
        assert_eq!(one.urgency, pressing);
    }
    // The milder row can be the one with the earlier turn.
    std::mem::swap(&mut low.urgency, &mut high.urgency);
    for (a, b) in [(&low, &high), (&high, &low)] {
        assert_eq!(union(a, b).urgency, pressing);
    }
    low.escalated = false;
    assert!(!union(&low, &high).escalated);
}

/// A Fix some of whose places are decided names the decision only when it is one for all of them.
#[test]
fn a_fix_decided_in_part_names_a_decision_only_when_they_are_alike() {
    let all = sites();
    let open = FixRule {
        rule_id: "ACME-ONE-1".to_string(),
        title: "One".to_string(),
        known: true,
        citation: String::new(),
        severity: "High".to_string(),
        places: 3,
        only_at: Vec::new(),
        state: RuleState::Open,
        edited: false,
        waiting: String::new(),
    };
    let of = |said: [&str; 3]| {
        let to_do = said.map(|decided| SiteFact {
            decided: decided.to_string(),
            ..all[0].clone()
        });
        decision_of(std::slice::from_ref(&open), &to_do)
    };
    let words = vocabulary::CONFIRMED_BY_REVIEWER;
    // Inside the sentence the decision is written small.
    let small = words.to_lowercase();
    let alike = of([words, words, ""]);
    assert!(alike.contains(&small), "{alike}");
    assert!(alike.starts_with("2 of 3 problems"), "{alike}");
    let mixed = of([words, vocabulary::SEVERITY_SET_BY_REVIEWER, ""]);
    assert!(!mixed.contains(&small), "{mixed}");
    assert!(mixed.contains(vocabulary::DECIDED), "{mixed}");
}

/// The size of a Fix is the largest among its rule groups with something left to do. A group with
/// nothing left counts only when no other is open.
#[test]
fn the_size_of_a_fix_is_read_from_what_is_left_to_do() {
    let rows: Vec<_> = [3, 4, 5]
        .map(|line| row("ACME-ONE-1", "src/a.ts", line, "low"))
        .into();
    let report = sealed(rows, |_| {});
    let reviewed = ReviewedReport::unreviewed(&report, &HashMap::new());
    let size = |of: [(&str, &str, bool); 3]| {
        let (mut rows, _) =
            super::super::partition_rows_for(&reviewed, None, &HashMap::new(), false);
        assert_eq!(rows.len(), 3);
        for (r, (group, effort, open)) in rows.iter_mut().zip(of) {
            r.facts.fix_id = "F1".to_string();
            r.facts.group = group.to_string();
            r.effort = effort.to_string();
            r.kind = KindOnWire(Some(FindingKind::Defect));
            r.disposition_kind = Some(if open {
                Disposition::Unresolved
            } else {
                Disposition::Ignored
            });
        }
        efforts_by_fix(&rows).remove("F1").unwrap_or_default()
    };
    let (a, b, c) = ("a", "b", "c");
    let all_open = [(a, "low", true), (b, "high", true), (c, "medium", true)];
    assert_eq!(size(all_open), "high");
    let big_closed = [(a, "low", true), (b, "high", false), (c, "medium", true)];
    assert_eq!(size(big_closed), "medium");
    let none_open = [(a, "low", false), (b, "medium", false), (c, "low", false)];
    assert_eq!(size(none_open), "medium");
}
