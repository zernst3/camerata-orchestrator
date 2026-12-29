//! What a client's package says of a problem that depends on a check: the workbook, the tickets, the
//! PDF's data and `json/inspection.json` say the same, a package without a check says nothing of it
//! and a package whose files disagree is refused.

use std::collections::BTreeMap;

use camerata_api_types::checks::{CheckQuestion, CheckResult};
use camerata_api_types::package_paths::TICKETS_CSV;
use serde_json::Value;

use super::consistency::counts_problems;
use super::counts_tests::{edit_json, entries_of, messages};
use super::tasks_tests::{column, sheet, tickets};
use super::tests::client_options;
use super::*;
use crate::checks::tests::{intended_question, payload_question, Fixture};
use crate::report_export::{build_report_json, render_data_json, AuditReportJson, ReviewedReport};

type Entries = BTreeMap<String, Vec<u8>>;

fn reviewed(fx: &Fixture) -> ReviewedReport {
    let entry = fx.state.inspections.latest(&fx.pid).unwrap();
    let sealed = entry.report.seal();
    crate::edits::routes::overlay_of(&fx.state, &fx.pid, &entry.id, &sealed, None)
}

fn package(fx: &Fixture) -> ProductPackage {
    let reviewed = reviewed(fx);
    let options = client_options();
    let json = build_report_json(&reviewed, None, &options);
    let data = render_data_json(&json).expect("data.json renders");
    assemble_package(
        &reviewed,
        None,
        &options,
        "acme-inspection",
        (json, data, b"%PDF-1.7 stand-in for the gate tests".to_vec()),
    )
    .expect("the package assembles")
}

/// Two open checks at two places, the second on the one row that is high.
async fn with_checks() -> Fixture {
    let fx = Fixture::new();
    fx.check("src/a.rs", payload_question(), Some(CheckResult::High))
        .await;
    fx.check("src/b.rs", intended_question(), None).await;
    fx
}

fn cell(grid: &[Vec<String>], path: &str, header: &str) -> String {
    let at = grid
        .iter()
        .skip(1)
        .position(|r| r.iter().any(|c| c.contains(path)))
        .unwrap_or_else(|| panic!("no row for {path}"));
    column(grid, header)[at].clone()
}

const PAYLOAD: &str = "Check this first: Can the payload hold a working link? Look at every place \
     that queues this job. If yes: high. If no: medium. Until this is checked, we rate it high.";

#[tokio::test]
async fn every_file_says_what_to_check_and_what_each_answer_changes() {
    let fx = with_checks().await;
    let (entries, report) = entries_of(package(&fx));

    // The workbook.
    let problems = sheet(&entries, "All problems");
    assert_eq!(
        cell(&problems, "src/a.rs", "Check first"),
        "Can the payload hold a working link? Look at every place that queues this job."
    );
    assert_eq!(
        cell(&problems, "src/a.rs", "What the answer changes"),
        "If yes: high.\nIf no: medium."
    );
    assert_eq!(cell(&problems, "src/c.rs", "Check first"), "");
    assert_eq!(cell(&problems, "src/a.rs", "Severity"), "High");
    let start = sheet(&entries, "Start here");
    let line = start
        .iter()
        .find(|r| r.iter().any(|c| c == "Problems that depend on a check"))
        .expect("the line of Start here");
    assert!(line.contains(&"2".to_string()), "{line:?}");
    assert!(column(&sheet(&entries, "Fix plan"), "Check first")
        .contains(&"2 of 3 places depend on a check".to_string()));

    // The tickets.
    let texts: Vec<String> = tickets(&entries)
        .iter()
        .map(|t| t["Description"].clone())
        .collect();
    let holding: Vec<&String> = texts.iter().filter(|t| t.contains(PAYLOAD)).collect();
    assert_eq!(holding.len(), 1, "{texts:#?}");
    assert!(
        holding[0].contains(
            "If yes, it is meant to be open: no problem. If no: high. It needs a login. Until \
             this is checked, we rate it high."
        ),
        "{}",
        holding[0]
    );

    // The PDF.
    let list = report.methodology.checks.as_ref().expect("the list");
    assert_eq!(list.heading, "Checks that can change a severity");
    assert_eq!(
        list.pointer,
        "The sheet All problems says how to check each one."
    );
    let questions: Vec<&str> = list.items.iter().map(|c| c.question.as_str()).collect();
    assert_eq!(questions.len(), 2);
    assert!(questions.contains(&"Can the payload hold a working link?"));

    // The data file.
    let inspection: Value = serde_json::from_slice(&entries["json/inspection.json"]).unwrap();
    let a = inspection["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["path"] == "src/a.rs")
        .unwrap();
    assert_eq!(
        a["check"],
        serde_json::json!({
            "question": "Can the payload hold a working link?",
            "how_to_check": "Look at every place that queues this job.",
            "answers": [
                {"answer": "Yes", "result": "high"},
                {"answer": "No", "result": "medium"},
            ],
        })
    );
    assert_eq!(inspection["counts"]["problems"]["depend_on_a_check"], 2);

    // Who wrote it stays in the app.
    for (name, bytes) in &entries {
        let text = String::from_utf8_lossy(bytes);
        assert!(!text.contains("chk-0000"), "{name} names the check");
    }
}

#[tokio::test]
async fn a_package_without_a_check_says_nothing_of_checks() {
    let fx = Fixture::new();
    fx.check("src/b.rs", payload_question(), None).await;
    let asked = fx.state.checks.active(&fx.pid)[0].id.clone();
    // An answered check is no open one: the row has its severity and the reason.
    fx.answer(&[asked], 0).await;
    let (entries, report) = entries_of(package(&fx));
    assert!(report.methodology.checks.is_none());
    for name in ["All problems", "Fix plan", "Tasks"] {
        let grid = sheet(&entries, name);
        assert!(!grid[0].contains(&"Check first".to_string()), "{name}");
    }
    for name in ["json/inspection.json", "json/all-findings.json"] {
        let text = String::from_utf8_lossy(&entries[name]).to_string();
        for word in ["\"check\"", "depend_on_a_check", "how_to_check", "By chat"] {
            assert!(!text.contains(word), "{name} has {word}");
        }
    }
}

/// `spoil` one file of a sound package, and the gate says so.
async fn refused(spoil: impl FnOnce(&mut Entries, &mut AuditReportJson), says: &str) {
    let fx = with_checks().await;
    let (mut entries, mut report) = entries_of(package(&fx));
    let sound = counts_problems(&entries, &report);
    assert!(sound.is_empty(), "{}", messages(&sound));
    spoil(&mut entries, &mut report);
    let found = messages(&counts_problems(&entries, &report));
    assert!(found.contains(says), "wanted {says:?} in:\n{found}");
}

fn each_row(entries: &mut Entries, change: impl Fn(&mut Value)) {
    edit_json(entries, "json/all-findings.json", |v| {
        for row in v.as_array_mut().unwrap() {
            change(row);
        }
    });
}

#[tokio::test]
async fn a_check_only_the_sheet_has_is_refused() {
    refused(
        |entries, _| {
            each_row(entries, |row| {
                row.as_object_mut().unwrap().remove("check");
            });
        },
        "the sheet states a check and no row of the place has one",
    )
    .await;
}

#[tokio::test]
async fn another_question_in_a_file_is_refused_in_every_other() {
    let change = |entries: &mut Entries, _: &mut AuditReportJson| {
        each_row(entries, |row| {
            if row["path"] == "src/a.rs" {
                row["check"]["question"] = "Is the queue private?".into();
            }
        });
    };
    refused(change, "the sheet does not say what to check").await;
    refused(change, "the ticket does not state it").await;
    refused(change, "the list has a check, or a severity, that no row").await;
}

#[tokio::test]
async fn a_ticket_with_another_severity_is_refused() {
    refused(
        |entries, _| {
            let text = String::from_utf8(entries[TICKETS_CSV].clone()).unwrap();
            entries.insert(
                TICKETS_CSV.to_string(),
                text.replace("we rate it high", "we rate it low")
                    .into_bytes(),
            );
        },
        "the ticket does not state it at the severity",
    )
    .await;
}

#[tokio::test]
async fn a_list_that_leaves_a_check_out_is_refused() {
    refused(
        |_, report| {
            report.methodology.checks.as_mut().unwrap().items.pop();
        },
        "the rows have 2 checks and the list names 1",
    )
    .await;
    refused(
        |_, report| report.methodology.checks = None,
        "the rows have 2 checks and the list names 0",
    )
    .await;
}

#[tokio::test]
async fn a_number_that_is_not_the_rows_is_refused() {
    refused(
        |_, report| report.counts.problems.depend_on_a_check = 1,
        "depend_on_a_check",
    )
    .await;
}

#[tokio::test]
async fn a_check_saved_in_part_holds_the_export() {
    let fx = with_checks().await;
    let id = fx.state.checks.active(&fx.pid)[0].clone();
    // A second check of the same row whose write stopped.
    let cut = camerata_api_types::checks::record::CheckRecord { parts: None, ..id };
    fx.state.checks.begin(&fx.pid, vec![cut]).unwrap();
    let failure = release(package(&fx)).expect_err("the export is held");
    let text = format!("{failure}");
    assert!(text.contains("cut short"), "{text}");
    assert!(text.contains("src/a.rs line 10"), "{text}");
}

/// A package with `questions` on the first two rows of one Fix, both high until checked.
async fn on_one_fix(questions: [CheckQuestion; 2]) -> (Entries, AuditReportJson) {
    let fx = Fixture::new();
    for (path, question) in ["src/a.rs", "src/b.rs"].into_iter().zip(questions) {
        fx.check(path, question, Some(CheckResult::High)).await;
    }
    entries_of(package(&fx))
}

#[tokio::test]
async fn two_checks_of_one_fix_that_differ_a_little_are_two_paragraphs() {
    let mut another_way = payload_question();
    another_way.how = "Ask the team that owns the queue.".to_string();
    let mut other_answers = payload_question();
    other_answers.answers[1].result = CheckResult::Low;
    let mut other_lines = payload_question();
    other_lines.how = "Look at every place\nthat queues this job.".to_string();
    for second in [another_way, other_answers, other_lines] {
        let (entries, report) = on_one_fix([payload_question(), second.clone()]).await;
        let found = counts_problems(&entries, &report);
        assert!(found.is_empty(), "{second:?}: {}", messages(&found));
    }
}

#[tokio::test]
async fn a_ticket_that_swaps_what_differs_between_two_checks_is_refused() {
    let mut second = payload_question();
    second.how = "Ask the team that owns the queue.".to_string();
    second.answers[1].result = CheckResult::Low;
    for (was, is) in [
        (
            "Ask the team that owns the queue.",
            "Look at every place that queues this job.",
        ),
        ("If no: low.", "If no: medium."),
    ] {
        let (mut entries, report) = on_one_fix([payload_question(), second.clone()]).await;
        let text = String::from_utf8(entries[TICKETS_CSV].clone()).unwrap();
        assert!(text.contains(was), "{text}");
        entries.insert(TICKETS_CSV.to_string(), text.replace(was, is).into_bytes());
        let found = messages(&counts_problems(&entries, &report));
        assert!(found.contains("the ticket does not state it"), "{found}");
    }
}

#[tokio::test]
async fn code_marks_in_a_check_do_not_hold_the_export() {
    let mut question = payload_question();
    question.what = "The finder did not see `loadOrders`. Does `isOwner` check it?".to_string();
    question.how = "Open `src/orders.rs` and look for `is_owner`.".to_string();
    question.answers[0].text = "Yes, `is_owner` runs first".to_string();
    let fx = Fixture::new();
    fx.check("src/b.rs", question, None).await;
    let (entries, report) = entries_of(package(&fx));
    let found = counts_problems(&entries, &report);
    assert!(found.is_empty(), "{}", messages(&found));
    let listed = &report.methodology.checks.as_ref().expect("the list").items[0];
    assert_eq!(
        listed.question,
        "The finder did not see loadOrders. Does isOwner check it?"
    );
}
