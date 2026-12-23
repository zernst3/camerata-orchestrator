#![allow(clippy::unwrap_used)]
//! `camerata schedule set | show | pause | resume` end to end (#491): the real binary over a temp
//! data folder holding one made-up project, `Acme shop`, with a released inspection and a
//! scheduled inspection spend limit. No model, no network, and no keychain: under
//! `CAMERATA_NO_KEYCHAIN=1` the key check asks the in-memory store and its environment fallback,
//! so a dummy `ANTHROPIC_API_KEY` is a key that reads without a prompt and none is "no key".
//!
//! The same seed is the smoke test's (docs/TECHNICAL.md, the schedule record section).

use std::path::Path;
use std::process::Output;

use camerata_api_types::limits::LimitKey;
use camerata_server::inspections::{
    InspectionEntry, InspectionKind, InspectionStore, PackageRecord,
};
use camerata_server::project::ProjectStore;
use serde_json::json;

/// A dummy value: never a real credential.
const DUMMY_KEY: &str = "dummy-key-not-a-real-credential";

/// A data folder with `Acme shop` (`proj-1`): one inspection, released, and a spend limit of
/// `spend` dollars when given.
fn seeded(released: bool, spend: Option<u64>) -> tempfile::TempDir {
    let data = tempfile::tempdir().unwrap();
    let camerata = data.path().join("camerata");
    std::fs::create_dir_all(&camerata).unwrap();
    let projects = ProjectStore::load_or_new(camerata.join("projects.json"));
    let project = projects
        .create("Acme shop", vec!["acme/shop".to_string()])
        .unwrap();
    assert_eq!(project.id, "proj-1");
    if let Some(dollars) = spend {
        projects
            .update(&project.id, |p| {
                p.limits.run.insert(
                    LimitKey::ScheduledInspectionSpendDollars.id().to_string(),
                    json!(dollars),
                );
            })
            .unwrap();
    }
    let report = serde_json::from_value(json!({
        "repos": ["acme/shop"],
        "files_scanned": 1,
        "findings": [],
        "proposed_rules": [],
        "gated": false,
        "message": null,
    }))
    .unwrap();
    let inspections = InspectionStore::at(camerata.join("inspections"));
    inspections
        .append(InspectionEntry::from_report(
            &project.id,
            report,
            InspectionKind::Full,
        ))
        .unwrap();
    if released {
        inspections
            .set_package(
                &project.id,
                PackageRecord {
                    generated_at: "2026-11-30T10:00:00Z".to_string(),
                    zip_sha256: "0".repeat(64),
                    manifest_json: json!({}),
                },
            )
            .unwrap();
    }
    data
}

/// `camerata schedule <args>` over `data`, offline and away from the keychain, with or without
/// the dummy key.
fn schedule(data: &Path, with_key: bool, args: &[&str]) -> Output {
    let mut cmd = camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"));
    cmd.arg("schedule")
        .args(args)
        .current_dir(data)
        .env("CAMERATA_DATA_DIR", data)
        .env("CAMERATA_STATE_DIR", data.join("state"))
        .env("CAMERATA_NO_KEYCHAIN", "1")
        .env("CAMERATA_OFFLINE", "1")
        .env("CAMERATA_FEATURE_SCHEDULED_INSPECTIONS", "true");
    if with_key {
        cmd.env("ANTHROPIC_API_KEY", DUMMY_KEY);
    } else {
        cmd.env_remove("ANTHROPIC_API_KEY");
    }
    cmd.output().unwrap()
}

fn text(out: &Output) -> (String, String) {
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn schedule_file(data: &Path) -> std::path::PathBuf {
    data.join("camerata").join("schedules").join("proj-1.json")
}

#[test]
fn set_show_pause_resume_and_the_schedule_survives_each_new_process() {
    let data = seeded(true, Some(250));
    let set = schedule(
        data.path(),
        true,
        &["set", "proj-1", "--day", "3", "--time", "09:00"],
    );
    let (stdout, stderr) = text(&set);
    assert!(set.status.success(), "{stdout}\n{stderr}");
    assert!(
        stdout.starts_with("Saved. Monthly on day 3 at 09:00. Next: "),
        "{stdout}"
    );
    assert!(!stderr.contains(DUMMY_KEY), "the key was printed: {stderr}");
    assert!(!stdout.contains(DUMMY_KEY), "the key was printed: {stdout}");

    // Every command is a new process: the schedule is read back from its file each time.
    let show = schedule(data.path(), false, &["show", "proj-1"]);
    let (stdout, stderr) = text(&show);
    assert!(show.status.success(), "{stdout}\n{stderr}");
    let lines: Vec<&str> = stdout.lines().collect();
    assert!(
        lines[0].starts_with("Monthly on day 3 at 09:00. Next: "),
        "{stdout}"
    );
    assert!(lines[0].ends_with(" 09:00."), "{stdout}");
    assert_eq!(lines[1], "Spend limit per run: 250 US dollars.");

    let pause = schedule(data.path(), false, &["pause", "proj-1"]);
    let (stdout, stderr) = text(&pause);
    assert!(pause.status.success(), "{stdout}\n{stderr}");
    let show = schedule(data.path(), false, &["show", "proj-1"]);
    let (stdout, _) = text(&show);
    assert_eq!(
        stdout.lines().next(),
        Some("Monthly on day 3 at 09:00. Paused. Nothing runs and nothing is recorded as missed.")
    );

    let resume = schedule(data.path(), true, &["resume", "proj-1"]);
    let (stdout, stderr) = text(&resume);
    assert!(resume.status.success(), "{stdout}\n{stderr}");
    assert!(
        stdout.starts_with("Resumed. Monthly on day 3 at 09:00. Next: "),
        "{stdout}"
    );

    let file = std::fs::read_to_string(schedule_file(data.path())).unwrap();
    for absent in [DUMMY_KEY, "limit", "250", "spend"] {
        assert!(
            !file.contains(absent),
            "{absent} is in the stored file: {file}"
        );
    }
}

#[test]
fn set_with_no_key_is_refused_and_writes_nothing() {
    let data = seeded(true, Some(250));
    let out = schedule(
        data.path(),
        false,
        &["set", "proj-1", "--day", "3", "--time", "09:00"],
    );
    let (stdout, stderr) = text(&out);
    assert_eq!(out.status.code(), Some(1), "{stdout}\n{stderr}");
    assert_eq!(stdout, "");
    // The last line: under the no-keychain seam the process says so on stderr first.
    assert_eq!(
        stderr.lines().last(),
        Some("Not saved: no API key is stored.")
    );
    assert!(!schedule_file(data.path()).exists());
}

#[test]
fn set_with_no_spend_limit_is_refused_and_takes_no_limit_flag() {
    let data = seeded(true, None);
    let out = schedule(
        data.path(),
        true,
        &["set", "proj-1", "--day", "3", "--time", "09:00"],
    );
    let (stdout, stderr) = text(&out);
    assert_eq!(out.status.code(), Some(1), "{stdout}\n{stderr}");
    assert_eq!(
        stderr.trim_end(),
        "Not saved: set the scheduled inspection spend limit first."
    );
    assert!(!schedule_file(data.path()).exists());

    // There is no limit flag: the limit lives in Settings, Limits.
    let out = schedule(
        data.path(),
        true,
        &[
            "set", "proj-1", "--day", "3", "--time", "09:00", "--limit", "100",
        ],
    );
    assert_eq!(out.status.code(), Some(2), "{:?}", text(&out));
    assert!(!schedule_file(data.path()).exists());
}

#[test]
fn set_without_a_released_inspection_and_out_of_range_days_are_refused() {
    let data = seeded(false, Some(250));
    let out = schedule(
        data.path(),
        true,
        &["set", "proj-1", "--day", "3", "--time", "09:00"],
    );
    let (_, stderr) = text(&out);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr.trim_end(),
        "A schedule needs a released inspection first. Release this project's inspection, then set the schedule."
    );

    let data = seeded(true, Some(250));
    for day in ["0", "29", "31"] {
        let out = schedule(
            data.path(),
            true,
            &["set", "proj-1", "--day", day, "--time", "09:00"],
        );
        let (_, stderr) = text(&out);
        assert_eq!(out.status.code(), Some(1), "day {day}");
        assert_eq!(stderr.trim_end(), "Not saved: pick a day from 1 to 28.");
    }
    let out = schedule(
        data.path(),
        true,
        &[
            "set",
            "proj-1",
            "--day",
            "3",
            "--time",
            "09:00",
            "--run",
            "after-each-release",
            "--release-tag-pattern",
            "v*",
        ],
    );
    let (_, stderr) = text(&out);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr.trim_end(),
        "Not saved: the release trigger is not available yet."
    );
    assert!(!schedule_file(data.path()).exists());
}

#[test]
fn a_malformed_schedule_file_is_reported_as_no_schedule() {
    let data = seeded(true, Some(250));
    let file = schedule_file(data.path());
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "{ not json").unwrap();
    let out = schedule(data.path(), false, &["show", "proj-1"]);
    let (stdout, stderr) = text(&out);
    assert!(out.status.success(), "{stdout}\n{stderr}");
    assert_eq!(
        stdout.lines().next(),
        Some("The saved schedule could not be read. It is treated as no schedule. Set it again.")
    );
    assert!(!stdout.contains("Next:"), "{stdout}");
    let pause = schedule(data.path(), false, &["pause", "proj-1"]);
    assert_eq!(pause.status.code(), Some(1));
}
