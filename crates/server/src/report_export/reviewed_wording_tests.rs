//! #1107: the report says the preparer reviewed it, never that they "signed off". In a security
//! report "signed off" reads as an attestation that the code is secure, which the report does not
//! make. The PO's rulings (issue body, then comment 7644926187, which wins over the body):
//!
//! - A reviewed run: "Prepared and reviewed by: <name>", then the dated line exactly as before
//!   (the day the package was made, `cover.package_made_on`; it was the sealed date before).
//! - An unreviewed draft: "Prepared by: <name> (unreviewed draft)".
//! - The next steps say "inspection", never "scan": the retest re-inspects and a short addendum
//!   shows which items are closed (nobody "signs" it), and ongoing coverage is "a monthly
//!   inspection of what changed", not "a monthly delta rescan".
//!
//! The template is checked as source and as rendered PDF text, so a wording that only lives in a
//! Typst comment cannot pass for the printed one.

use std::collections::HashMap;

use super::counts_prose::next_steps;
use super::tests::{empty_opts, finding, report_with, wire};
use super::*;

const TEMPLATE: &str = include_str!("../../templates/audit_report.typ");

/// The words a client must not read about the preparer's review, case ignored.
const SIGN_OFF_WORDS: [&str; 4] = ["signed off", "sign off", "sign-off", "signs a"];

/// The template with every Typst line comment removed: what can reach the printed page.
fn printed_template() -> String {
    TEMPLATE
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn sign_off_words_in(text: &str) -> Vec<&'static str> {
    let lower = text.to_lowercase();
    SIGN_OFF_WORDS
        .into_iter()
        .filter(|w| lower.contains(w))
        .collect()
}

/// The closing block of the template: from the draft branch to the end of the reviewed branch's
/// dated line.
fn closing_block() -> &'static str {
    const DATED: &str = "#d.cover.package_made_on]";
    let start = TEMPLATE
        .find("Prepared by: #text(weight: 600, fill: ink)[#d.cover.prepared_by]")
        .expect("the draft branch of the closing block");
    let end = TEMPLATE[start..]
        .find(DATED)
        .expect("the dated line of the reviewed branch");
    &TEMPLATE[start..start + end + DATED.len()]
}

#[test]
fn a_reviewed_report_reads_prepared_and_reviewed_by_then_the_unchanged_dated_line() {
    let block = closing_block();
    let reviewed = block
        .split("] else [")
        .nth(1)
        .expect("the reviewed branch follows the draft branch");
    assert!(
        reviewed.contains(
            "Prepared and reviewed by: #text(weight: 600, fill: ink)[#d.cover.prepared_by]"
        ),
        "the reviewed branch: {reviewed}"
    );
    assert!(
        reviewed.contains("#text(fill: ink_faint)[#d.cover.package_made_on]"),
        "the dated line stays exactly as it is: {reviewed}"
    );
    assert!(sign_off_words_in(reviewed).is_empty(), "{reviewed}");
}

#[test]
fn an_unreviewed_draft_reads_prepared_by_name_unreviewed_draft_and_nothing_more() {
    let block = closing_block();
    let draft = block.split("] else [").next().expect("the draft branch");
    assert_eq!(
        draft.trim_end(),
        "Prepared by: #text(weight: 600, fill: ink)[#d.cover.prepared_by] (unreviewed draft)",
        "the PO ruling of 2026-12-12: \"not reviewed\" only repeats \"unreviewed\""
    );
}

/// Nothing the template can print says "signed off", "sign off" or "sign-off".
#[test]
fn the_printed_template_never_says_signed_off() {
    let printed = printed_template();
    let hits: Vec<(usize, &str)> = printed
        .lines()
        .enumerate()
        .filter(|(_, l)| !sign_off_words_in(l).is_empty())
        .collect();
    assert!(hits.is_empty(), "printed template lines: {hits:?}");
}

/// The template's own comments quoted the old promise ("signs the report", "sign-off block").
/// The PO asked for them to change with the text, so a later edit does not copy the old verb back.
#[test]
fn the_template_comments_no_longer_quote_the_sign_off_promise() {
    let hits: Vec<&str> = TEMPLATE
        .lines()
        .filter(|l| {
            let lower = l.to_lowercase();
            lower.contains("signs the report")
                || lower.contains("sign-off")
                || lower.contains("signed off")
        })
        .collect();
    assert!(hits.is_empty(), "template lines: {hits:?}");
}

fn counts(problems: usize) -> ReportCounts {
    let mut c = ReportCounts::default();
    c.rows.total = problems;
    c.rows.problem = problems;
    c.problems.total = problems;
    c.problems.for_action = problems;
    c
}

const ONE_REPO_STEPS_2_AND_3: &str = "Second, a retest: the reviewing engineer re-inspects the \
     repo once the fixes are in and writes a short addendum showing which items are closed. \
     Third, ongoing coverage: a monthly inspection of what changed plus on-call architect \
     availability for anything new the codebase introduces between engagements.";

const MULTI_REPO_STEPS_2_AND_3: &str = "Second, a retest: the reviewing engineer re-inspects the \
     repos once the fixes are in and writes a short addendum showing which items are closed. \
     Third, ongoing coverage: a monthly inspection of what changed plus on-call architect \
     availability for anything new the codebases introduce between engagements.";

#[test]
fn the_next_steps_are_the_po_ruled_sentences_for_one_repo_and_for_several() {
    for state in [ReviewState::Raw, ReviewState::Reviewed] {
        for internal in [false, true] {
            let one = next_steps(&counts(3), false, state, internal);
            assert!(one.ends_with(ONE_REPO_STEPS_2_AND_3), "{one}");
            let many = next_steps(&counts(3), true, state, internal);
            assert!(many.ends_with(MULTI_REPO_STEPS_2_AND_3), "{many}");
        }
    }
}

/// Client text says "inspection", never "scan", and nobody "signs" the addendum.
#[test]
fn the_next_steps_never_say_scan_or_sign() {
    for multi_repo in [false, true] {
        for state in [ReviewState::Raw, ReviewState::Reviewed] {
            for problems in [0, 4] {
                let text = next_steps(&counts(problems), multi_repo, state, false);
                let lower = text.to_lowercase();
                assert!(!lower.contains("scan"), "{text}");
                assert!(!lower.contains("sign"), "{text}");
                assert!(!text.contains(['\u{2014}', '\u{2013}']), "{text}");
            }
        }
    }
}

/// The rendered PDF, whitespace collapsed to single spaces.
async fn pdf_text(json: &AuditReportJson) -> String {
    let pdf = compile_pdf(json).await.expect("the PDF compiles");
    pdf_extract::extract_text_from_mem(&pdf)
        .expect("the PDF's text extracts")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[tokio::test]
async fn the_rendered_pdf_of_a_reviewed_report_says_prepared_and_reviewed_by() {
    let f = finding("SEC-NO-HARDCODED-SECRETS-1", "src/a.rs", 10, "critical");
    let mut dispositions = HashMap::new();
    dispositions.insert(finding_key(&f), wire("Ignored", "test fixture only", ""));
    let report = report_with(vec![f], vec!["SEC-NO-HARDCODED-SECRETS-1"]);
    let json = build_report_json(
        &ReviewedReport::unreviewed(&report.seal(), &dispositions),
        None,
        &empty_opts(),
    );
    assert_eq!(json.review_state, ReviewState::Reviewed);
    let text = pdf_text(&json).await;
    let name = json.cover.prepared_by.clone();
    let dated = json.cover.package_made_on.clone();
    assert!(!dated.is_empty(), "anti-vacuity");
    assert!(
        text.contains(&format!("Prepared and reviewed by: {name} {dated}")),
        "the name, then the dated line: {text}"
    );
    assert!(sign_off_words_in(&text).is_empty(), "{text}");
    assert!(!text.contains("unreviewed draft"), "{text}");
    assert!(text.contains("re-inspects the repo"), "{text}");
}

#[tokio::test]
async fn the_rendered_pdf_of_a_draft_says_unreviewed_draft_once() {
    let report = report_with(
        vec![finding(
            "SEC-NO-HARDCODED-SECRETS-1",
            "src/a.rs",
            10,
            "critical",
        )],
        vec!["SEC-NO-HARDCODED-SECRETS-1"],
    );
    let json = build_report_json(
        &ReviewedReport::unreviewed(&report.seal(), &HashMap::new()),
        None,
        &empty_opts(),
    );
    assert!(json.review_state.is_draft());
    let text = pdf_text(&json).await;
    let name = json.cover.prepared_by.clone();
    assert_eq!(
        text.matches(&format!("Prepared by: {name} (unreviewed draft)"))
            .count(),
        1,
        "{text}"
    );
    assert!(!text.contains("(unreviewed draft,"), "{text}");
    assert!(sign_off_words_in(&text).is_empty(), "{text}");
    assert!(!text.contains("Prepared and reviewed by"), "{text}");
    // A draft's closing block carries no date: the cover's version line keeps it.
    assert!(
        !text.contains(&format!(
            "(unreviewed draft) {}",
            json.cover.package_made_on
        )),
        "{text}"
    );
}
