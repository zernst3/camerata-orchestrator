//! Another server answers on the address, on a data folder with the same project ids. Nothing the
//! person does in this window reaches that folder, and nothing of it is shown as this window's.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use dioxus::prelude::*;
use serde_json::json;
use wiremock::matchers::{method, path, path_regex};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use super::*;
use crate::click_harness::Mounted;
use crate::server_line::LINE;
use camerata_api_types::{DATA_FOLDER_HEADER, NO_DATA_FOLDER};

const REFUSAL: &str = "Another data folder.";

thread_local! {
    static WINDOW: AppFolder = AppFolder::default();
}

/// The folder of the window a test mounts. Each test has a thread of its own.
fn window() -> AppFolder {
    WINDOW.with(AppFolder::clone)
}

/// The window was opened on the folder `ours`.
async fn opened_on_ours() {
    let own = MockServer::start().await;
    let health = ResponseTemplate::new(200).insert_header(DATA_FOLDER_HEADER, "ours");
    Mock::given(path("/api/health"))
        .respond_with(health)
        .mount(&own)
        .await;
    window().learn(&own.uri()).await.unwrap();
}

/// The server of the other folder: it refuses what names `ours` and answers the rest with `served`.
fn of_another_folder(
    served: serde_json::Value,
) -> impl Fn(&Request) -> ResponseTemplate + Send + Sync {
    move |request| {
        if request.headers.contains_key(DATA_FOLDER_HEADER) {
            let refusal = json!({ "ok": false, "code": OTHER_DATA_FOLDER, "message": REFUSAL });
            return ResponseTemplate::new(409).set_body_json(refusal);
        }
        ResponseTemplate::new(200).set_body_json(served.clone())
    }
}

/// The other folder's Projects list, and that server's answers to everything the list can do.
async fn other_server() -> MockServer {
    let server = MockServer::start().await;
    let project = json!({
        "id": "proj-1", "name": "Acme", "repos": ["me/api"], "onboarded": ["me/api"],
    });
    let scan = json!({
        "repos": ["me/api"], "files_scanned": 1, "findings": [], "proposed_rules": [],
        "gated": false,
    });
    Mock::given(method("GET"))
        .and(path("/api/projects"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([project])))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/draft"))
        .respond_with(of_another_folder(json!({ "scan": scan })))
        .mount(&server)
        .await;
    // Another window opened the project there: this alone says nothing about whose folder it is.
    Mock::given(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "ok": true })))
        .mount(&server)
        .await;
    Mock::given(path_regex("^/api/projects/proj-1"))
        .respond_with(of_another_folder(json!({ "ok": true })))
        .mount(&server)
        .await;
    server
}

fn projects() -> Element {
    let toasts = use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let screen = use_context_provider(|| Signal::new(CockpitScreen::Projects));
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    use_context_provider(window);
    rsx! {
        for toast in toasts.read().iter() {
            p { "{toast.message}" }
        }
        match screen() {
            CockpitScreen::Projects => rsx! { ProjectsHome {} },
            CockpitScreen::InProject => rsx! { p { "The project is open" } },
        }
    }
}

async fn projects_list() -> Mounted {
    let mut screen = Mounted::mount_app(projects);
    screen.until("the list", |html| html.contains("Acme")).await;
    screen
}

/// The requests that change something, as `METHOD path` with the folder they name.
async fn changes(server: &MockServer) -> Vec<(String, Option<String>)> {
    let requests = server.received_requests().await.unwrap_or_default();
    let named = |r: &Request| {
        let id = r.headers.get(DATA_FOLDER_HEADER)?;
        id.to_str().ok().map(str::to_string)
    };
    requests
        .iter()
        .filter(|r| r.method.as_str() != "GET")
        .map(|r| (format!("{} {}", r.method, r.url.path()), named(r)))
        .collect()
}

/// Until `server` was asked for `what`.
async fn asked_for(screen: &mut Mounted, server: &MockServer, what: &str) {
    let start = std::time::Instant::now();
    loop {
        let asked = changes(server).await;
        if asked.iter().any(|(it, _)| it == what) {
            return;
        }
        assert!(start.elapsed().as_secs() < 30, "no {what}: {asked:?}");
        screen.pump(50).await;
    }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn what_the_projects_list_takes_away_is_never_taken_from_another_folder() {
    opened_on_ours().await;
    let other = other_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", other.uri());
    let mut screen = projects_list().await;
    let press_twice = async |screen: &mut Mounted, mark: &str| {
        screen.click(mark);
        screen.pump(100).await;
        screen.click(mark);
    };

    press_twice(&mut screen, "reset-onboarding").await;
    let said = format!("Onboarding was not reset: {REFUSAL}");
    let html = screen.until("why", |html| html.contains(&said)).await;
    assert!(!html.contains("Rescan when ready"), "{html}");
    press_twice(&mut screen, "remove-from-list").await;
    screen
        .until("why", |html| html.contains("Another data folder.<"))
        .await;
    screen.click("dp-open");
    let plan = "POST /api/projects/proj-1/delete-all-preview";
    asked_for(&mut screen, &other, plan).await;
    let asked = changes(&other).await;
    let ours = |what: &str| (what.to_string(), Some("ours".to_string()));
    assert_eq!(
        asked,
        [
            ours("POST /api/projects/proj-1/reset-onboarding"),
            ours("DELETE /api/projects/proj-1"),
            ours(plan),
        ]
    );

    // While it is not known whose server answers, nothing is asked of it.
    LINE.hold(true);
    press_twice(&mut screen, "reset-onboarding").await;
    let why = "Onboarding was not reset: the app has no server yet";
    screen.pump(300).await;
    LINE.hold(false);
    screen.until("why", |html| html.contains(why)).await;
    assert_eq!(changes(&other).await.len(), asked.len());
}

/// The typed name and the press on the red button: the calls behind the two deletion dialogs.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_deletion_names_the_folder() {
    opened_on_ours().await;
    let other = other_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", other.uri());
    let refused = crate::delete_project_ui::delete_all(&window(), "proj-1", "Acme").await;
    assert_eq!(refused.unwrap_err(), REFUSAL);
    let planned = crate::source_ui::preview_delete(&window(), "proj-1", "me/api").await;
    assert_eq!(planned.unwrap_err().message, REFUSAL);
    let refused =
        crate::source_ui::delete_source(&window(), "proj-1", "me/api", "me/api", false).await;
    assert_eq!(refused.unwrap_err().message, REFUSAL);
}

/// Both folders have a `proj-1`. The other one's saved draft is neither offered nor opened.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_draft_of_another_folder_is_never_offered() {
    opened_on_ours().await;
    let other = other_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", other.uri());
    let mut screen = projects_list().await;
    screen.click("open-project");
    let html = screen.until("why", |html| html.contains(REFUSAL)).await;
    assert!(!html.contains("Onboarding in progress"), "{html}");
}

/// The app's own server gave no id. The next one on the address has one: it is not this window's, and
/// what the window sends says so.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_window_whose_server_gave_no_id_never_takes_the_id_of_the_next_server() {
    let own = MockServer::start().await;
    Mock::given(path("/api/health"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&own)
        .await;
    window().learn(&own.uri()).await.unwrap();

    let other = other_server().await;
    let health = ResponseTemplate::new(200).insert_header(DATA_FOLDER_HEADER, "theirs");
    Mock::given(path("/api/health"))
        .respond_with(health)
        .mount(&other)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", other.uri());
    for _ in 0..2 {
        let cleared = clear_onboarding_draft(&window(), "proj-1").await;
        assert!(cleared.is_err());
    }
    let asked = changes(&other).await;
    assert_eq!(asked.len(), 2);
    for (_, named) in asked {
        assert_eq!(named.as_deref(), Some(NO_DATA_FOLDER));
    }
}

fn review() -> Element {
    use_context_provider(window);
    rsx! {
        review_shell::ReviewShellHost { project_id: "p1".to_string(), p { "the flat view" } }
    }
}

fn gate() -> Element {
    use_context_provider(window);
    rsx! {
        export_gate::ExportGateHost { project_id: "p1".to_string(), p { "the export" } }
    }
}

/// The review and the export gate ask with the folder of the window, not with one of their own.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_review_and_the_export_gate_ask_for_the_folder_of_the_window() {
    opened_on_ours().await;
    for screen in [review as fn() -> Element, gate] {
        let server = MockServer::start().await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let mut screen = Mounted::mount_app(screen);
        let start = std::time::Instant::now();
        let asked = loop {
            screen.pump(400).await;
            let mut asked = server.received_requests().await.unwrap();
            asked.retain(|r| r.url.path().starts_with("/api/projects/p1/"));
            if !asked.is_empty() {
                break asked;
            }
            assert!(start.elapsed().as_secs() < 30, "it asked for nothing");
        };
        for request in asked {
            let named = request.headers.get(DATA_FOLDER_HEADER);
            assert_eq!(named.unwrap(), "ours", "{}", request.url);
        }
    }
}

const STORED: &str = "src/stored_finding.rs";
/// The results of the stored review; the scan on its own has no finding.
const ONE_FINDING: &str = "<span class=\"scan-stat-n\">1</span> findings";

/// The server's saved draft: a review with one finding, of the scan the screen shows.
fn stored_draft() -> serde_json::Value {
    let scan = |findings: serde_json::Value| {
        json!({
            "repos": ["me/api"], "files_scanned": 1, "findings": findings,
            "proposed_rules": [], "gated": false
        })
    };
    json!({
        "scan": scan(json!([])),
        "audit": scan(json!([{
            "repo": "me/api", "path": STORED, "line": 9, "rule_id": "R-B", "severity": "high",
            "snippet": "a", "detail": "d", "status": "active", "kind": "defect"
        }])),
        "viewed_repo": "me/api",
    })
}

fn results() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(None::<ScanReportView>));
    use_context_provider(|| Signal::new(CockpitView::Stories));
    use_context_provider(AuditJobs::default);
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    let report: ScanReportView = serde_json::from_value(stored_draft()["scan"].take()).unwrap();
    rsx! { ScanResults { report } }
}

/// Whether the read of the draft fails. The test ends it, once it has seen what it is about: a
/// number of failures would be used up before a slow machine has drawn the first one.
#[derive(Clone)]
struct Broken(Arc<AtomicBool>);

impl Broken {
    fn mend(&self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// A server that has the draft and, while `broken`, answers its read with an error.
async fn server_with_the_draft(broken: bool) -> (MockServer, Broken) {
    let server = MockServer::start().await;
    let broken = Broken(Arc::new(AtomicBool::new(broken)));
    let reads = broken.clone();
    Mock::given(method("GET"))
        .and(path("/api/onboard/draft"))
        .respond_with(move |_: &Request| {
            if reads.0.load(Ordering::SeqCst) {
                return ResponseTemplate::new(500);
            }
            ResponseTemplate::new(200).set_body_json(stored_draft())
        })
        .mount(&server)
        .await;
    for (verb, at, answer) in [
        ("POST", "/api/onboard/draft", json!({ "ok": true })),
        (
            "GET",
            "/api/projects/active",
            json!({ "id": "p1", "name": "Acme", "client_name": "" }),
        ),
        (
            "GET",
            "/api/projects/p1/decisions",
            json!({
                "decisions": [], "standings": [], "migrated_from_draft": true,
                "latest_run_id": "insp-1"
            }),
        ),
    ] {
        Mock::given(method(verb))
            .and(path(at))
            .respond_with(ResponseTemplate::new(200).set_body_json(answer))
            .mount(&server)
            .await;
    }
    (server, broken)
}

/// Until the screen has asked for the draft two more times. The answer to the first of them has been
/// taken by then: the next is asked for after it.
async fn asks_for_the_draft_again(screen: &mut Mounted, server: &MockServer) {
    let asked = async || {
        let requests = server.received_requests().await.unwrap_or_default();
        let reads = requests
            .iter()
            .filter(|r| r.method.as_str() == "GET" && r.url.path() == "/api/onboard/draft");
        reads.count()
    };
    let before = asked().await;
    let start = std::time::Instant::now();
    while asked().await < before + 2 {
        assert!(start.elapsed().as_secs() < 30, "the draft is not asked for");
        screen.pump(50).await;
    }
}

/// The drafts the screen saved.
async fn saved(server: &MockServer) -> Vec<serde_json::Value> {
    let requests = server.received_requests().await.unwrap_or_default();
    requests
        .iter()
        .filter(|r| r.method.as_str() == "POST" && r.url.path() == "/api/onboard/draft")
        .map(|r| serde_json::from_slice(&r.body).unwrap())
        .collect()
}

const SAYS: &str = "The saved onboarding draft could not be loaded";

/// The screen has read the stored review, and what it saves holds it.
async fn shows_and_saves_the_stored_review(screen: &mut Mounted, server: &MockServer) {
    let html = screen
        .until("the stored review", |html| html.contains(ONE_FINDING))
        .await;
    assert!(!html.contains(SAYS), "{html}");
    screen
        .until("a save", |html| html.contains("Auto-saved at"))
        .await;
    for draft in saved(server).await {
        assert_eq!(draft["audit"]["findings"][0]["path"], STORED, "{draft}");
    }
}

/// The server is away for a moment while the results open. Nothing but one server is needed for it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn results_opened_while_the_server_is_away_never_replace_the_saved_draft() {
    let (server, _) = server_with_the_draft(false).await;
    let gone = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", "http://127.0.0.1:9");
    let mut screen = Mounted::mount_app(results);
    let html = screen.until("the reason", |html| html.contains(SAYS)).await;
    assert!(html.contains("Nothing is saved until it is read"), "{html}");
    assert!(
        !html.contains("Set up a new inspection"),
        "nothing to work on: {html}"
    );
    drop(gone);
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    shows_and_saves_the_stored_review(&mut screen, &server).await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn results_whose_draft_the_server_could_not_give_never_replace_it() {
    let (server, broken) = server_with_the_draft(true).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Mounted::mount_app(results);
    screen.until("the reason", |html| html.contains(SAYS)).await;
    asks_for_the_draft_again(&mut screen, &server).await;
    assert_eq!(saved(&server).await.len(), 0);
    broken.mend();
    shows_and_saves_the_stored_review(&mut screen, &server).await;
}

thread_local! {
    /// Whether the scan is on the screen, or still waits for the draft like the results do.
    static WITH_RESULTS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// The Inspection screen while `job-1` runs.
fn inspection_with_a_run() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| {
        let shown = WITH_RESULTS.get().then(|| stored_draft()["scan"].take());
        Signal::new(shown.map(|scan| serde_json::from_value::<ScanReportView>(scan).unwrap()))
    });
    use_context_provider(|| Signal::new(CockpitView::Onboard));
    let jobs = use_context_provider(AuditJobs::default);
    let folder = use_app_folder();
    use_hook(|| jobs.keep(AuditJob::new(&folder, "p1", "job-1")));
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    rsx! { OnboardView { connection: None } }
}

/// `server` answers for `job-1` with `status` and `report`, ahead of what it answered before.
async fn mount_run(server: &MockServer, status: &str, report: serde_json::Value, before: u8) {
    let job = json!({
        "project_id": "p1", "status": status, "done": 2, "total": 7, "findings": [], "report": report, "message": null
    });
    let answer = json!({ "job": job, "idle_ms": null, "cancel_requested": false });
    Mock::given(path("/api/onboard/audit/job/job-1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(answer))
        .with_priority(before)
        .mount(server)
        .await;
}

/// The server works and only the draft is broken. The inspection that runs costs money all the
/// while: how far it is and **Stop inspection** are on the screen, with its results and without.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_running_inspection_can_be_stopped_while_the_draft_cannot_be_read() {
    for with_results in [true, false] {
        WITH_RESULTS.set(with_results);
        let (server, _broken) = server_with_the_draft(true).await;
        mount_run(&server, "running", json!(null), 5).await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let mut screen = Mounted::mount_app(inspection_with_a_run);
        let html = screen
            .until("the run", |html| {
                html.contains(SAYS) && html.contains("2/7 passes")
            })
            .await;
        assert_eq!(html.matches("Stop inspection").count(), 1, "{html}");
        assert!(
            !html.contains("Set up a new inspection"),
            "nothing to work on: {html}"
        );
        screen.click("stop-inspection");
        let stop = "POST /api/onboard/audit/job/job-1/cancel";
        asked_for(&mut screen, &server, stop).await;
        assert!(saved(&server).await.is_empty());
    }
}

/// The inspection ends before the draft could be read. Its report is the newer one: the older one
/// of the draft does not take its place, on the screen or in what is saved.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_report_that_came_while_the_draft_waited_is_not_replaced_by_the_older_one() {
    WITH_RESULTS.set(true);
    let (server, broken) = server_with_the_draft(true).await;
    let mut report = stored_draft()["audit"].take();
    report["findings"][0]["path"] = json!("src/new_finding.rs");
    mount_run(&server, "done", report, 5).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Mounted::mount_app(inspection_with_a_run);
    screen
        .until("the end of the run", |html| {
            html.contains(SAYS) && html.contains("The inspection has ended.")
        })
        .await;
    broken.mend();
    screen
        .until("a save", |html| html.contains("Auto-saved at"))
        .await;
    for draft in saved(&server).await {
        let kept = &draft["audit"]["findings"][0]["path"];
        assert_eq!(kept, "src/new_finding.rs", "{draft}");
    }
}

/// Whatever starts paid work names the folder, so a server on another one starts nothing.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn nothing_that_costs_money_starts_in_another_folder() {
    opened_on_ours().await;
    let other = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(of_another_folder(
            json!({ "ok": true, "job_id": "j", "run_id": "r" }),
        ))
        .mount(&other)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", other.uri());
    let ours = &window();

    let repos = ["me/api".to_string()];
    let started = audit_job_start(
        ours,
        "proj-1",
        &repos,
        &[],
        "auto",
        true,
        false,
        true,
        true,
        Some(5.0),
    )
    .await;
    assert_eq!(started.unwrap_err().why, REFUSAL);
    assert_eq!(resume_start(ours, "r1").await.unwrap_err().why, REFUSAL);
    let raised = resume_start_at(ours, "r1", Some(9.0), "Run what remains").await;
    assert_eq!(raised.unwrap_err().why, REFUSAL);
    let again = saved_inspections::start_again_on_this_build(ours, "r1", None).await;
    assert_eq!(again.unwrap_err().why, REFUSAL);
    assert!(rescan_alternatives(ours, "proj-1", &[])
        .await
        .is_none_or(|answer| !answer.ok));
    for run in [
        uow::start_update_branch_run(ours, "s1", "main", "origin", "m").await,
        uow::start_pr_resolve_run(ours, "s1", "m").await,
    ] {
        assert!(matches!(run, StartRunOutcome::Blocked(why) if why == REFUSAL));
    }
    for run in [
        begin_investigation_run(ours, "s1", "m").await,
        rerun_investigation_run(ours, "s1", "m").await,
    ] {
        assert!(matches!(run, BeginInvestigationOutcome::Blocked(why) if why == REFUSAL));
    }
    assert!(
        live_run::answer_uow_escalation(ours, "e1", "yes", "approve")
            .await
            .is_none()
    );
    assert!(!live_run::answer_clarification(ours, "c1", Vec::new(), None).await);

    let rescans = [
        crate::source_ui::rescan_changes(ours, "proj-1", "me/api").await,
        crate::source_ui::rescan_changes_with(ours, "proj-1", "me/api", true).await,
    ];
    for rescan in rescans {
        assert!(rescan.is_err_and(|why| why.message.contains(REFUSAL)));
    }

    let asked = changes(&other).await;
    assert_eq!(asked.len(), 13);
    for (what, named) in asked {
        assert_eq!(named.as_deref(), Some("ours"), "{what}");
    }
}
