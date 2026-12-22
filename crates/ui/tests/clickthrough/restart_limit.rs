//! #927, clicked through on the whole-app harness: **Start again on this build** takes a new spend
//! limit. The seed saves a cockpit inspection of the seeded project, started on another build
//! under a $5 limit and not finished. The test opens the Inspection screen, reads the field with
//! the saved $5 filled in, types a limit that is not a dollar amount and reads the refusal (nothing
//! is sent), then types $40, clicks **Start again on this build** and checks the request and the
//! new run the server saved under the new limit. Run it with `scripts/clickthrough.sh`.

use camerata_server::run_store::{ModelsRecord, NewRun, RunOrigin, RunStatus, RunStore};

use crate::support::{Screen, Seed, SeededProject, Stack};

/// The Inspection tab, where the seeded project lands.
const INSPECTION: Screen = Screen {
    tab: "Inspection",
    shows: (".onboard-title", "Inspection"),
    boot_reads: &["/api/inspections", "/api/corpus-rules"],
};

/// The commit of the other build the planted inspection was started on.
const OTHER_COMMIT: &str = "1a2b3c4d5e6f00000000000000000000000000ff";

/// The project set up as [`Seed::Inspect`] sets it up (the API backend, a made-up key, the
/// maintainer's own engagement), with a cockpit inspection of its repository, started on another
/// build under a $5 limit, not finished (its process is gone).
fn plant_other_build_inspection(project: &SeededProject) {
    crate::support::ready_to_inspect(project);
    let controls = camerata_server::cost_cap::RunControls::default();
    let mut pin = camerata_server::run_store::engine_pin::EnginePin::for_run(None, &controls);
    pin.build.commit = Some(OTHER_COMMIT.to_string());
    let store = RunStore::create(NewRun {
        project_key: "restart-limit".to_string(),
        repos: vec![("acme/portal".to_string(), project.clone.to_path_buf())],
        models: ModelsRecord::from_picks(None, None, &controls, "api", "parallel"),
        ai_scan_key: camerata_server::scan_cache::AiScanKey::new(
            &camerata_server::ai_audit::resolve_audit_model(None),
            None,
            &[],
        ),
        args: serde_json::json!({
            "repos": ["acme/portal"],
            "rules": [{
                "id": "unchecked-input",
                "directive": "Every input must be checked before it is used.",
            }],
            "mode": "parallel",
            "incremental": false,
            "run_ai_review": true,
            "run_deterministic": false,
            "max_cost_usd": 5.0,
        }),
        estimate_usd: None,
        include_alternatives: false,
        origin: RunOrigin::Cockpit,
        restarted_from: None,
        project_id: Some(project.project.to_string()),
        pin,
        rules: None,
    })
    .expect("the run folder");
    drop(store);
}

/// The planted inspection's id.
fn planted() -> String {
    camerata_server::run_store::list_runs()
        .into_iter()
        .find(|r| r.origin == RunOrigin::Cockpit)
        .expect("the planted inspection")
        .run_id
}

/// Ask `found` again every 40 ms until it answers, for at most 1,500 asks (a minute); then fail
/// naming `what`, with what `explain` says of where things stand.
fn poll<T>(what: &str, found: impl Fn() -> Option<T>, explain: impl Fn() -> String) -> T {
    for _ in 0..1_500 {
        if let Some(it) = found() {
            return it;
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
    panic!("never saw {what}: {}", explain());
}

/// Every saved run, as `id origin status restarted_from max_cost_usd`.
fn saved_runs() -> String {
    camerata_server::run_store::list_runs()
        .into_iter()
        .filter_map(|r| camerata_server::run_store::read_record(&r.run_id).ok())
        .map(|r| {
            format!(
                "{} {:?} {:?} {:?} {}",
                r.run_id, r.origin, r.status, r.restarted_from, r.args["max_cost_usd"]
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

#[test]
#[serial_test::serial(process_env)]
fn start_again_on_this_build_takes_a_new_spend_limit() {
    let stack = Stack::open_app(Seed::variant("base").then(plant_other_build_inspection));
    stack.open_project("Acme Portal", &INSPECTION);
    let old = planted();

    // The row offers Start again, with the saved limit in its field.
    stack.wait_text(".scan-start-again", "Start again on this build");
    assert_eq!(
        stack.js_string("document.querySelector('.scan-start-again-limit').value"),
        "5"
    );

    // A limit that is not a dollar amount is refused under the field; nothing is sent.
    let before = stack.mark();
    stack.type_into(".scan-start-again-limit", "", "abc");
    stack.click(".scan-start-again", "Start again on this build");
    stack.wait_text(
        ".scan-start-again-refusal",
        "is not a positive dollar amount",
    );
    assert!(
        stack
            .requests_since(before)
            .into_iter()
            .all(|r| r.method != "POST"),
        "a refused limit sends nothing"
    );

    // $40 is sent with the restart, and the new run is saved under it.
    let before = stack.mark();
    stack.type_into(".scan-start-again-limit", "", "40");
    stack.click(".scan-start-again", "Start again on this build");
    let restart = poll(
        "the restart request",
        || {
            stack
                .requests_since(before)
                .into_iter()
                .find(|r| r.method == "POST" && r.path().ends_with("/restart"))
        },
        || format!("{:?}", stack.requests_since(before)),
    );
    assert_eq!(
        restart.target,
        format!("/api/inspections/{old}/restart?max_cost_usd=40")
    );
    // The server saves the new run before the job's first model call. A restart the server
    // refused says why on the page, and the test fails with that.
    let new_run = poll(
        "the new run",
        || {
            let page = stack.page_text();
            assert!(
                !page.contains("Cannot start it again now"),
                "the restart was refused: {page}"
            );
            camerata_server::run_store::list_runs()
                .into_iter()
                .map(|r| r.run_id)
                .filter(|id| *id != old)
                .find_map(|id| {
                    camerata_server::run_store::read_record(&id)
                        .ok()
                        .filter(|r| r.restarted_from.as_deref() == Some(old.as_str()))
                })
        },
        || {
            // The job the app polled, as the server answers for it now.
            let job = stack
                .requests_since(before)
                .into_iter()
                .find(|r| r.path().starts_with("/api/onboard/audit/job/"))
                .map(|r| crate::support::get_status(&format!("{}{}", stack.server, r.path())));
            format!(
                "saved runs: {}\njob: {job:?}\npage: {}\nrequests: {:?}",
                saved_runs(),
                stack.page_text().chars().take(1500).collect::<String>(),
                stack.requests_since(before)
            )
        },
    );
    assert_eq!(new_run.args["max_cost_usd"], serde_json::json!(40.0));
    assert_eq!(
        camerata_server::run_store::read_record(&old).unwrap().args["max_cost_usd"],
        serde_json::json!(5.0),
        "the inspection it started from keeps its own limit"
    );
    // The job runs on with the recorded judgments. Count the model calls once it has ended: read
    // while it runs, the meter can hold a turn the harness had not counted yet.
    poll(
        "the new run to end",
        || {
            camerata_server::run_store::read_record(&new_run.run_id)
                .ok()
                .filter(|r| r.status != RunStatus::Running)
        },
        saved_runs,
    );
    stack.assert_no_model_calls();
}
