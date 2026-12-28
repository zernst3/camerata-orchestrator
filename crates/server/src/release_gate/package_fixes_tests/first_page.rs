//! What the reader meets first: page 2 opens with how serious it is, raw tool lines and lists of
//! pictures are at the back or in the workbook, and every text gives one answer on sharing.

use super::super::contradictions::contradictions;
use super::*;
use camerata_api_types::package_paths::README_TXT;

fn exposed() -> ScanReport {
    report_of(vec![
        row(
            "SUPABASE-RLS-ENABLED-1",
            "supabase/a.sql",
            3,
            "critical",
            "The table invoices has no row level security",
        ),
        row(
            "SEC-NO-HARDCODED-SECRETS-1",
            "src/db.ts",
            9,
            "critical",
            "The database password is in the code",
        ),
        row(
            "SYN-A-1",
            "src/list.ts",
            9,
            "low",
            "The list is built twice",
        ),
    ])
}

#[test]
fn the_summary_opens_with_how_serious_it_is_and_what_is_exposed() {
    let report = exposed();
    let confirmed = decided(
        &report,
        |f| f.severity == "critical",
        &wire("Confirmed", "read it"),
    );
    let (entries, mut json) = written(report, &confirmed);
    let opening = &json.executive_summary.opening;
    assert!(
        opening.starts_with("The code has critical problems: 2 critical tasks are open"),
        "{opening}"
    );
    assert!(
        opening.contains("nobody has to sign in to use 1 of the critical"),
        "{opening}"
    );
    assert!(
        opening.contains("There is 1 place with a password"),
        "{opening}"
    );
    assert!(
        opening.ends_with("it is unknown whether anybody has used any of this."),
        "{opening}"
    );
    agrees(&entries, &json);
    json.executive_summary.opening = "All is well.".to_string();
    let said = messages(&counts_problems(&entries, &json));
    assert!(said.contains("the first paragraph reads"), "{said}");
}

#[test]
fn raw_tool_lines_and_the_budget_are_not_on_the_first_pages() {
    let mut report = exposed();
    report.coverage_notes = vec![crate::onboard::CoverageNote {
        tool: "eslint".to_string(),
        message: "eslint could not run `no-floating-promises`".to_string(),
        ..Default::default()
    }];
    let (entries, json) = written(report, &HashMap::new());
    let summary = &json.executive_summary;
    assert!(!summary.failed_passes.is_empty());
    assert!(
        summary.not_in_full_line.contains("at the back"),
        "{}",
        summary.not_in_full_line
    );
    assert!(json.methodology.failed_passes == summary.failed_passes);
    assert!(summary.failed_passes.iter().all(|l| !l.contains('`')));
    assert!(!json.escalations.review_line.contains("budget"));
    let template = include_str!("../../../templates/audit_report.typ");
    let page_2 = template
        .split_once("#section(\"Summary\"")
        .and_then(|(_, rest)| rest.split_once("#section("))
        .expect("the summary")
        .0;
    assert!(!page_2.contains("failed_passes"), "{page_2}");
    assert!(entries.contains_key(README_TXT));
}

#[test]
fn pictures_and_fonts_are_counted_in_the_pdf_and_named_in_the_workbook() {
    use crate::report_export::is_picture_or_font;
    for path in ["public/logo.PNG", "app/fonts/Inter.woff2", "a.svg"] {
        assert!(is_picture_or_font(path), "{path}");
    }
    for path in ["src/a.ts", "png", "keys/server.p12", "png/readme"] {
        assert!(!is_picture_or_font(path), "{path}");
    }
}

#[test]
fn the_first_page_and_the_readme_say_the_same_on_sharing() {
    let (entries, mut json) = written(exposed(), &HashMap::new());
    let one_line = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let readme = one_line(&String::from_utf8_lossy(&entries[README_TXT]));
    let same = "may show it to its own board, advisers and contractors and, under a \
                confidentiality agreement, to a buyer or an investor. It names the exact places of \
                weaknesses, so it isn't for publishing.";
    assert!(readme.contains(same), "{readme}");
    assert!(json.confidentiality.handling_note.contains(same));
    assert!(!readme.contains("written for a board"), "{readme}");
    agrees(&entries, &json);
    json.confidentiality.handling_note = "Please do not forward it.".to_string();
    let said = messages(&contradictions(&entries, &json));
    assert!(said.contains("who may see the package"), "{said}");
}
