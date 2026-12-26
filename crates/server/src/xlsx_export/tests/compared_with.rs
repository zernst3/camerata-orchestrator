//! A problem that two places make together (#1776): the row is at the call, and the server's side
//! is shown beside it in every output. It is no place of the row, so no count moves.

use super::*;
use crate::onboard::SealedReport;
use crate::review_view::test_support::{row, sealed};
use camerata_api_types::app_server::ComparedWith;

const RULE: &str = "ARCH-APP-SERVER-AGREE-1";
const SHOWN: &str = "Compared with: acme/api / src/orders.js, line 12";

/// A report of one call that does not agree with the server, and one other problem.
fn report(compared: bool) -> SealedReport {
    let mut call = row(RULE, "src/api.ts", 7, "critical");
    call.compared_with = compared.then(|| ComparedWith {
        repo: "acme/api".to_string(),
        path: "src/orders.js".to_string(),
        line: 12,
    });
    let other = row("SEC-LOGGING-1", "src/log.ts", 3, "medium");
    sealed(vec![call, other], |report| {
        let findings = report.findings.clone();
        report.tree.as_mut().unwrap().refresh_fixes(&findings);
    })
}

/// Every text output of the export, one after the other, and what the export counts.
async fn outputs(sealed: &SealedReport) -> (Vec<(&'static str, String)>, serde_json::Value) {
    let dispositions = HashMap::new();
    let reviewed = ReviewedReport::unreviewed(sealed, &dispositions);
    let book = build_workbook(&reviewed, None, &empty_opts()).unwrap();
    let pdf = crate::report_export::build_report_json(&reviewed, None, &empty_opts());
    let export = build_findings_export(&reviewed, None, &pdf, &HashMap::new());
    let tickets = tickets::tickets_csv(&reviewed, None, &HashMap::new()).unwrap();
    let sites: Vec<usize> = export.findings.iter().map(|f| f.site_count).collect();
    let counted = serde_json::json!([pdf.counts, export.counts, sites]);
    let printed = crate::report_export::compile_pdf(&pdf).await.unwrap();
    let printed = pdf_extract::extract_text_from_mem(&printed).unwrap();
    let texts = vec![
        (
            "PDF",
            printed.split_whitespace().collect::<Vec<_>>().join(" "),
        ),
        (
            "workbook",
            // The column is there only when a row has a value for it.
            if table_grid(&book, "All problems")[0].contains(&"Also found at".to_string()) {
                cell_by_header(&book, "All problems", "Also found at", 1)
            } else {
                String::new()
            },
        ),
        ("tickets", String::from_utf8(tickets).unwrap()),
        (
            "report",
            crate::report_export::render_data_json(&pdf).unwrap(),
        ),
        ("findings", serde_json::to_string(&export).unwrap()),
    ];
    (texts, counted)
}

#[tokio::test]
async fn every_output_shows_the_other_place_and_none_counts_it() {
    let (with, counted) = outputs(&report(true)).await;
    for (name, text) in &with {
        let told = text.contains(SHOWN)
            || text.contains(
                r#""compared_with":{"repo":"acme/api","path":"src/orders.js","line":12}"#,
            );
        assert!(told, "the {name} does not show it: {text}");
    }
    let (without, before) = outputs(&report(false)).await;
    for (name, text) in &without {
        assert!(!text.to_lowercase().contains("compared"), "{name}: {text}");
    }
    assert_eq!(counted, before, "the other place is no place of the row");
}

#[test]
fn the_other_place_survives_a_save_and_makes_no_row_on_load() {
    let sealed = report(true);
    let saved = serde_json::to_string(&*sealed).unwrap();
    let mut back: ScanReport = serde_json::from_str(&saved).unwrap();
    crate::review_tree::unfold_also_locations(&mut back.findings);
    assert_eq!(back.findings.len(), 2);
    assert_eq!(back.findings[0].compared_with.as_ref().unwrap().line, 12);
    let plain = serde_json::to_string(&*report(false)).unwrap();
    assert!(
        !plain.contains("compared_with"),
        "a row without one says nothing"
    );
}
