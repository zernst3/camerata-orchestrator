//! A resumed run carries into its report every pass that did not run, once (#637).
//!
//! A resume runs the whole pipeline again, with stored model replies answering what is stored, so
//! every coverage note and every failed pass is made again by the attempt that writes the report.
//! These tests pin that down for a pass whose gap is found before the interruption (the run stops
//! in the group review, after the scan tools ran) and one whose gap is found only after it (the
//! run stops in the fix stage, before the scan tools run). They also cover a run resumed twice.
//!
//! The gaps are real "did not run" disclosures that do not depend on the machine: semgrep is held
//! off by the test switch in [`super::env`], and `cargo clippy` is withheld because a client
//! engagement does not run the repository's own build without an opt-in.

use std::collections::BTreeSet;

use super::*;

use camerata_server::onboard::ScanReport;

/// The client-facing line for semgrep not having run.
const SEMGREP_LINE: &str =
    "The semgrep static-analysis checks did not fully run in this inspection";
/// The reason each semgrep-backed rule carries.
const TAINT_REASON: &str = "commodity taint pass did not run";
/// The disclosure of the withheld `cargo clippy`.
const CLIPPY_WITHHELD: &str = "cargo clippy was not run";

/// Every pass the export lists as failed or not run, in its order: `summary.failed_passes` of
/// `json/inspection.json`, where a line listed twice shows twice.
fn listed_gaps(export: &Path) -> Vec<String> {
    let json = entries(export)
        .remove("json/inspection.json")
        .expect("the export has json/inspection.json");
    let v: serde_json::Value = serde_json::from_slice(&json).unwrap();
    v["summary"]["failed_passes"]
        .as_array()
        .expect("summary.failed_passes is a list")
        .iter()
        .map(|line| line.as_str().expect("a line of text").to_string())
        .collect()
}

/// The export says that semgrep and `cargo clippy` did not run, and lists no line twice.
pub(super) fn assert_discloses_each_tool_gap_once(export: &Path) {
    let lines = listed_gaps(export);
    for needle in [SEMGREP_LINE, TAINT_REASON, CLIPPY_WITHHELD] {
        assert!(
            lines.iter().any(|l| l.contains(needle)),
            "the export discloses \"{needle}\": {lines:#?}"
        );
    }
    assert_eq!(
        lines.iter().filter(|l| l.starts_with(SEMGREP_LINE)).count(),
        1,
        "semgrep's line once: {lines:#?}"
    );
    let mut seen = BTreeSet::new();
    for line in &lines {
        assert!(seen.insert(line), "listed twice: {line}");
    }
}

/// The report the run `run_id` saved in its folder at the end of its last attempt.
fn saved_report(run_id: &str) -> ScanReport {
    let path = camerata_server::run_store::runs_dir()
        .join(run_id)
        .join("report.json");
    let bytes = std::fs::read(&path)
        .unwrap_or_else(|e| panic!("the run saved its report at {}: {e}", path.display()));
    serde_json::from_slice(&bytes).expect("the saved report reads back")
}

/// How many coverage notes of `report` are semgrep's.
fn semgrep_notes(report: &ScanReport) -> usize {
    report
        .coverage_notes
        .iter()
        .filter(|n| n.tool == "semgrep")
        .count()
}

/// No two coverage notes of `report` say the same thing about the same repo.
fn assert_no_note_twice(report: &ScanReport) {
    let mut seen = BTreeSet::new();
    for n in &report.coverage_notes {
        assert!(
            seen.insert((n.tool.clone(), n.repo.clone(), n.message.clone())),
            "a coverage note twice: {n:?}"
        );
    }
}

/// The uninterrupted run over a fresh copy of the fixture: its export, and that it disclosed the
/// gaps (the resumed exports are compared with it).
async fn baseline(out: &Path) -> PathBuf {
    let repo = tempfile::tempdir().unwrap();
    stage_fixture(repo.path());
    let export = out.join("baseline.zip");
    let healthy = Scripted::new(Outage::default());
    let outcome = run(&healthy, &[repo.path()], &["acme/one"], &export)
        .await
        .expect("the uninterrupted run completes");
    assert!(
        outcome.incomplete_reasons.is_empty(),
        "{:?}",
        outcome.incomplete_reasons
    );
    assert_discloses_each_tool_gap_once(&export);
    export
}

/// A run over a fresh copy of the fixture with `down` failing: refused as incomplete, saved. The
/// repo folder is returned so it outlives the resume.
async fn interrupted(llm: &Scripted, export: &Path) -> (tempfile::TempDir, String) {
    let repo = tempfile::tempdir().unwrap();
    stage_fixture(repo.path());
    let err = run(llm, &[repo.path()], &["acme/one"], export)
        .await
        .expect_err("a client export of a run with a failed part is refused");
    assert_eq!(err.exit_code(), EXIT_INCOMPLETE_RUN);
    assert!(!export.exists(), "no zip is written for a client");
    (repo, the_run_id(&err))
}

/// One gap found before the interruption and one found only after it: the run that stops in the
/// group review ran the scan tools first, so its saved report already holds semgrep's note; the
/// run that stops in the fix stage never reached them, so only its resume finds the gap. Both
/// resumed reports disclose it, once, and equal the uninterrupted run's.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_gap_found_before_or_after_the_interruption_is_in_the_resumed_report() {
    if !typst_available("a_gap_found_before_or_after_the_interruption") {
        return;
    }
    let _env = env();
    let out = tempfile::tempdir().unwrap();
    let baseline_export = baseline(out.path()).await;

    // Before: the group reviewer is down, after the scan tools have run.
    let before_export = out.path().join("before.zip");
    let llm = Scripted::new(Outage {
        group_review: true,
        ..Outage::default()
    });
    let (_repo_before, run_before) = interrupted(&llm, &before_export).await;
    let first = saved_report(&run_before);
    assert!(
        semgrep_notes(&first) >= 1,
        "the attempt that stopped in the group review had found the gap: {:?}",
        first.coverage_notes
    );
    llm.set(Outage::default());
    resume(&llm, &run_before, Some(before_export.clone()))
        .await
        .expect("the resume completes");
    assert_discloses_each_tool_gap_once(&before_export);
    assert_no_note_twice(&saved_report(&run_before));
    assert_same_exports(&before_export, &baseline_export);

    // After: the fix stage is down, before the scan tools run.
    let after_export = out.path().join("after.zip");
    let llm = Scripted::new(Outage {
        fix_stage: true,
        ..Outage::default()
    });
    let (_repo_after, run_after) = interrupted(&llm, &after_export).await;
    let first = saved_report(&run_after);
    assert_eq!(
        semgrep_notes(&first),
        0,
        "the attempt that stopped in the fix stage never ran the scan tools: {:?}",
        first.coverage_notes
    );
    llm.set(Outage::default());
    resume(&llm, &run_after, Some(after_export.clone()))
        .await
        .expect("the resume completes");
    assert_discloses_each_tool_gap_once(&after_export);
    assert_no_note_twice(&saved_report(&run_after));
    assert_same_exports(&after_export, &baseline_export);
}

/// Resumed twice: the first attempt stops in the fix stage, the first resume stops in the group
/// review (after it found the gaps), the second resume completes. The gaps are disclosed once, and
/// the export is the uninterrupted run's.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_run_resumed_twice_discloses_each_gap_once() {
    if !typst_available("a_run_resumed_twice_discloses_each_gap_once") {
        return;
    }
    let _env = env();
    let out = tempfile::tempdir().unwrap();
    let baseline_export = baseline(out.path()).await;

    let export = out.path().join("resumed.zip");
    let llm = Scripted::new(Outage {
        fix_stage: true,
        ..Outage::default()
    });
    let (_repo, run_id) = interrupted(&llm, &export).await;

    llm.set(Outage {
        group_review: true,
        ..Outage::default()
    });
    let err = resume(&llm, &run_id, Some(export.clone()))
        .await
        .expect_err("the first resume stops in the group review");
    assert_eq!(err.exit_code(), EXIT_INCOMPLETE_RUN);
    assert!(!export.exists(), "no zip is written for a client");
    let second = saved_report(&run_id);
    assert!(
        semgrep_notes(&second) >= 1,
        "the first resume found the gap before it stopped: {:?}",
        second.coverage_notes
    );
    assert_no_note_twice(&second);

    llm.set(Outage::default());
    resume(&llm, &run_id, Some(export.clone()))
        .await
        .expect("the second resume completes");
    let record = camerata_server::run_store::read_record(&run_id).unwrap();
    assert_eq!(record.attempt, 3, "three attempts: the run and two resumes");
    let last = saved_report(&run_id);
    assert_eq!(
        semgrep_notes(&last),
        semgrep_notes(&second),
        "the second resume holds the notes the first one found, not twice as many"
    );
    assert_no_note_twice(&last);
    assert_discloses_each_tool_gap_once(&export);
    assert_same_exports(&export, &baseline_export);
}

/// The order that failed in CI (#637): semgrep was not provisioned in the shared tooling folder
/// when the uninterrupted run ran, and another process (a spawned binary of that build) had
/// finished provisioning it by the time the resume ran. The resume then ran semgrep and the
/// uninterrupted run had disclosed it as not run, so the exports differed. Here the resume is
/// handed a tooling folder in which semgrep is installed (checked before the resume starts): the
/// tests' semgrep switch keeps it from running, so both runs disclose the same gap. Without the
/// switch the resume runs the installed semgrep and this test fails as CI did.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn semgrep_provisioned_between_the_runs_does_not_change_what_the_resume_discloses() {
    if !typst_available("semgrep_provisioned_between_the_runs") {
        return;
    }
    let _env = env();
    let out = tempfile::tempdir().unwrap();
    let baseline_export = baseline(out.path()).await;

    let export = out.path().join("resumed.zip");
    let llm = Scripted::new(Outage {
        fix_stage: true,
        ..Outage::default()
    });
    let (_repo, run_id) = interrupted(&llm, &export).await;
    llm.set(Outage::default());

    // A tooling folder in which semgrep is provisioned, as the shared folder was by the time the
    // CI resume ran. Installed here, not by the run: with the switch set the run's own
    // provisioning leaves semgrep out.
    let fakes = camerata_server::pinned_tools::fixtures::FakeTools::new();
    camerata_server::pinned_tools::ensure_semgrep(&fakes.env)
        .await
        .expect("the fakes install semgrep");
    assert!(
        camerata_server::pinned_tools::semgrep_is_installed(&fakes.env),
        "semgrep is installed in the folder the resume is given"
    );
    let sink = Mutex::new(Vec::new());
    let mut seams = seams(&llm, &sink);
    seams.tools = Some(&fakes.env);
    resume_inspect(
        &run_id,
        &[],
        Some(export.clone()),
        None,
        true,
        &store(),
        seams,
    )
    .await
    .expect("the resume completes");
    assert_discloses_each_tool_gap_once(&export);
    assert_same_exports(&export, &baseline_export);
}
