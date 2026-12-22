//! Which run a run is (#1663, review of PR 1702): one run given twice, in one form or in two, is
//! refused; a run that did not finish, that read another version of an app or that was made
//! with another rule library is not counted; a run that proves none of it is named.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::json;

use super::cli::{compare, compare_built};
use super::tests_cli::{findings, fixture, planted_rows, rule_set};
use super::ProofError;

/// What a saved run's record and provenance say.
#[derive(Clone)]
struct Saved {
    id: &'static str,
    started: &'static str,
    status: &'static str,
    held: bool,
    commit: &'static str,
    corpus: Option<String>,
}

fn current() -> String {
    camerata_rules::corpus_version(&rule_set(&[]))
}

fn saved(id: &'static str, started: &'static str) -> Saved {
    Saved {
        id,
        started,
        status: "complete",
        held: false,
        commit: "c0ffee",
        corpus: Some(current()),
    }
}

/// A run folder as the run store leaves it: `report.json` with its provenance and the planted
/// rows as findings, and `run.json` beside it.
fn run_folder(dir: &Path, name: &str, s: &Saved) -> PathBuf {
    let folder = dir.join(name);
    std::fs::create_dir_all(&folder).unwrap();
    let findings: Vec<camerata_server::onboard::Finding> = planted_rows()
        .as_array()
        .unwrap()
        .iter()
        .map(|r| camerata_server::onboard::Finding {
            repo: r["repo"].as_str().unwrap().into(),
            path: r["path"].as_str().unwrap().into(),
            line: r["line"].as_u64().unwrap() as usize,
            rule_id: r["rule_id"].as_str().unwrap().into(),
            severity: r["severity"].as_str().unwrap().into(),
            ..Default::default()
        })
        .collect();
    let provenance = json!({
        "started_at": s.started,
        "inspection_started_at": s.started,
        "audited_refs": [
            { "repo": "acme/acme-x", "sha": s.commit },
            { "repo": "acme/acme-x-right", "sha": "beef" },
        ],
        "scanned_with": { "corpus_version": s.corpus },
    });
    let report = json!({
        "repos": ["acme/acme-x", "acme/acme-x-right"],
        "findings": findings,
        "provenance": provenance,
    });
    std::fs::write(folder.join("report.json"), report.to_string()).unwrap();
    let record = json!({
        "run_id": s.id,
        "created_at": s.started,
        "inspection_started_at": s.started,
        "status": s.status,
        "export_held": s.held,
        "incomplete_reasons": if s.status == "incomplete" && !s.held {
            json!(["the finder of acme-x-right failed"])
        } else {
            json!([])
        },
        "pin": { "corpus_version": s.corpus.clone().unwrap_or_default() },
    });
    std::fs::write(folder.join("run.json"), record.to_string()).unwrap();
    folder
}

/// The client package of a run, its inspection document written by the exporter itself (the
/// cover the export builds, as `json/inspection.json` carries it), so a key the exporter renames
/// turns these tests red. `failed` marks a part that failed, exported as the operator's own
/// (internal) package of a run that did not finish.
fn package_of(dir: &Path, name: &str, s: &Saved) -> PathBuf {
    exported_package(dir, name, s, false)
}

fn exported_package(dir: &Path, name: &str, s: &Saved, failed: bool) -> PathBuf {
    use camerata_server::onboard::{AuditedRef, ScanProvenance, ScanReport};
    use camerata_server::report_export::{build_report_json, ReportOptions, ReviewedReport};
    use std::io::Write as _;
    let audited = |repo: &str, sha: &str| AuditedRef {
        repo: repo.to_string(),
        sha: Some(sha.to_string()),
        ..Default::default()
    };
    let repos = vec!["acme/acme-x".to_string(), "acme/acme-x-right".to_string()];
    let mut report = ScanReport::gated(&repos);
    report.gated = false;
    report.message = None;
    report.provenance = ScanProvenance {
        audited_refs: vec![
            audited("acme/acme-x", s.commit),
            audited("acme/acme-x-right", "beef"),
        ],
        started_at: s.started.to_string(),
        inspection_started_at: Some(s.started.to_string()),
        scanned_with: s.corpus.clone().map(|corpus| {
            camerata_server::run_store::engine_pin::ScanBuild {
                version: "0.0.0".into(),
                commit: None,
                dirty: false,
                corpus_version: Some(corpus),
            }
        }),
        ..Default::default()
    };
    if failed {
        report.failed_passes.push(
            serde_json::from_value(json!({
                "repo": "acme/acme-x-right",
                "pass": "finder",
                "reason": "the model provider could not be reached",
                "files_not_reviewed": 3,
            }))
            .unwrap(),
        );
    }
    let sealed = report.seal();
    let options = ReportOptions {
        client_name: "Acme Proof".into(),
        internal: failed,
        ..Default::default()
    };
    let reviewed = ReviewedReport::unreviewed(&sealed, &Default::default());
    let report_json = build_report_json(&reviewed, None, &options);
    let inspection = camerata_server::xlsx_export::build_findings_export(
        &reviewed,
        None,
        &report_json,
        &options.chosen_options,
    );
    let path = dir.join(name);
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    for (entry, text) in [
        (
            camerata_api_types::package_paths::ALL_FINDINGS_JSON,
            planted_rows().to_string(),
        ),
        (
            camerata_api_types::package_paths::INSPECTION_JSON,
            serde_json::to_string(&inspection).unwrap(),
        ),
    ] {
        zip.start_file(entry, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    path
}

/// A package whose inspection document gives no start the compare can read.
fn package_without_a_start(dir: &Path, name: &str) -> PathBuf {
    use std::io::Write as _;
    let path = dir.join(name);
    let inspection = json!({ "provenance": {
        "repos": ["acme/acme-x", "acme/acme-x-right"],
        "audited_refs": [
            { "repo": "acme/acme-x", "sha": "c0ffee" },
            { "repo": "acme/acme-x-right", "sha": "beef" },
        ],
        "scanned_with": { "corpus_version": current() },
        "generated_at": "soon",
    }});
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    for (entry, text) in [
        (
            camerata_api_types::package_paths::ALL_FINDINGS_JSON,
            planted_rows().to_string(),
        ),
        (
            camerata_api_types::package_paths::INSPECTION_JSON,
            inspection.to_string(),
        ),
    ] {
        zip.start_file(entry, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    path
}

/// The layout the printed lines make: `run/inspection.zip` beside `run/state`, which holds the
/// saved inspection under `runs/<id>`.
fn run_with_package(dir: &Path, name: &str, s: &Saved) -> (PathBuf, PathBuf) {
    let root = dir.join(name);
    let runs =
        camerata_api_types::state_dir::dir_from(Some(root.join("state").as_os_str()), None, None)
            .join("runs");
    std::fs::create_dir_all(&runs).unwrap();
    let folder = run_folder(&runs, s.id, s);
    let zip = package_of(&root, "inspection.zip", s);
    (folder, zip)
}

fn refusal(result: Result<super::cli::Compared, ProofError>) -> String {
    match result {
        Ok(done) => panic!("the compare ran: {}", done.text),
        Err(e) => e.to_string(),
    }
}

fn run(runs: &[PathBuf], bar: usize) -> Result<super::cli::Compared, ProofError> {
    // The fixture folder: the nearest folder above the first run that holds the keys.
    let dir = runs[0]
        .ancestors()
        .find(|d| d.join("keys").is_dir())
        .unwrap();
    let (apps, keys) = (dir.join("apps"), dir.join("keys"));
    compare(runs, &keys, &apps, &rule_set(&[]), bar, 3)
}

#[test]
fn one_findings_file_given_three_times_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path());
    let one = findings(dir.path(), "one.json", planted_rows());
    let out = refusal(run(&[one.clone(), one.clone(), one], 3));
    assert!(out.contains("run-2") && out.contains("run-1"), "{out}");
    assert!(out.contains("the same findings"), "{out}");
}

#[test]
fn a_copy_of_a_findings_file_is_the_same_run() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path());
    let one = findings(dir.path(), "one.json", planted_rows());
    let two = findings(dir.path(), "two.json", planted_rows());
    let three = findings(dir.path(), "three.json", planted_rows());
    let out = refusal(run(&[one, two, three], 3));
    assert!(out.contains("the same findings"), "{out}");
}

#[test]
fn a_run_folder_and_its_report_file_are_one_run() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path());
    let folder = run_folder(dir.path(), "r1", &saved("run-a", "2026-12-20T10:00:00Z"));
    let other = run_folder(dir.path(), "r2", &saved("run-b", "2026-12-20T11:00:00Z"));
    let out = refusal(run(&[folder.clone(), other, folder.join("report.json")], 3));
    assert!(out.contains("the same run id run-a"), "{out}");
}

#[test]
fn a_package_and_the_saved_run_it_came_from_are_one_run() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path());
    let s = saved("run-a", "2026-12-20T10:00:17Z");
    let folder = run_folder(dir.path(), "r1", &s);
    // The export writes the start to the minute (`generated_at`), so a package with no saved run
    // beside it is the run that started in that minute on the same commits.
    let zip = package_of(dir.path(), "r1.zip", &s);
    let out = refusal(run(&[folder, zip], 2));
    assert!(
        out.contains("the same start 2026-12-20 10:00 UTC on the same commits"),
        "{out}"
    );
}

#[test]
fn a_package_beside_its_saved_inspection_is_that_run_by_its_id() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path());
    let (folder, zip) =
        run_with_package(dir.path(), "one", &saved("run-a", "2026-12-20T10:00:17Z"));
    let out = refusal(run(&[zip.clone(), folder], 2));
    assert!(out.contains("the same run id run-a"), "{out}");
    // On its own it proves which run it is, so nothing is named as not proven.
    let done = run(&[zip], 1).unwrap();
    assert!(done.all_pass, "{}", done.text);
    assert!(!done.text.contains("not proven"), "{}", done.text);
}

#[test]
fn packages_of_two_runs_with_the_same_findings_are_two_runs() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path());
    // Beside their saved runs, and moved away from them: either way two runs, never "the same
    // findings", because a rule that works finds the same rows each time.
    let (_, one) = run_with_package(dir.path(), "one", &saved("run-a", "2026-12-20T10:00:17Z"));
    let (_, two) = run_with_package(dir.path(), "two", &saved("run-b", "2026-12-20T10:00:41Z"));
    let done = run(&[one, two], 2).unwrap();
    assert!(done.all_pass, "{}", done.text);
    let three = package_of(
        dir.path(),
        "three.zip",
        &saved("run-c", "2026-12-20T11:05:00Z"),
    );
    let four = package_of(
        dir.path(),
        "four.zip",
        &saved("run-d", "2026-12-20T12:30:00Z"),
    );
    let done = run(&[three, four], 2).unwrap();
    assert!(done.all_pass, "{}", done.text);
}

#[test]
fn two_packages_without_their_runs_that_started_in_one_minute_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path());
    let one = package_of(
        dir.path(),
        "one.zip",
        &saved("run-a", "2026-12-20T10:00:17Z"),
    );
    let two = package_of(
        dir.path(),
        "two.zip",
        &saved("run-b", "2026-12-20T10:00:41Z"),
    );
    let out = refusal(run(&[one, two], 2));
    assert!(out.contains("the same start 2026-12-20 10:00 UTC"), "{out}");
}

#[test]
fn a_package_away_from_its_saved_inspection_is_named_as_not_proven() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path());
    let zip = package_of(
        dir.path(),
        "r1.zip",
        &saved("run-a", "2026-12-20T10:00:17Z"),
    );
    let done = run(&[zip], 1).unwrap();
    assert!(
        done.text
            .contains("run-1 is a package without its saved inspection beside it"),
        "{}",
        done.text
    );
    // A saved inspection beside it that is another run lends it nothing.
    let (_, zip) = run_with_package(dir.path(), "moved", &saved("run-b", "2026-12-20T11:00:00Z"));
    let other = camerata_api_types::state_dir::dir_from(
        Some(dir.path().join("moved").join("state").as_os_str()),
        None,
        None,
    )
    .join("runs")
    .join("run-b");
    std::fs::rename(&other, other.with_file_name("run-x")).unwrap();
    for file in ["report.json", "run.json"] {
        let path = other.with_file_name("run-x").join(file);
        let text = std::fs::read_to_string(&path)
            .unwrap()
            .replace("2026-12-20T11:00:00Z", "2026-12-20T09:00:00Z");
        std::fs::write(&path, text).unwrap();
    }
    let done = run(&[zip], 1).unwrap();
    assert!(
        done.text
            .contains("is a package without its saved inspection beside it"),
        "{}",
        done.text
    );
}

#[test]
fn an_internal_package_of_a_run_that_did_not_finish_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path());
    let zip = exported_package(
        dir.path(),
        "r1.zip",
        &saved("run-a", "2026-12-20T10:00:17Z"),
        true,
    );
    let out = refusal(run(&[zip], 1));
    assert!(out.contains("did not finish"), "{out}");
}

#[test]
fn a_package_that_says_its_run_did_not_finish_stays_refused_after_the_run_finished() {
    // Exported while the run was stopped, then the run was resumed and finished: the package
    // holds the rows of the stopped run, so its own mark wins over the saved run beside it.
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path());
    let s = saved("run-a", "2026-12-20T10:00:17Z");
    let (_, zip) = run_with_package(dir.path(), "one", &s);
    exported_package(zip.parent().unwrap(), "inspection.zip", &s, true);
    let out = refusal(run(&[zip], 1));
    assert!(out.contains("did not finish"), "{out}");
}

#[test]
fn a_package_beside_a_saved_run_that_did_not_finish_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path());
    let mut s = saved("run-a", "2026-12-20T10:00:17Z");
    s.status = "incomplete";
    let (_, zip) = run_with_package(dir.path(), "one", &s);
    let out = refusal(run(&[zip], 1));
    assert!(
        out.contains("did not finish: the finder of acme-x-right failed"),
        "{out}"
    );
}

#[test]
fn a_package_with_no_start_it_can_read_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path());
    let zip = package_without_a_start(dir.path(), "r1.zip");
    let out = refusal(run(&[zip], 1));
    assert!(out.contains("give the run folder"), "{out}");
}

#[test]
fn three_different_saved_runs_with_the_same_findings_pass() {
    // A finder that finds exactly the planted cases gives the same rows every time: the runs are
    // told apart by their own record, not by their rows.
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path());
    let runs: Vec<PathBuf> = [
        ("run-a", "2026-12-20T10:00:00Z"),
        ("run-b", "2026-12-20T11:00:00Z"),
        ("run-c", "2026-12-20T12:00:00Z"),
    ]
    .iter()
    .map(|(id, at)| run_folder(dir.path(), id, &saved(id, at)))
    .collect();
    let done = run(&runs, 3).unwrap();
    assert!(done.all_pass, "{}", done.text);
    assert!(!done.text.contains("not proven"), "{}", done.text);
}

#[test]
fn a_run_that_stopped_half_way_is_refused_and_one_held_for_decisions_counts() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path());
    let mut stopped = saved("run-b", "2026-12-20T11:00:00Z");
    stopped.status = "incomplete";
    let mut running = saved("run-c", "2026-12-20T12:00:00Z");
    running.status = "running";
    let mut held = saved("run-d", "2026-12-20T13:00:00Z");
    held.status = "incomplete";
    held.held = true;
    let good = run_folder(dir.path(), "a", &saved("run-a", "2026-12-20T10:00:00Z"));
    let out = refusal(run(
        &[good.clone(), run_folder(dir.path(), "b", &stopped)],
        2,
    ));
    assert!(out.contains("did not finish"), "{out}");
    assert!(out.contains("the finder of acme-x-right failed"), "{out}");
    let out = refusal(run(
        &[good.clone(), run_folder(dir.path(), "c", &running)],
        2,
    ));
    assert!(
        out.contains("did not finish") && out.contains("still running"),
        "{out}"
    );
    let done = run(&[good, run_folder(dir.path(), "d", &held)], 2).unwrap();
    assert!(done.all_pass, "{}", done.text);
}

#[test]
fn a_run_made_with_another_rule_library_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path());
    let mut older = saved("run-b", "2026-12-20T11:00:00Z");
    older.corpus = Some("an-older-library".into());
    let mut none = saved("run-c", "2026-12-20T12:00:00Z");
    none.corpus = None;
    let good = run_folder(dir.path(), "a", &saved("run-a", "2026-12-20T10:00:00Z"));
    let out = refusal(run(&[good.clone(), run_folder(dir.path(), "b", &older)], 2));
    assert!(out.contains("an-older-library"), "{out}");
    assert!(out.contains("rule library"), "{out}");
    let out = refusal(run(&[good, run_folder(dir.path(), "c", &none)], 2));
    assert!(out.contains("no rule library"), "{out}");
}

#[test]
fn runs_that_read_different_versions_of_an_app_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path());
    let mut other = saved("run-b", "2026-12-20T11:00:00Z");
    other.commit = "d00d";
    let out = refusal(run(
        &[
            run_folder(dir.path(), "a", &saved("run-a", "2026-12-20T10:00:00Z")),
            run_folder(dir.path(), "b", &other),
        ],
        2,
    ));
    assert!(
        out.contains("acme-x") && out.contains("d00d") && out.contains("c0ffee"),
        "{out}"
    );
}

#[test]
fn a_run_of_another_version_than_this_checkout_builds_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (apps, keys) = fixture(dir.path());
    let runs = [run_folder(
        dir.path(),
        "a",
        &saved("run-a", "2026-12-20T10:00:00Z"),
    )];
    let built: BTreeMap<String, String> = [
        ("acme-x".to_string(), "abc123".to_string()),
        ("acme-x-right".to_string(), "beef".to_string()),
    ]
    .into();
    let out = refusal(compare_built(
        &runs,
        &keys,
        &apps,
        &rule_set(&[]),
        1,
        3,
        &built,
    ));
    assert!(out.contains("abc123") && out.contains("c0ffee"), "{out}");
    let built: BTreeMap<String, String> = [
        ("acme-x".to_string(), "c0ffee".to_string()),
        ("acme-x-right".to_string(), "beef".to_string()),
    ]
    .into();
    let done = compare_built(&runs, &keys, &apps, &rule_set(&[]), 1, 3, &built).unwrap();
    assert!(done.all_pass, "{}", done.text);
}

#[test]
fn a_findings_file_on_its_own_is_named_as_not_proven() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path());
    let one = findings(dir.path(), "one.json", planted_rows());
    let done = run(&[one], 1).unwrap();
    assert!(
        done.text
            .contains("run-1 is a findings file on its own: which run it is, what it read and whether it finished are not proven"),
        "{}",
        done.text
    );
    assert_eq!(done.json["not_proven"].as_array().unwrap().len(), 1);
}

#[test]
fn an_empty_result_or_a_run_of_another_app_does_not_pass() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path());
    // An empty findings file names no repository: it inspected nothing the key knows.
    let empty = findings(dir.path(), "empty.json", json!([]));
    let done = run(&[empty], 1).unwrap();
    assert!(!done.all_pass, "{}", done.text);
    // A run of another app.
    let other = findings(
        dir.path(),
        "other.json",
        json!([{ "repo": "acme/acme-y", "path": "src/a.ts", "line": 1,
                 "rule_id": "ARCH-EXAMPLE-1", "severity": "high", "kind": "defect" }]),
    );
    let done = run(&[other], 1).unwrap();
    assert!(!done.all_pass, "{}", done.text);
    // A saved run of the app with no finding: every planted case is missed.
    let mut s = saved("run-a", "2026-12-20T10:00:00Z");
    s.status = "complete";
    let folder = run_folder(dir.path(), "a", &s);
    let report = folder.join("report.json");
    let mut value: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&report).unwrap()).unwrap();
    value["findings"] = json!([]);
    std::fs::write(&report, value.to_string()).unwrap();
    let done = run(&[folder], 1).unwrap();
    assert!(!done.all_pass, "{}", done.text);
    assert!(done.text.contains("missed:"), "{}", done.text);
}

// ── A run of two inspections (an app and its server, their twins) ───────────────────────────────

fn joined(parts: &[&Path]) -> Result<super::rows::RunInput, ProofError> {
    let whole: Vec<String> = parts.iter().map(|p| p.display().to_string()).collect();
    super::rows::run_from_path(Path::new(&whole.join("+")))
}

fn checked(runs: Vec<super::rows::RunInput>) -> Result<Vec<String>, ProofError> {
    let named: Vec<(String, super::rows::RunInput)> = runs
        .into_iter()
        .enumerate()
        .map(|(i, r)| (format!("run-{}", i + 1), r))
        .collect();
    super::proof::check_runs(&named, &current(), None)
}

#[test]
fn three_runs_of_different_inspections_each_joined_from_two_count() {
    let dir = tempfile::tempdir().unwrap();
    let folders: Vec<PathBuf> = ["a", "b", "c", "d", "e", "f"]
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let id: &'static str = Box::leak(format!("run-{n}").into_boxed_str());
            let at: &'static str = Box::leak(format!("2026-12-20T1{i}:00:00Z").into_boxed_str());
            run_folder(dir.path(), n, &saved(id, at))
        })
        .collect();
    let runs: Vec<_> = folders
        .chunks(2)
        .map(|p| joined(&[&p[0], &p[1]]).unwrap())
        .collect();
    assert_eq!(runs[0].proof.run_id.as_deref(), Some("run-a+run-b"));
    checked(runs).unwrap();
}

#[test]
fn two_runs_that_share_an_inspection_are_one_run() {
    let dir = tempfile::tempdir().unwrap();
    let a = run_folder(dir.path(), "a", &saved("run-a", "2026-12-20T10:00:00Z"));
    let b = run_folder(dir.path(), "b", &saved("run-b", "2026-12-20T11:00:00Z"));
    let c = run_folder(dir.path(), "c", &saved("run-c", "2026-12-20T12:00:00Z"));
    let err = checked(vec![joined(&[&a, &b]).unwrap(), joined(&[&a, &c]).unwrap()])
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("run-2 is run-1 again (the same run id run-a)"),
        "{err}"
    );
}

#[test]
fn a_run_joined_from_one_inspection_twice_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let a = run_folder(dir.path(), "a", &saved("run-a", "2026-12-20T10:00:00Z"));
    let err = joined(&[&a, &a]).unwrap_err().to_string();
    assert!(
        err.contains("two of its parts are one inspection (the same run id run-a)"),
        "{err}"
    );
}

#[test]
fn a_joined_run_is_as_finished_as_its_least_finished_part() {
    let dir = tempfile::tempdir().unwrap();
    let a = run_folder(dir.path(), "a", &saved("run-a", "2026-12-20T10:00:00Z"));
    let mut half = saved("run-b", "2026-12-20T11:00:00Z");
    half.status = "incomplete";
    let b = run_folder(dir.path(), "b", &half);
    let err = checked(vec![joined(&[&a, &b]).unwrap()])
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("cannot be counted: it did not finish: the finder of acme-x-right failed"),
        "{err}"
    );
    // A part held only for the reviewer's decisions finished.
    let mut held = saved("run-c", "2026-12-20T12:00:00Z");
    held.status = "incomplete";
    held.held = true;
    let c = run_folder(dir.path(), "c", &held);
    checked(vec![joined(&[&a, &c]).unwrap()]).unwrap();
}

#[test]
fn a_joined_run_whose_parts_differ_in_rule_library_or_commit_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let a = run_folder(dir.path(), "a", &saved("run-a", "2026-12-20T10:00:00Z"));
    let mut older = saved("run-b", "2026-12-20T11:00:00Z");
    older.corpus = Some("0".repeat(16));
    let b = run_folder(dir.path(), "b", &older);
    let err = joined(&[&a, &b]).unwrap_err().to_string();
    assert!(
        err.contains("its parts were inspected with different rule libraries"),
        "{err}"
    );
    let mut moved = saved("run-c", "2026-12-20T12:00:00Z");
    moved.commit = "decade";
    let c = run_folder(dir.path(), "c", &moved);
    let err = joined(&[&a, &c]).unwrap_err().to_string();
    assert!(
        err.contains("its parts read acme-x at c0ffee and at decade"),
        "{err}"
    );
}
