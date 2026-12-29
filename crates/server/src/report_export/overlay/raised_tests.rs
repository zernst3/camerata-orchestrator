//! When an edit of the reviewer made a row critical or high: a decision its group got before that
//! moment was made on a milder row and does not count for it.

use camerata_api_types::edits::{Edit, EditField};

use super::super::apply_overlay_under_rules;
use super::super::tests::{at, edit, row, sealed};
use crate::onboard::{Finding, SealedReport};
use crate::severity_bounds::settle::RAISED_ON_LOAD_CAPTURE;

const PLAIN: &str = "SEC-1";
const HIGH: &str = "SEC-HIGH-1";
const CRITICAL: &str = "SEC-CRITICAL-1";
const DAY: [&str; 4] = [
    "2026-11-05T09:00:00+00:00",
    "2026-11-06T09:00:00+00:00",
    "2026-11-07T09:00:00+00:00",
    "2026-11-08T09:00:00+00:00",
];

fn rules() -> camerata_rules::RuleSet {
    let mut set = camerata_rules::RuleSet::default();
    for (id, min) in [
        (PLAIN, None),
        (HIGH, Some("high")),
        (CRITICAL, Some("critical")),
    ] {
        let mut rule = camerata_rules::bare_rule(id, "test-fixture");
        rule.min_severity = min.map(str::to_string);
        set.push(rule);
    }
    set
}

/// A row of `rule` that the inspection rated medium.
fn medium(rule: &str) -> SealedReport {
    let mut f = row(rule, "src/a.rs", 10, "let a = secret_a();");
    f.severity = "medium".to_string();
    sealed(vec![f])
}

/// The row was put under `rule` at `made`, and that was taken back at `back`.
fn moved(report: &SealedReport, n: usize, rule: &str, made: &str, back: Option<&str>) -> Edit {
    let f = at(report, "src/a.rs");
    Edit {
        at: made.to_string(),
        discarded_at: back.map(str::to_string),
        ..edit(n, &f, EditField::RuleId, &f.rule_id, rule)
    }
}

/// The severity shown, and the moment the row became that severe.
fn shown(report: &SealedReport, edits: &[Edit]) -> (String, Option<String>) {
    let reviewed = apply_overlay_under_rules(report, &[], edits, &[], &[], Some(&rules()));
    let f: Finding = at(reviewed.report(), "src/a.rs");
    let mark = f.captures.get(RAISED_ON_LOAD_CAPTURE).cloned();
    (f.severity, mark)
}

fn is(severity: &str, mark: Option<&str>) -> (String, Option<String>) {
    (severity.to_string(), mark.map(str::to_string))
}

#[test]
fn a_rule_that_makes_a_row_high_marks_the_moment_it_was_chosen() {
    let report = medium(PLAIN);
    assert_eq!(shown(&report, &[]), is("medium", None));
    let up = moved(&report, 1, HIGH, DAY[0], None);
    assert_eq!(shown(&report, &[up]), is("high", Some(DAY[0])));
}

/// From high to critical is a step too: who decided the row while it was high did not decide it as
/// critical.
#[test]
fn each_step_up_counts_and_the_last_one_is_marked() {
    let report = medium(PLAIN);
    let edits = [
        moved(&report, 1, HIGH, DAY[0], Some(DAY[2])),
        moved(&report, 2, CRITICAL, DAY[2], None),
    ];
    assert_eq!(shown(&report, &edits), is("critical", Some(DAY[2])));
}

/// The row was high, was put under a milder rule, and that was taken back: it is high again since
/// then.
#[test]
fn a_milder_rule_taken_back_makes_the_row_high_again_from_then_on() {
    let report = medium(HIGH);
    let (severity, mark) = shown(&report, &[]);
    assert_eq!((severity.as_str(), mark), ("high", None));
    let down = moved(&report, 1, PLAIN, DAY[0], Some(DAY[1]));
    assert_eq!(shown(&report, &[down]), is("high", Some(DAY[1])));
}

/// A step up that was taken back leaves the row as severe as it was seen before.
#[test]
fn a_step_up_taken_back_is_no_raise() {
    let report = medium(HIGH);
    let up = moved(&report, 1, CRITICAL, DAY[0], Some(DAY[1]));
    assert_eq!(shown(&report, &[up]), is("high", None));
    let report = medium(PLAIN);
    let up = moved(&report, 1, HIGH, DAY[0], Some(DAY[1]));
    assert_eq!(shown(&report, &[up]), is("medium", None));
}

/// An edit of the words of a row moves no severity.
#[test]
fn an_edit_of_the_words_is_no_raise() {
    let report = medium(HIGH);
    let words = Edit {
        at: DAY[3].to_string(),
        ..edit(1, &at(&report, "src/a.rs"), EditField::Headline, "", "New")
    };
    assert_eq!(shown(&report, &[words]).1, None);
}

/// A time that cannot be read is later than every decision: the row is asked about once more.
#[test]
fn a_time_nobody_can_read_is_later_than_every_decision() {
    let report = medium(PLAIN);
    let up = moved(&report, 1, HIGH, "yesterday", None);
    let (severity, mark) = shown(&report, &[up]);
    // An edit made in the far future is not in force yet for anything before it.
    assert_eq!(severity, "high");
    let mut f = at(&report, "src/a.rs");
    let mark = mark.expect("a mark");
    f.captures.insert(RAISED_ON_LOAD_CAPTURE.to_string(), mark);
    assert!(crate::severity_bounds::settle::raised_after(&f, DAY[3]));
}
