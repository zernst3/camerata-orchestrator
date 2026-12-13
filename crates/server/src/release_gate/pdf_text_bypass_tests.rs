//! The two PDF smoke tests that bypass the release gate on purpose, so the rendered-text checks
//! are shown CAN fail (docs/design/2026-10-23_secret-redaction-and-release-gate.md section 8.6).
//! They compile a hand-built `data.json`, which only the release module may do (#281), so they
//! live here rather than beside the rest of the smoke tests in `tests/release_gate_pdf_text.rs`.
//! Typst-present-only: skipped with a note when it is absent.

use std::collections::HashMap;

use camerata_secrets::fixtures::planted_all;
use serde_json::Value;

use super::tests::{scan_report, typst_on_path};
use super::ReleaseAssembly;
use crate::onboard::{Finding, SealedReport};
use crate::report_export::{build_report_json, render_data_json, ReportOptions, ReviewedReport};

/// One critical finding per fixture shape, each carrying its secret in the snippet, the detail
/// and the fix, each its own rule and so its own fix, each escalated: the fixture of
/// `tests/release_gate_pdf_text.rs`. The values are built at runtime by
/// `camerata_secrets::fixtures`.
fn report_with_one_finding_per_shape() -> SealedReport {
    let mut report = scan_report();
    report.findings = planted_all()
        .into_iter()
        .enumerate()
        .map(|(i, p)| {
            // The same fix text as the integration fixture, which the fix-text corpus test
            // (`report_export::fix_text_tests`) already counts; a local keeps it from being
            // counted twice.
            let fix = format!("Move the value in {} to your secrets manager.", p.text);
            Finding {
                repo: "acme/portal".to_string(),
                path: format!("src/config{i}.env"),
                line: i + 1,
                rule_id: format!("SEC-NO-VENDOR-TOKEN-{i}-1"),
                severity: "critical".to_string(),
                review: camerata_api_types::review::SiteReview {
                    escalation_state: camerata_api_types::review::EscalationState::Escalated,
                    ..Default::default()
                },
                snippet: p.text.clone(),
                detail: format!("A credential is committed here: {}", p.text),
                fix_specific: Some(fix),
                ..Finding::default()
            }
        })
        .collect();
    report.provenance.audited_rule_ids = vec!["SEC-NO-VENDOR-TOKEN-1".to_string()];
    report.seal()
}

/// The report's `data.json`, parsed, before any check: the value a test plants into.
fn unchecked_data(sealed: &SealedReport) -> Value {
    let json = build_report_json(
        &ReviewedReport::unreviewed(sealed, &HashMap::new()),
        None,
        &ReportOptions::default(),
    );
    serde_json::from_str(&render_data_json(&json).expect("renders")).expect("parses")
}

/// Set every headline of the data (the top three's and the escalated places') to `raw`: the one
/// string of a problem the PDF prints, now that it prints no snippet. The template sets the
/// headline from its `headline_segments` (Rust parses the code spans, the template parses
/// none), so the hand-built data carries the same text as one prose run.
fn set_every_headline(value: &mut Value, raw: &str) {
    match value {
        Value::Object(map) => {
            let planted = format!("const key = \"{raw}\";");
            if map.get("headline").is_some_and(Value::is_string) {
                map.insert("headline".to_string(), Value::String(planted.clone()));
                map.insert(
                    "headline_segments".to_string(),
                    serde_json::json!([{"code": false, "text": planted}]),
                );
            }
            for (key, item) in map.iter_mut() {
                if key != "headline" && key != "headline_segments" {
                    set_every_headline(item, raw);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|i| set_every_headline(i, raw)),
        _ => {}
    }
}

/// Every internal-only name and phrase found in `text` or in `text` with its line breaks removed
/// (Typst wraps long tokens).
fn internal_terms_in(text: &str) -> Vec<&'static str> {
    use camerata_api_types::review_timing::{INTERNAL_ONLY_KEYS, INTERNAL_ONLY_PHRASES};
    let joined: String = text.chars().filter(|c| *c != '\n').collect();
    INTERNAL_ONLY_KEYS
        .iter()
        .chain(INTERNAL_ONLY_PHRASES)
        .copied()
        .filter(|term| text.contains(term) || joined.contains(term))
        .collect()
}

#[tokio::test]
async fn pdf_text_extraction_detects_a_raw_secret_when_the_gate_is_bypassed() {
    if !typst_on_path() {
        eprintln!(
            "skipping pdf_text_extraction_detects_a_raw_secret_when_the_gate_is_bypassed: no typst"
        );
        return;
    }
    // Bypass construction-time redaction and the gate on purpose: render a hand-built data.json
    // whose every headline is a raw key (the PDF prints headlines, not snippets), then look at
    // what the PDF shows. This proves the
    // extraction approach CAN fail (a check that can never fail proves nothing), and that the
    // data.json check is the load-bearing one: a raw value in data.json is a raw value in the PDF.
    let mut data = unchecked_data(&report_with_one_finding_per_shape());
    let raw =
        camerata_secrets::fixtures::planted(camerata_secrets::SecretShape::StripeLiveSecretKey)
            .value;
    set_every_headline(&mut data, &raw);
    let pdf = crate::report_export::compile_pdf_from_data(
        &ReleaseAssembly::for_tests(),
        &data.to_string(),
    )
    .await
    .expect("typst compiles the hand-built data");

    let text = pdf_extract::extract_text_from_mem(&pdf).expect("the PDF's text extracts");
    let joined: String = text.chars().filter(|c| *c != '\n').collect();
    assert!(
        camerata_secrets::first_secret(&text).is_some()
            || camerata_secrets::first_secret(&joined).is_some(),
        "a raw key in data.json must be visible in the extracted PDF text"
    );
}

/// The check CAN fail: a name put into a rendered string shows up in the extracted text and is
/// found, so a clean result of `the_rendered_pdf_text_names_no_review_time_data` means
/// something.
#[tokio::test]
async fn the_rendered_pdf_text_check_finds_a_name_that_is_there() {
    if !typst_on_path() {
        eprintln!("skipping the_rendered_pdf_text_check_finds_a_name_that_is_there: no typst");
        return;
    }
    let mut data = unchecked_data(&report_with_one_finding_per_shape());
    set_every_headline(&mut data, "reviewed_by");
    let pdf = crate::report_export::compile_pdf_from_data(
        &ReleaseAssembly::for_tests(),
        &data.to_string(),
    )
    .await
    .expect("typst compiles the hand-built data");
    let text = pdf_extract::extract_text_from_mem(&pdf).expect("the PDF's text extracts");
    assert!(
        internal_terms_in(&text).contains(&"reviewed_by"),
        "a listed name rendered into the PDF must be found in its text"
    );
}
