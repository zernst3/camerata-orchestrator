//! The rerun tests hold semgrep off whatever the tooling folder holds (#848).
//!
//! Every run in this file passes `tools: None`, so it reads the tooling folder `CAMERATA_TOOLING_DIR`
//! names, or the shared per-user one. Another test, another process or a developer's own install
//! can put semgrep there, and then whether semgrep runs depends on what ran before. The test switch
//! in [`super::env`] keeps the real "did not run" disclosure path in every order. This test puts
//! semgrep in the folder FIRST (the order CI may use) and proves the switch holds.

use super::*;

/// The note's text a run held off by the switch gives for semgrep.
const HELD_OFF: &str = "CAMERATA_DISABLE_SEMGREP";

/// The coverage notes of the report the run `run_id` saved, as `(tool, message)`.
fn coverage_notes(run_id: &str) -> Vec<(String, String)> {
    let path = runs_dir()
        .join(run_id)
        .join(camerata_server::run_store::REPORT_FILE);
    let report: camerata_server::onboard::ScanReport =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    report
        .coverage_notes
        .into_iter()
        .map(|n| (n.tool, n.message))
        .collect()
}

/// Semgrep is installed in the tooling folder before the saved run and the rerun: neither runs it,
/// both disclose it as held off, and the rerun still passes with zero model calls.
#[test]
#[serial_test::serial(process_env)]
fn a_rerun_holds_semgrep_off_when_the_tooling_folder_already_has_it() {
    on_a_big_stack(async {
        if !typst_available("a_rerun_holds_semgrep_off_when_the_tooling_folder_already_has_it") {
            return;
        }
        let tooling = tempfile::tempdir().unwrap();
        let _tooling = camerata_test_env::EnvGuard::set("CAMERATA_TOOLING_DIR", tooling.path());
        let _offline = camerata_test_env::EnvGuard::set("CAMERATA_OFFLINE", "1");
        camerata_server::pinned_tools::fixtures::seed_fakes_under_the_real_pins(tooling.path())
            .await;
        let semgrep = camerata_server::pinned_tools::semgrep_bin(tooling.path());
        assert!(
            semgrep.is_file(),
            "semgrep is in the tooling folder first: {}",
            semgrep.display()
        );
        // Seeding checks the install, which starts semgrep: every start after this is a run's.
        let seeded = camerata_server::pinned_tools::fixtures::FakeTools::runs_of(&semgrep);

        let saved = saved_run_with_a_bookkeeping_defect().await;
        let first = coverage_notes(&saved.run_id);
        assert!(
            first
                .iter()
                .any(|(tool, message)| tool == "semgrep" && message.contains(HELD_OFF)),
            "the saved run discloses semgrep as held off: {first:#?}"
        );

        let done = rerun(&saved).await;
        let outcome = done
            .result
            .expect("the rerun passes with semgrep in the tooling folder");
        assert!(
            outcome.incomplete_reasons.is_empty(),
            "{:?}",
            outcome.incomplete_reasons
        );
        assert_eq!(done.model_calls, 0, "the scripted model was never asked");
        assert_eq!(done.agent_calls, 0, "the scripted agent was never asked");
        let again = coverage_notes(&saved.run_id);
        assert!(
            again
                .iter()
                .any(|(tool, message)| tool == "semgrep" && message.contains(HELD_OFF)),
            "the rerun discloses semgrep as held off: {again:#?}"
        );
        assert_eq!(
            camerata_server::pinned_tools::fixtures::FakeTools::runs_of(&semgrep),
            seeded,
            "neither the saved run nor the rerun started semgrep"
        );
    })
}
