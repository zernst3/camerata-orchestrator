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

/// The made-up history as written to disk, for the scan to look for.
struct Planted {
    // Fields drop in the order declared: the data folder setting is restored before the folder
    // goes.
    _data_dir_env: camerata_test_env::EnvGuard,
    _data_dir: tempfile::TempDir,
    /// The whole file.
    file: Vec<u8>,
    /// Each line of it.
    lines: Vec<String>,
}

/// Write the made-up history for the pin's project where production looks for it: the data
/// folder (`CAMERATA_DATA_DIR`) points at a temp folder for the test, and the lines go through
/// `ScheduleHistoryStore::in_data_dir`. Every test that calls this carries
/// `#[serial_test::serial(process_env)]`.
async fn plant_history() -> Planted {
    let data_dir = tempfile::tempdir().unwrap();
    let data_dir_env =
        camerata_test_env::EnvGuard::set(crate::app_dirs::DATA_DIR_ENV, data_dir.path());
    let store = ScheduleHistoryStore::in_data_dir().expect("the data folder is set");
    assert_eq!(
        store.dir(),
        data_dir.path().join("camerata").join(DIR_NAME),
        "the history sits where production reads it"
    );
    // The first two lines are one catch-up decision (October missed, November claimed), written
    // through the claim; the run's lines after them through the plain append.
    let planted = history();
    let (decision, run_lines) = planted.split_at(2);
    assert_eq!(
        store.claim(PROJECT, decision).await.unwrap(),
        crate::schedule_history::ClaimOutcome::Claimed
    );
    for line in run_lines {
        store.append(PROJECT, line).await.unwrap();
    }
    let file = std::fs::read(store.file_for(PROJECT)).unwrap();
    let lines: Vec<String> = String::from_utf8_lossy(&file)
        .lines()
        .map(str::to_string)
        .collect();
    assert_eq!(lines.len(), history().len(), "the history is on disk");
    Planted {
        _data_dir_env: data_dir_env,
        _data_dir: data_dir,
        file,
        lines,
    }
}

/// THE PIN: with a history on disk for the same project and run, the released client zip holds
/// no history file and no history line.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_released_client_zip_holds_no_file_or_line_from_the_schedule_history() {
    let planted = plant_history().await;
    let (zip, data_json) = released_client_zip();
    let hits = history_hits(&zip, &data_json, &planted.lines);
    assert!(
        hits.is_empty(),
        "the client package carries the schedule history: {hits:?}"
    );
}

/// The regression the pin guards against, played out: a package that read the project's history
/// the way production finds it (`ScheduleHistoryStore::in_data_dir`) and added it as a member. The
/// pin's scan must see it, so the planted history must sit where production looks.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_pin_fails_when_the_package_reads_the_history_from_the_data_folder() {
    let planted = plant_history().await;
    let (zip, data_json) = released_client_zip();
    let store = ScheduleHistoryStore::in_data_dir().expect("the data folder is known");
    let read = tokio::fs::read(store.file_for(PROJECT))
        .await
        .unwrap_or_default();
    let leaked = with_member(&zip, "appendix.txt", &read);
    let hits = history_hits(&leaked, &data_json, &planted.lines);
    assert!(
        REASONS.iter().all(|r| hits.iter().any(|h| h.contains(r))),
        "a package that reads the history from the data folder must fail the pin: {hits:?}"
    );
}

/// The control: the scan finds the history when it is in a zip, as a file or as one line inside
/// another member, so the pin's silence above means something.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_scan_finds_the_history_when_it_is_planted() {
    let planted = plant_history().await;
    let (file, lines) = (&planted.file, &planted.lines);
    let (zip, data_json) = released_client_zip();

    let as_file = with_member(
        &zip,
        &format!("{DIR_NAME}/{PROJECT}.{FILE_EXTENSION}"),
        file,
    );
    let hits = history_hits(&as_file, &data_json, lines);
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
    let mut planted_readme = readme.1.clone();
    planted_readme.extend_from_slice(b"\n");
    planted_readme.extend_from_slice(lines[2].as_bytes());
    let as_line = with_member(&zip, &readme.0, &planted_readme);
    let hits = history_hits(&as_line, &data_json, lines);
    assert!(hits.iter().any(|h| h.contains(&lines[2])), "{hits:?}");

    let hits = history_hits(&zip, &format!("{data_json}{}", REASONS[3]), lines);
    assert_eq!(hits.len(), 1, "{hits:?}");
}

// ── Nothing that builds the package names the history ─────────────────────────────────────────

/// This file, the one file under the package code allowed to name the history.
const PIN_FILE: &str = "release_gate/schedule_history_zip_tests.rs";

/// The names a reader of the history would use: the module, the store and the folder
/// (`schedule-history`).
const HISTORY_NAMES: [&str; 3] = ["schedule_history", "ScheduleHistoryStore", DIR_NAME];

/// Every Rust file that builds or releases a client package: `release_gate.rs`,
/// `report_export.rs` and everything under their folders, as (path from `src/`, text).
fn package_sources() -> Vec<(String, String)> {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = Vec::new();
    let mut folders = Vec::new();
    for module in ["release_gate", "report_export"] {
        let file = src.join(format!("{module}.rs"));
        let text = std::fs::read_to_string(&file)
            .unwrap_or_else(|e| panic!("{} cannot be read: {e}", file.display()));
        found.push((format!("{module}.rs"), text));
        folders.push(src.join(module));
    }
    while let Some(folder) = folders.pop() {
        let entries = std::fs::read_dir(&folder)
            .unwrap_or_else(|e| panic!("{} cannot be read: {e}", folder.display()));
        for entry in entries {
            let path = entry.expect("a folder entry").path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|x| x == "rs") {
                let text = std::fs::read_to_string(&path)
                    .unwrap_or_else(|e| panic!("{} cannot be read: {e}", path.display()));
                let relative = path
                    .strip_prefix(&src)
                    .expect("under src")
                    .to_string_lossy()
                    .replace('\\', "/");
                found.push((relative, text));
            }
        }
    }
    found
}

/// Each (file, name) where a package source other than the pin names the history.
fn history_named_in(sources: &[(String, String)]) -> Vec<String> {
    sources
        .iter()
        .filter(|(path, _)| path != PIN_FILE)
        .flat_map(|(path, text)| {
            HISTORY_NAMES
                .iter()
                .filter(|name| text.contains(**name))
                .map(move |name| format!("{path}: {name}"))
        })
        .collect()
}

/// THE SOURCE PIN: no file of `release_gate` or `report_export` names the schedule history, so
/// the package cannot read it whichever way it would find the folder. The planted control below
/// proves the scan reads those files and would see a name.
#[test]
fn nothing_that_builds_the_package_names_the_schedule_history() {
    let sources = package_sources();
    for must in ["release_gate.rs", "report_export.rs", PIN_FILE] {
        assert!(
            sources.iter().any(|(path, _)| path == must),
            "the scan did not read {must}"
        );
    }
    assert!(
        sources.iter().any(|(p, _)| p.starts_with("report_export/")),
        "the scan did not read report_export's folder"
    );
    let named = history_named_in(&sources);
    assert!(
        named.is_empty(),
        "package code names the schedule history: {named:?}"
    );

    // The control: the pin's own file names the history and is left out; the same text anywhere
    // else in the package code is found.
    let pin_text = &sources.iter().find(|(p, _)| p == PIN_FILE).unwrap().1;
    let mut planted = sources.clone();
    planted.push(("report_export/planted.rs".to_string(), pin_text.clone()));
    let named = history_named_in(&planted);
    assert_eq!(
        named.len(),
        HISTORY_NAMES.len(),
        "every name is found in a planted file: {named:?}"
    );
    assert!(named
        .iter()
        .all(|n| n.starts_with("report_export/planted.rs")));
}
