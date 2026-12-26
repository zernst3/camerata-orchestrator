//! #198: the live scan view's deterministic panel shows true tool states. A tool that checked
//! nothing (it did not run, it failed or it found no file it could check) is `not_checked` with
//! the run record's own reason, never a finished tool with zero findings; a zero is shown only
//! for a tool that checked something and found nothing.

use crate::dep_audit::{dep_audit_progress, show_dep_audit_progress, DepAuditProgress};
use crate::jobs::{det_status, JobStore};
use crate::onboard::CoverageNote;

fn note(message: &str) -> CoverageNote {
    CoverageNote {
        tool_failed: false,
        repo: Some("acme/api".to_string()),
        tool: "osv-scanner".to_string(),
        message: message.to_string(),
    }
}

/// Every outcome of one repository's dependency audit, as the panel shows it.
#[test]
fn a_dependency_audit_that_checked_nothing_is_never_zero_findings() {
    let timed_out = note("dependency audit (osv-scanner) timed out after 60 s for acme/api");
    let no_lockfiles = note("acme/api: osv-scanner found no lockfiles to audit");
    let partial = note(&format!(
        "{} in acme/api: package.json has no lockfile",
        crate::dep_audit::MANIFESTS_UNAUDITED
    ));

    // It did not run: not checked, in the note's words, whatever else it returned.
    assert_eq!(
        dep_audit_progress(0, Some(&timed_out), 0),
        DepAuditProgress::NotChecked(timed_out.message.clone())
    );
    // It ran and found no dependency file to check.
    assert!(crate::dep_audit::note_means_scanned(&no_lockfiles));
    assert_eq!(
        dep_audit_progress(0, Some(&no_lockfiles), 0),
        DepAuditProgress::NotChecked(no_lockfiles.message.clone())
    );
    // Nothing was given to it and nothing was said.
    assert_eq!(
        dep_audit_progress(0, None, 0),
        DepAuditProgress::NotChecked(
            "no dependency file was given to the dependency audit".to_string()
        )
    );
    // It checked files and found nothing: a true zero.
    assert_eq!(dep_audit_progress(0, None, 3), DepAuditProgress::Checked(0));
    assert_eq!(
        dep_audit_progress(0, Some(&partial), 3),
        DepAuditProgress::Checked(0),
        "a partial audit that checked files keeps its count"
    );
    // It found something: that is a result.
    assert_eq!(dep_audit_progress(4, None, 3), DepAuditProgress::Checked(4));
}

/// The job store keeps the state the panel polls: `not_checked` with its reason, counted once
/// toward the tools that ended, and in the JSON the app reads.
#[test]
fn the_job_store_keeps_a_not_checked_tool_with_its_reason() {
    let jobs = JobStore::new();
    let id = jobs.create("scan", None);
    jobs.declare_tools(&id, &["floor", "dep-audit"]);
    jobs.det_tool_running(&id, "floor");
    jobs.det_tool_done(&id, "floor", 0);
    jobs.det_tool_running(&id, "dep-audit");
    show_dep_audit_progress(
        &jobs,
        &id,
        "dep-audit",
        &DepAuditProgress::NotChecked("osv-scanner found no lockfiles to audit".to_string()),
    );
    // A second report of the same end does not count it twice.
    jobs.det_tool_not_checked(&id, "dep-audit", "osv-scanner found no lockfiles to audit");

    let progress = jobs.det_progress(&id).unwrap();
    assert_eq!((progress.done, progress.total), (2, 2));
    let dep = &progress.tools[1];
    assert_eq!(dep.status, det_status::NOT_CHECKED);
    assert_eq!(
        dep.reason.as_deref(),
        Some("osv-scanner found no lockfiles to audit")
    );
    let wire = serde_json::to_value(jobs.get(&id).unwrap()).unwrap();
    let tools = &wire["deterministic"]["tools"];
    assert_eq!(tools[1]["status"], "not_checked");
    assert_eq!(
        tools[1]["reason"],
        "osv-scanner found no lockfiles to audit"
    );
    assert!(
        tools[0].get("reason").is_none(),
        "a tool that checked something carries no reason: {tools}"
    );
}

/// A declared tool whose step is over without it having started ends too: it never reads as one
/// that still waits, and the tools that ended or belong to a later step keep their state.
#[test]
fn a_declared_tool_that_never_started_does_not_wait_forever() {
    let jobs = JobStore::new();
    let id = jobs.create("scan", None);
    jobs.declare_tools(&id, &["floor", "clippy", "semgrep", "dep-audit"]);
    jobs.det_tool_done(&id, "floor", 2);
    jobs.det_tool_running(&id, "semgrep");
    jobs.settle_unstarted_tools(&id, crate::jobs::NEVER_STARTED, |tool| tool != "dep-audit");

    let progress = jobs.det_progress(&id).unwrap();
    let states: Vec<(&str, &str)> = progress
        .tools
        .iter()
        .map(|t| (t.tool.as_str(), t.status.as_str()))
        .collect();
    assert_eq!(
        states,
        vec![
            ("floor", det_status::DONE),
            ("clippy", det_status::NOT_CHECKED),
            ("semgrep", det_status::RUNNING),
            ("dep-audit", det_status::STARTING),
        ]
    );
    assert_eq!(
        progress.tools[1].reason.as_deref(),
        Some(crate::jobs::NEVER_STARTED)
    );
}

/// The whole app path: an inspection started from the app on a repository with no dependency
/// file. Its dependency audit checks nothing, and the job's panel says so; before the fix it read
/// "done, 0 findings", the same as a clean audit.
#[test]
#[serial_test::serial(process_env)]
fn an_app_inspection_shows_its_dependency_audit_as_not_checked() {
    crate::cockpit_stop_resume_tests::on_runtime_workers(async {
        let rig = crate::cockpit_stop_resume_tests::rig();
        let mut req = crate::cockpit_stop_resume_tests::request(None);
        req.run_ai_review = false;
        req.run_deterministic = true;
        let job_id =
            crate::start_audit_job(&rig.state, req, crate::AuditJobOptions::default()).await;
        let job = crate::cockpit_resume_tests::finished(&rig.state, &job_id).await;
        assert_eq!(job.status, "done", "{:?}", job.message);
        let dep = job
            .deterministic
            .tools
            .iter()
            .find(|t| t.tool == "dep-audit")
            .unwrap_or_else(|| panic!("the dependency audit has a row: {:?}", job.deterministic));
        assert_eq!(
            dep.status,
            det_status::NOT_CHECKED,
            "a dependency audit that checked nothing is not zero findings: {dep:?}"
        );
        assert!(
            dep.reason.as_deref().is_some_and(|r| !r.is_empty()),
            "it says why: {dep:?}"
        );
        let floor = job
            .deterministic
            .tools
            .iter()
            .find(|t| t.tool == "floor")
            .expect("the floor has a row");
        assert_eq!(
            floor.status,
            det_status::DONE,
            "the floor checked the files"
        );
        assert!(
            job.deterministic
                .tools
                .iter()
                .all(|t| t.status == det_status::DONE || t.status == det_status::NOT_CHECKED),
            "no check of a finished run still waits: {:?}",
            job.deterministic
        );
    });
}
