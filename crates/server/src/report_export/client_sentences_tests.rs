//! House style for the fixed sentences of the report code: a client reads "inspection", never
//! "scan", "rescan" or "scanned" (the client text rule; the rule text has its own check in
//! `crates/rules/tests/client_text_says_inspection.rs`). These tests render every sentence the
//! report code writes itself, with no model prose in it, and refuse the stem.

use super::*;
use crate::onboard::CoverageNote;

/// The words a fixed client sentence must not carry. Any word with the stem `scan` in it.
fn scan_words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.contains("scan"))
        .map(str::to_string)
        .collect()
}

fn assert_no_scan(what: &str, text: &str) {
    let hits = scan_words(text);
    assert!(
        hits.is_empty(),
        "{what} says {hits:?} to a client, the word is \"inspection\": {text}"
    );
}

#[test]
fn the_counts_prose_never_says_scan() {
    let empty = ReportCounts::default();
    let mut some = ReportCounts::default();
    some.rows.total = 2;
    some.rows.problem = 2;
    some.problems.total = 2;
    some.problems.needs_decision = 1;
    some.problems.for_action = 1;
    for state in [ReviewState::Raw, ReviewState::Reviewed] {
        for counts in [&empty, &some] {
            assert_no_scan(
                "the executive summary",
                &counts_prose::narrative(counts, state),
            );
            for multi_repo in [false, true] {
                for internal in [false, true] {
                    assert_no_scan(
                        "the next steps",
                        &counts_prose::next_steps(counts, multi_repo, state, internal),
                    );
                }
            }
        }
    }
}

#[test]
fn an_empty_run_says_the_inspection_found_no_problems() {
    assert_eq!(
        counts_prose::narrative(&ReportCounts::default(), ReviewState::Raw),
        "The inspection found no problems to review in this run."
    );
}

#[test]
fn the_disclaimers_and_the_no_preview_line_never_say_scan() {
    assert_no_scan("the disclaimer", marking::audit_report_disclaimer(1));
    assert_no_scan(
        "the multi-repo disclaimer",
        marking::audit_report_disclaimer(2),
    );
    assert_no_scan("the no-preview-tool line", marking::NO_PREVIEW_TOOL_LINE);
}

#[test]
fn the_footer_and_the_tool_coverage_lines_never_say_scan() {
    assert_no_scan(
        "the confidentiality footer",
        &marking::marking_line("Example Client", "21 October 2026"),
    );
    for tool in ["unrouted", "ruff", "eslint"] {
        let notes = vec![CoverageNote {
            tool: tool.to_string(),
            message: "did not run".to_string(),
            ..Default::default()
        }];
        for repos in [1, 2] {
            for line in marking::tool_coverage_disclosures(&notes, repos) {
                assert_no_scan("a tool coverage line", &line);
            }
        }
    }
}
