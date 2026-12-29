//! **Rescan changes** that did not run straight to its end: stopped when every step was over,
//! stopped in a call of the model and finished with **Run what remains**, or cut off by a crash and
//! finished after a restart. It is a finished rescan, and the unit whose fixes it checked hears of it.

use std::time::Duration;

use super::rescan::{rescan_changes, RescanOutcome};
use super::rescan_judgment_tests::{latest, package_says, WAYS};
use super::rescan_one_story_tests::{
    agent, mocks, said_of_the_ways, select_with_the_agent, EVERYTHING, OUTSIDE,
};
use super::rescan_tests::{first_inspection, inspect_in_full, rig, wait_for_job, Rig, RULE};
use super::test_support::REPO;
use crate::ai_audit::agent_finder::run::with_agent_override;
use crate::inspections::{InspectionEntry, InspectionKind};
use crate::jobs::{LatePress, Stopped};
use crate::test_git::{commit_all, write_file};
use crate::AppState;
use camerata_api_types::uow::{AuditedCommit, FindingsSource, SourceFinding, UowSource};

/// A unit made of the finding `found` of the inspection `base`.
pub(super) fn a_unit_of(
    rig: &Rig,
    base: &InspectionEntry,
    found: &crate::onboard::Finding,
) -> String {
    a_unit_of_all(rig, base, &[found])
}

/// A unit made of these findings, all of one rule.
pub(super) fn a_unit_of_all(
    rig: &Rig,
    base: &InspectionEntry,
    all: &[&crate::onboard::Finding],
) -> String {
    let (state, project) = (&rig.fx.state, &rig.fx.project_id);
    let source = FindingsSource {
        inspection_id: base.id.clone(),
        audited: vec![AuditedCommit {
            repo: REPO.to_string(),
            sha: base.sha_for(REPO).map(str::to_string),
        }],
        rule_ids: vec![all[0].rule_id.clone()],
        findings: all
            .iter()
            .map(|found| SourceFinding {
                key: found.site_key.clone(),
                fingerprint: camerata_api_types::fingerprint::fingerprint(
                    &found.rule_id,
                    &found.snippet,
                ),
                repo: REPO.to_string(),
                path: found.path.clone(),
                line: found.line,
                rule_id: found.rule_id.clone(),
                severity: found.severity.clone(),
                snippet: found.snippet.clone(),
                merged_into: None,
            })
            .collect(),
        ..FindingsSource::default()
    };
    let unit = state
        .uow
        .create_native(Some(REPO.to_string()), Some(project.clone()));
    let unit = unit.unwrap().story_id;
    state
        .uow
        .set_source(&unit, Some(UowSource::Findings(source)));
    unit
}

/// The first inspection, a unit made of its finding in `src/stable.ts`, and the committed fix.
/// Gives the inspection and the unit.
async fn a_unit_with_its_fix(rig: &Rig) -> (InspectionEntry, String) {
    let base = first_inspection(rig).await;
    let found =
        |f: &&crate::onboard::Finding| f.path == "src/stable.ts" && f.rule_id.ends_with(RULE);
    let found = base.report.findings.iter().find(found).unwrap();
    let unit = a_unit_of(rig, &base, found);

    let fixed = "export function stableTotal(order: Order): number {\n  return order.total;\n}\n";
    write_file(&rig.fx.checkout, "src/stable.ts", fixed);
    commit_all(&rig.fx.checkout, "mend it");
    (base, unit)
}

async fn rescan(state: &AppState, project: &str) -> String {
    let outcome = rescan_changes(state, project, REPO).await.expect("allowed");
    let RescanOutcome::Started { job_id, .. } = outcome else {
        panic!("expected a job, got {outcome:?}");
    };
    job_id
}

async fn until(what: &str, is_so: impl Fn() -> bool) {
    for _ in 0..1_200 {
        if is_so() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("not reached: {what}");
}

/// Until nothing works on the run in the folder `run` any more.
async fn until_free(run: &std::path::Path) {
    use crate::run_store::{liveness_of, Liveness};
    until("the run is let go", || liveness_of(run) != Liveness::Live).await;
}

/// The folder of the run whose record knows that it is a rescan of this rig's code.
fn run_of_the_rescan(rig: &Rig) -> std::path::PathBuf {
    let runs = std::fs::read_dir(crate::run_store::runs_dir()).unwrap();
    let of_rescan = |dir: &std::path::PathBuf| {
        let record = crate::run_store::read_record_in(dir);
        // Other tests leave runs there too.
        let is_ours = |dir: &String| std::path::Path::new(dir).starts_with(&rig.fx.root);
        record.is_ok_and(|r| r.rescan.is_some() && r.repos.iter().any(|repo| is_ours(&repo.dir)))
    };
    let run = runs.map(|entry| entry.unwrap().path()).find(of_rescan);
    run.expect("the record of the run knows the rescan")
}

/// Press **Run what remains** and wait for the end: how the job ended, and what it said.
async fn run_what_remains(state: &AppState, run_id: &str) -> (String, String) {
    let answer = crate::run_resume_start(
        axum::extract::State(state.clone()),
        axum::extract::Path(run_id.to_string()),
        axum::extract::Query(crate::ResumeQuery::default()),
    );
    let answer = crate::cockpit_resume_tests::body_json(answer.await).await;
    let job_id = answer["job_id"].as_str().expect("a job").to_string();
    let job = crate::cockpit_resume_tests::finished(state, &job_id).await;
    (job.status, job.message.unwrap_or_default())
}

/// The latest inspection is the finished rescan of `base`, `unit` has its result, and there is
/// nothing left to rescan.
async fn assert_the_unit_heard_of_it(
    state: &AppState,
    project: &str,
    base: &InspectionEntry,
    unit: &str,
) {
    let latest = state.inspections.latest(project).unwrap();
    let InspectionKind::DeltaRetest {
        base_inspection_id,
        from_sha,
        to_sha,
    } = &latest.kind
    else {
        panic!("a rescan is saved as one, not as {:?}", latest.kind);
    };
    assert_eq!(*base_inspection_id, base.id);
    assert_eq!(Some(from_sha.as_str()), base.sha_for(REPO));
    assert_eq!(Some(to_sha.as_str()), latest.sha_for(REPO));
    assert!(latest.report.incomplete_reasons().is_empty());
    let retests = state.uow.get(unit).unwrap().retests;
    assert_eq!(retests.len(), 1, "the unit hears of its check");
    assert_eq!(retests[0].inspection_id, latest.id);
    assert_eq!(retests[0].resolved.len(), 1);
    assert_eq!(
        state.get_last_scan(project).unwrap().run_id,
        latest.report.run_id
    );
    let again = rescan_changes(state, project, REPO).await.expect("allowed");
    assert!(matches!(again, RescanOutcome::NothingChanged), "{again:?}");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_stop_that_held_nothing_back_leaves_a_finished_rescan_with_the_units_evidence() {
    let rig = rig();
    let (base, unit) = a_unit_with_its_fix(&rig).await;
    let (state, project) = (&rig.fx.state, &rig.fx.project_id);
    let press = LatePress::of(&state.jobs);
    let job_id = rescan(state, project).await;
    let over = async {
        while state.jobs.get(&job_id).unwrap().status != "done" {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    let over = tokio::time::timeout(Duration::from_secs(60), over).await;
    let status = state.jobs.get(&job_id).unwrap().status;
    over.unwrap_or_else(|_| panic!("a stop that held nothing back leaves the job {status}"));
    drop(press);
    assert_the_unit_heard_of_it(state, project, &base, &unit).await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_rescan_stopped_in_a_model_call_and_finished_by_run_what_remains_reaches_the_unit() {
    let rig = rig();
    let (base, unit) = a_unit_with_its_fix(&rig).await;
    let (state, project) = (&rig.fx.state, &rig.fx.project_id);
    rig.hang(true);
    let job_id = rescan(state, project).await;
    rig.until_a_call_hangs().await;
    assert!(matches!(state.jobs.cancel(&job_id), Stopped::Yes));
    // The run hears of the stop before the call gets its answer.
    tokio::time::sleep(Duration::from_secs(2)).await;
    rig.hang(false);
    until("the stopped rescan is saved", || {
        state.inspections.list(project).len() == 2
    })
    .await;
    assert_eq!(state.jobs.get(&job_id).unwrap().status, "cancelled");
    assert!(state.uow.get(&unit).unwrap().retests.is_empty());
    let stopped = state.inspections.list(project);
    let stopped = stopped.iter().find(|e| e.id != base.id).unwrap();
    assert!(!stopped.report.incomplete_reasons().is_empty());
    let run_id = stopped.report.run_id.clone().unwrap();
    until_free(&crate::run_store::runs_dir().join(&run_id)).await;

    // The resume holds no claim on the working copy, so it looks whether something changes it.
    let busy = state.source_ops.try_begin(project, REPO).unwrap();
    let (status, why) = run_what_remains(state, &run_id).await;
    assert_eq!(status, "failed");
    assert!(why.contains("are being changed right now"), "{why}");
    drop(busy);

    let (status, why) = run_what_remains(state, &run_id).await;
    assert_eq!(status, "done", "{why}");
    assert_the_unit_heard_of_it(state, project, &base, &unit).await;
}

/// The app went away in the middle of a rescan, so no inspection was saved for it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_rescan_cut_off_by_a_crash_and_finished_after_a_restart_reaches_the_unit() {
    let rig = rig();
    let (base, unit) = a_unit_with_its_fix(&rig).await;
    let project = &rig.fx.project_id;
    rig.hang(true);
    let app = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let (state, of) = (rig.fx.state.clone(), project.clone());
    let started = app.spawn(async move { rescan(&state, &of).await });
    started.await.unwrap();
    rig.until_a_call_hangs().await;
    app.shutdown_background();
    rig.hang(false);

    let run = run_of_the_rescan(&rig);
    until_free(&run).await;
    let state = rig.fx.restarted();
    assert_eq!(state.inspections.list(project).len(), 1);
    let run_id = run.file_name().unwrap().to_string_lossy().into_owned();
    let (status, why) = run_what_remains(&state, &run_id).await;
    assert_eq!(status, "done", "{why}");
    assert_the_unit_heard_of_it(&state, project, &base, &unit).await;
}

/// 14 tests go one way and 6 another, and an inspection lists at most ten places of each. A commit
/// only deletes some of them, places that are not listed among them. The rescan runs straight
/// through or, when `is_cut_off`, fails after its first stage and is finished with **Run what
/// remains**. Gives the record of the ways, the rows about them and what the package says.
async fn after_files_were_deleted(is_cut_off: bool) -> (serde_json::Value, Vec<String>, String) {
    let rig = rig();
    let (state, dir) = (&rig.fx.state, &rig.fx.checkout);
    let file = |way: &str, n: usize| format!("src/{way}{n:02}.test.ts");
    for (way, name, n) in [(OUTSIDE, "outside", 14), (EVERYTHING, "everything", 6)] {
        for i in 1..=n {
            write_file(dir, &file(name, i), &mocks(&[way]));
        }
    }
    commit_all(dir, "tests with mocks");
    select_with_the_agent(&rig, &[WAYS]);
    with_agent_override(agent(), inspect_in_full(&rig)).await;
    let before = latest(&rig);
    let record = |report: &crate::onboard::ScanReport| {
        let mut all = report.conventions.iter();
        all.find(|c| c.repo == REPO && c.rule_id == WAYS)
            .unwrap()
            .clone()
    };
    let listed = serde_json::to_string(&record(&before).options).unwrap();
    let is_listed = |path: &String| listed.contains(path.as_str());
    let of_the_code = (1..=14).map(|n| file("outside", n));
    let unlisted: Vec<String> = of_the_code.filter(|path| !is_listed(path)).collect();
    assert_eq!(unlisted.len(), 4, "{listed}");
    for path in unlisted.iter().chain([&file("everything", 1)]) {
        std::fs::remove_file(dir.join(path)).unwrap();
    }
    commit_all(dir, "delete");

    if is_cut_off {
        let fail = camerata_test_env::EnvGuard::set("CAMERATA_TEST_FAIL_JOB_AFTER_STAGE_ONE", "1");
        let job_id = with_agent_override(agent(), rescan(state, &rig.fx.project_id)).await;
        assert_eq!(wait_for_job(&rig.fx, &job_id).await, "failed");
        drop(fail);
        assert_eq!(state.inspections.list(&rig.fx.project_id).len(), 1);
        let run = run_of_the_rescan(&rig);
        until_free(&run).await;
        let run_id = run.file_name().unwrap().to_string_lossy().into_owned();
        let (status, why) = with_agent_override(agent(), run_what_remains(state, &run_id)).await;
        assert_eq!(status, "done", "{why}");
    } else {
        let job_id = with_agent_override(agent(), rescan(state, &rig.fx.project_id)).await;
        assert_eq!(wait_for_job(&rig.fx, &job_id).await, "done");
    }
    let after = latest(&rig);
    assert_ne!(after.run_id, before.run_id);
    let rows = said_of_the_ways(&after).into_iter();
    let rows = rows.map(|(path, said)| format!("{path}: {said}")).collect();
    let said = package_says(&after, WAYS).await;
    (serde_json::to_value(record(&after)).unwrap(), rows, said)
}

/// Nobody counted the ways again, so no number of the earlier inspection is told as today's. The run
/// folder has to say that files are gone: no changed file does.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_rescan_of_deleted_files_tells_the_same_when_run_what_remains_finished_it() {
    let straight = after_files_were_deleted(false).await;
    assert_eq!(straight.0["counted_earlier"], true, "{:#}", straight.0);
    assert!(!straight.2.contains("14 of"), "{}", straight.2);
    assert_eq!(after_files_were_deleted(true).await, straight);
}
