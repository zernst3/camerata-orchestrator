//! The Queue and the decision store agree: after Review or another window has written to the
//! store, while a batch is on its way and while the server is away.
//!
//! The real screen (`ScanResults`) runs over a stub server that keeps the decisions it takes and
//! refuses one made over another decision, as the real one does. A test holds its answers back or
//! takes it away, so nothing here depends on how long anything takes.

use std::sync::{Arc, Mutex};

use axum07::extract::State;
use axum07::http::StatusCode;
use axum07::routing::{get, post};
use axum07::{Json, Router};
use camerata_api_types::decisions::{
    latest_on_row, Decision, DecisionError, DecisionRecorded, DecisionState, NewDecisionReq,
    PostDecisionsReq, Scope, DECISION_CHANGED_CODE, DECISION_CHANGED_MESSAGE,
};
use camerata_api_types::review_view::{ExportGateView, HeldRow, HoldReason};
use serde_json::{json, Value};
use tokio::sync::watch;

use super::*;
use crate::click_harness::Mounted;

const RULE: &str = "R-A";
const EVIDENCE_GONE: &str = "the evidence re-check held 1 finding(s) for review";
const FIRST: usize = 3;
const SECOND: usize = 7;
const THIRD: usize = 11;
/// The part of the inspection that did not run, and does not run on the next try either.
const PART: &str = "the part that did not run";

fn key_of(line: usize) -> String {
    format!("acme/api\0src/a.rs\0{line:016x}\x000")
}

fn scan_with(lines: &[usize]) -> Value {
    let rows: Vec<Value> = lines
        .iter()
        .map(|line| {
            json!({
                "repo": "acme/api", "path": "src/a.rs", "line": line, "rule_id": RULE,
                "severity": "medium", "snippet": format!("code at {line}"), "detail": "d",
                "status": "active", "kind": "deviation", "deviating_sites": lines.len(),
                "assessed_sites": 40, "convention_label": "URI versioning",
                "site_key": key_of(*line),
            })
        })
        .collect();
    json!({
        "repos": ["acme/api"], "files_scanned": 1, "findings": rows,
        "proposed_rules": [], "gated": false
    })
}

#[derive(Default)]
struct Held {
    records: Vec<Decision>,
    /// The row of every decision that arrived, refused ones too.
    arrived: Vec<String>,
    active: String,
    draft: Value,
    gone: bool,
    /// The next decision is stored and its answer lost.
    lose_an_answer: bool,
    /// How often **Run what remains** was started, and what the run ends with once it is over.
    resumed: usize,
    resumed_report: Option<Value>,
    /// No decision is taken, while everything else is answered.
    takes_no_decision: bool,
    /// The row an export's evidence check holds, and whether an export has found it.
    evidence_gone_at: Option<usize>,
    hold_found: bool,
    /// How many changes the last export was told are not stored.
    unsynced_at_export: usize,
}

/// The server. `answers` is false while it holds back the answer to a decision.
#[derive(Clone)]
struct Server {
    held: Arc<Mutex<Held>>,
    answers: Arc<watch::Sender<bool>>,
}

impl Server {
    /// Serve a project whose saved draft holds `waiting` on top of the inspection of `lines`.
    async fn start(lines: &[usize], waiting: &[usize]) -> (Self, camerata_test_env::EnvGuard) {
        let confirmed = Disposition {
            state: TriageState::Confirmed,
            ..Disposition::default()
        };
        let pending: std::collections::HashMap<String, Disposition> = waiting
            .iter()
            .map(|line| (key_of(*line), confirmed.clone()))
            .collect();
        let stamps: std::collections::HashMap<String, Value> = waiting
            .iter()
            .map(|line| {
                let stamp = json!({ "run_id": "insp-1", "at": "2026-12-22T09:00:00Z", "seen": "" });
                (key_of(*line), stamp)
            })
            .collect();
        let server = Self {
            held: Arc::new(Mutex::new(Held {
                active: "p1".to_string(),
                draft: json!({
                    "scan": scan_with(&[]), "audit": scan_with(lines),
                    "dispositions": pending, "pending_stamps": stamps,
                }),
                ..Held::default()
            })),
            answers: Arc::new(watch::channel(true).0),
        };
        let app = Router::new()
            .route("/api/onboard/draft", get(draft).post(|| async { "{}" }))
            .route("/api/projects/active", get(active))
            .route("/api/projects/:id/decisions", post(decide).get(decisions))
            .route("/api/projects/:id/review/export-gate", get(export_gate))
            .route("/api/projects/:id/product-export", post(export))
            .route(
                "/api/inspections/run-1/plan",
                get(|| async { Json(json!({ "text": "One part would run.", "refusal": null })) }),
            )
            .route("/api/inspections/run-1/resume", post(resume))
            .route("/api/onboard/audit/job/job-1", get(job))
            .with_state(server.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("a port");
        let at = format!("http://{}", listener.local_addr().expect("an address"));
        tokio::spawn(async move { axum07::serve(listener, app).await });
        (
            server,
            camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", at),
        )
    }

    fn with<R>(&self, look: impl FnOnce(&mut Held) -> R) -> R {
        look(&mut self.held.lock().expect("the server"))
    }

    fn go_away(&self, gone: bool) {
        self.with(|held| held.gone = gone);
    }

    /// Review, or another window, decides the row.
    fn decide_elsewhere(&self, line: usize, state: DecisionState, reason: &str) {
        self.with(|held| held.record(&key_of(line), state, reason, "2026-12-22T10:00:00Z"));
    }

    fn arrived(&self) -> usize {
        self.with(|held| held.arrived.len())
    }

    /// The live decision on the row, and how many records it has.
    fn holds(&self, line: usize) -> (Option<DecisionState>, usize) {
        let key = key_of(line);
        self.with(|held| {
            (
                latest_on_row(&held.records, &key).map(|d| d.state.clone()),
                held.records.iter().filter(|d| d.key == key).count(),
            )
        })
    }
}

impl Held {
    fn record(&mut self, key: &str, state: DecisionState, reason: &str, at: &str) -> Decision {
        let decision = Decision {
            ruling_scope: None,
            id: format!("dec-{}", self.records.len() + 1),
            key: key.to_string(),
            state,
            reason: reason.to_string(),
            scope: Scope::Site,
            applies_to: Vec::new(),
            except: Vec::new(),
            inherited_from: None,
            decided_by: "reviewer".to_string(),
            decided_at: at.to_string(),
            run_id: "insp-1".to_string(),
            engine_version: "test".to_string(),
            needed_me: None,
            sample_verdict: None,
            confirmed_by_client: None,
            kept_own: Vec::new(),
            replaces: None,
            revoked_at: None,
        };
        self.records.push(decision.clone());
        decision
    }
}

type Answer = Result<Json<Value>, StatusCode>;

/// The release gate: clear until an export has found the row whose evidence is gone. No decision
/// here releases the hold, as in the real one for a decision made before it.
async fn export_gate(State(server): State<Server>) -> Json<ExportGateView> {
    let mut gate = ExportGateView::default();
    server.with(|held| {
        if let Some(line) = held.evidence_gone_at.filter(|_| held.hold_found) {
            gate.held.push(HeldRow {
                key: key_of(line),
                path: "src/a.rs".to_string(),
                line,
                rule_id: RULE.to_string(),
                reason: HoldReason::EvidenceUnverified,
                detail: String::new(),
                node_id: String::new(),
            });
        }
    });
    Json(gate)
}

/// A client export: refused, with the hold its evidence check records.
async fn export(State(server): State<Server>, Json(req): Json<Value>) -> (StatusCode, Json<Value>) {
    server.with(|held| {
        held.hold_found = true;
        let unsynced = req["options"]["unsynced_changes"].as_array();
        held.unsynced_at_export = unsynced.map_or(0, Vec::len);
    });
    let refusal = json!({ "gate": "evidence_recheck_hold", "message": EVIDENCE_GONE });
    (StatusCode::UNPROCESSABLE_ENTITY, Json(refusal))
}

async fn draft(State(server): State<Server>) -> Json<Value> {
    Json(server.with(|held| held.draft.clone()))
}

async fn active(State(server): State<Server>) -> Answer {
    server.with(|held| match held.gone {
        true => Err(StatusCode::BAD_GATEWAY),
        false => Ok(Json(
            json!({ "id": held.active, "name": "Acme", "client_name": "" }),
        )),
    })
}

async fn decisions(
    State(server): State<Server>,
    axum07::extract::Path(id): axum07::extract::Path<String>,
) -> Answer {
    server.with(|held| match held.gone {
        true => Err(StatusCode::BAD_GATEWAY),
        false => Ok(Json(json!({
            "decisions": if id == "p1" { held.records.clone() } else { Vec::new() },
            "standings": [], "migrated_from_draft": true, "latest_run_id": "insp-1"
        }))),
    })
}

async fn decide(
    State(server): State<Server>,
    Json(req): Json<PostDecisionsReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let PostDecisionsReq::Decide(req) = req else {
        return Err((StatusCode::BAD_REQUEST, Json(Value::Null)));
    };
    let NewDecisionReq {
        key,
        state,
        reason,
        seen_decision,
        decided_at,
        ..
    } = *req;
    let gone = server.with(|held| {
        let gone = held.gone || held.takes_no_decision;
        if !gone {
            held.arrived.push(key.clone());
        }
        gone
    });
    if gone {
        return Err((StatusCode::BAD_GATEWAY, Json(Value::Null)));
    }
    let mut answers = server.answers.subscribe();
    let _ = answers.wait_for(|answers| *answers).await;
    server.with(|held| {
        if held.gone {
            return Err((StatusCode::BAD_GATEWAY, Json(Value::Null)));
        }
        let live = latest_on_row(&held.records, &key).map(|d| d.id.clone());
        if seen_decision.is_some_and(|seen| seen != live.unwrap_or_default()) {
            let refusal = DecisionError {
                ok: false,
                code: DECISION_CHANGED_CODE.to_string(),
                message: DECISION_CHANGED_MESSAGE.to_string(),
            };
            return Err((StatusCode::CONFLICT, Json(json!(refusal))));
        }
        let decision = held.record(&key, state, &reason, &decided_at);
        if std::mem::take(&mut held.lose_an_answer) {
            return Err((StatusCode::BAD_GATEWAY, Json(Value::Null)));
        }
        Ok(Json(json!(DecisionRecorded {
            decision,
            replaced: 0,
            inherited_count: 0,
        })))
    })
}

async fn resume(State(server): State<Server>) -> Json<Value> {
    server.with(|held| held.resumed += 1);
    Json(json!({ "job_id": "job-1" }))
}

async fn job(State(server): State<Server>) -> Json<Value> {
    let (report, project) = server.with(|held| (held.resumed_report.clone(), held.active.clone()));
    let status = if report.is_some() { "done" } else { "running" };
    Json(json!({
        "job": { "project_id": project, "status": status, "done": 0, "total": 1, "findings": [],
                 "report": report, "message": null },
        "idle_ms": null, "cancel_requested": false
    }))
}

/// The inspection of `lines`, saved as a run, with one part of it not checked.
fn unfinished(lines: &[usize]) -> Value {
    let mut report = scan_with(lines);
    report["run_id"] = json!("run-1");
    report["failed_passes"] = json!([{
        "repo": "acme/api", "pass": PART, "reason": "the service was overloaded",
        "files_not_reviewed": 1, "class": "transport"
    }]);
    report
}

const LEAVE: &str = "leave-the-results";

/// The open project: its results and a way out of them and back.
fn project() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(None::<ScanReportView>));
    use_context_provider(|| Signal::new(CockpitView::Stories));
    use_context_provider(AuditJobs::default);
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    use_context_provider(DecisionDesks::default);
    let mut left = use_signal(|| false);
    let report: ScanReportView =
        serde_json::from_value(scan_with(&[])).expect("the scan the draft belongs to");
    rsx! {
        button { "data-control": LEAVE, onclick: move |_| left.toggle(), "Leave" }
        if left() {
            p { "Another screen" }
        } else {
            ScanResults { report }
        }
    }
}

async fn queue_reads(screen: &mut Mounted, counts: &str) -> String {
    let counts = counts.to_string();
    screen
        .until(&counts.clone(), move |html| html.contains(&counts))
        .await
}

/// Open Review and wait until the Queue is gone.
async fn open_review(screen: &mut Mounted) {
    screen.click("review-open");
    screen
        .until("Review", |html| !html.contains("Undecided"))
        .await;
}

/// Pump until the server is where the test wants it.
async fn until_server(screen: &mut Mounted, what: &str, ready: impl Fn() -> bool) {
    for _ in 0..400 {
        if ready() {
            return;
        }
        screen.pump(20).await;
    }
    panic!("the server never got there: {what}");
}

fn not_stored(html: &str) -> bool {
    html.contains(&UNSENT_DECISIONS[..40])
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_decision_made_in_review_is_decided_in_the_queue_too() {
    let _old = crate::cockpit::old_screens::for_this_test();
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    queue_reads(&mut screen, "Undecided 2 of 2").await;

    open_review(&mut screen).await;
    server.decide_elsewhere(FIRST, DecisionState::FalsePositive, "a test id");
    screen.click("kind-tab-Queue");
    let html = queue_reads(&mut screen, "Undecided 1 of 2").await;
    assert!(html.contains("FP 1"), "{html}");

    // A group action takes what the Queue shows as undecided and leaves Review's decision alone.
    screen.click(super::queue_table::CONFIRM_ALL_CONTROL);
    until_server(&mut screen, "the group's decision", || {
        server.holds(SECOND).0.is_some()
    })
    .await;
    queue_reads(&mut screen, "Undecided 0 of 2").await;
    assert_eq!(server.holds(SECOND), (Some(DecisionState::Confirmed), 1));
    assert_eq!(server.holds(FIRST), (Some(DecisionState::FalsePositive), 1));
}

/// The server goes away with a decision waiting. The screen says so, also after a visit to Review
/// that finds it still away, and the decision is stored once it is back.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_decision_waits_for_the_server_through_a_visit_to_review() {
    let _old = crate::cockpit::old_screens::for_this_test();
    let (server, _env) = Server::start(&[FIRST, SECOND], &[FIRST]).await;
    server.answers.send_replace(false);
    let mut screen = Mounted::mount_app(project);
    until_server(&mut screen, "the first try", || server.arrived() == 1).await;
    // The first try is lost with the server.
    server.go_away(true);
    server.answers.send_replace(true);
    screen.until("the line", not_stored).await;

    open_review(&mut screen).await;
    screen.click("kind-tab-Queue");
    let html = queue_reads(&mut screen, "Undecided 1 of 2").await;
    assert!(not_stored(&html), "still said: {html}");
    assert!(
        !html.contains("Decisions not loaded"),
        "one line, not two that disagree: {html}"
    );

    server.go_away(false);
    screen
        .until("the line leaves", |html| !not_stored(html))
        .await;
    assert_eq!(server.holds(FIRST), (Some(DecisionState::Confirmed), 1));
}

/// A decision waited while the same row was decided in Review: the newer one stands with its
/// reason, and the screen names the row.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_waiting_decision_never_replaces_a_newer_one() {
    let _old = crate::cockpit::old_screens::for_this_test();
    let (server, _env) = Server::start(&[FIRST, SECOND], &[FIRST]).await;
    server.decide_elsewhere(FIRST, DecisionState::FalsePositive, "called by reflection");
    let mut screen = Mounted::mount_app(project);
    let html = screen
        .until("what gave way", |html| {
            html.contains("was decided again elsewhere")
        })
        .await;
    assert!(
        html.contains("src/a.rs:3 was decided again elsewhere and is False positive now"),
        "{html}"
    );
    queue_reads(&mut screen, "FP 1").await;
    assert_eq!(server.holds(FIRST), (Some(DecisionState::FalsePositive), 1));
}

/// Review is opened and closed while a batch is being stored: every decision arrives once.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_visit_to_review_during_a_batch_stores_nothing_twice() {
    let _old = crate::cockpit::old_screens::for_this_test();
    let lines: Vec<usize> = (1..=12).collect();
    let (server, _env) = Server::start(&lines, &lines).await;
    server.answers.send_replace(false);
    let mut screen = Mounted::mount_app(project);
    until_server(&mut screen, "the first decision", || server.arrived() == 1).await;

    open_review(&mut screen).await;
    screen.click("kind-tab-Queue");
    screen.pump(100).await;
    assert_eq!(server.arrived(), 1, "one request is out at a time");
    server.answers.send_replace(true);
    until_server(&mut screen, "the whole batch", || {
        lines.iter().all(|line| server.holds(*line).0.is_some())
    })
    .await;
    queue_reads(&mut screen, "Confirmed 12").await;
    screen.pump(300).await;
    assert_eq!(server.arrived(), 12);
}

/// The server is away when the results open: what the saved draft holds is kept, and **Retry**
/// finds the project and stores it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn results_opened_without_the_server_keep_the_decision_that_waited() {
    let _old = crate::cockpit::old_screens::for_this_test();
    let (server, _env) = Server::start(&[FIRST, SECOND], &[FIRST]).await;
    server.go_away(true);
    let mut screen = Mounted::mount_app(project);
    screen
        .until("the line with Retry", |html| {
            html.contains("Decisions not loaded")
        })
        .await;
    server.go_away(false);
    screen.click(DECISIONS_RETRY_CONTROL);
    queue_reads(&mut screen, "Undecided 1 of 2").await;
    until_server(&mut screen, "the decision", || {
        server.holds(FIRST).0.is_some()
    })
    .await;
    assert_eq!(server.holds(FIRST), (Some(DecisionState::Confirmed), 1));
}

/// Another window opens another project on the same server: this one keeps its own decisions.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_results_keep_their_project_when_another_window_opens_one() {
    let _old = crate::cockpit::old_screens::for_this_test();
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    server.decide_elsewhere(FIRST, DecisionState::Confirmed, "");
    let mut screen = Mounted::mount_app(project);
    queue_reads(&mut screen, "Undecided 1 of 2").await;

    server.with(|held| held.active = "p2".to_string());
    open_review(&mut screen).await;
    server.decide_elsewhere(SECOND, DecisionState::Confirmed, "");
    screen.click("kind-tab-Queue");
    queue_reads(&mut screen, "Undecided 0 of 2").await;
}

/// The reviewer leaves the results with a decision on its way: it is stored all the same, and the
/// results show it when they are opened again.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn leaving_the_results_leaves_no_decision_behind() {
    let _old = crate::cockpit::old_screens::for_this_test();
    let (server, _env) = Server::start(&[FIRST, SECOND], &[FIRST, SECOND]).await;
    server.answers.send_replace(false);
    let mut screen = Mounted::mount_app(project);
    until_server(&mut screen, "the first decision", || server.arrived() == 1).await;
    screen.click(LEAVE);
    screen
        .until("another screen", |html| html.contains("Another screen"))
        .await;
    server.answers.send_replace(true);
    until_server(&mut screen, "both decisions", || {
        server.holds(FIRST).0.is_some() && server.holds(SECOND).0.is_some()
    })
    .await;
    screen.click(LEAVE);
    queue_reads(&mut screen, "Undecided 0 of 2").await;
    assert_eq!(server.arrived(), 2);
}

/// The store took the decision and its answer was lost: the task reads the store, finds it there
/// and sends it no second time. The line leaves and the row stays decided.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_decision_whose_answer_was_lost_is_found_in_the_store() {
    let _old = crate::cockpit::old_screens::for_this_test();
    let (server, _env) = Server::start(&[FIRST, SECOND], &[FIRST]).await;
    server.with(|held| held.lose_an_answer = true);
    let mut screen = Mounted::mount_app(project);
    screen.until("the line", not_stored).await;
    screen
        .until("the line leaves", |html| !not_stored(html))
        .await;
    queue_reads(&mut screen, "Undecided 1 of 2").await;
    assert_eq!(server.arrived(), 1);
    assert_eq!(server.holds(FIRST), (Some(DecisionState::Confirmed), 1));
}

/// The same, and another window takes the decision back before this one knows that it was stored:
/// that is the newer word. The row reads undecided and the screen names it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_decision_taken_back_in_another_window_after_a_lost_answer_stays_taken_back() {
    let _old = crate::cockpit::old_screens::for_this_test();
    let (server, _env) = Server::start(&[FIRST, SECOND], &[FIRST]).await;
    server.with(|held| held.lose_an_answer = true);
    let mut screen = Mounted::mount_app(project);
    until_server(&mut screen, "the decision", || server.holds(FIRST).1 == 1).await;
    server.with(|held| held.records[0].revoked_at = Some("2026-12-22T10:00:00Z".to_string()));
    let html = screen
        .until("what gave way", |html| {
            html.contains("was decided again elsewhere")
        })
        .await;
    assert!(
        html.contains("src/a.rs:3 was decided again elsewhere and is Unresolved now"),
        "{html}"
    );
    queue_reads(&mut screen, "Undecided 2 of 2").await;
    assert_eq!(server.holds(FIRST), (None, 1));
    assert_eq!(server.arrived(), 1);
}

/// **Run what remains** is pressed while a decision is on its way to the store. The row stays
/// decided while the parts run and when their result takes the place of the rows, the decision is
/// stored once, and the part that failed again is still named as not checked.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn run_what_remains_keeps_the_decision_that_waits_and_the_part_that_fails_again() {
    let _old = crate::cockpit::old_screens::for_this_test();
    let (server, _env) = Server::start(&[FIRST, SECOND], &[FIRST]).await;
    server.with(|held| held.draft["audit"] = unfinished(&[FIRST, SECOND]));
    server.answers.send_replace(false);
    let mut screen = Mounted::mount_app(project);
    until_server(&mut screen, "the decision on its way", || {
        server.arrived() == 1
    })
    .await;
    let html = queue_reads(&mut screen, "Undecided 1 of 2").await;
    assert!(html.contains(PART), "{html}");

    screen.click(RUN_WHAT_REMAINS_CONTROL);
    screen
        .until("the plan", |html| html.contains("One part would run."))
        .await;
    screen.click(RESUME_CONFIRM_CONTROL);
    until_server(&mut screen, "the run", || {
        server.with(|held| held.resumed) == 1
    })
    .await;
    queue_reads(&mut screen, "Undecided 1 of 2").await;

    // The run ends with a new row, and with the same part failed again.
    server.with(|held| held.resumed_report = Some(unfinished(&[FIRST, SECOND, THIRD])));
    let html = queue_reads(&mut screen, "Undecided 2 of 3").await;
    assert!(html.contains("Confirmed 1"), "{html}");
    assert!(html.contains(PART), "still named as not checked: {html}");
    assert_eq!(server.holds(FIRST), (None, 0), "it is still on its way");

    server.answers.send_replace(true);
    until_server(&mut screen, "the decision", || {
        server.holds(FIRST).0.is_some()
    })
    .await;
    queue_reads(&mut screen, "Undecided 2 of 3").await;
    screen.pump(300).await;
    assert_eq!(server.holds(FIRST), (Some(DecisionState::Confirmed), 1));
    assert_eq!(server.arrived(), 1, "sent once");
}

/// Pump until `ready`, and require `always` of every page drawn on the way.
async fn until_with(
    screen: &mut Mounted,
    what: &str,
    always: impl Fn(&str) -> bool,
    ready: impl Fn(&str) -> bool,
) {
    for _ in 0..400 {
        screen.pump(10).await;
        let html = dioxus_ssr::render(&screen.vdom);
        assert!(always(&html), "until {what}: {html}");
        if ready(&html) {
            return;
        }
    }
    panic!("never reached: {what}");
}

/// The Confirmed decision on `FIRST` is not stored yet when an export is refused for a hold it
/// found on the row `gone`. The decision is on the screen at every moment, the hold shows, and
/// the decision is stored once and with the moment it was made.
async fn an_export_is_refused_while_a_decision_waits(gone: usize) {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[FIRST]).await;
    server.with(|held| {
        held.takes_no_decision = true;
        held.evidence_gone_at = Some(gone);
    });
    let mut screen = Mounted::mount_app(project);
    screen.until("the line", not_stored).await;
    let decided = |html: &str| html.contains("Undecided 1 of 2") && html.contains("Confirmed 1");
    let held = |html: &str| html.contains("export-blocked");
    let html = queue_reads(&mut screen, "Undecided 1 of 2").await;
    assert!(decided(&html) && !held(&html), "{html}");

    screen.click(EXPORT_CONTROL);
    until_with(&mut screen, "the hold", decided, held).await;
    assert_eq!(server.with(|held| held.unsynced_at_export), 1);
    assert_eq!(server.holds(FIRST), (None, 0), "still not stored");

    server.with(|held| held.takes_no_decision = false);
    until_with(
        &mut screen,
        "the line leaves",
        |html| decided(html) && held(html),
        |html| !not_stored(html),
    )
    .await;
    screen.pump(600).await;
    let html = dioxus_ssr::render(&screen.vdom);
    assert!(decided(&html) && held(&html), "{html}");
    assert_eq!(server.arrived(), 1);
    assert_eq!(server.holds(FIRST), (Some(DecisionState::Confirmed), 1));
    let made = server.with(|held| held.records[0].decided_at.clone());
    assert_eq!(made, "2026-12-22T09:00:00Z", "the moment of the decision");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_refused_export_with_a_hold_on_another_row_keeps_the_decision_that_waits() {
    let _old = crate::cockpit::old_screens::for_this_test();
    an_export_is_refused_while_a_decision_waits(SECOND).await;
}

/// The hold is on the row whose decision waits: it was made before the hold was known, so it is
/// stored with its own moment and the row stays held.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_refused_export_with_a_hold_on_the_row_that_waits_shows_both() {
    let _old = crate::cockpit::old_screens::for_this_test();
    an_export_is_refused_while_a_decision_waits(FIRST).await;
}
