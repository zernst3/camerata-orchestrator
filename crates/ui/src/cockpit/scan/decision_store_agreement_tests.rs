//! The one table and the decision store agree: after another window has written to the store, while a batch is on its way and while the server is away.
//!
//! The real screen (`ScanResults`) runs over a stub server that keeps the decisions it takes and
//! refuses one made over another decision, as the real one does. A test holds its answers back or
//! takes it away, so nothing here depends on how long anything takes.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use axum07::extract::{Path, Query, State};
use axum07::http::StatusCode;
use axum07::routing::{get, post};
use axum07::{Json, Router};
use camerata_api_types::decisions::{
    latest_on_row, Decision, DecisionError, DecisionRecorded, DecisionState, NewDecisionReq,
    PostDecisionsReq, RevokeReq, Scope, ALREADY_TAKEN_BACK_CODE, DECISION_CHANGED_CODE,
    DECISION_CHANGED_MESSAGE, TAKEN_BACK_BEFORE_MESSAGE,
};
use camerata_api_types::review_view::{ExportGateView, HeldRow, HoldReason};
use camerata_ui_core::decide_now::HANDED_OVER_MS;
use serde_json::{json, Value};
use tokio::sync::watch;

mod off_screen;
mod whole;

use super::*;
use crate::click_harness::Mounted;
use crate::cockpit::review_stub::{self, under};

const RULE: &str = "R-A";
const EVIDENCE_GONE: &str = "the evidence re-check held 1 finding(s) for review";
const FIRST: usize = 3;
const DISK_FULL: &str = "the decision could not be written: the disk is full";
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
        "repos": ["acme/api"], "files_scanned": 1, "code_chars": 4000, "findings": rows,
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
    /// How often the saved draft was read, and whether nobody can read it.
    draft_reads: usize,
    draft_gone: bool,
    gone: bool,
    /// The next decision is stored and its answer lost.
    lose_an_answer: bool,
    /// How often **Run what remains** was started, and what the run ends with once it is over.
    resumed: usize,
    resumed_report: Option<Value>,
    /// The project of every read of the review.
    reviewed: Vec<String>,
    /// How often the store's own list was read.
    store_reads: usize,
    /// No decision on a row is taken, while everything else is answered.
    takes_no_decision: bool,
    /// The same for a decision on a group.
    takes_no_group: bool,
    /// The same for an undo.
    takes_no_undo: bool,
    /// The row whose decision the server fails to write, while it answers everything else.
    fails_at: Option<usize>,
    /// The draft the screen saved last.
    saved: Value,
    /// The row an export's evidence check holds, and whether an export has found it.
    evidence_gone_at: Option<usize>,
    hold_found: bool,
    /// The held row was decided with its group, and that decision does not count any more.
    hold_stopped: bool,
    /// How many changes the last export was told are not stored.
    unsynced_at_export: usize,
    /// When each of them was decided.
    decided_at_export: Vec<String>,
    /// Every export that arrived, with the number of records the store held for it.
    exports: Vec<usize>,
    /// How many of the records the last export found were in force.
    in_force_at_export: usize,
    /// Every decision that was asked for, the ones without an answer too.
    asked: Vec<NewDecisionReq>,
    /// Every record taken back, and the refusal the next decisions get.
    revoked: Vec<String>,
    refuses: Option<String>,
    /// The next decision was taken back by another window while it was on its way.
    taken_back_before: bool,
    /// When the last apply to kept rows says that it was asked for.
    apply_asked_at: Value,
    /// The rows it names.
    apply_seen: Value,
    /// Every row is in the Engine Check's sample.
    sampled: bool,
    /// The edits and the Engine Check answers that are stored.
    edits: Vec<Value>,
    verdicts: Vec<Value>,
}

/// The server. `answers` is false while it holds back the answer to a decision.
#[derive(Clone)]
struct Server {
    held: Arc<Mutex<Held>>,
    answers: Arc<watch::Sender<bool>>,
    /// The same for a read of the store.
    store_answers: Arc<watch::Sender<bool>>,
    /// The same for the question which project is open.
    project_answers: Arc<watch::Sender<bool>>,
    /// The same for the reads of the table's rows, and how many wait.
    row_answers: Arc<watch::Sender<bool>>,
    rows_waiting: Arc<AtomicUsize>,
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
            store_answers: Arc::new(watch::channel(true).0),
            project_answers: Arc::new(watch::channel(true).0),
            row_answers: Arc::new(watch::channel(true).0),
            rows_waiting: Arc::default(),
        };
        let app = Router::new()
            .route("/api/onboard/draft", get(draft).post(save_draft))
            .route("/api/projects/active", get(active))
            .route("/api/projects/:id/decisions", post(decide).get(decisions))
            .route("/api/projects/:id/decisions/:of/revoke", post(revoke))
            .route(
                "/api/projects/:id/decisions/:of/apply-to-kept",
                post(apply_to_kept),
            )
            .route("/api/projects/:id/edits", post(edit))
            .route(
                "/api/projects/:id/review/engine-check/:key",
                post(engine_answer),
            )
            .route("/api/projects/:id/review/export-gate", get(export_gate))
            .route("/api/projects/:id/product-export", post(export))
            .route(
                "/api/projects/:id/product-export/progress",
                get(export_progress),
            )
            .route("/api/projects/:id/review", get(review_shell))
            .route("/api/projects/:id/review/:part", get(review_part))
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

    /// Another window decides the row.
    fn decide_elsewhere(&self, line: usize, state: DecisionState, reason: &str) {
        self.with(|held| held.record(&key_of(line), state, reason, "2026-12-22T10:00:00Z"));
    }

    /// A request that got no answer reaches the store after all.
    fn arrives_late(&self, req: &NewDecisionReq) {
        let (state, reason, at) = (&req.state, req.reason.trim(), &req.decided_at);
        self.with(|held| match &req.scope {
            Scope::Site => held.record(&req.key, state.clone(), reason, at),
            Scope::Node(node) => held.record_group(node, state, reason, &req.except, at),
        });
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

impl Held {
    /// A decision on the group `node`: a record of its own, and one for every row of it that has no
    /// decision yet and is not left out. Answers the group's record.
    fn record_group(
        &mut self,
        node: &str,
        state: &DecisionState,
        reason: &str,
        left_out: &[String],
        at: &str,
    ) -> Decision {
        let mut group = self.record(node, state.clone(), reason, at);
        group.scope = Scope::Node(node.to_string());
        let report = self.resumed_report.as_ref().unwrap_or(&self.draft["audit"]);
        let findings = report["findings"].as_array().cloned().unwrap_or_default();
        for row in review_stub::rows(&findings, &self.records) {
            if row.group_path.iter().any(|n| n == node)
                && row.decision.is_none()
                && !left_out.contains(&row.site_key)
            {
                self.record(&row.site_key, state.clone(), reason, at);
                let of_group = self.records.last_mut().expect("just recorded");
                of_group.inherited_from = Some(group.id.clone());
                group.applies_to.push(row.site_key);
            } else if row.decision.is_some() && row.group_path.iter().any(|n| n == node) {
                group.kept_own.push(row.site_key);
            }
        }
        if let Some(stored) = self.records.iter_mut().find(|d| d.id == group.id) {
            stored.clone_from(&group);
        }
        group
    }
}

type Answer = Result<Json<Value>, StatusCode>;
type Review = (StatusCode, Json<Value>);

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
                stopped: (held.hold_stopped)
                    .then_some(camerata_api_types::decisions::WhyStopped::CodeNotFound),
            });
        }
    });
    Json(gate)
}

async fn review_shell(
    state: State<Server>,
    Path(id): Path<String>,
    asked: Query<BTreeMap<String, String>>,
) -> Review {
    review_part(state, Path((id, String::new())), asked).await
}

/// The review routes, over the rows of the report on screen and the decisions the store holds.
async fn review_part(
    State(server): State<Server>,
    Path((id, part)): Path<(String, String)>,
    asked: Query<BTreeMap<String, String>>,
) -> Review {
    if part == "sites" && !*server.row_answers.borrow() {
        server.rows_waiting.fetch_add(1, Ordering::SeqCst);
        let _ = server.row_answers.subscribe().wait_for(|on| *on).await;
    }
    server.with(|held| {
        held.reviewed.push(id);
        if held.gone {
            return (StatusCode::BAD_GATEWAY, Json(Value::Null));
        }
        let report = held.resumed_report.as_ref().unwrap_or(&held.draft["audit"]);
        let findings = report["findings"].as_array().cloned().unwrap_or_default();
        let rows = review_stub::rows(&findings, &held.records);
        if held.sampled && part == "engine-check" {
            return (StatusCode::OK, Json(review_stub::engine_check(&rows)));
        }
        let mut answer = review_stub::answer(&part, asked, &rows);
        if held.sampled && part.is_empty() {
            answer.1["lanes"]["engine_check"] = json!(rows.len());
            answer.1["lanes"]["engine_check_off"] = json!(false);
        }
        answer
    })
}

/// Once the answers are not held back: whether there is a server at all.
async fn answers(server: &Server) -> Result<(), StatusCode> {
    let mut answers = server.answers.subscribe();
    let _ = answers.wait_for(|answers| *answers).await;
    match server.with(|held| held.gone) {
        true => Err(StatusCode::BAD_GATEWAY),
        false => Ok(()),
    }
}

/// **Apply to them too**: the group's decision on every row that had kept its own.
async fn apply_to_kept(
    State(server): State<Server>,
    Path((_, id)): Path<(String, String)>,
    Json(req): Json<Value>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    server.with(|held| {
        held.arrived.push(format!("apply {id}"));
        held.apply_asked_at = req["decided_at"].clone();
        held.apply_seen = req["seen"].clone();
    });
    answers(&server)
        .await
        .map_err(|status| (status, Json(Value::Null)))?;
    server.with(|held| {
        let refuse = |status, message: &str| {
            let said = json!({ "ok": false, "code": "x", "message": message });
            Err((status, Json(said)))
        };
        let group = held.records.iter().find(|d| d.id == id && d.is_active());
        let Some(mut group) = group.cloned() else {
            return refuse(
                StatusCode::NOT_FOUND,
                "This decision is not there any more.",
            );
        };
        if let Some(message) = &held.refuses {
            return refuse(StatusCode::UNPROCESSABLE_ENTITY, message);
        }
        for key in std::mem::take(&mut group.kept_own) {
            let at = "2026-12-22T11:30:00Z";
            held.record(&key, group.state.clone(), &group.reason, at);
            held.records
                .last_mut()
                .expect("just recorded")
                .inherited_from = Some(id.clone());
            group.applies_to.push(key);
        }
        if let Some(stored) = held.records.iter_mut().find(|d| d.id == id) {
            stored.clone_from(&group);
        }
        Ok(Json(json!(DecisionRecorded {
            kept: Vec::new(),
            inherited_count: group.applies_to.len(),
            decision: group,
            replaced: 0,
        })))
    })
}

/// An edit of a text, on a row or on a group.
async fn edit(State(server): State<Server>, Json(req): Json<Value>) -> Answer {
    server.with(|held| held.arrived.push(format!("edit {}", req["key"])));
    answers(&server).await?;
    server.with(|held| {
        held.edits.push(req.clone());
        Ok(Json(json!({ "edit": {
            "id": format!("edit-{}", held.edits.len()), "key": req["key"], "field": req["field"],
            "old": "", "new": req["new"], "reason": req["reason"], "by": "reviewer",
            "at": "2026-12-22T11:00:00Z", "run_id": "insp-1", "fingerprint_at_edit": "",
        } })))
    })
}

/// A Yes or a No on a card of the Engine Check.
async fn engine_answer(
    State(server): State<Server>,
    Path((_, key)): Path<(String, String)>,
    Json(req): Json<Value>,
) -> Answer {
    server.with(|held| held.arrived.push(format!("answer {key}")));
    answers(&server).await?;
    server.with(|held| {
        held.verdicts.push(req.clone());
        Ok(Json(json!({
            "key": key, "run_id": "insp-1", "right": req["right"], "wrong": req["wrong"],
            "correction": req["correction"], "by": "reviewer", "at": "2026-12-22T11:00:00Z",
        })))
    })
}

/// A client export: refused, with the hold its evidence check records.
async fn export(State(server): State<Server>, Json(req): Json<Value>) -> (StatusCode, Json<Value>) {
    server.with(|held| {
        held.hold_found = true;
        held.exports.push(held.records.len());
        held.in_force_at_export = held.records.iter().filter(|d| d.is_active()).count();
        let unsynced = req["options"]["unsynced_changes"].as_array();
        held.unsynced_at_export = unsynced.map_or(0, Vec::len);
        let at = |c: &Value| c["decided_at"].as_str().unwrap_or_default().to_string();
        held.decided_at_export = unsynced.into_iter().flatten().map(at).collect();
    });
    let refusal = json!({ "gate": "evidence_recheck_hold", "message": EVIDENCE_GONE });
    (StatusCode::UNPROCESSABLE_ENTITY, Json(refusal))
}

async fn draft(State(server): State<Server>) -> Answer {
    server.with(|held| {
        held.draft_reads += 1;
        match held.draft_gone {
            true => Err(StatusCode::BAD_GATEWAY),
            false => Ok(Json(held.draft.clone())),
        }
    })
}

/// The project's latest inspection is `insp-1`, and no export says how far it is.
async fn export_progress(Query(asked): Query<BTreeMap<String, String>>) -> Json<Value> {
    let named = asked.get("inspection").map_or("insp-1", String::as_str);
    Json(json!({ "inspection": named, "running": null }))
}

async fn save_draft(State(server): State<Server>, Json(draft): Json<Value>) -> &'static str {
    server.with(|held| held.saved = draft);
    "{}"
}

async fn active(State(server): State<Server>) -> Answer {
    let mut answers = server.project_answers.subscribe();
    let _ = answers.wait_for(|answers| *answers).await;
    server.with(|held| match held.gone {
        true => Err(StatusCode::BAD_GATEWAY),
        false => Ok(Json(
            json!({ "id": held.active, "name": "Acme", "client_name": "" }),
        )),
    })
}

async fn decisions(State(server): State<Server>, Path(id): Path<String>) -> Answer {
    server.with(|held| held.store_reads += 1);
    let mut answers = server.store_answers.subscribe();
    let _ = answers.wait_for(|answers| *answers).await;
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
    server.with(|held| held.asked.push((*req).clone()));
    let NewDecisionReq {
        key,
        state,
        reason,
        seen_decision,
        decided_at,
        scope,
        except,
        ..
    } = *req;
    let (gone, refuses) = server.with(|held| {
        let gone = held.gone
            || match scope {
                Scope::Site => held.takes_no_decision,
                Scope::Node(_) => held.takes_no_group,
            };
        if !gone {
            held.arrived.push(match &scope {
                Scope::Site => key.clone(),
                Scope::Node(node) => node.clone(),
            });
        }
        (gone, held.refuses.clone())
    });
    if gone {
        return Err((StatusCode::BAD_GATEWAY, Json(Value::Null)));
    }
    if server.with(|held| held.fails_at.is_some_and(|line| key_of(line) == key)) {
        let failed = json!({ "ok": false, "code": "persist", "message": DISK_FULL });
        return Err((StatusCode::INTERNAL_SERVER_ERROR, Json(failed)));
    }
    if let Some(message) = refuses {
        let refusal = DecisionError {
            rows: Vec::new(),
            ok: false,
            code: "locked".to_string(),
            message,
        };
        return Err((StatusCode::UNPROCESSABLE_ENTITY, Json(json!(refusal))));
    }
    let mut answers = server.answers.subscribe();
    let _ = answers.wait_for(|answers| *answers).await;
    server.with(|held| {
        if held.gone {
            return Err((StatusCode::BAD_GATEWAY, Json(Value::Null)));
        }
        if std::mem::take(&mut held.taken_back_before) {
            let refusal = DecisionError {
                rows: Vec::new(),
                ok: false,
                code: ALREADY_TAKEN_BACK_CODE.to_string(),
                message: TAKEN_BACK_BEFORE_MESSAGE.to_string(),
            };
            return Err((StatusCode::CONFLICT, Json(json!(refusal))));
        }
        // A group's rows are looked at one by one where they are written.
        let live = latest_on_row(&held.records, &key).filter(|_| scope == Scope::Site);
        let live = live.map(|d| d.id.clone());
        if seen_decision.is_some_and(|seen| seen != live.unwrap_or_default()) {
            let refusal = DecisionError {
                rows: Vec::new(),
                ok: false,
                code: DECISION_CHANGED_CODE.to_string(),
                message: DECISION_CHANGED_MESSAGE.to_string(),
            };
            return Err((StatusCode::CONFLICT, Json(json!(refusal))));
        }
        let decision = match &scope {
            Scope::Site => held.record(&key, state, &reason, &decided_at),
            Scope::Node(node) => held.record_group(node, &state, &reason, &except, &decided_at),
        };
        if std::mem::take(&mut held.lose_an_answer) {
            return Err((StatusCode::BAD_GATEWAY, Json(Value::Null)));
        }
        Ok(Json(json!(DecisionRecorded {
            kept: Vec::new(),
            decision,
            replaced: 0,
            inherited_count: 0,
        })))
    })
}

async fn revoke(
    State(server): State<Server>,
    Path((_, id)): Path<(String, String)>,
    Json(req): Json<RevokeReq>,
) -> Result<Json<Value>, StatusCode> {
    if server.with(|held| held.gone || held.takes_no_undo) {
        return Err(StatusCode::BAD_GATEWAY);
    }
    let mut answers = server.answers.subscribe();
    let _ = answers.wait_for(|answers| *answers).await;
    server.with(|held| {
        let at = "2026-12-22T12:00:00Z".to_string();
        let live = held
            .records
            .iter_mut()
            .find(|d| d.id == id && d.revoked_at.is_none())
            .ok_or(StatusCode::NOT_FOUND)?;
        live.revoked_at = Some(at.clone());
        let key = live.key.clone();
        let under = |d: &&mut Decision| d.key == key && d.scope == Scope::Site;
        for earlier in held.records.iter_mut().filter(under) {
            if req.whole_row && earlier.revoked_at.is_none() {
                earlier.revoked_at = Some(at.clone());
            }
        }
        held.revoked.push(id.clone());
        if std::mem::take(&mut held.lose_an_answer) {
            return Err(StatusCode::BAD_GATEWAY);
        }
        Ok(Json(json!({ "revoked": [id], "revoked_at": at })))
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
    app(false, || rsx! { p { "Another screen" } })
}

/// The app, on the results or, once they are left, on `other`.
fn app(starts_left: bool, other: fn() -> Element) -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(None::<ScanReportView>));
    use_context_provider(|| Signal::new(CockpitView::Stories));
    use_context_provider(AuditJobs::default);
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    use_context_provider(DecisionDesks::default);
    let mut left = use_signal(|| starts_left);
    let report: ScanReportView =
        serde_json::from_value(scan_with(&[])).expect("the scan the draft belongs to");
    rsx! {
        button { "data-control": LEAVE, onclick: move |_| left.toggle(), "Leave" }
        if left() {
            {other()}
        } else {
            ScanResults { report }
        }
    }
}

/// Wait until the table has read `of` rows of which `undecided` are.
async fn table_reads(screen: &mut Mounted, undecided: usize, of: usize) -> String {
    let what = format!("{undecided} undecided of {of}");
    screen
        .until(&what, move |html| {
            under(html, "unresolved") == Some(undecided) && under(html, "all") == Some(of)
        })
        .await
}

/// Press another button of the page and wait until the table is gone.
async fn leave_the_table(screen: &mut Mounted) {
    screen.click("kind-tab-Rule options");
    screen
        .until("another list", |html| under(html, "all").is_none())
        .await;
}

const BACK_TO_THE_TABLE: &str = "kind-tab-Queue";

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

/// The rows of the table that say their decision is not stored yet.
fn rows_that_wait(html: &str) -> usize {
    html.matches(crate::cockpit::tree::NOT_STORED).count()
}

fn not_stored(html: &str) -> bool {
    html.contains(&UNSENT_DECISIONS[..40])
}

/// Another window decides a row while this one looks at another list. Back in the table the row is
/// decided, and the export line counts it too.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_decision_made_in_another_window_is_in_the_table_on_the_way_back() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    table_reads(&mut screen, 2, 2).await;

    leave_the_table(&mut screen).await;
    server.decide_elsewhere(FIRST, DecisionState::FalsePositive, "a test id");
    screen.click(BACK_TO_THE_TABLE);
    let html = table_reads(&mut screen, 1, 2).await;
    assert_eq!(under(&html, "false-positive"), Some(1), "{html}");
    assert_eq!(server.holds(FIRST), (Some(DecisionState::FalsePositive), 1));

    // A group decision takes what the table shows as undecided and leaves the other one alone.
    group_prompt(&mut screen, SECOND).await;
    screen.click(crate::cockpit::tree::PROMPT_COMMIT);
    let html = table_reads(&mut screen, 0, 2).await;
    assert_eq!(under(&html, "false-positive"), Some(1), "{html}");
    assert_eq!(server.holds(SECOND), (Some(DecisionState::TechDebtNow), 1));
    assert_eq!(server.holds(FIRST), (Some(DecisionState::FalsePositive), 1));
}

/// Every row has a decision, and one of them does not count any more. That row is open for the page's
/// own counts too, so what comes once every row is decided is not offered yet.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_row_whose_group_decision_stopped_is_open_for_what_comes_after_the_review() {
    const AFTER_THE_REVIEW: &str = "Optional: wire CI rules into CI";
    for stopped in [false, true] {
        let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
        for line in [FIRST, SECOND] {
            server.decide_elsewhere(line, DecisionState::Confirmed, "");
        }
        server.with(|held| {
            held.evidence_gone_at = Some(FIRST);
            (held.hold_found, held.hold_stopped) = (true, stopped);
        });
        let mut screen = Mounted::mount_app(project);
        table_reads(&mut screen, 0, 2).await;
        screen.pump(500).await;
        let html = dioxus_ssr::render(&screen.vdom);
        assert_eq!(html.contains(AFTER_THE_REVIEW), !stopped);
    }
}

/// The server goes away with a decision waiting. The screen and the row say so, also after a look
/// at another list that finds it still away, and the decision is stored once it is back.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_decision_waits_for_the_server_through_a_look_at_another_list() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[FIRST]).await;
    server.answers.send_replace(false);
    let mut screen = Mounted::mount_app(project);
    until_server(&mut screen, "the first try", || server.arrived() == 1).await;
    table_reads(&mut screen, 1, 2).await;
    open_row(&mut screen, FIRST).await;
    // The first try is lost with the server.
    server.go_away(true);
    server.answers.send_replace(true);
    screen.until("the line", not_stored).await;

    leave_the_table(&mut screen).await;
    screen.click(BACK_TO_THE_TABLE);
    let html = table_reads(&mut screen, 1, 2).await;
    assert!(not_stored(&html), "still said: {html}");
    assert_eq!(rows_that_wait(&html), 1, "the row says it: {html}");
    assert!(
        !html.contains("Decisions not loaded"),
        "one line, not two that disagree: {html}"
    );

    server.go_away(false);
    screen
        .until("the line leaves", |html| {
            !not_stored(html) && rows_that_wait(html) == 0
        })
        .await;
    table_reads(&mut screen, 1, 2).await;
    assert_eq!(server.holds(FIRST), (Some(DecisionState::Confirmed), 1));
}

/// A decision waited while the same row was decided in another window: the newer one stands with its
/// reason, and the screen names the row.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_waiting_decision_never_replaces_a_newer_one() {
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
    let html = table_reads(&mut screen, 1, 2).await;
    assert_eq!(under(&html, "false-positive"), Some(1), "{html}");
    assert_eq!(server.holds(FIRST), (Some(DecisionState::FalsePositive), 1));
}

/// The reviewer looks at another list and comes back while a batch is being stored: every decision arrives once.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_look_at_another_list_during_a_batch_stores_nothing_twice() {
    let lines: Vec<usize> = (1..=12).collect();
    let (server, _env) = Server::start(&lines, &lines).await;
    server.answers.send_replace(false);
    let mut screen = Mounted::mount_app(project);
    until_server(&mut screen, "the first decision", || server.arrived() == 1).await;

    leave_the_table(&mut screen).await;
    screen.click(BACK_TO_THE_TABLE);
    screen.pump(100).await;
    assert_eq!(server.arrived(), 1, "one request is out at a time");
    server.answers.send_replace(true);
    until_server(&mut screen, "the whole batch", || {
        lines.iter().all(|line| server.holds(*line).0.is_some())
    })
    .await;
    let html = table_reads(&mut screen, 0, 12).await;
    assert_eq!(under(&html, "confirmed"), Some(12), "{html}");
    screen.pump(300).await;
    assert_eq!(server.arrived(), 12);
}

/// The server is away when the results open: what the saved draft holds is kept, and **Retry**
/// finds the project and stores it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn results_opened_without_the_server_keep_the_decision_that_waited() {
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
    table_reads(&mut screen, 1, 2).await;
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
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    server.decide_elsewhere(FIRST, DecisionState::Confirmed, "");
    let mut screen = Mounted::mount_app(project);
    table_reads(&mut screen, 1, 2).await;

    server.with(|held| held.active = "p2".to_string());
    leave_the_table(&mut screen).await;
    server.decide_elsewhere(SECOND, DecisionState::Confirmed, "");
    screen.click(BACK_TO_THE_TABLE);
    table_reads(&mut screen, 0, 2).await;
}

/// The reviewer leaves the results with a decision on its way: it is stored all the same, and the
/// results show it when they are opened again.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn leaving_the_results_leaves_no_decision_behind() {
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
    table_reads(&mut screen, 0, 2).await;
    assert_eq!(server.arrived(), 2);
}

/// The store took the decision and its answer was lost: the task reads the store, finds it there
/// and sends it no second time. The line leaves and the row stays decided.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_decision_whose_answer_was_lost_is_found_in_the_store() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[FIRST]).await;
    server.with(|held| held.lose_an_answer = true);
    let mut screen = Mounted::mount_app(project);
    screen.until("the line", not_stored).await;
    screen
        .until("the line leaves", |html| !not_stored(html))
        .await;
    table_reads(&mut screen, 1, 2).await;
    assert_eq!(server.arrived(), 1);
    assert_eq!(server.holds(FIRST), (Some(DecisionState::Confirmed), 1));
}

/// The same, and another window takes the decision back before this one knows that it was stored:
/// that is the newer word. The row reads undecided and the screen names it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_decision_taken_back_in_another_window_after_a_lost_answer_stays_taken_back() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[FIRST]).await;
    server.with(|held| held.lose_an_answer = true);
    let mut screen = Mounted::mount_app(project);
    until_server(&mut screen, "the decision", || server.holds(FIRST).1 == 1).await;
    server.with(|held| held.records[0].revoked_at = Some("2026-12-22T10:00:00Z".to_string()));
    let html = screen
        .until("what gave way", |html| html.contains("elsewhere"))
        .await;
    let said = "The decision on src/a.rs:3 was taken back elsewhere and it is Unresolved now. \
                Decide it again if you do not agree.";
    assert!(html.contains(said), "{html}");
    assert!(!html.contains("was not stored"), "it had been: {html}");
    table_reads(&mut screen, 2, 2).await;
    assert_eq!(server.holds(FIRST), (None, 1));
    assert_eq!(server.arrived(), 1);
}

/// **Run what remains** is pressed while a decision is on its way to the store. The row stays
/// decided while the parts run and when their result takes the place of the rows, the decision is
/// stored once, and the part that failed again is still named as not checked.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn run_what_remains_keeps_the_decision_that_waits_and_the_part_that_fails_again() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[FIRST]).await;
    server.with(|held| held.draft["audit"] = unfinished(&[FIRST, SECOND]));
    server.answers.send_replace(false);
    let mut screen = Mounted::mount_app(project);
    until_server(&mut screen, "the decision on its way", || {
        server.arrived() == 1
    })
    .await;
    let html = table_reads(&mut screen, 1, 2).await;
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
    table_reads(&mut screen, 1, 2).await;

    // The run ends with a new row, and with the same part failed again.
    server.with(|held| held.resumed_report = Some(unfinished(&[FIRST, SECOND, THIRD])));
    let html = table_reads(&mut screen, 2, 3).await;
    assert_eq!(under(&html, "confirmed"), Some(1), "{html}");
    assert!(html.contains(PART), "still named as not checked: {html}");
    assert_eq!(server.holds(FIRST), (None, 0), "it is still on its way");

    server.answers.send_replace(true);
    until_server(&mut screen, "the decision", || {
        server.holds(FIRST).0.is_some()
    })
    .await;
    table_reads(&mut screen, 2, 3).await;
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
    let decided =
        |html: &str| under(html, "unresolved") == Some(1) && under(html, "confirmed") == Some(1);
    let held = |html: &str| html.contains("export-blocked");
    let html = table_reads(&mut screen, 1, 2).await;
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
    an_export_is_refused_while_a_decision_waits(SECOND).await;
}

/// The hold is on the row whose decision waits: it was made before the hold was known, so it is
/// stored with its own moment and the row stays held.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_refused_export_with_a_hold_on_the_row_that_waits_shows_both() {
    an_export_is_refused_while_a_decision_waits(FIRST).await;
}

/// Put the cursor on the row, in its open group.
async fn open_row(screen: &mut Mounted, line: usize) {
    review_stub::go_to(&screen.vdom, &key_of(line), RULE);
    let place = format!("src/a.rs:{line}");
    // The table names every place it holds and the pane has its buttons for any row, so it is the
    // row in hand that is waited for.
    let in_hand = |row: &str| {
        let class = row.split('"').next().unwrap_or_default();
        class.starts_with("site-row") && class.ends_with(" focused") && row.contains(&place)
    };
    screen
        .until("the row in the pane", |html| {
            html.contains(CONFIRMED) && html.split("<tr class=\"").skip(1).any(in_hand)
        })
        .await;
    // A press in the first moment of a row that a jump has brought decides nothing.
    screen.pump(HANDED_OVER_MS + 50).await;
}

/// The line of the row in hand, `None` when it is a group or nothing.
fn row_in_hand(html: &str) -> Option<usize> {
    let rows = html.split("<tr class=\"").skip(1);
    let mut marked = rows.filter(|row| {
        let class = row.split('"').next().unwrap_or_default();
        class.starts_with("site-row") && class.split(' ').any(|c| c == "focused")
    });
    let row = marked.next()?;
    let line = row.split("src/a.rs:").nth(1)?;
    line.split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()
}

/// The table with [`FIRST`] in hand, and a jump to [`THIRD`] that waits for its row.
async fn a_jump_on_its_way() -> (Server, camerata_test_env::EnvGuard, Mounted) {
    let (server, env) = Server::start(&[FIRST, SECOND, THIRD], &[]).await;
    let mut screen = Mounted::mount_app(project);
    table_reads(&mut screen, 3, 3).await;
    // Where a decided row makes way for the next one.
    screen.click("tab:unresolved");
    screen.pump(100).await;
    open_row(&mut screen, FIRST).await;
    server.row_answers.send_replace(false);
    review_stub::go_to(&screen.vdom, &key_of(THIRD), RULE);
    let waiting = || server.rows_waiting.load(Ordering::SeqCst) > 0;
    until_server(&mut screen, "the jump's read", waiting).await;
    (server, env, screen)
}

/// The row the jump waits for is read, and the page has all the time it takes to land.
async fn the_row_is_read(server: &Server, screen: &mut Mounted) -> String {
    server.row_answers.send_replace(true);
    screen.pump(700).await;
    dioxus_ssr::render(&screen.vdom)
}

/// A jump asks the server for its row before it lands. A reviewer who has clicked something else
/// meanwhile stays there: pulled back to the row, the next key would decide it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_jump_that_would_land_late_leaves_the_reviewer_where_they_clicked() {
    use crate::cockpit::tree::BATCH_DEBT_NOW;
    let (server, _env, mut screen) = a_jump_on_its_way().await;
    screen.click(&format!(
        "node:{}",
        camerata_ui_core::tree::dom_token(&group())
    ));
    let on_the_group = |html: &str| html.contains(BATCH_DEBT_NOW);
    screen.until("the group in the pane", on_the_group).await;
    let html = the_row_is_read(&server, &mut screen).await;
    assert!(on_the_group(&html), "the group is left: {html}");

    // The next jump lands.
    open_row(&mut screen, SECOND).await;
}

/// The group of the row is closed with its arrow while the jump waits: it stays closed.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_jump_that_would_land_late_does_not_open_a_group_its_arrow_closed() {
    let (server, _env, mut screen) = a_jump_on_its_way().await;
    crate::cockpit::tree::press_arrow(&screen.vdom, &group());
    let closed = |html: &str| !html.contains("<tr class=\"site-row");
    screen.until("the group closed", closed).await;
    let html = the_row_is_read(&server, &mut screen).await;
    assert!(closed(&html), "open again: {html}");
}

/// Shift+Left closes every group while the jump waits: they stay closed.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_jump_that_would_land_late_does_not_open_what_shift_left_closed() {
    let (server, _env, mut screen) = a_jump_on_its_way().await;
    let table = *screen.keyed_regions().first().expect("the table");
    screen.press_shift_and(table, Key::ArrowLeft);
    let closed = |html: &str| !html.contains("<tr class=\"site-row");
    screen.until("every group closed", closed).await;
    let html = the_row_is_read(&server, &mut screen).await;
    assert!(closed(&html), "open again: {html}");
}

/// `C` decides the row in hand while the jump waits, and the next row comes up. The next `C` is
/// for that one, not for the row of the jump.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_jump_that_would_land_late_does_not_take_the_next_decision() {
    let (server, _env, mut screen) = a_jump_on_its_way().await;
    let confirm = |screen: &Mounted| {
        let table = *screen.keyed_regions().first().expect("the table");
        screen.press_key(table, Key::Character("c".to_string()));
    };
    confirm(&screen);
    until_server(&mut screen, "the first decision", || {
        server.holds(FIRST).1 == 1
    })
    .await;
    the_row_is_read(&server, &mut screen).await;
    let next = |html: &str| row_in_hand(html) == Some(SECOND);
    screen.until("the next row in hand", next).await;
    screen.pump(HANDED_OVER_MS + 50).await;
    confirm(&screen);
    until_server(&mut screen, "the second decision", || server.arrived() == 2).await;
    assert_eq!(server.holds(SECOND), (Some(DecisionState::Confirmed), 1));
    assert_eq!(
        server.holds(THIRD),
        (None, 0),
        "the jump's row is untouched"
    );
}

/// Another tab is pressed while the jump waits: the row in hand stays in hand.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_jump_that_would_land_late_leaves_the_row_in_hand_when_a_filter_is_pressed() {
    let (server, _env, mut screen) = a_jump_on_its_way().await;
    screen.click("tab:all");
    screen.pump(100).await;
    let html = the_row_is_read(&server, &mut screen).await;
    assert_eq!(row_in_hand(&html), Some(FIRST), "{html}");
}

/// `key` opens something for the row in hand while the jump waits. It stays open, and the row in hand
/// stays the one it was opened for: the next key would decide the row of the jump otherwise.
async fn what_is_open_keeps_its_row(key: &str, open: &str) {
    let (server, _env, mut screen) = a_jump_on_its_way().await;
    let table = *screen.keyed_regions().first().expect("the table");
    screen.press_key(table, Key::Character(key.to_string()));
    let shows = |html: &str| html.contains(open);
    screen.until("what the key opens", shows).await;
    let html = the_row_is_read(&server, &mut screen).await;
    assert!(shows(&html), "closed by the jump: {html}");
    assert_eq!(row_in_hand(&html), Some(FIRST), "{html}");
    assert_eq!(server.arrived(), 0, "nothing is decided");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_jump_that_would_land_late_does_not_change_the_row_under_the_code() {
    what_is_open_keeps_its_row("o", "cv-overlay").await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_jump_that_would_land_late_does_not_change_the_row_under_the_stack() {
    what_is_open_keeps_its_row("b", "sk-overlay").await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_jump_that_would_land_late_does_not_close_a_form_of_the_pane() {
    what_is_open_keeps_its_row("a", "site-detail-add-form").await;
}

/// A jump lands in the moment a key goes down that was meant for the row before it: nothing is
/// decided, and the reviewer is told why.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_key_in_the_moment_a_jump_lands_decides_nothing() {
    let (server, _env, mut screen) = a_jump_on_its_way().await;
    server.row_answers.send_replace(true);
    for _ in 0..200 {
        if row_in_hand(&dioxus_ssr::render(&screen.vdom)) == Some(THIRD) {
            break;
        }
        screen.pump(5).await;
    }
    let table = *screen.keyed_regions().first().expect("the table");
    screen.press_key(table, Key::Character("c".to_string()));
    screen.pump(300).await;
    assert_eq!(server.arrived(), 0, "nothing is decided");
    screen.pump(HANDED_OVER_MS).await;
    screen.press_key(table, Key::Character("c".to_string()));
    until_server(&mut screen, "a press of its own", || server.arrived() == 1).await;
    assert_eq!(server.holds(THIRD), (Some(DecisionState::Confirmed), 1));
}

/// Put the cursor on the row and press **Confirmed**.
async fn confirm(screen: &mut Mounted, line: usize) {
    open_row(screen, line).await;
    screen.click(CONFIRMED);
    screen.pump(50).await;
}

const CONFIRMED: &str = "site-detail-decide-confirmed";

/// Review of PR 1846, must-fix 4. A row is decided in the table while the server is away. The
/// table showed a toast and forgot the decision. It is kept, the row and the line say that it is
/// not stored, and it is stored once the server is back.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_row_decided_while_the_server_is_away_is_kept_said_and_stored_later() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    table_reads(&mut screen, 2, 2).await;
    open_row(&mut screen, FIRST).await;
    server.go_away(true);
    screen.click(CONFIRMED);
    let html = screen
        .until("the line and the row", |html| {
            not_stored(html) && rows_that_wait(html) == 1
        })
        .await;
    assert_eq!(under(&html, "confirmed"), Some(1), "{html}");
    server.go_away(false);
    screen
        .until("both leave", |html| {
            !not_stored(html) && rows_that_wait(html) == 0
        })
        .await;
    table_reads(&mut screen, 1, 2).await;
    assert_eq!(server.holds(FIRST), (Some(DecisionState::Confirmed), 1));
}

/// The server took the decision and its answer was lost: it is stored once, not twice.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_row_decided_with_its_answer_lost_is_stored_once() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    table_reads(&mut screen, 2, 2).await;
    server.with(|held| held.lose_an_answer = true);
    confirm(&mut screen, FIRST).await;
    until_server(&mut screen, "the decision", || server.holds(FIRST).1 == 1).await;
    screen
        .until("nothing waits", |html| {
            !not_stored(html) && rows_that_wait(html) == 0 && under(html, "confirmed") == Some(1)
        })
        .await;
    screen.pump(300).await;
    assert_eq!(server.holds(FIRST), (Some(DecisionState::Confirmed), 1));
}

/// Review of PR 1846, must-fix 1, on the whole page. Another button is pressed while the decision
/// is on its way: it arrives, and on the way back the row is decided and has its Undo.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_decision_on_its_way_outlives_a_press_on_another_button() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    table_reads(&mut screen, 2, 2).await;
    server.answers.send_replace(false);
    confirm(&mut screen, FIRST).await;
    until_server(&mut screen, "the decision", || server.arrived() == 1).await;
    leave_the_table(&mut screen).await;
    server.answers.send_replace(true);
    until_server(&mut screen, "the record", || server.holds(FIRST).1 == 1).await;
    screen.click(BACK_TO_THE_TABLE);
    let html = table_reads(&mut screen, 1, 2).await;
    assert!(
        html.contains("data-control=\"tree-undo\""),
        "its Undo is there: {html}"
    );
    assert_eq!(server.arrived(), 1);
}

/// A row was decided in another window after the table read it. The table's own decision is not
/// put over it unseen: the server refuses it, and the row shows what stands.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_row_decided_over_a_newer_decision_does_not_replace_it() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    table_reads(&mut screen, 2, 2).await;
    server.decide_elsewhere(FIRST, DecisionState::FalsePositive, "called by reflection");
    confirm(&mut screen, FIRST).await;
    let html = table_reads(&mut screen, 1, 2).await;
    assert_eq!(under(&html, "false-positive"), Some(1), "{html}");
    assert_eq!(server.holds(FIRST), (Some(DecisionState::FalsePositive), 1));
}

/// The screen reads the store, the project and the rows side by side. A row decided before the
/// store has answered stays decided, and is stored.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_decision_is_not_undone_by_a_decision_store_that_answers_late() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    server.store_answers.send_replace(false);
    let mut screen = Mounted::mount_app(project);
    table_reads(&mut screen, 2, 2).await;
    confirm(&mut screen, FIRST).await;
    server.store_answers.send_replace(true);
    until_server(&mut screen, "the decision", || server.holds(FIRST).1 == 1).await;
    screen.pump(500).await;
    table_reads(&mut screen, 1, 2).await;
    assert_eq!(server.holds(FIRST), (Some(DecisionState::Confirmed), 1));
}

/// A row decided in an earlier sitting is never offered as undecided, also not while the store is
/// still being read.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn rows_decided_earlier_are_not_offered_again_when_the_store_answers_late() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    server.decide_elsewhere(FIRST, DecisionState::Ignored, "earlier");
    server.store_answers.send_replace(false);
    let mut screen = Mounted::mount_app(project);
    until_with(
        &mut screen,
        "the table",
        |html| under(html, "unresolved") != Some(2),
        |html| under(html, "unresolved") == Some(1) && under(html, "ignored") == Some(1),
    )
    .await;
    server.store_answers.send_replace(true);
    screen.pump(300).await;
    table_reads(&mut screen, 1, 2).await;
}

/// The store was out of reach, **Retry** is pressed, and a row is decided while that read is out:
/// the answer does not undo the decision, and it is stored.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_decision_made_while_retry_reads_the_store_is_kept_and_stored() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    server.go_away(true);
    let mut screen = Mounted::mount_app(project);
    screen
        .until("the banner", |html| html.contains("Decisions not loaded"))
        .await;
    server.go_away(false);
    server.store_answers.send_replace(false);
    let before = server.with(|held| held.store_reads);
    screen.click(DECISIONS_RETRY_CONTROL);
    table_reads(&mut screen, 2, 2).await;
    until_server(&mut screen, "the read", || {
        server.with(|held| held.store_reads) > before
    })
    .await;
    confirm(&mut screen, FIRST).await;
    server.store_answers.send_replace(true);
    screen
        .until("the banner leaves", |html| {
            !html.contains("Decisions not loaded")
        })
        .await;
    until_server(&mut screen, "the decision", || server.holds(FIRST).1 == 1).await;
    table_reads(&mut screen, 1, 2).await;
    assert_eq!(server.holds(FIRST), (Some(DecisionState::Confirmed), 1));
}

/// The rows of the inspection land before the open project is known. The table waits for it, and
/// reads that project and no blank one.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_table_waits_for_the_project_when_the_project_is_known_last() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    server.project_answers.send_replace(false);
    let mut screen = Mounted::mount_app(project);
    screen.pump(500).await;
    assert!(under(&dioxus_ssr::render(&screen.vdom), "all").is_none());
    server.project_answers.send_replace(true);
    table_reads(&mut screen, 2, 2).await;
    confirm(&mut screen, FIRST).await;
    until_server(&mut screen, "the decision", || server.holds(FIRST).1 == 1).await;
    let read = server.with(|held| held.reviewed.clone());
    assert!(
        !read.is_empty() && read.iter().all(|id| id == "p1"),
        "{read:?}"
    );
}

/// With no open project the page says so. No row is offered and nothing is read for a blank one.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn with_no_open_project_the_table_says_so() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    server.with(|held| held.active = String::new());
    let mut screen = Mounted::mount_app(project);
    let html = screen
        .until("the words", |html| {
            html.contains("Open the project of this inspection")
        })
        .await;
    assert!(under(&html, "all").is_none());
    assert!(server.with(|held| held.reviewed.is_empty()));
}

/// An inspection with nothing in it is not "No inspection to review".
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_open_inspection_with_no_findings_says_that_it_has_none() {
    let (_server, _env) = Server::start(&[], &[]).await;
    let mut screen = Mounted::mount_app(project);
    let html = screen
        .until("the words", |html| {
            html.contains("This inspection has no findings to review.")
        })
        .await;
    assert!(!html.contains("No inspection to review"), "{html}");
}

/// The rows of two repositories are in the one table, and a decision goes to the row it was made
/// on, not to its namesake.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_table_over_two_repositories_decides_the_row_of_the_right_one() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let namesake = format!("acme/web\0src/a.rs\0{FIRST:016x}\x000");
    server.with(|held| {
        let audit = &mut held.draft["audit"];
        let mut other = audit["findings"][0].clone();
        other["repo"] = json!("acme/web");
        other["site_key"] = json!(namesake);
        audit["findings"]
            .as_array_mut()
            .expect("the rows")
            .push(other);
        audit["repos"] = json!(["acme/api", "acme/web"]);
    });
    let mut screen = Mounted::mount_app(project);
    table_reads(&mut screen, 3, 3).await;
    review_stub::go_to(&screen.vdom, &namesake, RULE);
    screen
        .until("the row in the pane", |html| html.contains(CONFIRMED))
        .await;
    screen.pump(HANDED_OVER_MS + 50).await;
    screen.click(CONFIRMED);
    table_reads(&mut screen, 2, 3).await;
    assert_eq!(server.holds(FIRST), (None, 0));
    assert!(server.with(|held| latest_on_row(&held.records, &namesake).is_some()));
}

/// The group every row of these tests is in.
fn group() -> String {
    format!("sub:{RULE}/1")
}

/// Press the head of the group of the row at `line`, once it is drawn.
async fn press_group_head(screen: &mut Mounted, line: usize) {
    // The group is open, so its rows have been on the screen.
    open_row(screen, line).await;
    let head = format!("node:{}", camerata_ui_core::tree::dom_token(&group()));
    screen
        .until("the group's head", |html| {
            html.contains(&format!(
                "data-node=\"{}\"",
                head.trim_start_matches("node:")
            ))
        })
        .await;
    screen.click(&head);
}

/// Raise the prompt of **Tech debt now, all** on the group, with a reason typed.
async fn group_prompt(screen: &mut Mounted, line: usize) {
    use crate::cockpit::tree::{BATCH_DEBT_NOW, PROMPT_REASON};
    press_group_head(screen, line).await;
    screen
        .until("the group in the pane", |html| {
            html.contains(BATCH_DEBT_NOW)
        })
        .await;
    screen.click(BATCH_DEBT_NOW);
    screen
        .until("the prompt", |html| html.contains("batch-sentence"))
        .await;
    screen.type_text(PROMPT_REASON, "one plan for all of them");
    screen.pump(HANDED_OVER_MS + 50).await;
}

fn exports(server: &Server) -> Vec<usize> {
    server.with(|held| held.exports.clone())
}

const STILL_SAVING: &str = "A decision is still being saved. Nothing was exported.";

/// Second look at PR 1846, the must-fix. The table sends a decision itself, and the queue has it
/// only once it got no answer. An export made meanwhile gave the client the row as it was before.
/// It is refused, and goes through when the decision is stored.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_export_does_not_go_out_while_a_row_decision_is_on_its_way() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    table_reads(&mut screen, 2, 2).await;
    server.answers.send_replace(false);
    confirm(&mut screen, FIRST).await;
    until_server(&mut screen, "the decision", || server.arrived() == 1).await;
    screen.click(EXPORT_CONTROL);
    screen
        .until("the refusal", |html| html.contains(STILL_SAVING))
        .await;
    assert!(exports(&server).is_empty());

    server.answers.send_replace(true);
    table_reads(&mut screen, 1, 2).await;
    screen.click(EXPORT_CONTROL);
    until_server(&mut screen, "the export", || !exports(&server).is_empty()).await;
    assert_eq!(exports(&server), [1], "with the decision in the store");
}

/// The answer comes while the export waits for it: no second press is needed.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_export_waits_a_moment_for_a_decision_that_is_being_saved() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    table_reads(&mut screen, 2, 2).await;
    server.answers.send_replace(false);
    confirm(&mut screen, FIRST).await;
    until_server(&mut screen, "the decision", || server.arrived() == 1).await;
    screen.click(EXPORT_CONTROL);
    screen.pump(100).await;
    assert!(exports(&server).is_empty());
    server.answers.send_replace(true);
    until_server(&mut screen, "the export", || !exports(&server).is_empty()).await;
    assert_eq!(exports(&server), [1]);
}

/// The same for a decision on a group. With low rows marked as false positives nothing else would
/// have stopped it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_export_does_not_go_out_while_a_group_decision_is_on_its_way() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    table_reads(&mut screen, 2, 2).await;
    group_prompt(&mut screen, FIRST).await;
    server.answers.send_replace(false);
    screen.click(crate::cockpit::tree::PROMPT_COMMIT);
    until_server(&mut screen, "the decision", || server.arrived() == 1).await;
    screen.click(EXPORT_CONTROL);
    screen
        .until("the refusal", |html| html.contains(STILL_SAVING))
        .await;
    assert!(exports(&server).is_empty());

    server.answers.send_replace(true);
    table_reads(&mut screen, 0, 2).await;
    screen.click(EXPORT_CONTROL);
    until_server(&mut screen, "the export", || !exports(&server).is_empty()).await;
    assert_eq!(exports(&server), [3], "the group's record and both rows");
}

/// A group decision got no answer. It waits as a row's own does (#1713): its rows show it and say
/// that it is not stored, it is stored once, and an export meanwhile is told of it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_group_decision_without_an_answer_waits_and_an_export_is_told() {
    for stored in [false, true] {
        let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
        let mut screen = Mounted::mount_app(project);
        table_reads(&mut screen, 2, 2).await;
        group_prompt(&mut screen, FIRST).await;
        server.with(|held| {
            held.takes_no_group = !stored;
            held.lose_an_answer = stored;
        });
        screen.click(crate::cockpit::tree::PROMPT_COMMIT);
        if !stored {
            let html = table_reads(&mut screen, 0, 2).await;
            assert_eq!(under(&html, "tech-debt"), Some(2), "{html}");
            screen.until("the line", not_stored).await;
            screen.click(EXPORT_CONTROL);
            until_server(&mut screen, "the export", || !exports(&server).is_empty()).await;
            assert!(server.with(|held| held.unsynced_at_export) > 0, "it holds");
        }
        server.with(|held| held.takes_no_group = false);
        until_server(&mut screen, "the group", || server.holds(SECOND).1 > 0).await;
        screen
            .until("nothing waits", |html| !not_stored(html))
            .await;
        screen.pump(500).await;
        table_reads(&mut screen, 0, 2).await;
        for line in [FIRST, SECOND] {
            let once = (Some(DecisionState::TechDebtNow), 1);
            assert_eq!(server.holds(line), once, "stored: {stored}");
        }
    }
}

/// An Undo is a decision too: the export would still have the one that is being taken back.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_export_does_not_go_out_while_an_undo_is_on_its_way() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    table_reads(&mut screen, 2, 2).await;
    confirm(&mut screen, FIRST).await;
    table_reads(&mut screen, 1, 2).await;
    server.answers.send_replace(false);
    screen.click(crate::cockpit::tree::UNDO_CONTROL);
    screen.pump(50).await;
    screen.click(EXPORT_CONTROL);
    screen
        .until("the refusal", |html| html.contains(STILL_SAVING))
        .await;
    assert!(exports(&server).is_empty());
    server.answers.send_replace(true);
    table_reads(&mut screen, 2, 2).await;
}

/// With one write on its way: an export is refused until it is stored, and goes out after that.
/// `stored` tells when it is.
async fn no_export_until_stored(
    screen: &mut Mounted,
    server: &Server,
    before: usize,
    stored: impl Fn(&Held) -> bool,
) {
    until_server(screen, "the write", || server.arrived() > before).await;
    screen.click(EXPORT_CONTROL);
    screen
        .until("the refusal", |html| html.contains(STILL_SAVING))
        .await;
    assert!(exports(server).is_empty());
    assert!(!server.with(|held| stored(held)), "it is still on its way");

    server.answers.send_replace(true);
    until_server(screen, "the write", || server.with(|held| stored(held))).await;
    screen.pump(200).await;
    screen.click(EXPORT_CONTROL);
    until_server(screen, "the export", || !exports(server).is_empty()).await;
}

/// The summary of a group is in the package.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_export_does_not_go_out_while_a_text_is_on_its_way() {
    use crate::cockpit::tree::{PROMPT_COMMIT, PROMPT_REASON, PROMPT_TEXT};
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    table_reads(&mut screen, 2, 2).await;
    press_group_head(&mut screen, FIRST).await;
    screen.pump(200).await;
    for region in screen.keyed_regions() {
        screen.press_key(region, Key::Character("e".to_string()));
        screen.press_key(region, Key::Character("e".to_string()));
        screen.pump(100).await;
        if dioxus_ssr::render(&screen.vdom).contains(PROMPT_TEXT) {
            break;
        }
    }
    screen
        .until("the prompt", |html| html.contains(PROMPT_TEXT))
        .await;
    screen.type_text(PROMPT_TEXT, "The versions are in the address.");
    screen.type_text(PROMPT_REASON, "it named another rule");
    screen.pump(50).await;
    let before = server.arrived();
    server.answers.send_replace(false);
    screen.click(PROMPT_COMMIT);
    no_export_until_stored(&mut screen, &server, before, |held| held.edits.len() == 1).await;
}

/// A finding's fix, edited in the side pane.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_export_does_not_go_out_while_an_edit_of_the_side_pane_is_on_its_way() {
    use crate::cockpit::site_detail::{EDIT_COMMIT, EDIT_REASON, EDIT_TEXT};
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    table_reads(&mut screen, 2, 2).await;
    open_row(&mut screen, FIRST).await;
    screen.click("edit-fix");
    screen
        .until("the form", |html| html.contains(EDIT_TEXT))
        .await;
    screen.type_text(EDIT_TEXT, "Put the version in the address.");
    screen.type_text(EDIT_REASON, "the fix was for another rule");
    screen.pump(50).await;
    let before = server.arrived();
    server.answers.send_replace(false);
    screen.click(EDIT_COMMIT);
    no_export_until_stored(&mut screen, &server, before, |held| held.edits.len() == 1).await;
}

/// **Apply to them too** replaces the decision a row had of its own.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_export_does_not_go_out_while_apply_to_them_too_is_on_its_way() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    table_reads(&mut screen, 2, 2).await;
    confirm(&mut screen, FIRST).await;
    table_reads(&mut screen, 1, 2).await;
    group_prompt(&mut screen, SECOND).await;
    screen.click(crate::cockpit::tree::PROMPT_COMMIT);
    screen
        .until("the offer", |html| html.contains("tree-kept-offer"))
        .await;
    let before = server.arrived();
    server.answers.send_replace(false);
    screen.click(crate::cockpit::tree::OFFER_APPLY_KEPT_ID);
    no_export_until_stored(&mut screen, &server, before, |held| {
        let mut on_it = held.records.iter().filter(|d| d.key == key_of(FIRST));
        on_it.any(|d| d.inherited_from.is_some() && d.state == DecisionState::TechDebtNow)
    })
    .await;
}

/// Third look at PR 1846, the must-fix. A No on an Engine Check card holds its row from the
/// client. The card sent it by itself, so an export pressed meanwhile gave the client a row that
/// had just been called wrong.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_export_does_not_go_out_while_an_engine_check_no_is_on_its_way() {
    use crate::cockpit::engine_check::{ENGINE_LEAVE, ENGINE_NO};
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    server.with(|held| held.sampled = true);
    let mut screen = Mounted::mount_app(project);
    table_reads(&mut screen, 2, 2).await;
    screen.pump(300).await;
    screen.click(&format!("chip:{}", crate::cockpit::one_table::ENGINE_CHIP));
    screen
        .until("the card", |html| html.contains(ENGINE_NO))
        .await;
    screen.click(ENGINE_NO);
    screen.pump(100).await;
    screen.click("engine-wrong-1");
    screen
        .until("the correction", |html| html.contains(ENGINE_LEAVE))
        .await;
    let before = server.arrived();
    server.answers.send_replace(false);
    screen.click(ENGINE_LEAVE);
    no_export_until_stored(&mut screen, &server, before, |held| {
        held.verdicts.len() == 1 && held.verdicts[0]["right"] == json!(false)
    })
    .await;
}

/// A decision on `FIRST` that waits for the server, which takes everything else.
async fn with_a_decision_that_waits(screen: &mut Mounted, server: &Server) {
    table_reads(screen, 2, 2).await;
    server.with(|held| held.takes_no_decision = true);
    confirm(screen, FIRST).await;
    let html = screen
        .until("the row says so", |html| rows_that_wait(html) == 1)
        .await;
    assert_eq!(under(&html, "confirmed"), Some(1), "{html}");
}

/// Undo and back to Unresolved on a row whose decision waits: the row is undecided at once, says
/// nothing any more, and nothing is stored on it later.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_decision_that_waits_can_be_taken_back_on_the_page() {
    use crate::cockpit::{site_detail::MOVE_TO_UNRESOLVED, tree::UNDO_CONTROL};
    for control in [UNDO_CONTROL, MOVE_TO_UNRESOLVED] {
        let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
        let mut screen = Mounted::mount_app(project);
        with_a_decision_that_waits(&mut screen, &server).await;
        screen.click(control);
        table_reads(&mut screen, 2, 2).await;
        server.with(|held| held.takes_no_decision = false);
        screen
            .until("nothing waits", |html| {
                rows_that_wait(html) == 0 && !not_stored(html)
            })
            .await;
        screen.pump(500).await;
        table_reads(&mut screen, 2, 2).await;
        // One more try can have been on its way at the press. Then its record is taken back too.
        assert_eq!(server.holds(FIRST).0, None, "{control}");
    }
}

/// Another decision on the row that waits: the last word is what the store gets, once.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_decision_that_waits_can_be_changed_to_tech_debt_on_the_page() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    with_a_decision_that_waits(&mut screen, &server).await;
    screen.click("site-detail-decide-tech-debt");
    screen
        .until("the row", |html| under(html, "tech-debt") == Some(1))
        .await;
    server.with(|held| held.takes_no_decision = false);
    until_server(&mut screen, "the decision", || server.holds(FIRST).1 > 0).await;
    screen.pump(500).await;
    table_reads(&mut screen, 1, 2).await;
    let (state, records) = server.holds(FIRST);
    assert!(
        matches!(
            state,
            Some(DecisionState::TechDebtLater | DecisionState::TechDebtNow)
        ),
        "{state:?}"
    );
    assert_eq!(records, 1);
}

/// A group is decided while a decision on one of its rows waits. The group's record is stored
/// first; it is not a newer word on the row, and the reviewer's own decision is stored after it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_group_decision_leaves_the_row_alone_whose_own_decision_waits() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    with_a_decision_that_waits(&mut screen, &server).await;
    group_prompt(&mut screen, SECOND).await;
    screen.click(crate::cockpit::tree::PROMPT_COMMIT);
    until_server(&mut screen, "the group", || server.holds(SECOND).1 == 1).await;
    assert_eq!(
        server.holds(FIRST),
        (None, 0),
        "it has a decision of its own"
    );
    // While that one keeps failing the table shows the group's all the same.
    let html = table_reads(&mut screen, 0, 2).await;
    assert_eq!(under(&html, "confirmed"), Some(1), "{html}");
    assert_eq!(under(&html, "tech-debt"), Some(1), "{html}");
    assert!(server.with(|held| held.takes_no_decision));

    server.with(|held| held.takes_no_decision = false);
    until_server(&mut screen, "the row", || server.holds(FIRST).1 == 1).await;
    table_reads(&mut screen, 0, 2).await;
    assert_eq!(server.holds(FIRST), (Some(DecisionState::Confirmed), 1));
}

/// The server is back and refuses the decision that waited. The row says why and does not promise
/// to send it again; the same decision pressed again sends it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_decision_the_server_refuses_later_says_why_and_is_sent_when_pressed_again() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    with_a_decision_that_waits(&mut screen, &server).await;
    server.with(|held| {
        held.refuses = Some("The project is locked.".to_string());
        held.takes_no_decision = false;
    });
    // The row and the pane are drawn one after the other.
    screen
        .until("the reason, and no promise", |html| {
            html.contains("The server refused it: The project is locked.")
                && !html.contains("sends it again every")
        })
        .await;
    let tries = server.arrived();
    screen.pump(500).await;
    assert_eq!(server.arrived(), tries, "not again by itself");

    server.with(|held| held.refuses = None);
    screen.click(CONFIRMED);
    until_server(&mut screen, "the decision", || server.holds(FIRST).1 == 1).await;
    screen
        .until("nothing waits", |html| rows_that_wait(html) == 0)
        .await;
    assert_eq!(server.holds(FIRST), (Some(DecisionState::Confirmed), 1));
}

/// Another window opened another project on the server and **Retry** was pressed here. The table is
/// over the project its results were opened with, and so is every decision made in it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn after_retry_a_decision_goes_to_the_project_of_the_results() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    table_reads(&mut screen, 2, 2).await;
    server.go_away(true);
    leave_the_table(&mut screen).await;
    screen.click(BACK_TO_THE_TABLE);
    screen
        .until("the banner", |html| html.contains(DECISIONS_RETRY_CONTROL))
        .await;
    server.with(|held| {
        held.active = "p2".to_string();
        held.gone = false;
        held.reviewed.clear();
    });
    screen.click(DECISIONS_RETRY_CONTROL);
    screen.pump(500).await;
    table_reads(&mut screen, 2, 2).await;
    confirm(&mut screen, FIRST).await;
    until_server(&mut screen, "the decision", || server.holds(FIRST).1 == 1).await;
    let read = server.with(|held| held.reviewed.clone());
    assert!(read.iter().all(|id| id == "p1"), "{read:?}");
}
