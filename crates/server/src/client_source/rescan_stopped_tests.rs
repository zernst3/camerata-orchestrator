//! **Stop inspection** pressed during **Rescan changes** when every step is over: the report misses
//! nothing, so it is a finished rescan, and the unit whose fixes it checked hears of it.

use std::time::Duration;

use super::rescan::{rescan_changes, RescanOutcome};
use super::rescan_tests::{first_inspection, rig, RULE};
use super::test_support::REPO;
use crate::inspections::InspectionKind;
use crate::jobs::LatePress;
use crate::test_git::{commit_all, write_file};
use camerata_api_types::uow::{AuditedCommit, FindingsSource, SourceFinding, UowSource};

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_stop_that_held_nothing_back_leaves_a_finished_rescan_with_the_units_evidence() {
    let rig = rig();
    let (state, project) = (&rig.fx.state, &rig.fx.project_id);
    let base = first_inspection(&rig).await;
    let found =
        |f: &&crate::onboard::Finding| f.path == "src/stable.ts" && f.rule_id.ends_with(RULE);
    let found = base.report.findings.iter().find(found).unwrap();
    let source = FindingsSource {
        inspection_id: base.id.clone(),
        audited: vec![AuditedCommit {
            repo: REPO.to_string(),
            sha: base.sha_for(REPO).map(str::to_string),
        }],
        rule_ids: vec![found.rule_id.clone()],
        findings: vec![SourceFinding {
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
        }],
        ..FindingsSource::default()
    };
    let unit = state
        .uow
        .create_native(Some(REPO.to_string()), Some(project.clone()));
    let unit = unit.unwrap().story_id;
    state
        .uow
        .set_source(&unit, Some(UowSource::Findings(source)));

    // The fix, and its check that is stopped once every step is over.
    let fixed = "export function stableTotal(order: Order): number {\n  return order.total;\n}\n";
    write_file(&rig.fx.checkout, "src/stable.ts", fixed);
    commit_all(&rig.fx.checkout, "mend it");
    let press = LatePress::of(&state.jobs);
    let outcome = rescan_changes(state, project, REPO).await.expect("allowed");
    let RescanOutcome::Started { job_id, .. } = outcome else {
        panic!("expected a job, got {outcome:?}");
    };
    let over = async {
        while state.jobs.get(&job_id).unwrap().status != "done" {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    let over = tokio::time::timeout(Duration::from_secs(60), over).await;
    let status = state.jobs.get(&job_id).unwrap().status;
    over.unwrap_or_else(|_| panic!("a stop that held nothing back leaves the job {status}"));
    drop(press);

    let latest = state.inspections.latest(project).unwrap();
    assert!(matches!(latest.kind, InspectionKind::DeltaRetest { .. }));
    assert!(latest.report.incomplete_reasons().is_empty());
    let retests = state.uow.get(&unit).unwrap().retests;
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
