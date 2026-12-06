//! PIN (#493): a released client package holds no file and no line of the schedule history.
//!
//! The history is for the operator only (`DATA_HANDLING.md`). This property already holds: the
//! package is built from the inspection report alone and nothing in `release_gate` or
//! `report_export` reads the history. The test is written as a pin, not failing first: it guards
//! against a later change that puts the history (or any line of it) into a client file.
//!
//! The pin builds a real client package through the production assembly and releases it through
//! the gate. It writes a made-up history for the same project and run into a temp data folder and
//! looks for the history in every member's name, every member's text, every workbook cell and the PDF's
//! data. A detector that finds nothing proves nothing, so the same scan is run over a zip with
//! the history planted in it, and must find it.
//!
//! Declared from `crate::schedule_history` (the `release_gate` module file is not changed by this
//! story), so it reaches the gate through its crate-visible API.

use std::collections::{BTreeMap, HashMap};
use std::io::Write;

use chrono::{TimeZone, Utc};

use crate::release_gate::{assemble_package, read_zip_entries, release, xlsx_strings};
use crate::report_export::{build_report_json, render_data_json, ReportOptions, ReviewedReport};
use crate::schedule_history::{
    Event, HistoryLine, HistoryTime, MonthSlot, Outcome, RunId, ScheduleHistoryStore, Slot,
    Trigger, DIR_NAME, FILE_EXTENSION,
};

const PROJECT: &str = "acme-shop";
const RUN: &str = "run-acme-shop-pin-0001";
const STEM: &str = "acme-inspection";
const STAND_IN_PDF: &[u8] = b"%PDF-1.7 stand-in for the gate tests";

/// Every reason sentence of the made-up history: distinctive, so a hit is the history and never
/// a coincidence.
const REASONS: [&str; 4] = [
    "Pin claim: the November slot of acme-shop was claimed by the hourly check.",
    "Pin start: the scheduled run started unattended for the November slot.",
    "Pin draft: the scheduled run completed and its draft waits for review.",
    "Pin missed: the October slot passed while the machine was off.",
];

fn history() -> Vec<HistoryLine> {
    let at = |day| HistoryTime::new(Utc.with_ymd_and_hms(2026, 11, day, 9, 0, 0).unwrap());
    let nov = Slot::Month(MonthSlot::new(2026, 11).unwrap());
    let oct = Slot::Month(MonthSlot::new(2026, 10).unwrap());
    let run = || Some(RunId::new(RUN).unwrap());
    let l = |slot: &Slot, trigger, day, run_id, event, reason: &str| HistoryLine {
        slot: slot.clone(),
        trigger,
        at: at(day),
        run_id,
        event,
        reason: reason.to_string(),
    };
    vec![
        l(
            &oct,
            Trigger::Monthly,
            2,
            None,
            Event::Outcome(Outcome::Missed),
            REASONS[3],
        ),
        l(&nov, Trigger::CatchUp, 3, None, Event::Claimed, REASONS[0]),
        l(
            &nov,
            Trigger::CatchUp,
            3,
            run(),
            Event::Outcome(Outcome::Running),
            REASONS[1],
        ),
        l(
            &nov,
            Trigger::CatchUp,
            4,
            run(),
            Event::Outcome(Outcome::WaitingForReview),
            REASONS[2],
        ),
    ]
}

/// A clean client package of the same run, released through the gate.
fn released_client_zip() -> (Vec<u8>, String) {
    let mut report = crate::release_gate::test_scan_report();
    report.run_id = Some(RUN.to_string());
    let sealed = report.seal();
    let options = ReportOptions {
        client_name: "Example Client Ltd".to_string(),
        ..ReportOptions::default()
    };
    crate::report_export::require_complete_run(&sealed, &options).expect("a complete run");
    let reviewed = ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let json = build_report_json(&reviewed, None, &options);
    let data = render_data_json(&json).expect("data.json renders");
    let package = assemble_package(
        &reviewed,
        None,
        &options,
        STEM,
        (json, data.clone(), STAND_IN_PDF.to_vec()),
    )
    .expect("the package assembles");
    let released = release(package).expect("a clean client package clears the gate");
    (released.bytes, data)
}

/// Where the history shows up in `zip` (and in the PDF's data `data_json`): one entry per hit.
/// A hit is a member named like a history file, or any history line or reason sentence in a
/// member's text, a workbook cell or the PDF's data.
fn history_hits(zip: &[u8], data_json: &str, lines: &[String]) -> Vec<String> {
    let mut needles: Vec<&str> = REASONS.to_vec();
    needles.extend(lines.iter().map(String::as_str));
    let scan = |what: &str, text: &str| -> Vec<String> {
        needles
            .iter()
            .filter(|needle| text.contains(**needle))
            .map(|needle| format!("{what}: {needle}"))
            .collect()
    };
    let mut hits = scan("PDF data (data.json)", data_json);
    let entries = read_zip_entries(zip).expect("the released package is a zip");
    assert!(!entries.is_empty(), "the package has members");
    for (name, bytes) in &entries {
        let lower = name.to_ascii_lowercase();
        if lower.contains(DIR_NAME)
            || lower.contains("schedule_history")
            || lower.ends_with(&format!(".{FILE_EXTENSION}"))
        {
            hits.push(format!("member name {name}"));
        }
        if name.ends_with(".xlsx") {
            for part in read_zip_entries(bytes)
                .expect("the workbook is a zip")
                .values()
            {
                hits.extend(scan(name, &String::from_utf8_lossy(part)));
            }
            for cell in xlsx_strings(bytes).expect("the workbook reads") {
                hits.extend(scan(&format!("{name} (cell)"), &cell));
            }
        } else {
            hits.extend(scan(name, &String::from_utf8_lossy(bytes)));
        }
    }
    hits
}

fn with_member(zip: &[u8], name: &str, bytes: &[u8]) -> Vec<u8> {
    let mut entries: BTreeMap<String, Vec<u8>> = read_zip_entries(zip).expect("zip");
    entries.insert(name.to_string(), bytes.to_vec());
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (n, b) in &entries {
        writer.start_file(n.clone(), options).expect("start");
        writer.write_all(b).expect("write");
    }
    writer.finish().expect("finish").into_inner()
}

/// THE PIN: with a history on disk for the same project and run, the released client zip holds
/// no history file and no history line.
#[tokio::test]
async fn a_released_client_zip_holds_no_file_or_line_from_the_schedule_history() {
    let data_dir = tempfile::tempdir().unwrap();
    let store = ScheduleHistoryStore::at(data_dir.path().join("camerata").join(DIR_NAME));
    for line in history() {
        store.append(PROJECT, &line).await.unwrap();
    }
    let file = std::fs::read_to_string(store.file_for(PROJECT)).unwrap();
    let lines: Vec<String> = file.lines().map(str::to_string).collect();
    assert_eq!(lines.len(), history().len(), "the history is on disk");

    let (zip, data_json) = released_client_zip();
    let hits = history_hits(&zip, &data_json, &lines);
    assert!(
        hits.is_empty(),
        "the client package carries the schedule history: {hits:?}"
    );
}

/// The control: the scan finds the history when it is in a zip, as a file or as one line inside
/// another member, so the pin's silence above means something.
#[tokio::test]
async fn the_scan_finds_the_history_when_it_is_planted() {
    let data_dir = tempfile::tempdir().unwrap();
    let store = ScheduleHistoryStore::at(data_dir.path().join(DIR_NAME));
    for line in history() {
        store.append(PROJECT, &line).await.unwrap();
    }
    let file = std::fs::read(store.file_for(PROJECT)).unwrap();
    let lines: Vec<String> = String::from_utf8_lossy(&file)
        .lines()
        .map(str::to_string)
        .collect();
    let (zip, data_json) = released_client_zip();

    let as_file = with_member(
        &zip,
        &format!("{DIR_NAME}/{PROJECT}.{FILE_EXTENSION}"),
        &file,
    );
    let hits = history_hits(&as_file, &data_json, &lines);
    assert!(
        hits.iter().any(|h| h.starts_with("member name")),
        "{hits:?}"
    );
    assert!(hits.iter().any(|h| h.contains(REASONS[0])), "{hits:?}");

    let entries = read_zip_entries(&zip).unwrap();
    let readme = entries
        .iter()
        .find(|(n, _)| n.ends_with("README.txt"))
        .map(|(n, b)| (n.clone(), b.clone()))
        .expect("the package has a README");
    let mut planted = readme.1.clone();
    planted.extend_from_slice(b"\n");
    planted.extend_from_slice(lines[2].as_bytes());
    let as_line = with_member(&zip, &readme.0, &planted);
    let hits = history_hits(&as_line, &data_json, &lines);
    assert!(hits.iter().any(|h| h.contains(&lines[2])), "{hits:?}");

    let hits = history_hits(&zip, &format!("{data_json}{}", REASONS[3]), &lines);
    assert_eq!(hits.len(), 1, "{hits:?}");
}
