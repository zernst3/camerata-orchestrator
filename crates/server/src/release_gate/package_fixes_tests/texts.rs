//! The texts of a Fix: the fix written for this code first, the general advice behind it for this
//! stack only, no gap, no empty cell and no code advice for a text file.

use super::*;
use crate::onboard::RepoStack;

const FITTED: &str = "Bind the search term as `$1` in `searchOrders`.";

fn typescript_app() -> ScanReport {
    let mut sql = row(
        "SEC-NO-RAW-SQL-CONCAT-1",
        "src/search.ts",
        8,
        "critical",
        "The search builds its SQL from the input",
    );
    sql.fix_specific = Some(FITTED.to_string());
    let audit = row(
        "SQL-PRIVILEGED-WRITE-AUDIT-1",
        "supabase/roles.sql",
        4,
        "high",
        "Granting a role leaves no entry",
    );
    let session = row(
        "ARCH-REQUEST-DATA-ISOLATION-1",
        "src/session.ts",
        3,
        "high",
        "The current user is kept in a module variable",
    );
    let secret = row(
        "SEC-NO-HARDCODED-SECRETS-1",
        "BILLING_NOTES.md",
        2,
        "critical",
        "A payment key stands in the notes",
    );
    let unknown = row(
        "SYN-NO-ADVICE-1",
        "src/old.ts",
        5,
        "medium",
        "A finding with no text on what to do",
    );
    let mut report = report_of(vec![sql, audit, session, secret, unknown]);
    report.stacks = vec![RepoStack {
        repo: "acme/shop".to_string(),
        languages: vec!["TypeScript".to_string()],
        frameworks: vec!["React".to_string(), "Next.js".to_string()],
        ..RepoStack::default()
    }];
    report
}

/// Every text of the package a reader gets, with its file.
fn every_text(entries: &Entries, json: &AuditReportJson) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = entries
        .iter()
        .filter(|(name, _)| !name.ends_with(".xlsx") && !name.ends_with(".pdf"))
        .map(|(name, bytes)| (name.clone(), String::from_utf8_lossy(bytes).into_owned()))
        .collect();
    for name in [v::ALL_PROBLEMS, v::FIX_PLAN, v::TASKS] {
        for cells in sheet(entries, name) {
            out.push((name.to_string(), cells.join(" | ")));
        }
    }
    out.push(("PDF data".to_string(), serde_json::to_string(json).unwrap()));
    out
}

#[tokio::test]
async fn no_file_holds_a_gap_or_the_advice_for_another_framework() {
    let (entries, json) = written_with_the_library(typescript_app(), &HashMap::new()).await;
    for (file, text) in every_text(&entries, &json) {
        for wrong in [
            "the affected resource",
            "<privileged action>",
            "in Django",
            "in Flask",
            "in Rails",
            "in Laravel",
            // The names of an article in a list of sources are no advice.
            "in Psycopg",
            "Change the code at BILLING_NOTES.md",
            "change the code at BILLING_NOTES.md",
        ] {
            assert!(!text.contains(wrong), "{file} holds {wrong:?}: {text}");
        }
    }
}

#[tokio::test]
async fn the_fix_written_for_this_code_comes_first_and_no_cell_is_empty() {
    let (entries, _) = written_with_the_library(typescript_app(), &HashMap::new()).await;
    let plan = sheet(&entries, v::FIX_PLAN);
    let (what, advice) = (
        column(&plan, v::H_WHAT_TO_DO),
        column(&plan, v::H_GENERAL_ADVICE),
    );
    assert_eq!(what.len(), 5);
    for text in what.iter().chain(&advice) {
        assert!(!text.trim().is_empty(), "{plan:?}");
    }
    let fitted = FITTED.replace('`', "");
    let at = what
        .iter()
        .position(|t| *t == fitted)
        .expect("the fitted fix");
    assert!(advice[at].contains("placeholder"), "{}", advice[at]);
    // A Fix with no fitted text has the rule's advice as its What to do.
    let session = column(&plan, v::H_WHAT_IS_WRONG);
    assert_eq!(session.len(), 5);
    assert!(
        what.iter().any(|t| t.contains("AsyncLocalStorage")),
        "{what:?}"
    );
    assert!(what.iter().any(|t| t == v::NO_FIX_WRITTEN), "{what:?}");
    let tasks = column(&sheet(&entries, v::TASKS), v::H_WHAT_TO_DO);
    assert!(tasks.iter().all(|t| !t.trim().is_empty()), "{tasks:?}");
    for cell in column(&sheet(&entries, v::ALL_PROBLEMS), v::H_WHAT_TO_DO_HERE) {
        assert!(!cell.trim().is_empty());
    }
    // The ticket says it in the same order.
    let ticket = tickets(&entries)
        .into_iter()
        .find(|t| t["Description"].contains(&fitted))
        .expect("the ticket of the search");
    let text = &ticket["Description"];
    let general = text.find("General advice: ").expect("the general advice");
    let first = text
        .find(&format!("What to do: {fitted}"))
        .expect("the fix");
    assert!(first < general, "{text}");
}

/// A saved inspection keeps the guidance of its rule in the words of the build that made it.
#[tokio::test]
async fn the_guidance_a_saved_inspection_copied_is_printed_as_it_is_now() {
    use crate::report_export::{FIX_SOURCE_CAPTURE, STANDARD_FIX};
    let mut report = typescript_app();
    let old = "In the same transaction as the affected resource, insert a row.";
    report.findings[1].fix_specific = Some(old.to_string());
    report.findings[1]
        .captures
        .insert(FIX_SOURCE_CAPTURE.to_string(), STANDARD_FIX.to_string());
    let (entries, json) = written_with_the_library(report.clone(), &HashMap::new()).await;
    for (file, text) in every_text(&entries, &json) {
        assert!(!text.contains("the affected resource"), "{file}: {text}");
    }
    // The gate holds a row to the fix written for it, and nobody wrote this one for the row.
    let refused = |report: ScanReport| {
        let own = fix_heading::own_fixes(&report.seal());
        fix_heading::problems(&entries, &json, &own).len()
    };
    assert_eq!(refused(report.clone()), 0);
    report.findings[1].captures.remove(FIX_SOURCE_CAPTURE);
    assert_ne!(refused(report), 0, "anti-vacuity: a fix of its own is held");
}

/// A gap in a text the engine did not write is named, with its file and place and what to do, and
/// never stops the export.
#[tokio::test]
async fn a_gap_that_is_left_is_named_and_stops_nothing() {
    let mut report = typescript_app();
    report.findings[0].fix_specific = Some("Bind it in the affected resource.".to_string());
    let (entries, _) = written_with_the_library(report.clone(), &HashMap::new()).await;
    let ctx = framework_claims::ClaimContext::for_archive(&entries);
    let found: Vec<_> = entries
        .iter()
        .filter(|(name, _)| name.ends_with(".csv"))
        .flat_map(|(name, bytes)| framework_claims::csv_problems(name, bytes, &ctx))
        .collect();
    let ticket = found
        .iter()
        .find(|p| p.file == camerata_api_types::package_paths::TICKETS_CSV)
        .expect("the ticket file");
    assert!(ticket.location.starts_with("row "), "{ticket:?}");
    assert!(
        ticket.message.contains("the affected resource"),
        "{ticket:?}"
    );
    assert!(ticket.message.contains("Edit or accept"), "{ticket:?}");
    assert!(CheckId::FrameworkClaimWords.only_warns());
    // The window of the export lists the text, so it can be changed or accepted there.
    let sealed = report.seal();
    let none = HashMap::new();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &none);
    let listed = crate::client_wording::words_to_change(&reviewed);
    assert!(
        listed.iter().any(|w| w.word == "the affected resource"),
        "{listed:?}"
    );
    // Accepted, it is not named again.
    let accepted = framework_claims::ClaimContext::for_archive(&entries)
        .accepting(&["Bind it in the affected resource.".to_string()]);
    for (name, bytes) in entries.iter().filter(|(name, _)| name.ends_with(".csv")) {
        let left = framework_claims::csv_problems(name, bytes, &accepted);
        assert!(left.is_empty(), "{left:?}");
    }
}
