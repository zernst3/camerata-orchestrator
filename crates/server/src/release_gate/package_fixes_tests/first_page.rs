//! What the reader meets first: page 2 opens with how serious it is, raw tool lines and lists of
//! pictures are at the back or in the workbook, and every text gives one answer on sharing.

use super::super::contradictions::contradictions;
use super::*;
use camerata_api_types::package_paths::README_TXT;

fn exposed() -> ScanReport {
    report_of(vec![
        row(
            "SUPABASE-AUTH-EDGE-JWT-1",
            "supabase/functions/invoices/index.ts",
            3,
            "critical",
            "The function invoices checks no caller",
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
        opening.contains(
            "1 of the critical and high severity problems can be used without signing in."
        ),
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

const NOT_TOO_WIDELY: &str = "It names the exact places of weaknesses, so we suggest sharing it \
                              only with people you trust until they are fixed.";

#[test]
fn the_first_page_and_the_readme_say_the_same_on_sharing() {
    let (entries, mut json) = written(exposed(), &HashMap::new());
    let one_line = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let readme = one_line(&String::from_utf8_lossy(&entries[README_TXT]));
    let note = json.confidentiality.handling_note.clone();
    let begins = "You may share this package as you see fit. ";
    assert!(
        readme.contains(&format!("{begins}{NOT_TOO_WIDELY}")),
        "{readme}"
    );
    assert!(
        readme.contains(&format!("Sharing this package {begins}")),
        "{readme}"
    );
    let (_, relies) = note.split_once(NOT_TOO_WIDELY).expect("the first page");
    assert!(
        relies.contains("accepts no responsibility to anybody else who relies on it."),
        "{note}"
    );
    assert!(readme.contains(relies), "{readme}");
    for text in [&readme, &note] {
        assert!(!text.contains("consent") && !text.contains("forward"));
    }
    agrees(&entries, &json);
    json.confidentiality.handling_note = "Please do not forward it.".to_string();
    let said = messages(&contradictions(&entries, &json));
    assert!(said.contains("who may share the package"), "{said}");
    json.confidentiality.handling_note =
        note.replace("accepts no responsibility", "answers for it");
    let said = messages(&contradictions(&entries, &json));
    assert!(said.contains("who may share the package"), "{said}");
}

/// A name is the operator's to choose: whatever it holds, the two texts still agree.
#[test]
fn no_name_makes_the_first_page_and_the_readme_disagree() {
    for (client, brand) in [
        ("Müller & Söhne GmbH (\"M&S\") #1 *best*", "Cantus Works"),
        (
            "[Ex_ample] $5 \\ Co. \u{2014} 100%",
            "Works\nof  Cantus\t<b>",
        ),
        (
            "Example Client",
            "It names the exact places of weaknesses. Ltd",
        ),
        ("Example Client", ""),
        (
            &"A very long name of a company ".repeat(8),
            &"Works ".repeat(40),
        ),
    ] {
        let mut options = super::super::tests::client_options();
        options.client_name = client.to_string();
        options.brand = brand.to_string();
        let (sealed, none) = (exposed().seal(), HashMap::new());
        let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &none);
        let (entries, json) = written_for(&reviewed, None, &options);
        agrees(&entries, &json);
    }
}
