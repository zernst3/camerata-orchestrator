#![allow(clippy::unwrap_used)]
//! `camerata schedule history <project>` end to end (#493): the real binary over a made-up
//! history in a temp data folder. No model, no network, no keychain.
//!
//! The fixture `tests/schedule_history/acme-shop.jsonl` is made up: the project `acme-shop` with
//! three slots (September released, October missed, November failed after its catch-up claim).
//! It is also the smoke test's file (docs/TECHNICAL.md section 6w).

use std::path::{Path, PathBuf};
use std::process::Output;

const PROJECT: &str = "acme-shop";

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("schedule_history")
        .join(format!("{PROJECT}.jsonl"))
}

/// A temp data folder holding the fixture where the command looks for it.
fn data_dir_with_fixture() -> tempfile::TempDir {
    let data = tempfile::tempdir().unwrap();
    let dir = data.path().join("camerata").join("schedule-history");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(fixture(), dir.join(format!("{PROJECT}.jsonl"))).unwrap();
    data
}

/// `camerata schedule history <project>` with `data` as the data folder, offline, away from the
/// keychain and the real state folder.
fn history(data: &Path, project: &str) -> Output {
    camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"))
        .args(["schedule", "history", project])
        .current_dir(data)
        .env("CAMERATA_DATA_DIR", data)
        .env("CAMERATA_STATE_DIR", data.join("state"))
        .env("CAMERATA_NO_KEYCHAIN", "1")
        .env("CAMERATA_OFFLINE", "1")
        .env("CAMERATA_FEATURE_SCHEDULED_INSPECTIONS", "true")
        .output()
        .unwrap()
}

#[test]
fn history_prints_the_rows_newest_first_with_their_outcomes_and_reasons() {
    let data = data_dir_with_fixture();
    let out = history(data.path(), PROJECT);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stdout}\n{stderr}");
    assert!(
        !stderr.contains("Note:"),
        "a clean file has no notes: {stderr}"
    );
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines[0], "Schedule history for acme-shop, newest first:");
    for column in [
        "Slot",
        "Trigger",
        "Claimed at",
        "Outcome",
        "Reason",
        "Released on",
    ] {
        assert!(lines[1].contains(column), "{}", lines[1]);
    }
    assert_eq!(
        lines.len(),
        5,
        "a heading, the column line and three rows:\n{stdout}"
    );

    let row = |i: usize, want: &[&str]| {
        for part in want {
            assert!(
                lines[i].contains(part),
                "row {i} lacks {part:?}: {}",
                lines[i]
            );
        }
    };
    row(
        2,
        &[
            "2026-11",
            "Catch-up",
            "2026-11-03 09:05 UTC",
            "Failed",
            "Stopped by a provider outage. Not complete: 1 part did not run.",
        ],
    );
    assert!(
        lines[2].trim_end().ends_with('-'),
        "not released: {}",
        lines[2]
    );
    row(
        3,
        &[
            "2026-10",
            "Monthly",
            "Missed",
            "No check ran while this slot was due.",
        ],
    );
    row(
        4,
        &[
            "2026-09",
            "Monthly",
            "2026-09-03 09:00 UTC",
            "Released",
            "Released through the normal export.",
            "2026-09-05",
        ],
    );
}

/// "Released on" is the owner's local date, not the UTC one: a release on a US evening is the
/// same day for the owner, though UTC has already moved to the next one. `TZ` is set on the child
/// only, as a POSIX rule (US Eastern), so no time zone database is needed.
#[test]
fn released_on_is_the_local_date_of_the_release() {
    let data = tempfile::tempdir().unwrap();
    let dir = data.path().join("camerata").join("schedule-history");
    std::fs::create_dir_all(&dir).unwrap();
    let lines = [
        r#"{"slot":{"month":"2026-09"},"trigger":"monthly","at":"2026-09-03T09:00:00Z","event":"claimed","reason":"Claimed by the hourly check."}"#,
        r#"{"slot":{"month":"2026-09"},"trigger":"monthly","at":"2026-09-03T09:02:00Z","run_id":"run-acme-evening-0903","event":"running","reason":"The scheduled run started."}"#,
        r#"{"slot":{"month":"2026-09"},"trigger":"monthly","at":"2026-09-03T11:20:00Z","run_id":"run-acme-evening-0903","event":"waiting_for_review","reason":"The run completed. Its draft is waiting for your review."}"#,
        r#"{"slot":{"month":"2026-09"},"trigger":"monthly","at":"2026-09-05T22:40:00Z","run_id":"run-acme-evening-0903","event":"signed_off","reason":"Signed off by the owner."}"#,
        r#"{"slot":{"month":"2026-09"},"trigger":"monthly","at":"2026-09-06T01:10:00Z","run_id":"run-acme-evening-0903","event":"released","reason":"Released through the normal export."}"#,
    ];
    std::fs::write(dir.join("acme-evening.jsonl"), lines.join("\n") + "\n").unwrap();
    let out = camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"))
        .args(["schedule", "history", "acme-evening"])
        .current_dir(data.path())
        .env("CAMERATA_DATA_DIR", data.path())
        .env("CAMERATA_STATE_DIR", data.path().join("state"))
        .env("CAMERATA_NO_KEYCHAIN", "1")
        .env("CAMERATA_OFFLINE", "1")
        .env("CAMERATA_FEATURE_SCHEDULED_INSPECTIONS", "true")
        .env("TZ", "EST5EDT,M3.2.0,M11.1.0")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let row = stdout.lines().nth(2).unwrap_or_default();
    assert!(row.contains("Released"), "{stdout}");
    assert!(
        row.trim_end().ends_with("2026-09-05"),
        "released on the evening of 5 September in US Eastern time: {row}"
    );
}

#[test]
fn an_unknown_project_prints_the_empty_state() {
    let data = data_dir_with_fixture();
    let out = history(data.path(), "no-such-project");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{stdout}");
    assert_eq!(
        stdout,
        "Schedule history for no-such-project: No slot has come due yet.\n"
    );
}

#[test]
fn a_torn_line_is_named_and_the_other_rows_still_print() {
    let data = data_dir_with_fixture();
    let file = data
        .path()
        .join("camerata/schedule-history")
        .join(format!("{PROJECT}.jsonl"));
    let mut bytes = std::fs::read(&file).unwrap();
    bytes.extend_from_slice(br#"{"slot":{"month":"2026-12"},"trig"#);
    std::fs::write(&file, bytes).unwrap();
    let out = history(data.path(), PROJECT);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    assert_eq!(stdout.lines().count(), 5, "{stdout}");
    assert!(!stdout.contains("2026-12"), "{stdout}");
    assert!(
        stderr.contains("line 10 of ")
            && stderr.contains("was cut off part way by a write that never finished"),
        "{stderr}"
    );

    // A later line written after it (as the next write starts on a line of its own) leaves the
    // cut line torn in the middle: still named, never an unreadable line, and the new row prints.
    let mut bytes = std::fs::read(&file).unwrap();
    bytes.extend_from_slice(
        b"\n{\"slot\":{\"month\":\"2027-01\"},\"trigger\":\"monthly\",\"at\":\"2027-01-01T09:00:00Z\",\"event\":\"claimed\",\"reason\":\"Made up.\"}\n",
    );
    std::fs::write(&file, bytes).unwrap();
    let out = history(data.path(), PROJECT);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    assert!(stdout.contains("2027-01"), "{stdout}");
    assert!(
        stderr.contains("line 10 of ")
            && stderr.contains("was cut off part way by a write that never finished"),
        "{stderr}"
    );
    assert!(!stderr.contains("could not be read"), "{stderr}");
}

#[test]
fn the_command_writes_nothing() {
    let data = data_dir_with_fixture();
    let file = data
        .path()
        .join("camerata/schedule-history")
        .join(format!("{PROJECT}.jsonl"));
    let before = std::fs::read(&file).unwrap();
    let out = history(data.path(), "no-such-project");
    assert!(out.status.success());
    assert_eq!(std::fs::read(&file).unwrap(), before);
    assert!(
        !data
            .path()
            .join("camerata/schedule-history/no-such-project.jsonl")
            .exists(),
        "reading an unknown project creates no file"
    );
}

#[test]
fn with_scheduled_inspections_off_the_command_says_so_and_reads_nothing() {
    let data = data_dir_with_fixture();
    let out = camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"))
        .args(["schedule", "history", PROJECT])
        .current_dir(data.path())
        .env("CAMERATA_DATA_DIR", data.path())
        .env("CAMERATA_STATE_DIR", data.path().join("state"))
        .env("CAMERATA_NO_KEYCHAIN", "1")
        .env("CAMERATA_OFFLINE", "1")
        .env_remove("CAMERATA_FEATURE_SCHEDULED_INSPECTIONS")
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(out.stdout.is_empty(), "nothing of the history is printed");
    assert!(String::from_utf8_lossy(&out.stderr)
        .contains("This part of Camerata is switched off in this version."));
}
