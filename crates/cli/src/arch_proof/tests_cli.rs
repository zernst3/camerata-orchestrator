//! The command: the severity ranges the rule library gives, the compare from files and the
//! inspect command `build` prints.

use std::path::Path;

use clap::Parser;
use serde_json::json;

use super::cli::*;
use super::judge::Bar;
use super::key::{Severity, SeverityRange};
use super::tests_key::{good_apps, GOOD};

pub(super) fn rule_set(bounds: &[(&str, Option<&str>, Option<&str>)]) -> camerata_rules::RuleSet {
    let mut set = camerata_rules::RuleSet::default();
    for (id, min, max) in bounds {
        let template = camerata_rules::ruleset_with_unauthored_rule(id);
        let mut rule = template.get_by_id(id).expect("the template rule").clone();
        rule.min_severity = min.map(str::to_string);
        rule.max_severity = max.map(str::to_string);
        set.push(rule);
    }
    set
}

fn range(min: Severity, max: Severity) -> SeverityRange {
    SeverityRange { min, max }
}

#[test]
fn the_library_range_is_open_at_an_end_it_does_not_give() {
    let set = rule_set(&[
        ("R-BOTH-1", Some("medium"), Some("high")),
        ("R-FLOOR-1", Some("high"), None),
        ("R-CEILING-1", None, Some("medium")),
        ("R-NONE-1", None, None),
        ("R-BAD-1", Some("severe"), None),
        ("R-UPSIDE-1", Some("high"), Some("low")),
    ]);
    let ids: Vec<String> = [
        "R-BOTH-1",
        "R-FLOOR-1",
        "R-CEILING-1",
        "R-NONE-1",
        "R-BAD-1",
        "R-UPSIDE-1",
        "R-ABSENT-1",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let ranges = corpus_ranges(&set, &ids);
    assert_eq!(
        ranges.get("R-BOTH-1"),
        Some(&range(Severity::Medium, Severity::High))
    );
    assert_eq!(
        ranges.get("R-FLOOR-1"),
        Some(&range(Severity::High, Severity::Critical))
    );
    assert_eq!(
        ranges.get("R-CEILING-1"),
        Some(&range(Severity::Low, Severity::Medium))
    );
    for none in ["R-NONE-1", "R-BAD-1", "R-UPSIDE-1", "R-ABSENT-1"] {
        assert_eq!(ranges.get(none), None, "{none}");
    }
}

pub(super) fn fixture(dir: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let apps = dir.join("apps");
    good_apps(&apps);
    let keys = dir.join("keys");
    std::fs::create_dir_all(&keys).unwrap();
    std::fs::write(keys.join("acme-x.toml"), GOOD).unwrap();
    (apps, keys)
}

pub(super) fn findings(dir: &Path, name: &str, rows: serde_json::Value) -> std::path::PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, rows.to_string()).unwrap();
    path
}

pub(super) fn planted_rows() -> serde_json::Value {
    json!([
        { "repo": "acme/acme-x", "path": "src/b.ts", "line": 2,
          "rule_id": "ARCH-EXAMPLE-1", "severity": "high", "kind": "defect" },
        { "repo": "acme/acme-x-right", "path": "src/a.ts", "line": 1,
          "rule_id": "SEC-ONE-1", "severity": "low", "kind": "defect" }
    ])
}

#[test]
fn three_good_runs_pass_and_one_bad_run_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let (apps, keys) = fixture(dir.path());
    // Three different runs: the same planted cases found, and each its own row elsewhere (one
    // findings file given three times is one run, which the compare refuses).
    let good: Vec<_> = (1..=3)
        .map(|n| {
            let mut rows = planted_rows();
            rows.as_array_mut().unwrap().push(json!({
                "repo": "acme/acme-x-right", "path": "src/a.ts", "line": n,
                "rule_id": "SEC-ONE-1", "severity": "low", "kind": "defect" }));
            findings(dir.path(), &format!("good-{n}.json"), rows)
        })
        .collect();
    let set = rule_set(&[]);
    let done = compare(&good, &keys, &apps, &set, 3, 3).expect("compares");
    assert!(done.all_pass, "{}", done.text);
    assert_eq!(
        done.json["rules"]["ARCH-EXAMPLE-1"]["verdict"],
        json!("passes")
    );

    let bad = findings(
        dir.path(),
        "bad.json",
        json!([{ "repo": "acme/acme-x", "path": "src/c.ts", "line": 2,
                 "rule_id": "ARCH-EXAMPLE-1", "severity": "high", "kind": "defect" },
               { "repo": "acme/acme-x-right", "path": "src/a.ts", "line": 1,
                 "rule_id": "SEC-ONE-1", "severity": "low", "kind": "defect" }]),
    );
    let runs = vec![good[0].clone(), good[1].clone(), bad];
    let done = compare(&runs, &keys, &apps, &set, 3, 3).unwrap();
    assert!(!done.all_pass);
    assert!(
        done.text.contains("missed: saved-apart in run-3"),
        "{}",
        done.text
    );
    assert!(
        done.text.contains("on the trap log-after-write"),
        "{}",
        done.text
    );
}

/// The bar of one run that also asks for every app of the keys.
fn every_app() -> Bar {
    Bar {
        every_app: true,
        ..Bar::from(1)
    }
}

/// [`fixture`] and a second app `acme-y` with a key of its own.
fn two_apps(dir: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let (apps, keys) = fixture(dir);
    let files = [("src/a.ts", "await saveFirst(order)\n")];
    super::tests_key::app(&apps, "acme-y", &files);
    let files = [("src/a.ts", "await saveBoth(order)\n")];
    super::tests_key::app(&apps, "acme-y-right", &files);
    let key = r#"
app = "acme-y"
twin = "acme-y-right"

[[rule]]
id = "ARCH-EXAMPLE-1"
story = 1664
severity = ["medium", "high"]

[[case]]
id = "stock-apart"
rule = "ARCH-EXAMPLE-1"
expect = "finding"
shape = "plain"
note = "Two writes, no transaction."
places = [{ file = "src/a.ts", marker = "await saveFirst(" }]
twin = [{ file = "src/a.ts", marker = "await saveBoth(" }]
"#;
    std::fs::write(keys.join("acme-y.toml"), key).unwrap();
    (apps, keys)
}

fn row_in(repo: &str, path: &str, line: usize, rule: &str) -> serde_json::Value {
    json!({ "repo": format!("acme/{repo}"), "path": path, "line": line,
            "rule_id": rule, "severity": "high", "kind": "defect" })
}

/// Rows of a run of `acme-y` that finds its case, and its twin when `twin`.
fn rows_y(twin: bool) -> serde_json::Value {
    let mut rows = vec![row_in("acme-y", "src/a.ts", 1, "ARCH-EXAMPLE-1")];
    if twin {
        rows.push(row_in("acme-y-right", "src/a.ts", 1, "SEC-ONE-1"));
    }
    json!(rows)
}

#[test]
fn with_every_app_asked_for_an_app_without_a_run_fails_the_compare() {
    let dir = tempfile::tempdir().unwrap();
    let (apps, keys) = two_apps(dir.path());
    let x = findings(dir.path(), "x.json", planted_rows());
    let set = rule_set(&[]);
    let runs = vec![x.clone()];
    let without = compare(&runs, &keys, &apps, &set, 1, 3).unwrap();
    assert!(without.all_pass, "{}", without.text);
    assert_eq!(without.json["every_app"], json!(false));

    let with = compare(&runs, &keys, &apps, &set, every_app(), 3).unwrap();
    assert!(!with.all_pass, "{}", with.text);
    assert!(
        with.text
            .contains("every app is asked for: no run inspected acme-y together with its twin\n"),
        "{}",
        with.text
    );
    assert_eq!(with.json["every_app"], json!(true));
    assert_eq!(
        with.json["not_complete"],
        json!(["no run inspected acme-y together with its twin"])
    );

    let y = findings(dir.path(), "y.json", rows_y(true));
    let both = compare(&[x, y], &keys, &apps, &set, every_app(), 3).unwrap();
    assert!(both.all_pass, "{}", both.text);
    assert_eq!(both.json["not_complete"], json!([]));
}

#[test]
fn with_every_app_asked_for_an_app_without_its_twin_fails_the_compare() {
    let dir = tempfile::tempdir().unwrap();
    let (apps, keys) = two_apps(dir.path());
    let x = findings(dir.path(), "x.json", planted_rows());
    let y = findings(dir.path(), "y.json", rows_y(true));
    // One more run of acme-y that left its twin out, beside the whole one.
    let half = findings(dir.path(), "half.json", rows_y(false));
    let set = rule_set(&[]);
    let runs = vec![x, y, half];
    let without = compare(&runs, &keys, &apps, &set, 1, 3).unwrap();
    assert!(without.all_pass, "{}", without.text);
    let with = compare(&runs, &keys, &apps, &set, every_app(), 3).unwrap();
    assert!(!with.all_pass, "{}", with.text);
    assert!(
        with.text
            .contains("inspected acme-y without acme-y-right\n")
            && with.text.contains("every app is asked for: run-3 ("),
        "{}",
        with.text
    );
    // The twin without its app proves as little as the app without its twin.
    let only_twin = findings(
        dir.path(),
        "twin.json",
        json!([row_in("acme-y-right", "src/a.ts", 1, "SEC-ONE-1")]),
    );
    let runs = vec![runs[0].clone(), runs[1].clone(), only_twin];
    let with = compare(&runs, &keys, &apps, &set, every_app(), 3).unwrap();
    assert!(!with.all_pass, "{}", with.text);
    assert!(
        with.text
            .contains("inspected acme-y-right without acme-y\n"),
        "{}",
        with.text
    );
}

#[test]
fn the_command_line_asks_for_every_app_only_when_told_to() {
    for (args, asked) in [
        (vec!["x", "compare", "a.zip"], false),
        (vec!["x", "compare", "a.zip", "--every-app"], true),
    ] {
        let probe = Probe::try_parse_from(args).unwrap();
        let ArchProofCommand::Compare { every_app, .. } = probe.command else {
            panic!("compare")
        };
        assert_eq!(every_app, asked);
    }
}

#[test]
fn a_rule_the_library_bounds_is_checked_against_the_library() {
    let dir = tempfile::tempdir().unwrap();
    let (apps, keys) = fixture(dir.path());
    let run = findings(dir.path(), "r.json", planted_rows());
    let set = rule_set(&[("ARCH-EXAMPLE-1", Some("critical"), None)]);
    let done = compare(&[run], &keys, &apps, &set, 1, 3).unwrap();
    assert!(
        done.text
            .contains("severity in the range critical to critical (from the rule library): 0 of 1"),
        "{}",
        done.text
    );
}

#[test]
fn a_run_or_a_key_that_cannot_be_read_stops_the_compare() {
    let dir = tempfile::tempdir().unwrap();
    let (apps, keys) = fixture(dir.path());
    let set = rule_set(&[]);
    let missing = dir.path().join("gone.json");
    let err = compare(&[missing], &keys, &apps, &set, 1, 3).unwrap_err();
    assert!(err.to_string().contains("gone.json"), "{err}");

    let empty = dir.path().join("no-keys");
    std::fs::create_dir_all(&empty).unwrap();
    let run = findings(dir.path(), "r.json", planted_rows());
    let err = compare(std::slice::from_ref(&run), &empty, &apps, &set, 1, 3).unwrap_err();
    assert!(err.to_string().contains("no key"), "{err}");

    // A second key that resolves and reuses the case ids of the first: a clash.
    std::fs::write(keys.join("again.toml"), GOOD).unwrap();
    let err = compare(&[run], &keys, &apps, &set, 1, 3).unwrap_err();
    let text = err.to_string();
    assert!(
        text.contains("disagree on, or share") && text.contains("saved-apart"),
        "{text}"
    );
}

#[derive(Parser)]
struct Probe {
    #[command(subcommand)]
    command: ArchProofCommand,
}

#[test]
fn the_command_line_has_the_bar_and_the_slack_as_settings() {
    let probe = Probe::try_parse_from(["x", "compare", "a.zip", "b.zip"]).unwrap();
    let ArchProofCommand::Compare {
        runs,
        bar,
        slack,
        json,
        ..
    } = probe.command
    else {
        panic!("compare")
    };
    assert_eq!(runs.len(), 2);
    assert_eq!((bar, slack), (super::DEFAULT_BAR, super::DEFAULT_SLACK));
    assert!(json.is_none());
    let probe = Probe::try_parse_from([
        "x", "compare", "a.zip", "--bar", "5", "--slack", "0", "--json", "o.json",
    ])
    .unwrap();
    let ArchProofCommand::Compare {
        bar, slack, json, ..
    } = probe.command
    else {
        panic!("compare")
    };
    assert_eq!((bar, slack), (5, 0));
    assert_eq!(json.unwrap(), Path::new("o.json"));
    assert!(
        Probe::try_parse_from(["x", "compare"]).is_err(),
        "a run is required"
    );
    let probe = Probe::try_parse_from(["x", "compare", "a.zip"]).unwrap();
    let ArchProofCommand::Compare {
        sealed_share,
        minor_share,
        ..
    } = probe.command
    else {
        panic!("compare")
    };
    assert_eq!((sealed_share, minor_share), (90, 80), "the table's shares");
    let probe = Probe::try_parse_from([
        "x",
        "compare",
        "a.zip",
        "--sealed-share",
        "95",
        "--minor-share",
        "100",
    ])
    .unwrap();
    let ArchProofCommand::Compare {
        sealed_share,
        minor_share,
        ..
    } = probe.command
    else {
        panic!("compare")
    };
    assert_eq!((sealed_share, minor_share), (95, 100));
    assert!(
        Probe::try_parse_from(["x", "compare", "a.zip", "--minor-share", "101"]).is_err(),
        "a share is at most 100"
    );
    assert!(
        Probe::try_parse_from(["x", "build"]).is_err(),
        "--into is required"
    );
}

#[test]
fn the_inspect_command_names_the_app_and_its_twin_as_one_project() {
    let dir = tempfile::tempdir().unwrap();
    let (apps, keys) = fixture(dir.path());
    let key = super::key::load_keys(&keys, &apps).unwrap().remove(0);
    let line = inspect_command(&key, Path::new("/built"), "/runs/1");
    // Each run keeps its own new data and state folders, and the compare reads the state one.
    assert!(
        line.starts_with(
            "CAMERATA_DATA_DIR=/runs/1/data CAMERATA_STATE_DIR=/runs/1/state camerata inspect "
        ),
        "{line}"
    );
    for part in [
        "--repo /built/acme-x ",
        "--repo-name acme/acme-x ",
        "--repo /built/acme-x-right ",
        "--repo-name acme/acme-x-right ",
        "--export /runs/1/inspection.zip",
        "--client ",
    ] {
        assert!(line.contains(part), "{part}: {line}");
    }
    assert!(
        !line.contains("--internal"),
        "the proof runs as a client inspection: {line}"
    );
}

#[test]
fn the_compare_command_reads_each_runs_state_folder() {
    let line = compare_command(&["/runs/1", "/runs/2", "/runs/3"], "/notes/proof.json");
    assert_eq!(
        line,
        "camerata arch-proof compare /runs/1/state /runs/2/state /runs/3/state --json /notes/proof.json"
    );
}

#[test]
fn the_notes_are_written_whole_or_not_at_all() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.json");
    write_notes(&path, &json!({ "bar": 3 })).expect("writes");
    let read: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(read, json!({ "bar": 3 }));
    let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
    assert_eq!(left.len(), 1, "no side file is left behind");
}

#[test]
fn a_refused_notes_write_fails_naming_the_path_and_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    // A folder cannot be made under a file, whoever runs the test.
    let blocker = dir.path().join("a-file");
    std::fs::write(&blocker, "x").unwrap();
    let path = blocker.join("notes.json");
    let err = write_notes(&path, &json!({})).unwrap_err();
    assert!(err.to_string().contains("notes.json"), "{err}");
    let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
    assert_eq!(left.len(), 1);

    // A notes path that is a folder: the old content stays and no side file is left.
    let folder = dir.path().join("notes-folder");
    std::fs::create_dir(&folder).unwrap();
    let err = write_notes(&folder, &json!({})).unwrap_err();
    assert!(err.to_string().contains("notes-folder"), "{err}");
    assert!(folder.is_dir());
    let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
    assert_eq!(left.len(), 2, "{left:?}");
}
