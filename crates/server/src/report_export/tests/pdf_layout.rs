//! How the PDF stands on its pages: no page with two lines on it, no short table over two pages,
//! no name alone on the last page, and no badge that touches the line above it. Each is measured on
//! a compiled PDF, with synthetic data only.

use serde_json::{json, Value};

use super::*;
use crate::report_export::{apply_overlay, build_report_json, render_data_json, FontSources};

/// The data of a small report, with a client's name.
fn data() -> Value {
    let sealed = crate::release_gate::test_scan_report().seal();
    let options = ReportOptions {
        client_name: "Example Client Ltd".to_string(),
        project_title: "Example".to_string(),
        ..ReportOptions::default()
    };
    let reviewed = apply_overlay(&sealed, &[], &[], &[]);
    let built = build_report_json(&reviewed, None, &options);
    serde_json::from_str(&render_data_json(&built).expect("data.json")).expect("it parses")
}

/// The text of every page of the PDF of `data`, on one line each; `None` without Typst.
async fn pages(data: &Value) -> Option<Vec<String>> {
    if !camerata_test_env::typst_on_path() {
        eprintln!("skipping: typst not on PATH");
        return None;
    }
    let (pdf, warnings) = run_typst(
        &crate::release_gate::ReleaseAssembly::for_tests(),
        &data.to_string(),
        FontSources::BundledFirst,
    )
    .await
    .expect("the PDF compiles");
    assert!(
        !warnings.contains("converge") && !warnings.contains("stabilize"),
        "the pages settle: {warnings}"
    );
    let pages = pdf_extract::extract_text_from_mem_by_pages(&pdf).expect("the PDF's text");
    Some(
        pages
            .iter()
            .map(|p| p.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect(),
    )
}

/// The repositories of the cover, `n` of them.
fn with_repos(mut data: Value, n: usize) -> Value {
    let refs = (0..n).map(|i| {
        json!({
            "repo": format!("acme/service-{i}"),
            "sha": "a1b2c3d4e5f6",
            "short_sha": "a1b2c3d",
            "branch": "main",
            "dirty": false,
        })
    });
    data["cover"]["audited_refs"] = refs.collect();
    data
}

/// The scorecard with `n` areas.
fn with_areas(mut data: Value, n: usize) -> Value {
    let row = data["scorecard"]["rows"][0].clone();
    assert!(row.is_object(), "anti-vacuity: the report has an area");
    let rows = (0..n).map(|i| {
        let mut row = row.clone();
        row["category"] = format!("Area-{i}").into();
        row
    });
    data["scorecard"]["rows"] = rows.collect();
    data
}

#[tokio::test]
async fn no_page_holds_only_a_few_lines() {
    for repos in [1, 13, 40] {
        let Some(pages) = pages(&with_repos(data(), repos)).await else {
            return;
        };
        for (i, page) in pages.iter().enumerate() {
            let words = page.split_whitespace().count();
            assert!(
                words >= 80,
                "{repos} repositories: page {} holds {words} words, header and footer included: \
                 {page}",
                i + 1
            );
        }
    }
}

#[tokio::test]
async fn the_handling_note_is_on_the_first_page_whatever_the_number_of_repositories() {
    for repos in [1, 13, 40] {
        let Some(pages) = pages(&with_repos(data(), repos)).await else {
            return;
        };
        assert!(
            pages[0].contains("This report is confidential"),
            "{repos} repositories: {}",
            pages[0]
        );
    }
}

#[tokio::test]
async fn a_short_table_stands_on_one_page() {
    for areas in [1, 4, 7, 10, 13] {
        let Some(pages) = pages(&with_areas(data(), areas)).await else {
            return;
        };
        // The scorecard: its header and every area.
        let page = pages
            .iter()
            .find(|p| p.contains("Area-0"))
            .expect("the scorecard");
        assert!(page.contains("Rules of the area"), "{areas} areas: {page}");
        for i in 0..areas {
            assert!(page.contains(&format!("Area-{i}")), "{areas} areas: {page}");
        }
        // The matrix: its heading, its header and the line under it.
        let page = pages
            .iter()
            .find(|p| p.contains("Severity by effort matrix") && !p.contains("Next steps . ."))
            .expect("the matrix");
        assert!(page.contains("Severity Not yet"), "{areas} areas: {page}");
        assert!(
            page.contains("Each cell counts"),
            "{areas} areas: the matrix runs on to the next page: {page}"
        );
    }
}

#[tokio::test]
async fn the_name_at_the_end_stands_with_the_disclaimer() {
    for repos in [1, 13] {
        // More of the methodology pushes the end of the report down the page.
        for lines in [0, 6, 12, 18, 24] {
            let mut data = with_repos(data(), repos);
            data["methodology"]["not_done"] = (0..lines)
                .map(|i| format!("Nothing was done about matter {i}."))
                .collect();
            let Some(pages) = pages(&data).await else {
                return;
            };
            let last = pages.last().expect("a page");
            assert!(
                last.contains("by: ") && last.contains("advisory architectural"),
                "{lines} lines: {last}"
            );
        }
    }
}

/// A badge draws the room around its word outside its line, so the line is as high as the word and
/// the badge reaches no other line. The template's own definitions are measured, by Typst.
#[tokio::test]
async fn a_badge_is_no_higher_than_its_word_and_the_lines_of_a_list_stand_apart() {
    if !camerata_test_env::typst_on_path() {
        eprintln!("skipping: typst not on PATH");
        return;
    }
    let template = include_str!("../../../templates/audit_report.typ");
    let (definitions, _) = template
        .split_once("// \u{2500}\u{2500} 1. Cover")
        .expect("the cover follows the definitions");
    let probe = r#"
#context {
  let word = measure(text(size: 8pt, weight: 600, tracking: 0.04em)[CRITICAL]).height
  assert(measure(severity_chip("critical")).height <= word, message: "a severity badge")
  assert(measure(chip("CRITICAL", "action")).height <= word, message: "a status chip")
  let one = measure(block(width: 12cm, entry[One line])).height
  let two = measure(block(width: 12cm)[#entry[One line] #entry[One line]]).height
  assert(two - 2 * one >= 8pt, message: "two entries of a list")
}
"#;
    let dir = tempfile::tempdir().expect("a folder");
    std::fs::write(dir.path().join("data.json"), data().to_string()).expect("the data");
    std::fs::write(
        dir.path().join("probe.typ"),
        format!("{definitions}{probe}"),
    )
    .expect("the probe");
    let typst = typst_program().await.expect("typst");
    let out = std::process::Command::new(&typst.program)
        .current_dir(dir.path())
        .args(["compile", "probe.typ", "probe.pdf"])
        .output()
        .expect("typst runs");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    // And no list of the template sets its lines closer than that by itself.
    for tight in ["above: 2pt, below: 2pt", "above: 3pt, below: 3pt"] {
        assert!(!template.contains(tight), "{tight}");
    }
}
