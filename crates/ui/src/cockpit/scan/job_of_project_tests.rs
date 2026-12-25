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

use super::inspection_screen_tests::Screen;
use crate::cockpit::{CockpitScreen, CockpitShell};

/// What the servers of a test answer from, and what they were asked for.
#[derive(Default)]
struct State {
    /// The project that is open.
    open: String,
    /// The server does not say which project is open.
    silent: bool,
    drafts: HashMap<String, Value>,
    /// Every draft that was saved, with its project.
    saved: Vec<(String, Value)>,
    /// `job-1`: its project, where it stands and its report.
    job: Option<(String, &'static str, Value)>,
    started: usize,
    stopped: usize,
    /// Why a stop is refused.
    no_stop: Option<&'static str>,
}

/// A server on the data folder `folder` with the projects `p1` and `p2`.
#[derive(Clone)]
struct Camerata {
    folder: &'static str,
    state: Arc<Mutex<State>>,
}

impl Camerata {
    fn on(folder: &'static str) -> Self {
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

    async fn serve(&self) -> MockServer {
        let server = MockServer::start().await;
        Mock::given(any())
            .respond_with(self.clone())
            .with_priority(10)
            .mount(&server)
            .await;
        super::preflight_start_tests::mount_open_plan(&server).await;
        server
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    /// The paths of the findings in the drafts saved for `project`, one for each save.
    fn saved_for(&self, project: &str) -> Vec<Option<String>> {
        let state = self.state();
        let of_project = state.saved.iter().filter(|(p, _)| p == project);
        of_project
            .map(|(_, draft)| Some(draft["audit"]["findings"][0]["path"].as_str()?.to_string()))
            .collect()
    }

    fn end_the_job(&self) {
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
            ("GET", "/api/projects/active") if state.silent => ResponseTemplate::new(503),
            ("GET", "/api/projects/active") => ok(project(&state.open)),
            ("POST", "/api/projects/active") => {
                let asked: Value = serde_json::from_slice(&request.body).unwrap();
                state.open = asked["id"].as_str().unwrap().to_string();
                ok(json!({ "ok": true }))
            }
            ("GET", "/api/onboard/draft") => ok(json!(state.drafts.get(&state.open))),
            ("POST", "/api/onboard/draft") if of.as_deref() == Some(&state.open) => {
                let draft: Value = serde_json::from_slice(&request.body).unwrap();
                let open = state.open.clone();
                state.drafts.insert(open.clone(), draft.clone());
                state.saved.push((open, draft));
                ok(json!({ "ok": true }))
            }
            ("POST", "/api/onboard/draft") => ResponseTemplate::new(409).set_body_json(json!({
                "ok": false, "code": DRAFT_OF_ANOTHER_PROJECT, "message": "Not open.",
            })),
            ("GET", at) if at.ends_with("/decisions") => ok(json!({
                "decisions": [], "standings": [], "migrated_from_draft": true,
                "latest_run_id": "insp-1",
            })),
            ("POST", "/api/onboard/audit/start") => {
                state.started += 1;
                state.job = Some((of.unwrap_or(state.open.clone()), "running", json!(null)));
                ok(json!({ "job_id": "job-1" }))
            }
            ("GET", "/api/onboard/audit/job/job-1") => {
                ok(state
                    .job
                    .as_ref()
                    .map_or(json!(null), |(p, status, report)| {
                        json!({
                            "job": {
                                "status": status, "done": 2, "total": 7, "findings": [],
                                "report": report, "message": null, "project_id": p,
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
                if let Some(job) = &mut state.job {
                    job.1 = "cancelled";
                }
                ResponseTemplate::new(204)
            }
            _ => ResponseTemplate::new(404),
        }
    }
}

/// The review of `p2`, the report of the inspection and the report of the other folder's job. They
/// differ in the number of findings, which is what the screen shows of them first.
const OF_P2: &[&str] = &["src/b.rs"];
const REPORT: &[&str] = &["src/a.rs", "src/a2.rs"];
const THEIRS: &[&str] = &["src/x.rs", "src/x2.rs", "src/x3.rs"];

/// Whether the page shows `found`.
fn shows(html: &str, found: &[&str]) -> bool {
    let n = found.len();
    html.contains(&format!("<span class=\"scan-stat-n\">{n}</span> findings"))
}

/// A scan of `repo` with one rule and a finding in each file of `found`.
fn scan(repo: &str, found: &[&str]) -> Value {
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

fn cockpit() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(CockpitScreen::InProject));
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    rsx! { CockpitShell {} }
}

/// Pump until the page satisfies `ready`, or fail with the page.
async fn until(screen: &mut Screen, what: &str, ready: impl Fn(&str) -> bool) -> String {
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

const START: &str = "Inspect code against selected rules";
const STOP: &str = "Stop inspection";

/// The Inspection screen of `p1`, with an inspection started and running.
async fn started_in_p1() -> Screen {
    let mut screen = Screen::mount(cockpit);
    until(&mut screen, "the rules of p1", |html| html.contains(START)).await;
    screen.pump(300).await;
    screen.type_into("inspection-spend-limit", "50");
    screen.pump(200).await;
    screen.click_tour("run-inspection");
    until(&mut screen, "the pre-flight", |html| {
        html.contains("Projected cost")
    })
    .await;
    screen.click("preflight-start");
    until(&mut screen, "the run", |html| {
        html.contains(STOP) && html.contains("2/7 passes")
    })
    .await;
    screen
}

/// Open `project` from the Rules screen and go to its Inspection screen.
async fn open(screen: &mut Screen, project: &str) {
    screen.click_control("nav-rules");
    let chip = format!("open-{project}");
    until(screen, "the projects", |html| html.contains(&chip)).await;
    screen.click_control(&chip);
    screen.pump(300).await;
    screen.click_tour("nav-onboard");
    screen.pump(300).await;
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
        shows(html, OF_P2) && html.contains("2/7 passes")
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
    screen.click_control("nav-projects");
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
        html.contains("nav-rules")
    })
    .await;
    open(&mut screen, "p1").await;
    let html = until(&mut screen, "the run", |html| {
        html.contains(START) && html.contains("2/7 passes")
    })
    .await;
    assert_eq!(html.matches(STOP).count(), 1, "{html}");
    let start = super::inspection_screen_tests::tag_of(&html, "run-inspection");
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
    let mut screen = Screen::mount(cockpit);
    until(&mut screen, "the rules of p1", |html| html.contains(START)).await;

    screen.click_control("nav-rules");
    until(&mut screen, "the projects", |html| html.contains("open-p2")).await;
    screen.click_control("open-p2");
    screen.pump(300).await;
    own.state().silent = true;
    screen.click_tour("nav-onboard");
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
