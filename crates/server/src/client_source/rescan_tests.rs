//! "Rescan changes": only what changed since the inspected commit is sent to the model, the
//! findings for the rest carry forward, and the result is recorded as a delta retest.
//!
//! The model is a fake `claude` on PATH that logs every prompt it is given and answers with a
//! canned result, so the tests can assert exactly which file bodies reached it.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use camerata_test_env::EnvGuard;
use tempfile::TempDir;

use super::rescan::{rescan_changes, RescanOutcome};
use super::test_support::{fixture, install_fake_claude, Fx, REPO};
use crate::inspections::InspectionKind;
use crate::test_git::{commit_all, git, write_file};
use crate::{start_audit_job, AuditJobOptions, AuditReq};

pub(super) const STABLE_MARKER: &str = "UNIQUE-STABLE-BODY-7731";
const CHANGED_MARKER_OLD: &str = "UNIQUE-CHANGED-BODY-OLD-4402";
const CHANGED_MARKER_NEW: &str = "UNIQUE-CHANGED-BODY-NEW-9158";
pub(super) const RULE: &str = "ARCH-CURRENCY-CONSISTENCY-1";

/// The line the fake model flags in the stable file. The marker is NOT on it: later passes show
/// the model a finding's own line, and the marker must reach the model only if the whole file
/// body does.
const STABLE_FINDING_CODE: &str = "const base = order.subtotal + order.shippingCents;";

fn stable_ts() -> String {
    format!(
        "export function stableTotal(order: Order): number {{\n  {STABLE_FINDING_CODE}\n  return base;\n}}\n// {STABLE_MARKER}\n"
    )
}

fn changed_ts(marker: &str) -> String {
    format!(
        "export function changedTotal(order: Order): number {{\n  const tag = \"{marker}\";\n  return order.subtotal * 2;\n}}\n"
    )
}

pub(super) struct Rig {
    pub(super) fx: Fx,
    tools: TempDir,
    _guards: Vec<EnvGuard>,
}

impl Rig {
    pub(super) fn prompts(&self) -> String {
        std::fs::read_to_string(self.tools.path().join("prompts.log")).unwrap_or_default()
    }

    /// Make the fake model answer `answer` to every prompt that holds `trigger`, and nothing to
    /// the others.
    pub(super) fn answer(&self, trigger: &str, answer: &serde_json::Value) {
        let no_fix = serde_json::json!({ "fixes": [] });
        install_fake_claude(self.tools.path(), trigger, answer, &no_fix);
    }

    /// Let every call of the model wait from now on, or let go of those: they fail, and the next ones
    /// are answered.
    pub(super) fn hang(&self, on: bool) {
        let flag = |name: &str| self.tools.path().join(name);
        if on {
            let _ = std::fs::remove_file(flag("hanging"));
            std::fs::write(flag("hang"), "").unwrap();
        } else {
            std::fs::remove_file(flag("hang")).unwrap();
        }
    }

    /// Until a call of the model waits.
    pub(super) async fn until_a_call_hangs(&self) {
        for _ in 0..1_200 {
            if self.tools.path().join("hanging").exists() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("no call of the model came");
    }

    pub(super) fn forget_prompts(&self) {
        let _ = std::fs::remove_file(self.tools.path().join("prompts.log"));
    }
}

/// The fake model for these tests: whenever a prompt contains the STABLE file's body it "finds"
/// a violation in it.
fn install_model(dir: &Path) {
    let finding = serde_json::json!({
        "findings": [{
            "path": "src/stable.ts",
            "line": 2,
            "severity": "high",
            "rule": RULE,
            "title": "currency mixed with a shipping amount",
            "code": STABLE_FINDING_CODE,
            "detail": "the shipping amount is in another currency",
        }],
        "proposed_rules": [], "needs_files": []
    });
    // The fix-specific pass: a plain-prose fix for finding 0 that passes the self-check.
    let fix = serde_json::json!({
        "fixes": [{ "index": 0, "fix": "Convert the shipping amount into the order's currency before adding it to the subtotal." }]
    });
    install_fake_claude(dir, STABLE_MARKER, &finding, &fix);
}

/// A project of one repo with two TypeScript files committed, the rule selected, and a fake
/// `claude` on PATH. The first (full) inspection has NOT run yet.
pub(super) fn rig() -> Rig {
    let tools = TempDir::new().unwrap();
    install_model(tools.path());
    let path = format!(
        "{}:{}",
        tools.path().display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let guards = vec![
        EnvGuard::set("PATH", path),
        EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1"),
        EnvGuard::set(crate::scan_tools::DISABLE_SEMGREP_ENV_VAR, "1"),
    ];
    let fx = fixture();
    write_file(&fx.checkout, "package.json", "{\"private\":true}\n");
    write_file(&fx.checkout, "src/stable.ts", &stable_ts());
    write_file(
        &fx.checkout,
        "src/changed.ts",
        &changed_ts(CHANGED_MARKER_OLD),
    );
    commit_all(&fx.checkout, "typescript sources");
    fx.state
        .projects
        .update(&fx.project_id, |p| {
            // The fake `claude` plays the engine's scan passes; a new project runs the agent finder.
            p.review.finder = camerata_api_types::project::ProjectFinder::Engine;
            p.ruleset.selections.push(crate::project::RuleSelection {
                rule_id: RULE.to_string(),
                chosen_option: None,
                repos: Vec::new(),
                ..Default::default()
            });
        })
        .unwrap();
    Rig {
        fx,
        tools,
        _guards: guards,
    }
}

/// The scan the project's settings describe, built by the same code the delta uses so the two
/// share a rule fingerprint.
async fn scan_request(fx: &Fx) -> AuditReq {
    let project = fx.state.projects.get(&fx.project_id).unwrap();
    super::rescan::project_scan_request(&project, &project.repos)
        .await
        .unwrap()
}

/// Wait for a job to finish; returns its final status.
pub(super) async fn wait_for_job(fx: &Fx, job_id: &str) -> String {
    for _ in 0..1_200 {
        if let Some(job) = fx.state.jobs.get(job_id) {
            if job.status != "running" {
                return job.status;
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("job {job_id} did not finish");
}

/// Run a full inspection through the same job path the scan button uses.
pub(super) async fn inspect_in_full(rig: &Rig) -> crate::inspections::InspectionEntry {
    let job = start_audit_job(
        &rig.fx.state,
        scan_request(&rig.fx).await,
        AuditJobOptions {
            project_id: Some(rig.fx.project_id.clone()),
            ..AuditJobOptions::default()
        },
    )
    .await;
    assert_eq!(wait_for_job(&rig.fx, &job).await, "done");
    let latest = rig.fx.state.inspections.latest(&rig.fx.project_id);
    latest.expect("the inspection is recorded")
}

/// The first inspection, with what the fake model finds in it.
pub(super) async fn first_inspection(rig: &Rig) -> crate::inspections::InspectionEntry {
    let entry = inspect_in_full(rig).await;
    assert!(entry.sha_for(REPO).is_some());
    assert!(
        entry
            .report
            .findings
            .iter()
            .any(|f| f.path == "src/stable.ts" && f.rule_id.ends_with(RULE)),
        "the fake model found a violation in the stable file: {:?}",
        entry.report.findings
    );
    entry
}

/// Change `src/changed.ts` and commit it, then run the delta. Returns the finished job id.
async fn change_and_rescan(rig: &Rig) -> String {
    write_file(
        &rig.fx.checkout,
        "src/changed.ts",
        &changed_ts(CHANGED_MARKER_NEW),
    );
    commit_all(&rig.fx.checkout, "edit the changed file");
    rig.forget_prompts();
    let outcome = rescan_changes(&rig.fx.state, &rig.fx.project_id, REPO)
        .await
        .expect("the delta starts");
    let RescanOutcome::Started { job_id, .. } = outcome else {
        panic!("expected a job, got {outcome:?}");
    };
    assert_eq!(wait_for_job(&rig.fx, &job_id).await, "done");
    job_id
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn rescan_changes_audits_only_files_changed_since_inspected_sha() {
    let rig = rig();
    first_inspection(&rig).await;
    assert!(
        rig.prompts().contains(STABLE_MARKER),
        "the full scan read every file"
    );

    change_and_rescan(&rig).await;

    let prompts = rig.prompts();
    assert!(
        prompts.contains(CHANGED_MARKER_NEW),
        "the changed file's body reached the model"
    );
    assert!(
        !prompts.contains(STABLE_MARKER),
        "the unchanged file's body must NOT be sent again: {}",
        prompts
            .lines()
            .filter(|l| l.contains("stable"))
            .take(5)
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert!(!prompts.contains(CHANGED_MARKER_OLD));
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn rescan_changes_carries_forward_ai_findings_for_unchanged_files_with_line_numbers() {
    let rig = rig();
    let base = first_inspection(&rig).await;
    let before = base
        .report
        .findings
        .iter()
        .find(|f| f.path == "src/stable.ts" && f.rule_id.ends_with(RULE))
        .cloned()
        .unwrap();

    change_and_rescan(&rig).await;

    let latest = rig.fx.state.inspections.latest(&rig.fx.project_id).unwrap();
    let carried: Vec<_> = latest
        .report
        .findings
        .iter()
        .filter(|f| f.path == "src/stable.ts" && f.rule_id.ends_with(RULE))
        .collect();
    assert_eq!(
        carried.len(),
        1,
        "carried once, not duplicated: {carried:?}"
    );
    assert_eq!(carried[0].line, before.line, "line numbers intact");
    assert_eq!(carried[0].snippet, before.snippet);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn rescan_changes_writes_delta_retest_entry_with_from_and_to_sha() {
    let rig = rig();
    let base = first_inspection(&rig).await;
    let from = base.sha_for(REPO).unwrap().to_string();

    change_and_rescan(&rig).await;

    let entries = rig.fx.state.inspections.list(&rig.fx.project_id);
    assert_eq!(entries.len(), 2);
    let to = git(&rig.fx.checkout, &["rev-parse", "HEAD"]);
    assert_ne!(from, to);
    assert_eq!(
        entries[0].kind,
        InspectionKind::DeltaRetest {
            base_inspection_id: base.id.clone(),
            from_sha: from,
            to_sha: to.clone(),
        }
    );
    assert_eq!(
        entries[0].sha_for(REPO),
        Some(to.as_str()),
        "the new entry covers HEAD"
    );
    assert_eq!(entries[1].kind, InspectionKind::Full, "the base is kept");
    // The review screen's current scan is the delta's result.
    assert_eq!(
        rig.fx
            .state
            .get_last_scan(&rig.fx.project_id)
            .unwrap()
            .provenance
            .audited_refs[0]
            .sha
            .as_deref(),
        Some(to.as_str())
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn rescan_changes_falls_back_to_full_when_rules_changed() {
    let rig = rig();
    first_inspection(&rig).await;
    // The rule selection changes after the inspection: carried findings would reflect the old
    // rules, so the engine must audit EVERYTHING again.
    rig.fx
        .state
        .projects
        .update(&rig.fx.project_id, |p| {
            p.ruleset.selections.push(crate::project::RuleSelection {
                rule_id: "ARCH-EXACT-DECIMALS-1".to_string(),
                chosen_option: None,
                repos: Vec::new(),
                ..Default::default()
            });
        })
        .unwrap();

    change_and_rescan(&rig).await;

    let prompts = rig.prompts();
    assert!(prompts.contains(CHANGED_MARKER_NEW));
    let message = rig
        .fx
        .state
        .inspections
        .latest(&rig.fx.project_id)
        .and_then(|e| e.report.message);
    assert!(
        prompts.contains(STABLE_MARKER),
        "a changed rule set means a full re-scan, so the stable file is audited again; \
         report message: {message:?}"
    );
    let latest = rig.fx.state.inspections.latest(&rig.fx.project_id).unwrap();
    assert!(
        latest
            .report
            .message
            .as_deref()
            .unwrap_or_default()
            .contains("rule selection changed"),
        "{:?}",
        latest.report.message
    );
}

/// Carried findings answered a question put to a particular model. If the model is different now,
/// the delta must not hand the old model's answers back as if they were current.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn rescan_changes_falls_back_to_full_when_the_model_changed() {
    let rig = rig();
    first_inspection(&rig).await;
    // The project's audit step now runs on a different model.
    rig.fx
        .state
        .projects
        .set_step_model(
            &rig.fx.project_id,
            crate::project::StepKind::Audit,
            "claude-opus-5".to_string(),
        )
        .expect("the project exists");

    change_and_rescan(&rig).await;

    let prompts = rig.prompts();
    assert!(prompts.contains(CHANGED_MARKER_NEW));
    assert!(
        prompts.contains(STABLE_MARKER),
        "a changed model means a full re-scan, so the stable file is audited again"
    );
    let latest = rig.fx.state.inspections.latest(&rig.fx.project_id).unwrap();
    assert!(
        latest
            .report
            .message
            .as_deref()
            .unwrap_or_default()
            .contains("model, prompt or rule wording changed"),
        "{:?}",
        latest.report.message
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn rescan_changes_nothing_changed_returns_without_a_job() {
    let rig = rig();
    first_inspection(&rig).await;
    let jobs_before = rig
        .fx
        .state
        .jobs
        .has_running_for_project(&rig.fx.project_id);
    assert!(!jobs_before);
    // Another window may show the rescan's job: it must not read as an inspection that was lost.
    let said = Arc::new(Mutex::new(Vec::new()));
    let hook = {
        let said = said.clone();
        Arc::new(move |_: &str, job: &crate::jobs::JobState| {
            said.lock().unwrap().push(job.message.clone());
        })
    };
    let _hook = rig.fx.state.jobs.on_end_for_tests(hook);

    let outcome = rescan_changes(&rig.fx.state, &rig.fx.project_id, REPO)
        .await
        .expect("allowed");

    assert!(
        matches!(outcome, RescanOutcome::NothingChanged),
        "{outcome:?}"
    );
    assert_eq!(
        rig.fx.state.inspections.list(&rig.fx.project_id).len(),
        1,
        "no new entry"
    );
    let nothing_changed = camerata_api_types::rescan::NOTHING_CHANGED;
    assert_eq!(*said.lock().unwrap(), [Some(nothing_changed.to_string())]);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn rescan_changes_counts_uncommitted_edits_as_changes() {
    let rig = rig();
    first_inspection(&rig).await;
    write_file(
        &rig.fx.checkout,
        "src/changed.ts",
        &changed_ts(CHANGED_MARKER_NEW),
    );
    rig.forget_prompts();

    let outcome = rescan_changes(&rig.fx.state, &rig.fx.project_id, REPO)
        .await
        .expect("allowed");

    let RescanOutcome::Started {
        job_id,
        changed_files,
        ..
    } = outcome
    else {
        panic!("a dirty tree is a change");
    };
    assert_eq!(changed_files, 1);
    assert_eq!(wait_for_job(&rig.fx, &job_id).await, "done");
    assert!(rig.prompts().contains(CHANGED_MARKER_NEW));
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn rescan_changes_warns_when_inspection_was_dirty() {
    let rig = rig();
    // An inspection whose tree had uncommitted changes when it ran.
    let sha = git(&rig.fx.checkout, &["rev-parse", "HEAD"]);
    let mut report = super::test_support::report_at(REPO, &sha);
    report.provenance.audited_refs[0].dirty = true;
    report.provenance.audit_model = Some("test-model".to_string());
    rig.fx
        .state
        .set_last_scan(rig.fx.project_id.clone(), report);
    write_file(
        &rig.fx.checkout,
        "src/changed.ts",
        &changed_ts(CHANGED_MARKER_NEW),
    );
    commit_all(&rig.fx.checkout, "edit");

    let outcome = rescan_changes(&rig.fx.state, &rig.fx.project_id, REPO)
        .await
        .expect("allowed");

    let RescanOutcome::Started { job_id, notes, .. } = outcome else {
        panic!("expected a job");
    };
    assert!(
        notes
            .iter()
            .any(|n| n.contains("uncommitted changes") && n.contains("full re-inspection")),
        "{notes:?}"
    );
    assert_eq!(wait_for_job(&rig.fx, &job_id).await, "done");
    let latest = rig.fx.state.inspections.latest(&rig.fx.project_id).unwrap();
    assert!(latest
        .report
        .message
        .as_deref()
        .unwrap_or_default()
        .contains("uncommitted"));
}

#[tokio::test]
async fn rescan_changes_refuses_on_deleted_source() {
    use super::delete::{delete_source, DeleteOutcome, DeleteRequest};
    let fx = fixture();
    fx.inspect_at(&fx.head);
    let deleted = delete_source(
        &fx.state,
        &fx.project_id,
        REPO,
        &DeleteRequest {
            confirm: REPO.to_string(),
            include_uncommitted: false,
        },
    )
    .await;
    assert!(matches!(deleted, Ok(DeleteOutcome::Done { .. })));

    let refused = rescan_changes(&fx.state, &fx.project_id, REPO)
        .await
        .unwrap_err();

    assert_eq!(refused.code, "source_deleted");
    assert!(
        refused.message.starts_with("Source deleted on "),
        "{}",
        refused.message
    );
    assert!(refused.message.contains("Re-fetch source to rescan"));
}

#[tokio::test]
async fn rescan_changes_refuses_when_there_is_no_inspection() {
    let fx = fixture();
    let refused = rescan_changes(&fx.state, &fx.project_id, REPO)
        .await
        .unwrap_err();
    assert_eq!(refused.code, "no_inspection");
    assert!(refused.message.contains("run a scan instead"));
}

#[tokio::test]
async fn rescan_changes_refuses_when_inspected_commit_unreachable() {
    let fx = fixture();
    fx.inspect_at(&"1".repeat(40));
    let refused = rescan_changes(&fx.state, &fx.project_id, REPO)
        .await
        .unwrap_err();
    assert_eq!(refused.code, "inspected_commit_unreachable");
    assert!(refused.message.contains("full re-inspection"));
}

#[tokio::test]
async fn rescan_changes_refuses_while_a_scan_runs_or_when_another_repo_is_unavailable() {
    let fx = fixture();
    fx.inspect_at(&fx.head);
    let job = fx.state.jobs.create("audit", Some(fx.project_id.clone()));
    let busy = rescan_changes(&fx.state, &fx.project_id, REPO)
        .await
        .unwrap_err();
    assert_eq!(busy.code, "scan_in_progress");
    fx.state
        .jobs
        .finish(&job, crate::onboard::ScanReport::gated(&[REPO.to_string()]));

    // An inspection that covered a second repo whose clone is gone cannot be re-run.
    let mut report = super::test_support::report_at(REPO, &fx.head);
    report.provenance.audited_refs.push(
        super::test_support::report_at("acme/lib", &"2".repeat(40))
            .provenance
            .audited_refs[0]
            .clone(),
    );
    fx.state.set_last_scan(fx.project_id.clone(), report);
    let missing = rescan_changes(&fx.state, &fx.project_id, REPO)
        .await
        .unwrap_err();
    assert_eq!(missing.code, "source_not_present");
    assert!(missing.message.contains("acme/lib"));
}

/// The synthetic prior must agree with `partition`: an unchanged file is unchanged, a changed
/// or renamed file is changed, a deleted file's finding is not carried.
#[test]
fn synthetic_prior_fingerprints_equal_partition_fingerprints() {
    use crate::scan_cache::{partition, ScanManifest, MANIFEST_VERSION};
    use std::collections::HashSet;

    let current: Vec<(String, String)> = vec![
        ("keep.rs".into(), "same body".into()),
        ("edited.rs".into(), "new body".into()),
        ("new_name.rs".into(), "renamed body".into()),
    ];
    // Git said: edited.rs changed; old_name.rs -> new_name.rs; gone.rs deleted.
    let changed: HashSet<String> = ["edited.rs", "old_name.rs", "new_name.rs", "gone.rs"]
        .into_iter()
        .map(String::from)
        .collect();
    let mut report = super::test_support::report_at(REPO, &"a".repeat(40));
    for path in ["keep.rs", "edited.rs", "old_name.rs", "gone.rs"] {
        report.findings.push(crate::onboard::Finding {
            repo: REPO.to_string(),
            path: path.to_string(),
            rule_id: "AI-STANCE".to_string(),
            ..crate::onboard::Finding::default()
        });
    }
    // A floor finding on an unchanged file is recomputed, never carried.
    report.findings.push(crate::onboard::Finding {
        repo: REPO.to_string(),
        path: "keep.rs".to_string(),
        rule_id: "SEC-NO-HARDCODED-SECRETS-1".to_string(),
        ..crate::onboard::Finding::default()
    });
    report.ledger.record_rule(
        "",
        "SEC-NO-HARDCODED-SECRETS-1".to_string(),
        crate::scan_ledger::RuleTier::Deterministic,
        true,
        None,
        3,
        1,
    );
    let entry = crate::inspections::InspectionEntry::from_report(
        "p",
        report,
        crate::inspections::InspectionKind::Full,
    );

    let delta = super::rescan::repo_delta(REPO, &current, &changed, &entry);
    let mut prior = ScanManifest {
        version: MANIFEST_VERSION,
        ..ScanManifest::default()
    };
    prior.files.insert(REPO.to_string(), delta.unchanged);
    prior.findings = delta.carried;

    let part = partition(Some(&prior), REPO, &current);

    let changed_paths: HashSet<&str> = part.changed.iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(
        changed_paths,
        HashSet::from(["edited.rs", "new_name.rs"]),
        "exactly the files git reported as changed (that still exist) are re-audited"
    );
    assert_eq!(part.unchanged_count, 1);
    let carried: Vec<(&str, &str)> = part
        .carried
        .iter()
        .map(|f| (f.path.as_str(), f.rule_id.as_str()))
        .collect();
    assert_eq!(
        carried,
        [("keep.rs", "AI-STANCE")],
        "only the unchanged file's AI finding carries; changed, renamed-from and deleted files' \
         findings drop, and the floor finding is recomputed instead"
    );
}

/// H12: the delta carries a finding the MODEL produced even when it sits under a rule id the
/// deterministic floor owns. The ledger holds that id as a deterministic rule (whichever tier ran
/// first), so judging by the ledger dropped the model's finding from the delta; the finding's own
/// recorded producer decides, and the floor's findings are still recomputed, never carried.
#[test]
fn an_ai_finding_under_a_floor_rule_id_survives_the_delta() {
    use crate::onboard::{Finding, PRODUCED_TIER_CAPTURE};
    use std::collections::HashSet;

    const FLOOR_RULE: &str = "SEC-NO-HARDCODED-SECRETS-1";
    let current: Vec<(String, String)> = vec![
        ("model.rs".into(), "body".into()),
        ("floor.rs".into(), "body".into()),
        ("legacy.rs".into(), "body".into()),
    ];
    let changed: HashSet<String> = HashSet::new();
    let mut report = super::test_support::report_at(REPO, &"a".repeat(40));
    let finding = |path: &str, producer: Option<&str>| {
        let mut f = Finding {
            repo: REPO.to_string(),
            path: path.to_string(),
            rule_id: FLOOR_RULE.to_string(),
            ..Finding::default()
        };
        if let Some(p) = producer {
            f.captures
                .insert(PRODUCED_TIER_CAPTURE.to_string(), p.to_string());
        }
        f
    };
    report.findings.push(finding("model.rs", Some("semantic")));
    report
        .findings
        .push(finding("floor.rs", Some("deterministic")));
    // Saved before the producer was recorded: judged by the ledger tier, as before.
    report.findings.push(finding("legacy.rs", None));
    report.ledger.record_rule(
        "",
        FLOOR_RULE.to_string(),
        crate::scan_ledger::RuleTier::Deterministic,
        true,
        None,
        3,
        3,
    );
    let entry = crate::inspections::InspectionEntry::from_report(
        "p",
        report,
        crate::inspections::InspectionKind::Full,
    );

    let delta = super::rescan::repo_delta(REPO, &current, &changed, &entry);
    let carried: Vec<&str> = delta.carried.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(carried, ["model.rs"], "{carried:?}");
}

/// A check's row that took in the reviewer's words about the same lines is made again by the check
/// alone, so the reviewer's row is carried on beside it: else "Rescan changes" would turn the
/// reviewer's critical into the check's medium in code nobody touched. An inspection that did not
/// save that row has the file read again. A row that took in only a linter's costs no reading.
#[test]
fn a_reviewers_row_that_a_check_took_in_is_carried_or_its_file_is_read_again() {
    use crate::ai_audit::agent_finder::reply::FINDER_END_LINE_CAPTURE;
    use crate::onboard::evidence_check::MODEL_WRITTEN_CAPTURE;
    use crate::onboard::{Finding, PRODUCED_TIER_CAPTURE};
    use std::collections::HashSet;

    const LINE: &str = "cursor.execute(sql + city)";
    let text: String = (1..=20)
        .map(|n| {
            if n == 17 {
                format!("    {LINE}\n")
            } else {
                "    pass\n".to_string()
            }
        })
        .collect();
    let current: Vec<(String, String)> = ["joined.py", "alone.py", "edited.py"]
        .map(|path| (path.to_string(), text.clone()))
        .to_vec();
    let check = |path: &str| {
        let mut f = Finding {
            repo: REPO.to_string(),
            path: path.to_string(),
            line: 17,
            rule_id: "SEC-NO-RAW-SQL-CONCAT-1".to_string(),
            severity: "medium".to_string(),
            snippet: LINE.to_string(),
            ..Finding::default()
        };
        f.captures.insert(
            PRODUCED_TIER_CAPTURE.to_string(),
            "deterministic".to_string(),
        );
        f
    };
    let mut reviewers = check("joined.py");
    reviewers.line = 10;
    reviewers.severity = "critical".to_string();
    reviewers.snippet = "pass".to_string();
    reviewers.confidence = Some("high".to_string());
    for (key, value) in [
        (PRODUCED_TIER_CAPTURE, "semantic"),
        (MODEL_WRITTEN_CAPTURE, "1"),
        (FINDER_END_LINE_CAPTURE, "19"),
    ] {
        reviewers
            .captures
            .insert(key.to_string(), value.to_string());
    }
    let tools = crate::review_tree::ToolMap::builtin();
    let rows = vec![check("joined.py"), reviewers, check("alone.py")];
    let before = crate::scan_ledger::BeforeCollapse::of(&rows);
    let collapse = crate::review_tree::collapse_identical_in(rows, &tools, &current);
    let saved = before.joined(&collapse);
    let mut rows = collapse.rows;
    assert_eq!(rows.len(), 2, "the pair is one row: {rows:#?}");
    let joined = rows.iter().find(|f| f.path == "joined.py").unwrap();
    assert_eq!(joined.severity, "critical");
    // The other row took in what a linter says of the same line.
    let alone = rows.iter_mut().find(|f| f.path == "alone.py").unwrap();
    alone.flagged_by.push(crate::review_tree::FlaggedBy {
        rule_id: "S608".to_string(),
        tool: Some("ruff".to_string()),
        site_key: "k".to_string(),
        path: "alone.py".to_string(),
        line: 17,
    });
    let mut report = super::test_support::report_at(REPO, &"a".repeat(40));
    report.findings = rows;
    let mut entry = crate::inspections::InspectionEntry::from_report(
        "p",
        report,
        crate::inspections::InspectionKind::Full,
    );

    let changed = HashSet::from(["edited.py".to_string()]);
    let delta = super::rescan::repo_delta(REPO, &current, &changed, &entry);
    let unchanged: Vec<&str> = delta.unchanged.keys().map(String::as_str).collect();
    assert_eq!(unchanged, ["alone.py"]);
    assert_eq!(delta.changed, 1, "only what git named counts as changed");
    assert_eq!(delta.read_again, 1);

    // The inspection saved the reviewer's row: nothing is read again, and the two rows make the
    // same one again.
    entry.report.ledger.record_joined(saved);
    let delta = super::rescan::repo_delta(REPO, &current, &changed, &entry);
    let unchanged: Vec<&str> = delta.unchanged.keys().map(String::as_str).collect();
    assert_eq!(unchanged, ["alone.py", "joined.py"]);
    assert_eq!(delta.read_again, 0);
    let mut again = delta.carried;
    assert_eq!(again.len(), 1, "{again:#?}");
    again.push(check("joined.py"));
    let again = crate::review_tree::collapse_identical_in(again, &tools, &current).rows;
    assert_eq!(again.len(), 1, "{again:#?}");
    assert_eq!(again[0].severity, "critical");

    // The rule counted one problem of the reviewer's. Its saved row shows it, and what the check's
    // row says of the rule does not hide that. Without the saved row nobody can tell.
    const SQL: &str = "SEC-NO-RAW-SQL-CONCAT-1";
    let mut report = entry.report;
    report.provenance.audited_rule_ids = vec![SQL.to_string()];
    let semantic = crate::scan_ledger::RuleTier::Semantic;
    report
        .ledger
        .record_rule(REPO, SQL, semantic, true, None, 3, 1);
    let is_open = |report: &crate::onboard::ScanReport| {
        let judgment = &super::rescan::earlier_judgments(REPO, report)[SQL];
        judgment.carried.as_ref().is_some_and(|c| c.open.is_some())
    };
    assert!(!is_open(&report));
    for f in &mut report.findings {
        for by in f.flagged_by.iter_mut().filter(|by| by.tool.is_none()) {
            by.site_key = "not saved".to_string();
        }
    }
    assert!(is_open(&report));
}

/// A rescan from before the earlier counts came along counted the changed files only. Its records
/// are not taken for the repository's.
#[test]
fn counts_of_a_part_of_the_files_are_not_used() {
    use crate::scan_ledger::IncrementalCarry;
    let mut report = super::test_support::report_at(REPO, &"a".repeat(40));
    report
        .conventions
        .push(camerata_api_types::audit::RuleConvention {
            repo: REPO.to_string(),
            rule_id: RULE.to_string(),
            places_recorded: true,
            ..Default::default()
        });
    let counts = |report: &_| super::rescan::earlier_conventions(REPO, report).map(|all| all.len());
    assert_eq!(counts(&report), Some(1), "a full inspection");
    for (conventions_carried, used) in [(true, Some(1)), (false, None)] {
        report.ledger.record_incremental(IncrementalCarry {
            changed: 1,
            carried_files: 1,
            conventions_carried,
            ..IncrementalCarry::default()
        });
        assert_eq!(counts(&report), used);
    }
}

/// Item 9, round 3 ruling: the delta rescan no longer refuses a file over the limit that Excluded
/// by agreement does not name; it is a warning at the start, and the rescan goes ahead.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn rescan_changes_does_not_refuse_a_file_over_the_limit() {
    let rig = rig();
    first_inspection(&rig).await;
    write_file(
        &rig.fx.checkout,
        "seeds/big.js",
        &"x".repeat(crate::onboard::files::MAX_FILE_BYTES + 1),
    );
    write_file(
        &rig.fx.checkout,
        "src/changed.ts",
        &changed_ts(CHANGED_MARKER_NEW),
    );
    commit_all(&rig.fx.checkout, "edit and add a big file");
    let outcome = rescan_changes(&rig.fx.state, &rig.fx.project_id, REPO).await;
    let text = format!("{outcome:?}");
    assert!(outcome.is_ok(), "{text}");
    // The file warning is in the notes, as on the scan route.
    let Ok(RescanOutcome::Started { notes, .. }) = outcome else {
        panic!("expected a started rescan: {text}");
    };
    let notes = notes.join("\n");
    assert!(
        notes.contains("app/seeds/big.js") && notes.contains("will not be read for the inspection"),
        "{notes}"
    );
}

// ── Item 4 (gap closed): the preview linters' results honor Excluded by agreement ───────────

/// A stub `ruff`, served as Camerata's pinned ruff (#587: never one from PATH), that reports one
/// problem in `seeds/q.py` and one in `src/a.py`. The returned fixture must outlive the test.
fn install_stub_ruff(rig: &mut Rig) -> crate::pinned_tools::fixtures::FakeTools {
    let json = r#"[{"code":"S608","message":"Possible SQL injection","filename":"seeds/q.py","location":{"row":1,"column":1}},{"code":"S608","message":"Possible SQL injection","filename":"src/a.py","location":{"row":1,"column":1}}]"#;
    let tools = crate::pinned_tools::fixtures::FakeTools::with_tool_script(
        crate::pinned_tools::Artifact::Ruff,
        &format!("#!/bin/sh\ncat <<'EOF'\n{json}\nEOF\nexit 1\n"),
    );
    rig.fx.state = rig.fx.state.clone().with_tool_env(tools.env.clone());
    write_file(&rig.fx.checkout, "src/a.py", "q = 1\n");
    write_file(&rig.fx.checkout, "seeds/q.py", "q = 1\n");
    commit_all(&rig.fx.checkout, "python files");
    rig.fx
        .state
        .projects
        .update(&rig.fx.project_id, |p| {
            p.ruleset.selections.push(crate::project::RuleSelection {
                rule_id: "SEC-NO-RAW-SQL-CONCAT-1".to_string(),
                chosen_option: None,
                repos: Vec::new(),
                ..Default::default()
            });
        })
        .unwrap();
    tools
}

fn preview_paths(findings: &[crate::onboard::Finding]) -> Vec<String> {
    let mut paths: Vec<String> = findings
        .iter()
        .filter(|f| f.preview_tool.as_deref() == Some("ruff"))
        .map(|f| f.path.clone())
        .collect();
    paths.sort();
    paths
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_job_path_drops_a_linter_result_in_an_excluded_file() {
    let mut rig = rig();
    let _ruff = install_stub_ruff(&mut rig);
    let entry = first_inspection(&rig).await;
    assert_eq!(
        preview_paths(&entry.report.findings),
        ["seeds/q.py", "src/a.py"],
        "control: the stub linter reports both when nothing is excluded"
    );
    rig.fx
        .state
        .projects
        .set_scan_exclusions(&rig.fx.project_id, &["app/seeds/**".to_string()])
        .unwrap();
    let entry = first_inspection(&rig).await;
    assert_eq!(preview_paths(&entry.report.findings), ["src/a.py"]);
}

/// #587, the PO's ruling: the changed-file list comes from gitoxide, and when it cannot be made
/// (here: a damaged index, so the uncommitted changes cannot be listed) the delta becomes a full
/// rescan of that repository and says so in the run's record. Never a partial rescan.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_diff_that_cannot_be_made_rescans_the_repository_in_full_and_says_so() {
    if std::process::Command::new("git")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!(
            "SKIPPED a_diff_that_cannot_be_made_rescans_the_repository_in_full_and_says_so: it \
             needs a system git to build its fixture, and none is installed"
        );
        return;
    }
    let rig = rig();
    let sha = git(&rig.fx.checkout, &["rev-parse", "HEAD"]);
    let mut report = super::test_support::report_at(REPO, &sha);
    report.provenance.audit_model = Some("test-model".to_string());
    rig.fx
        .state
        .set_last_scan(rig.fx.project_id.clone(), report);
    write_file(
        &rig.fx.checkout,
        "src/changed.ts",
        &changed_ts(CHANGED_MARKER_NEW),
    );
    commit_all(&rig.fx.checkout, "edit");
    std::fs::write(
        rig.fx.checkout.join(".git").join("index"),
        b"DIRC acme damaged",
    )
    .unwrap();
    let every_file = crate::onboard::read_local_repo_files(
        &rig.fx.checkout,
        &crate::onboard::scope::RepoScope::none(),
    )
    .unwrap()
    .files
    .len();
    assert!(every_file > 1);

    let outcome = rescan_changes(&rig.fx.state, &rig.fx.project_id, REPO)
        .await
        .expect("allowed");

    let RescanOutcome::Started {
        job_id,
        notes,
        changed_files,
        ..
    } = outcome
    else {
        panic!("expected a job");
    };
    assert!(
        notes.iter().any(|n| n.contains("rescanned in full")),
        "the fallback is said: {notes:?}"
    );
    assert_eq!(
        changed_files, every_file,
        "every file is rescanned, none carried"
    );
    assert_eq!(wait_for_job(&rig.fx, &job_id).await, "done");
    let latest = rig.fx.state.inspections.latest(&rig.fx.project_id).unwrap();
    assert!(
        latest
            .report
            .message
            .as_deref()
            .unwrap_or_default()
            .contains("rescanned in full"),
        "the run's record says so: {:?}",
        latest.report.message
    );
}

/// #816: a rescan on a rule library that did not load in full refuses before it claims the
/// repository or reads a file, so a refused start changes nothing: no job, no claim left behind,
/// and the project's inspection is the one it had. Without the check first, a changed file
/// started a job that failed at its own start.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn rescan_changes_refuses_a_short_rule_library_and_changes_nothing() {
    let fx = fixture();
    fx.inspect_at(&fx.head);
    write_file(&fx.checkout, "src/main.rs", "fn main() {}\n");
    commit_all(&fx.checkout, "edit main");
    let library = TempDir::new().unwrap();
    let broken = library.path().join("principles");
    std::fs::create_dir_all(broken.join("made-up")).unwrap();
    std::fs::write(
        broken.join("made-up/made-up-raised-1.toml"),
        "id = \"MADE-UP-RAISED-1\"\ntitle = \"T\nenforcement = \"prose\"\n",
    )
    .unwrap();
    let _env = EnvGuard::set("CAMERATA_CORPUS_PATH", &broken);
    let before = fx.state.inspections.latest(&fx.project_id).unwrap().id;

    let refused = rescan_changes(&fx.state, &fx.project_id, REPO)
        .await
        .unwrap_err();

    assert_eq!(refused.code, "rule_library_not_loaded");
    assert!(
        refused
            .message
            .starts_with("Not started: the rule library could not be fully loaded. "),
        "{}",
        refused.message
    );
    assert!(refused.message.contains("made-up-raised-1.toml"));
    // The refusal names the file for the app's Show, in the body the route sends.
    let file = broken
        .join("made-up/made-up-raised-1.toml")
        .display()
        .to_string();
    assert_eq!(
        refused.rule_file.as_ref().map(|f| f.path.clone()),
        Some(file.clone())
    );
    assert_eq!(refused.body()["rule_file"]["path"], file);
    assert!(
        !fx.state.jobs.has_running_for_project(&fx.project_id),
        "no job was started"
    );
    assert!(
        fx.state
            .source_ops
            .try_begin(&fx.project_id, REPO)
            .is_some(),
        "no claim on the repository was left"
    );
    assert_eq!(
        fx.state.inspections.latest(&fx.project_id).unwrap().id,
        before,
        "the project's inspection is unchanged"
    );
}

/// "Rescan changes" works out what changed before it has a job, and that takes a while. It counts
/// as the project's inspection from the start: a Start pressed meanwhile makes no second one.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn rescan_changes_and_a_start_at_the_same_moment_make_one_inspection() {
    let rig = rig();
    first_inspection(&rig).await;
    write_file(
        &rig.fx.checkout,
        "src/changed.ts",
        &changed_ts(CHANGED_MARKER_NEW),
    );
    commit_all(&rig.fx.checkout, "edit the changed file");
    let request = scan_request(&rig.fx).await;
    let mut rescan = Box::pin(rescan_changes(&rig.fx.state, &rig.fx.project_id, REPO));
    assert!(futures::poll!(&mut rescan).is_pending());

    let start = tower::ServiceExt::oneshot(
        crate::router(rig.fx.state.clone()),
        axum::http::Request::post(format!(
            "/api/onboard/audit/start?project_id={}",
            rig.fx.project_id
        ))
        .header("content-type", "application/json")
        .body(axum::body::Body::from(
            serde_json::to_string(&request).unwrap(),
        ))
        .unwrap(),
    );
    assert_eq!(start.await.unwrap().status(), 409);
    let RescanOutcome::Started { job_id, .. } = rescan.await.expect("the rescan starts") else {
        panic!("expected a job");
    };
    assert_eq!(wait_for_job(&rig.fx, &job_id).await, "done");
}
