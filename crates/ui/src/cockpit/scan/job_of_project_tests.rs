//! The cockpit as a whole over stand-in servers: an inspection is started with the operator's own
//! controls, and its report ends up in the project that started it and nowhere else, whichever
//! project is opened and whichever server answers meanwhile.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use camerata_api_types::{DATA_FOLDER_HEADER, DRAFT_OF_ANOTHER_PROJECT, OTHER_DATA_FOLDER};
use dioxus::prelude::*;
use serde_json::{json, Value};
use wiremock::matchers::any;
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use super::inspection_screen_tests::{close_settings, open_settings, tag_of, Screen};
use super::{RESUME_CONFIRM_CONTROL, RUN_WHAT_REMAINS_CONTROL};
use crate::cockpit::{CockpitScreen, CockpitShell};

/// What the servers of a test answer from, and what they were asked for.
#[derive(Default)]
pub(super) struct State {
    /// The project that is open.
    open: String,
    /// The server does not say which project is open.
    pub(super) silent: bool,
    pub(super) drafts: HashMap<String, Value>,
    /// Every draft that was saved, with its project.
    pub(super) saved: Vec<(String, Value)>,
    /// The server takes no draft for now, so a save waits and is sent again.
    pub(super) no_save: bool,
    /// `job-1`: its project, where it stands and its report.
    pub(super) job: Option<(String, &'static str, Value)>,
    pub(super) started: usize,
    /// How many parts of `job-1` are done beyond the first two, why it failed and where it stands
    /// against its spend limit.
    pub(super) more_done: usize,
    pub(super) why_failed: Option<&'static str>,
    pub(super) checkpoint: Value,
    /// How often the server was asked where `job-1` stands.
    pub(super) asked: usize,
    /// The project and the spend limit of every start.
    limits: Vec<(String, Value)>,
    stopped: usize,
    /// Why a stop is refused.
    no_stop: Option<&'static str>,
    /// How long the answer to a start takes. The job is there at once, as on the real server.
    slow_start: Duration,
    /// An inspection of `p1` can be finished with **Run what remains**.
    unfinished: bool,
    /// No repository of `p1` is linked to a folder on this computer.
    pub(super) unlinked: bool,
}

/// A server on the data folder `folder` with the projects `p1` and `p2`.
#[derive(Clone)]
pub(super) struct Camerata {
    folder: &'static str,
    state: Arc<Mutex<State>>,
}

impl Camerata {
    pub(super) fn on(folder: &'static str) -> Self {
        let state = State {
            open: "p1".to_string(),
            drafts: [("p1", "me/a"), ("p2", "me/b")]
                .map(|(project, repo)| (project.to_string(), json!({ "scan": scan(repo, &[]) })))
                .into(),
            ..State::default()
        };
        Self {
            folder,
            state: Arc::new(Mutex::new(state)),
        }
    }

    pub(super) async fn serve(&self) -> MockServer {
        let server = MockServer::start().await;
        Mock::given(any())
            .respond_with(self.clone())
            .with_priority(10)
            .mount(&server)
            .await;
        super::preflight_start_tests::mount_open_plan(&server).await;
        server
    }

    pub(super) fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    /// The paths of the findings in the drafts saved for `project`, one for each save.
    pub(super) fn saved_for(&self, project: &str) -> Vec<Option<String>> {
        let state = self.state();
        let of_project = state.saved.iter().filter(|(p, _)| p == project);
        of_project
            .map(|(_, draft)| Some(draft["audit"]["findings"][0]["path"].as_str()?.to_string()))
            .collect()
    }

    pub(super) fn end_the_job(&self) {
        let mut state = self.state();
        let project = state.job.as_ref().map(|j| j.0.clone()).unwrap();
        let repo = if project == "p1" { "me/a" } else { "me/b" };
        state.job = Some((project, "done", scan(repo, REPORT)));
    }
}

impl Respond for Camerata {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let named = request.headers.get(DATA_FOLDER_HEADER);
        let answer = if named.is_some_and(|named| named != self.folder) {
            ResponseTemplate::new(409).set_body_json(json!({
                "ok": false, "code": OTHER_DATA_FOLDER, "message": "Another data folder.",
            }))
        } else {
            self.answer(request)
        };
        answer.insert_header(DATA_FOLDER_HEADER, self.folder)
    }
}

impl Camerata {
    fn answer(&self, request: &Request) -> ResponseTemplate {
        let ok = |body: Value| ResponseTemplate::new(200).set_body_json(body);
        let of = request.url.query_pairs().find(|(k, _)| k == "project_id");
        let of = of.map(|(_, project)| project.to_string());
        let project = |id: &str| {
            let repo = if id == "p1" { "me/a" } else { "me/b" };
            let name = if id == "p1" { "Acme" } else { "Beta" };
            json!({ "id": id, "name": name, "repos": [repo], "onboarded": [], "client_name": "" })
        };
        let mut state = self.state();
        match (request.method.as_str(), request.url.path()) {
            (_, "/api/health") => ok(json!({ "ok": true })),
            ("GET", "/api/projects") => ok(json!([project("p1"), project("p2")])),
            ("GET", "/api/projects/p1/readiness") if state.unlinked => ok(json!({
                "ok": true, "readiness": "unlinked",
                "repos": [{ "repo": "me/a", "resolved": false, "path": null }],
            })),
            ("GET", "/api/projects/active") if state.silent => ResponseTemplate::new(503),
            ("GET", "/api/projects/active") => ok(project(&state.open)),
            ("POST", "/api/projects/active") => {
                let asked: Value = serde_json::from_slice(&request.body).unwrap();
                state.open = asked["id"].as_str().unwrap().to_string();
                ok(json!({ "ok": true }))
            }
            ("GET", "/api/onboard/draft") => ok(json!(state.drafts.get(&state.open))),
            ("POST", "/api/onboard/draft")
                if of.as_deref() == Some(&state.open) && !state.no_save =>
            {
                let draft: Value = serde_json::from_slice(&request.body).unwrap();
                let open = state.open.clone();
                state.drafts.insert(open.clone(), draft.clone());
                state.saved.push((open, draft));
                ok(json!({ "ok": true }))
            }
            ("POST", "/api/onboard/draft/clear") => {
                let project = of.unwrap_or(state.open.clone());
                state.drafts.remove(&project);
                ok(json!({ "ok": true }))
            }
            ("POST", "/api/onboard/scan") => {
                let repo = if state.open == "p1" { "me/a" } else { "me/b" };
                ok(scan(repo, &[]))
            }
            ("POST", "/api/onboard/draft") => ResponseTemplate::new(409).set_body_json(json!({
                "ok": false, "code": DRAFT_OF_ANOTHER_PROJECT, "message": "Not open.",
            })),
            ("GET", at) if at.ends_with("/decisions") => ok(json!({
                "decisions": [], "standings": [], "migrated_from_draft": true,
                "latest_run_id": "insp-1",
            })),
            ("POST", "/api/onboard/audit/start" | "/api/inspections/r1/resume") => {
                state.started += 1;
                let of = of.unwrap_or(state.open.clone());
                let asked: Value = serde_json::from_slice(&request.body).unwrap_or_default();
                state
                    .limits
                    .push((of.clone(), asked["max_cost_usd"].clone()));
                let there = |job: &(String, &str, Value)| job.0 == of && job.1 == "running";
                let answer = if state.job.as_ref().is_some_and(there) {
                    ResponseTemplate::new(409)
                        .set_body_json(json!({ "error": ONE_IS_THERE, "running_job": "job-1" }))
                } else {
                    state.job = Some((of, "running", json!(null)));
                    ok(json!({ "job_id": "job-1" }))
                };
                answer.set_delay(state.slow_start)
            }
            ("GET", "/api/inspections") if state.unfinished => ok(json!({
                "project_id": "p1",
                "inspections": [{
                    "id": "r1", "started": "2026-12-15T10:00:00Z", "repos": ["me/a"],
                    "status": "interrupted", "origin": "cockpit", "remaining_parts": 6,
                    "estimate_usd": 0.4, "resumable_here": true, "reasons": [],
                }],
            })),
            ("GET", "/api/inspections/r1/plan") => ok(json!({ "text": "One part would run." })),
            ("GET", "/api/onboard/audit/job/job-1") => {
                state.asked += 1;
                let (done, why) = (2 + state.more_done, state.why_failed);
                let checkpoint = state.checkpoint.clone();
                ok(state
                    .job
                    .as_ref()
                    .map_or(json!(null), |(p, status, report)| {
                        json!({
                            "job": {
                                "status": status, "done": done, "total": 7, "findings": [],
                                "report": report, "message": why, "project_id": p,
                                "cost_checkpoint": checkpoint,
                            },
                            "idle_ms": null, "cancel_requested": false,
                        })
                    }))
            }
            ("POST", "/api/onboard/audit/job/job-1/cancel") => {
                state.stopped += 1;
                if let Some(why) = state.no_stop {
                    return ResponseTemplate::new(500).set_body_json(json!({ "message": why }));
                }
                match &mut state.job {
                    Some(job) if of.is_none_or(|of| of == job.0) => {
                        job.1 = "cancelled";
                        ResponseTemplate::new(204)
                    }
                    _ => ResponseTemplate::new(409).set_body_json(json!({ "message": NOT_YOURS })),
                }
            }
            _ => ResponseTemplate::new(404),
        }
    }
}

/// The review of `p2`, the report of the inspection and the report of the other folder's job. They
/// differ in the number of findings, which is what the screen shows of them first.
const OF_P2: &[&str] = &["src/b.rs"];
pub(super) const REPORT: &[&str] = &["src/a.rs", "src/a2.rs"];
const THEIRS: &[&str] = &["src/x.rs", "src/x2.rs", "src/x3.rs"];

const ONE_IS_THERE: &str = "An inspection of this project is already running.";
const NOT_YOURS: &str = "This inspection is not running any more.";

/// Whether the page shows `found`.
pub(super) fn shows(html: &str, found: &[&str]) -> bool {
    let n = found.len();
    html.contains(&format!("<span class=\"scan-stat-n\">{n}</span> findings"))
}

/// A scan of `repo` with one rule and a finding in each file of `found`.
pub(super) fn scan(repo: &str, found: &[&str]) -> Value {
    let findings = found.iter().map(|path| {
        json!({
            "repo": repo, "path": path, "line": 9, "rule_id": "R-1", "severity": "high",
            "snippet": "a", "detail": "d", "status": "active", "kind": "defect",
        })
    });
    json!({
        "repos": [repo], "files_scanned": 1, "code_chars": 4000, "gated": false,
        "findings": Vec::from_iter(findings),
        "proposed_rules": [{
            "id": "R-1", "title": "No raw SQL", "kind": "semantic", "scope": "repo-local",
            "repos": [repo], "is_auto_recommended": true, "recommended": true,
            "verification": "grounded",
        }],
    })
}

pub(super) fn cockpit() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(CockpitScreen::InProject));
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    use_context_provider(super::Exports::default);
    crate::cockpit::project_menu::tests::provide_for_settings();
    rsx! { CockpitShell {} }
}

/// Pump until the page satisfies `ready`, or fail with the page.
pub(super) async fn until(screen: &mut Screen, what: &str, ready: impl Fn(&str) -> bool) -> String {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(12);
    while tokio::time::Instant::now() < deadline {
        screen.pump(50).await;
        let html = screen.html();
        if ready(&html) {
            return html;
        }
    }
    panic!("never reached: {what}\n{}", screen.html());
}

pub(super) const START: &str = "Inspect code against selected rules";
pub(super) const STOP: &str = "Stop inspection";

/// To a console of the open project by its menu, from wherever in the project the screen is.
pub(super) async fn go_to(screen: &mut Screen, console: &str) {
    if screen.html().contains("\"crumb-project\"") {
        screen.click_control("crumb-project");
    }
    let entry = format!("menu-{console}");
    until(screen, "the project menu", |html| html.contains(&entry)).await;
    screen.click_control(&entry);
}

/// The Inspection screen of the project that is open.
pub(super) async fn inspection_screen() -> Screen {
    let mut screen = Screen::mount(cockpit);
    go_to(&mut screen, "inspection").await;
    screen
}

/// The Inspection screen of `p1`, with the pre-flight open.
async fn pre_flight_of_p1() -> Screen {
    let mut screen = inspection_screen().await;
    open_the_pre_flight(&mut screen).await;
    screen
}

async fn open_the_pre_flight(screen: &mut Screen) {
    until(screen, "the rules of p1", |html| html.contains(START)).await;
    screen.pump(300).await;
    open_settings(screen).await;
    screen.type_into("inspection-spend-limit", "50");
    screen.pump(200).await;
    close_settings(screen).await;
    screen.click_tour("run-inspection");
    until(screen, "the pre-flight", |html| {
        html.contains("Projected cost")
    })
    .await;
}

/// The Inspection screen of `p1`, with an inspection started and running.
pub(super) async fn started_in_p1() -> Screen {
    let mut screen = inspection_screen().await;
    start_in_p1(&mut screen).await;
    screen
}

/// Start an inspection from the results of `p1`.
pub(super) async fn start_in_p1(screen: &mut Screen) {
    open_the_pre_flight(screen).await;
    screen.click("preflight-start");
    until(screen, "the run", |html| {
        html.contains(STOP) && html.contains("2/7 passes")
    })
    .await;
}

/// Open `project` from the Rules screen and go to its Inspection screen.
async fn open(screen: &mut Screen, project: &str) {
    go_to(screen, "rules").await;
    let chip = format!("open-{project}");
    until(screen, "the projects", |html| html.contains(&chip)).await;
    screen.click_control(&chip);
    screen.pump(300).await;
    go_to(screen, "inspection").await;
    screen.pump(300).await;
}

/// The strip across the top is the window's. Each view had its own, which asked the server again:
/// it was gone on every change of view, came back late and pushed the page down under the pointer,
/// and what was dismissed came back with it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_strip_across_the_top_is_asked_for_once_and_stays_on_a_change_of_view() {
    let own = Camerata::on("ours");
    let server = own.serve().await;
    let packs = json!({ "overdue": [], "due_soon": [], "never_confirmed_count": 3 });
    Mock::given(wiremock::matchers::path("/api/updates/check"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(Duration::from_millis(400))
                .set_body_json(json!({ "ok": true, "app": null, "corpus_freshness": packs })),
        )
        .expect(1)
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let note = "3 rule packs have not been confirmed";
    let mut screen = inspection_screen().await;
    until(&mut screen, "the strip", |html| html.contains(note)).await;

    go_to(&mut screen, "rules").await;
    screen.pump(1).await;
    let html = screen.html();
    assert!(
        html.contains("open-p2") || !html.contains(START),
        "another view: {html}"
    );
    assert!(html.contains(note), "it did not go: {html}");

    screen.click_control("dismiss-corpus-freshness");
    screen.pump(1).await;
    assert!(!screen.html().contains(note), "{}", screen.html());
    go_to(&mut screen, "inspection").await;
    until(&mut screen, "the rules of p1", |html| html.contains(START)).await;
    screen.pump(800).await;
    assert!(!screen.html().contains(note), "{}", screen.html());
}

/// Both folders have a `p1` and a `job-1`. Only the one of this window's folder counts.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_report_of_another_folder_is_neither_shown_nor_saved() {
    let own = Camerata::on("ours");
    let other = Camerata::on("theirs");
    let (at_own, at_other) = (own.serve().await, other.serve().await);
    other.state().job = Some(("p1".into(), "done", scan("me/a", THEIRS)));
    let env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", at_own.uri());
    let mut screen = started_in_p1().await;

    drop(env);
    let env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", at_other.uri());
    screen.pump(3_500).await;
    let html = screen.html();
    assert!(!shows(&html, THEIRS), "{html}");
    assert!(html.contains(STOP), "it may still run: {html}");

    drop(env);
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", at_own.uri());
    own.end_the_job();
    until(&mut screen, "the report", |html| shows(html, REPORT)).await;
    screen.pump(500).await;
    assert!(other.state().saved.is_empty());
    let saved = own.saved_for("p1");
    assert!(!saved.contains(&Some(THEIRS[0].into())), "{saved:?}");
    assert_eq!(saved.last(), Some(&Some(REPORT[0].into())));
}

/// `p2` is opened while the inspection of `p1` runs. `p2` keeps its own review, the inspection can be
/// stopped from there, and its report is in `p1` when the owner is back.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_report_stays_with_the_project_that_started_the_inspection() {
    let own = Camerata::on("ours");
    let server = own.serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    own.state().drafts.insert(
        "p2".into(),
        json!({ "scan": scan("me/b", &[]), "audit": scan("me/b", OF_P2) }),
    );
    let mut screen = started_in_p1().await;

    open(&mut screen, "p2").await;
    let html = until(&mut screen, "the review of p2", |html| {
        shows(html, OF_P2) && html.contains("2/7 passes") && html.contains("the code of Acme")
    })
    .await;
    assert_eq!(html.matches(STOP).count(), 1, "{html}");
    own.end_the_job();
    screen.pump(3_500).await;
    let html = screen.html();
    assert!(shows(&html, OF_P2), "{html}");
    for saved in own.saved_for("p2") {
        assert_eq!(saved.as_deref(), Some(OF_P2[0]));
    }

    open(&mut screen, "p1").await;
    until(&mut screen, "the report", |html| shows(html, REPORT)).await;
    screen.pump(500).await;
    assert_eq!(own.saved_for("p1").last(), Some(&Some(REPORT[0].into())));
    assert_eq!(own.state().started, 1);
}

/// The inspection is still there after the owner was on the list of projects, and a second one
/// cannot be started beside it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_running_inspection_is_in_reach_again_after_the_list_of_projects() {
    let own = Camerata::on("ours");
    let server = own.serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = started_in_p1().await;
    screen.click_control("crumb-projects");
    until(&mut screen, "the list", |html| {
        html.contains("open-project")
    })
    .await;
    screen.click_control("open-project");
    until(&mut screen, "the question", |html| {
        html.contains("continue-onboarding")
    })
    .await;
    screen.click_control("continue-onboarding");
    until(&mut screen, "the project", |html| {
        html.contains("menu-rules")
    })
    .await;
    open(&mut screen, "p1").await;
    let html = until(&mut screen, "the run", |html| {
        html.contains(START) && html.contains("2/7 passes")
    })
    .await;
    assert_eq!(html.matches(STOP).count(), 1, "{html}");
    let start = tag_of(&html, "run-inspection");
    assert!(start.contains("disabled"), "{start}");
    screen.click_control("stop-inspection");
    until(&mut screen, "its end", |html| !html.contains(STOP)).await;
    assert_eq!(own.state().stopped, 1);
}

/// `p2` is opened and its server goes away before it said so. The scan of `p1`, which the window
/// still holds, is not shown as the scan of `p2`, and `p2` keeps its draft.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_scan_is_never_saved_over_the_draft_of_the_project_opened_after_it() {
    let own = Camerata::on("ours");
    let server = own.serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = inspection_screen().await;
    until(&mut screen, "the rules of p1", |html| html.contains(START)).await;

    go_to(&mut screen, "rules").await;
    until(&mut screen, "the projects", |html| html.contains("open-p2")).await;
    screen.click_control("open-p2");
    screen.pump(300).await;
    own.state().silent = true;
    go_to(&mut screen, "inspection").await;
    screen.pump(1_000).await;
    let html = screen.html();
    assert!(!html.contains(START), "whose rules are these? {html}");
    own.state().silent = false;
    until(&mut screen, "the rules of p2", |html| html.contains(START)).await;
    screen.pump(500).await;
    let state = own.state();
    let of_p2: Vec<_> = state.saved.iter().filter(|(p, _)| p == "p2").collect();
    assert!(!of_p2.is_empty());
    for (_, draft) in of_p2 {
        assert_eq!(draft["scan"]["repos"], json!(["me/b"]));
    }
}

/// A Stop the server does not take is said beside the button, which stays.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_stop_that_fails_says_so() {
    let own = Camerata::on("ours");
    let server = own.serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = started_in_p1().await;
    own.state().no_stop = Some("No permission.");
    screen.click_control("stop-inspection");
    let html = until(&mut screen, "why", |html| html.contains("No permission.")).await;
    assert!(html.contains("The inspection was not stopped"), "{html}");
    assert!(html.contains(STOP), "{html}");
}

/// The answer to a start can take a while. Until it is there the inspection counts as running, on
/// every screen, and no second one can be started.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_start_that_waits_for_its_answer_counts_as_running_after_a_change_of_screen() {
    let own = Camerata::on("ours");
    own.state().slow_start = Duration::from_secs(4);
    let server = own.serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = pre_flight_of_p1().await;
    screen.click("preflight-start");
    screen.pump(300).await;
    go_to(&mut screen, "rules").await;
    screen.pump(300).await;
    go_to(&mut screen, "inspection").await;
    let html = until(&mut screen, "the rules of p1", |html| {
        html.contains("run-inspection")
    })
    .await;
    assert!(!html.contains(STOP), "the answer is not there yet: {html}");
    let start = tag_of(&html, "run-inspection");
    assert!(start.contains("disabled"), "{start}");
    assert!(html.contains("is starting the inspection"), "{html}");

    let html = until(&mut screen, "the run", |html| html.contains("2/7 passes")).await;
    assert_eq!(html.matches(STOP).count(), 1, "{html}");
    let start = tag_of(&html, "run-inspection");
    assert!(start.contains("disabled"), "{start}");
    assert_eq!(own.state().started, 1);
}

/// The pre-flight is open while an earlier inspection is finished with **Run what remains**.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_start_in_the_pre_flight_is_off_while_another_start_waits_for_its_answer() {
    let own = Camerata::on("ours");
    own.state().slow_start = Duration::from_secs(4);
    own.state().unfinished = true;
    let server = own.serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = pre_flight_of_p1().await;
    let start = tag_of(&screen.html(), "preflight-start");
    assert!(!start.contains("disabled"), "{start}");
    screen.click_control(RUN_WHAT_REMAINS_CONTROL);
    until(&mut screen, "the plan", |html| {
        html.contains("One part would run.")
    })
    .await;
    screen.click_control(RESUME_CONFIRM_CONTROL);
    let html = until(&mut screen, "the pre-flight's Start to go off", |html| {
        tag_of(html, "preflight-start").contains("disabled")
    })
    .await;
    assert!(html.contains("Start is off until it ends"), "{html}");
    screen.click("preflight-start");
    until(&mut screen, "the run", |html| html.contains("2/7 passes")).await;
    assert_eq!(own.state().started, 1);
}

/// Another window started an inspection of the project. A start here is refused, says so, and this
/// window shows the run that is there, up to its report.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_refused_start_shows_the_inspection_that_is_there() {
    let own = Camerata::on("ours");
    let server = own.serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = pre_flight_of_p1().await;
    own.state().job = Some(("p1".into(), "running", json!(null)));
    screen.click("preflight-start");
    let html = until(&mut screen, "the run", |html| {
        html.contains(STOP) && html.contains("2/7 passes")
    })
    .await;
    assert!(html.contains(ONE_IS_THERE), "{html}");
    let start = tag_of(&html, "run-inspection");
    assert!(start.contains("disabled"), "{start}");
    own.end_the_job();
    let html = until(&mut screen, "the report", |html| shows(html, REPORT)).await;
    assert!(!html.contains(ONE_IS_THERE), "{html}");
}

/// The server was started again and its `job-1` is the inspection of `p2`. The screen of `p1` still
/// shows its own as running until it asks again.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_stop_does_not_reach_the_inspection_of_another_project() {
    let own = Camerata::on("ours");
    let server = own.serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = started_in_p1().await;
    own.state().job = Some(("p2".into(), "running", json!(null)));
    screen.click_control("stop-inspection");
    until(&mut screen, "the end of the inspection of p1", |html| {
        !html.contains(STOP)
    })
    .await;
    assert_eq!(own.state().stopped, 1, "the stop was asked for");
    assert_eq!(own.state().job.as_ref().unwrap().1, "running");
}

/// The same, and the other project's inspection is over: its report is not the one of `p1`.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_report_of_another_project_under_the_same_id_is_neither_shown_nor_saved() {
    let own = Camerata::on("ours");
    let server = own.serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = started_in_p1().await;
    own.state().job = Some(("p2".into(), "done", scan("me/b", THEIRS)));
    let html = until(&mut screen, "the end", |html| !html.contains(STOP)).await;
    assert!(html.contains("The scan is no longer running"), "{html}");
    screen.pump(1_000).await;
    assert!(!shows(&screen.html(), THEIRS));
    let saved = own.saved_for("p1");
    assert!(!saved.contains(&Some(THEIRS[0].into())), "{saved:?}");
}

/// **Rescan changes** starts an inspection too. The window keeps it although the card with the
/// button is gone before the answer is there, and counts it as running from the press on.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn rescan_changes_keeps_its_inspection_when_its_card_is_left() {
    fn card() -> Element {
        use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
        use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
        let jobs = use_context_provider(super::AuditJobs::default);
        let (mut here, leave) = (use_signal(|| true), "leave".to_string());
        let kept = jobs.all().into_iter();
        let kept = kept.map(|job| format!("{} of {}", job.id, job.project));
        let kept = Vec::from_iter(kept).join(", ");
        rsx! {
            button { "data-control": "{leave}", onclick: move |_| here.set(false) }
            if here() {
                crate::source_ui::RescanChangesButton { project_id: "p1", repo: "me/a" }
            }
            p { "Kept: {kept}. Starting: {jobs.is_starting(Some(\"p1\"))}." }
        }
    }
    let server = MockServer::start().await;
    let started = json!({
        "ok": true, "job_id": "job-4", "notes": [], "changed_files": 1, "from_sha": "3f2a9c1",
        "to_sha": "9b7e21c", "commits_newer": 1, "importers": null,
    });
    let answer = ResponseTemplate::new(200).set_body_json(started);
    Mock::given(wiremock::matchers::method("POST"))
        .respond_with(answer.set_delay(Duration::from_secs(1)))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(card);
    screen.pump(200).await;
    screen.click_control(crate::source_ui::CTRL_RESCAN_CHANGES);
    until(&mut screen, "the start", |html| {
        html.contains("Starting: true")
    })
    .await;
    screen.click_control("leave");
    until(&mut screen, "the job", |html| {
        html.contains("Kept: job-4 of p1. Starting: false")
    })
    .await;
}

/// Each project keeps the spend limit that was typed for it, and an inspection starts under the
/// limit of its own project.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn two_projects_keep_their_own_spend_limits() {
    let own = Camerata::on("ours");
    let server = own.serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = inspection_screen().await;
    let limit = |html: &str| {
        let id = html
            .find("id=\"inspection-spend-limit\"")
            .expect("the limit");
        let start = html[..id].rfind('<').unwrap();
        let tag = &html[start..start + html[start..].find('>').unwrap()];
        let value = tag.split("value=\"").nth(1).unwrap_or_default();
        value.split('"').next().unwrap_or_default().to_string()
    };
    until(&mut screen, "the rules of p1", |html| html.contains(START)).await;
    screen.pump(300).await;
    open_settings(&mut screen).await;
    screen.type_into("inspection-spend-limit", "50");
    screen.pump(200).await;
    close_settings(&mut screen).await;

    open(&mut screen, "p2").await;
    until(&mut screen, "the rules of p2", |html| html.contains(START)).await;
    open_settings(&mut screen).await;
    let html = screen.html();
    assert_ne!(limit(&html), "50", "the limit of p1 is not the one of p2");
    screen.type_into("inspection-spend-limit", "20");
    screen.pump(200).await;
    close_settings(&mut screen).await;

    for (project, usd) in [("p1", 50.0), ("p2", 20.0)] {
        open(&mut screen, project).await;
        until(&mut screen, "its rules", |html| html.contains(START)).await;
        open_settings(&mut screen).await;
        let html = screen.html();
        close_settings(&mut screen).await;
        assert_eq!(limit(&html).parse::<f64>().unwrap(), usd, "{project}");
        screen.click_tour("run-inspection");
        until(&mut screen, "the pre-flight", |html| {
            html.contains("Projected cost")
        })
        .await;
        screen.click("preflight-start");
        until(&mut screen, "the run", |html| html.contains("2/7 passes")).await;
        let asked = own.state().limits.last().cloned().unwrap();
        assert_eq!((asked.0.as_str(), asked.1.as_f64()), (project, Some(usd)));
        own.end_the_job();
        until(&mut screen, "the report", |html| shows(html, REPORT)).await;
    }
}

/// A unit's **Rescan changes** checks its fixes with an inspection of the project. It counts as
/// running in the whole window, and it can be stopped where it was started.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_check_of_a_units_fixes_counts_as_running_and_can_be_stopped() {
    fn unit() -> Element {
        use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
        use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
        let jobs = use_context_provider(super::AuditJobs::default);
        let uow_refresh = use_signal(|| 0_u32);
        rsx! {
            crate::cockpit::remediation::FindingsSourceSection {
                source: crate::cockpit::remediation::FindingsSourceView::default(),
                retests: Vec::new(),
                repo: "me/a".to_string(),
                project_id: Some("p1".to_string()),
                uow_refresh,
            }
            p { "Busy: {jobs.busy(Some(\"p1\"))}. Read again: {uow_refresh}." }
        }
    }
    let own = Camerata::on("ours");
    let server = own.serve().await;
    let started = json!({
        "ok": true, "job_id": "job-1", "notes": [], "changed_files": 1, "from_sha": "3f2a9c1",
        "to_sha": "9b7e21c", "commits_newer": 1, "importers": null,
    });
    let answer = ResponseTemplate::new(200)
        .insert_header(DATA_FOLDER_HEADER, "ours")
        .set_body_json(started);
    Mock::given(wiremock::matchers::path(
        "/api/projects/p1/repos/me%2Fa/rescan-changes",
    ))
    .respond_with(answer.set_delay(Duration::from_secs(1)))
    .with_priority(1)
    .mount(&server)
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let rescan = crate::source_ui::CTRL_RESCAN_CHANGES;
    let off = |html: &str| {
        let at = html
            .find(&format!("data-control=\"{rescan}\""))
            .expect("the button");
        html[at..at + html[at..].find('>').unwrap()].contains(" disabled")
    };
    for stopped in [true, false] {
        own.state().job = Some(("p1".into(), "running", json!(null)));
        let mut screen = Screen::mount(unit);
        screen.pump(300).await;
        screen.click_control(rescan);
        until(&mut screen, "the start", |html| html.contains("Busy: true")).await;
        let html = until(&mut screen, "the run", |html| html.contains("2/7 passes")).await;
        assert!(off(&html), "{html}");
        if stopped {
            screen.click_control("stop-inspection");
        } else {
            own.state().job = Some(("p1".into(), "failed", json!(null)));
        }
        let html = until(&mut screen, "its end", |html| {
            !html.contains(STOP) && html.contains("Read again: 1")
        })
        .await;
        assert!(!off(&html), "{html}");
        assert_eq!(own.state().stopped, 1);
    }
}
