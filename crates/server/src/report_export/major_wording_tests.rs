//! #1133: a "major problem" is one rated critical or high. Where the report states the review
//! promise it says "major"; tier names stay wherever a tier is meant.

use std::collections::HashMap;

use super::tests::{empty_opts, finding, report_with};
use super::*;
use crate::xlsx_export::vocabulary as v;

const PDF_CLAUSE: &str = "Every major problem (each one rated critical or high) and every problem \
                          the review marked unsure was shown to me and decided, on its own or \
                          together with the other problems of its fix.";

/// A critical, a high and a medium under one rule.
fn three_tiers() -> crate::onboard::ScanReport {
    report_with(
        vec![
            finding("SEC-NO-HARDCODED-SECRETS-1", "src/a.rs", 1, "critical"),
            finding("SEC-NO-HARDCODED-SECRETS-1", "src/b.rs", 2, "high"),
            finding("SEC-NO-HARDCODED-SECRETS-1", "src/c.rs", 3, "medium"),
        ],
        vec!["SEC-NO-HARDCODED-SECRETS-1"],
    )
}

fn decided_lines(
    report: &crate::onboard::ScanReport,
    lines: &[usize],
) -> HashMap<String, DispositionWire> {
    report
        .findings
        .iter()
        .filter(|f| lines.contains(&f.line))
        .map(|row| {
            (
                finding_key(row),
                DispositionWire {
                    state: "Confirmed".to_string(),
                    reason: "read it in person".to_string(),
                    ..DispositionWire::default()
                },
            )
        })
        .collect()
}

fn method_note(lines: &[usize]) -> String {
    let report = three_tiers();
    let dispositions = decided_lines(&report, lines);
    let reviewed = ReviewedReport::unreviewed(&report.seal(), &dispositions);
    build_report_json(&reviewed, None, &empty_opts())
        .methodology
        .ai_tier_note
}

#[test]
fn the_methodology_says_every_major_problem_once_the_critical_and_the_high_are_decided() {
    let note = method_note(&[1, 2]);
    assert!(note.contains(PDF_CLAUSE), "{note}");
    assert!(!note.contains("Every critical problem"), "{note}");
}

#[test]
fn the_major_clause_is_withheld_while_a_high_is_undecided() {
    let note = method_note(&[1]);
    assert!(note.contains("I reviewed 1 place in person"), "{note}");
    assert!(!note.contains("Every major problem"), "{note}");
    assert!(!note.contains("Every critical problem"), "{note}");
}

#[test]
fn the_workbook_review_line_says_every_place_with_a_major_problem() {
    let counts = ReviewCounts {
        reviewed_in_person: 2,
        review_budget: Some(20),
        every_major_and_unsure_decided: true,
    };
    assert_eq!(
        v::review_line(&counts),
        "2 places were reviewed in person. The review budget for this inspection is 20 places. \
         Every place with a major problem and every place the review marked unsure was also \
         shown to the reviewer and decided, on its own or together with the other places of its \
         fix, whatever the budget. The other places were checked by the engine against the \
         code where they quote a line of it, so their Reviewed in person cell is blank."
    );
}

fn glossary(term: &str) -> &'static v::GlossaryEntry {
    v::GLOSSARY_ENTRIES
        .iter()
        .find(|e| e.term == term)
        .unwrap_or_else(|| panic!("no glossary entry {term}"))
}

#[test]
fn the_review_budget_entry_says_every_place_with_a_major_problem() {
    assert_eq!(
        glossary("Review budget").meaning,
        "How many places a person reads in person in one inspection, set from the amount of \
         code. Every place with a major problem and every place the review marked unsure is \
         shown to the reviewer and decided, on its own or together with the other places of its \
         fix, whatever the budget."
    );
}

#[test]
fn major_problem_is_a_key_term_right_after_severity() {
    let entry = glossary("Major problem");
    assert_eq!(
        entry.meaning,
        "A problem rated Critical or High. The reviewer is shown every major problem and \
         decides it, whatever the review budget."
    );
    let keys = v::key_terms();
    let at = keys
        .iter()
        .position(|(term, _)| *term == "Major problem")
        .expect("a key term");
    assert_eq!(keys[at].1, "A problem rated critical or high.");
    assert_eq!(keys[at - 1].0, "Severity", "{keys:?}");
    assert!(keys.len() <= v::KEY_TERMS_MAX, "{}", keys.len());
}

/// The Glossary's fix order is the owner's order table (`order_rule_tests`, #1223): critical is
/// First, high is First only at low effort or with no estimate and Next otherwise, medium and low
/// are Later. It names tiers, not the review promise.
#[test]
fn the_fix_order_still_names_the_tiers() {
    for (term, tiers) in [
        (
            "First",
            "Every critical fix, and each high fix that is quick or has no effort estimate.",
        ),
        ("Next", "The rest of the high fixes."),
        ("Later", "The medium and low fixes."),
    ] {
        let meaning = &glossary(term).meaning;
        assert!(meaning.ends_with(tiers), "{term}: {meaning}");
    }
}
