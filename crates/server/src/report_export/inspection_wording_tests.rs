//! #1129: client text says "inspection", never "scan". The fixed sentences the report code writes
//! into the PDF, its data, the workbook and `json/inspection.json` are held here one by one, and
//! the template's printed text as a whole. The rule text has its own check
//! (`client_text_says_inspection.rs`); this one covers the sentences the code itself writes.
//!
//! Not held here: identifiers and field names (`files_scanned`, `scanned_with`), which a client
//! reads only as keys, and the tool name "osv-scanner".

use std::sync::LazyLock;

use regex::Regex;

use super::counts_prose::{narrative, next_steps};
use super::coverage_gaps::dependency_gaps;
use super::marking::{
    tool_coverage_disclosures, AUDIT_REPORT_DISCLAIMER, AUDIT_REPORT_DISCLAIMER_MULTI,
    NO_PREVIEW_TOOL_LINE,
};
use super::tests::{finding, report_with};
use super::*;

const TEMPLATE: &str = include_str!("../../templates/audit_report.typ");

/// "scan", "scans", "scanned", "scanning", "rescan" and "re-scan" as words, case ignored. A tool
/// name such as "osv-scanner" and an identifier such as `files_scanned` are not words of it.
static SCAN_WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(re-?)?scan(s|ned|ning)?\b").expect("the pattern"));

pub(crate) fn scan_words(text: &str) -> Vec<String> {
    SCAN_WORD
        .find_iter(text)
        .map(|m| {
            let from = text[..m.start()]
                .char_indices()
                .rev()
                .nth(30)
                .map_or(0, |(i, _)| i);
            let to = (m.end() + 30).min(text.len());
            let to = (to..=text.len())
                .find(|&i| text.is_char_boundary(i))
                .unwrap_or(text.len());
            text[from..to].to_string()
        })
        .collect()
}

#[test]
fn the_pattern_finds_the_words_and_leaves_tool_names_and_identifiers() {
    for hit in [
        "the scan",
        "Scanned",
        "re-scans",
        "a rescan",
        "scanning",
        "SCAN time",
    ] {
        assert_eq!(scan_words(hit).len(), 1, "{hit}");
    }
    for clean in ["osv-scanner", "files_scanned", "scanned_with", "inspection"] {
        assert!(scan_words(clean).is_empty(), "{clean}");
    }
}

#[test]
fn a_run_with_no_rows_says_the_inspection_found_no_problems() {
    for state in [ReviewState::Raw, ReviewState::Reviewed] {
        assert_eq!(
            narrative(&ReportCounts::default(), state),
            "The inspection found no problems to review in this run."
        );
    }
}

#[test]
fn both_disclaimers_speak_of_the_time_of_the_inspection() {
    for disclaimer in [AUDIT_REPORT_DISCLAIMER, AUDIT_REPORT_DISCLAIMER_MULTI] {
        assert!(
            disclaimer.contains(
                "Findings reflect evidence present in the inspected code at the time of the \
                 inspection and may not represent the live production"
            ),
            "{disclaimer}"
        );
        assert!(scan_words(disclaimer).is_empty(), "{disclaimer}");
    }
}

#[test]
fn the_no_preview_tool_line_says_inspection() {
    assert_eq!(
        NO_PREVIEW_TOOL_LINE,
        "Some selected checks had no preview tool available in this inspection; they are not \
         reflected in this report and enforce once wired into CI."
    );
}

#[test]
fn a_static_analysis_tool_that_did_not_fully_run_says_this_inspection() {
    let note = crate::onboard::CoverageNote {
        tool_failed: true,
        repo: None,
        tool: "semgrep".to_string(),
        message: "semgrep exited 2".to_string(),
    };
    assert_eq!(
        tool_coverage_disclosures(&[note], 1),
        vec![
            "The semgrep static-analysis checks did not fully run in this inspection; anything \
             they would have reported is not reflected in this report."
                .to_string()
        ]
    );
}

#[test]
fn a_dependency_audit_that_did_not_run_says_this_inspection() {
    let mut report = report_with(
        vec![finding("SEC-NO-HARDCODED-SECRETS-1", "src/a.rs", 1, "high")],
        vec!["SEC-NO-HARDCODED-SECRETS-1"],
    );
    report.provenance.osv_scanner_version = None;
    let gaps = dependency_gaps(&report);
    assert_eq!(
        gaps.first().map(String::as_str),
        Some(
            "Dependency audit (osv-scanner) did not run in this inspection, so known \
             vulnerable dependencies were not checked."
        ),
        "{gaps:?}"
    );
}

/// Every fixed sentence above, and the next steps in every shape, together: no scan word.
#[test]
fn no_fixed_client_sentence_says_scan() {
    let mut sentences: Vec<String> = vec![
        AUDIT_REPORT_DISCLAIMER.to_string(),
        AUDIT_REPORT_DISCLAIMER_MULTI.to_string(),
        NO_PREVIEW_TOOL_LINE.to_string(),
        crate::xlsx_export::vocabulary::P_FILES_SCANNED.to_string(),
    ];
    for state in [ReviewState::Raw, ReviewState::Reviewed] {
        sentences.push(narrative(&ReportCounts::default(), state));
        for multi_repo in [false, true] {
            for internal in [false, true] {
                sentences.push(next_steps(
                    &ReportCounts::default(),
                    multi_repo,
                    state,
                    internal,
                ));
            }
        }
    }
    let hits: Vec<(String, Vec<String>)> = sentences
        .into_iter()
        .map(|s| {
            let words = scan_words(&s);
            (s, words)
        })
        .filter(|(_, words)| !words.is_empty())
        .collect();
    assert!(hits.is_empty(), "{hits:#?}");
}

#[test]
fn the_files_label_says_inspected() {
    assert_eq!(
        crate::xlsx_export::vocabulary::P_FILES_SCANNED,
        "Files inspected"
    );
    assert!(
        TEMPLATE.contains("[*Files inspected*], [#thousands(d.cover.files_scanned)"),
        "the PDF cover uses the workbook's label"
    );
}

/// Nothing the template can print says "scan": every Typst line comment is removed, and the
/// data fields it reads (`d.cover.files_scanned`) are identifiers, not words.
#[test]
fn the_printed_template_never_says_scan() {
    let hits: Vec<(usize, Vec<String>)> = TEMPLATE
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim_start().starts_with("//"))
        .map(|(n, l)| (n + 1, scan_words(l)))
        .filter(|(_, words)| !words.is_empty())
        .collect();
    assert!(hits.is_empty(), "template lines: {hits:?}");
}
