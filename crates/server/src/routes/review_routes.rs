//! The review read model's routes (review UI spec sections 4 to 10; work order WO9c).
//!
//! - `GET /api/projects/:id/review`: the shell (counts, lanes, the escalation line, the export gate).
//! - `GET /api/projects/:id/review/tree`: nodes, counts and markers; never a site (U1).
//! - `GET /api/projects/:id/review/sites?node=&cursor=&limit=`: one node's sites, 500 at a time.
//! - `GET /api/projects/:id/review/queue?show_below=&below_offset=&below_limit=`: the escalations;
//!   `show_below` is a view flag and writes nothing (U5).
//! - `GET /api/projects/:id/review/engine-check` and `POST .../review/engine-check/:key`.
//! - `GET /api/projects/:id/review/export-gate`: what the release gate refuses.
//! - `GET /api/projects/:id/review/tasks`: the client package's Tasks and the Task of each row,
//!   for the review table's By Task view and Task column (#936). Read-only.
//! - `GET /api/projects/:id/review/settings`.
//! - `POST /api/projects/:id/escalation-budget/preview`: the line for a proposed rate and floor;
//!   writes nothing. `POST /api/projects/:id/escalation-budget`: the same, and saves the setting.
//! - `POST /api/projects/:id/sample-size`.
//!
//! Request and response types are in `camerata_api_types::review_view`, shared with the UI. Every
//! view is composed from the reviewed report by [`crate::review_view::ReviewComposer`]; a handler
//! only loads the inputs. Every route takes an `inspection` query (#790): without it the latest
//! inspection is served, with it the inspection it names; an earlier one is read only
//! ([`crate::served_inspection`]). A `run_id` query that is not the inspection served answers 409
//! `run_changed`, so a screen never mixes two runs.

use std::collections::HashMap;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use camerata_api_types::project::ReviewSettings;
use camerata_api_types::review::{EscalationBudget, EscalationReason};
use camerata_api_types::review_view::{
    EngineCheckVerdictReq, EscalationBudgetOutcome, EscalationBudgetReq, MovedFromView,
    ReviewViewError, SampleSizeReq, SampleSizeResp, ESCALATION_FLOOR_MAX, ESCALATION_RATE_MAX,
    QUEUE_BELOW_PAGE_SIZE, SAMPLE_SIZE_MAX, SITES_PAGE_SIZE,
};
use serde::Deserialize;

use crate::inspections::InspectionEntry;
use crate::review_tree::KeyLink;
use crate::review_view::{decode_cursor, ReviewComposer, ReviewInputs};
use crate::served_inspection::{served, writable, InspectionQuery};
use crate::AppState;

/// The review routes, for the router to merge in.
pub(crate) fn review_routes() -> Router<AppState> {
    Router::new()
        .route("/api/projects/:id/review", get(get_shell))
        .route("/api/projects/:id/review/tree", get(get_tree))
        .route("/api/projects/:id/review/sites", get(get_sites))
        .route("/api/projects/:id/review/queue", get(get_queue))
        .route(
            "/api/projects/:id/review/engine-check",
            get(get_engine_check),
        )
        .route(
            "/api/projects/:id/review/engine-check/:key",
            post(post_engine_check_verdict),
        )
        .route("/api/projects/:id/review/export-gate", get(get_export_gate))
        .route("/api/projects/:id/review/tasks", get(get_tasks))
        .route("/api/projects/:id/review/settings", get(get_settings))
        .route(
            "/api/projects/:id/escalation-budget/preview",
            post(preview_escalation_budget),
        )
        .route(
            "/api/projects/:id/escalation-budget",
            post(set_escalation_budget),
        )
        .route("/api/projects/:id/sample-size", post(set_sample_size))
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn refusal(status: StatusCode, code: &str, message: impl Into<String>) -> Response {
    (
        status,
        Json(ReviewViewError {
            ok: false,
            code: code.to_string(),
            message: message.into(),
        }),
    )
        .into_response()
}

fn no_inspection() -> Response {
    refusal(
        StatusCode::CONFLICT,
        "no_inspection",
        "This project has no completed inspection to review. Run an audit first.",
    )
}

/// The project exists and none of its stores is damaged.
#[allow(clippy::result_large_err)]
fn guard(state: &AppState, id: &str) -> Result<crate::project::Project, Response> {
    let Some(project) = state.projects.get(id) else {
        return Err(refusal(
            StatusCode::NOT_FOUND,
            "no_project",
            "no such project",
        ));
    };
    if state.decisions.is_corrupt(id) {
        return Err(crate::decisions::routes::corrupt_response());
    }
    if state.edits.is_corrupt(id) {
        return Err(crate::edits::routes::corrupt_response());
    }
    if state.engine_check.is_corrupt(id) {
        return Err(refusal(
            StatusCode::SERVICE_UNAVAILABLE,
            "store_corrupt",
            crate::engine_check::EngineCheckStoreError::Corrupt.to_string(),
        ));
    }
    Ok(project)
}

/// The sites that moved between each earlier run a decision or an edit was made on and `latest`:
/// the key links the decision standings read, and where each moved site was.
fn moved_sites(
    state: &AppState,
    id: &str,
    latest: &InspectionEntry,
) -> (Vec<KeyLink>, HashMap<String, MovedFromView>) {
    let mut runs: Vec<String> = state
        .decisions
        .active(id)
        .into_iter()
        .map(|d| d.run_id)
        .chain(state.edits.active(id).into_iter().map(|e| e.run_id))
        .filter(|r| !r.is_empty() && *r != latest.id)
        .collect();
    runs.sort();
    runs.dedup();
    let mut links: Vec<KeyLink> = Vec::new();
    let mut moved: HashMap<String, MovedFromView> = HashMap::new();
    if runs.is_empty() {
        return (links, moved);
    }
    let entries = state.inspections.list(id);
    for run in runs {
        let Some(prev) = entries.iter().find(|e| e.id == run) else {
            continue;
        };
        let old_lines: HashMap<&str, usize> = prev
            .report
            .findings
            .iter()
            .map(|f| (f.site_key.as_str(), f.line))
            .collect();
        for link in
            crate::review_tree::match_runs(&prev.report.findings, &latest.report.findings).moved
        {
            if links.iter().any(|l| l.old_key == link.old_key) {
                continue;
            }
            moved
                .entry(link.new_key.clone())
                .or_insert_with(|| MovedFromView {
                    key: link.old_key.clone(),
                    line: old_lines.get(link.old_key.as_str()).copied(),
                });
            links.push(link);
        }
    }
    (links, moved)
}

/// Load what the views are composed from and run `compose` on it, with whether the inspection
/// served is an earlier one. Refuses with the route's answer when the project, a store or the
/// inspection is not there, or `run_id` is not the inspection served.
async fn with_composer(
    state: &AppState,
    id: &str,
    run_id: Option<&str>,
    inspection: Option<&str>,
    compose: impl FnOnce(&ReviewComposer<'_>, bool) -> Response,
) -> Response {
    // The rules the served inspection ran with; an unknown id is refused below.
    let corpus = match served(state, id, inspection) {
        Ok(Some(s)) => load_review_corpus(state, id, &s.entry),
        _ => None,
    };
    with_composer_using(state, id, run_id, inspection, corpus.as_ref(), compose)
}

/// The rules the review screens, the decision routes and the release gate read for the
/// inspection `shown` of project `id` (the current one, or an earlier one opened by its id,
/// #790): the rules it ran with (its run's snapshot, #560), never the live library. The rule's
/// bounds ride on each row, and an inspection without verified rules shows none (its export
/// refuses with the reason). One loader, so the screens, the routes and the release gate agree on
/// which rows are critical at export (#611).
pub(crate) fn load_review_corpus(
    state: &AppState,
    id: &str,
    shown: &InspectionEntry,
) -> Option<camerata_rules::RuleSet> {
    crate::export_rules::rules_for_review(state, id, shown.report.run_id.as_deref())
}

/// What is wrong with the rules an inspection ran with, in plain words for the reviewer.
enum CorpusProblem {
    /// The rules could not be read (not kept, not verifying against the run's pin) or hold no
    /// rules. The words name the problem only; restoring the rules is the way on.
    Unreadable(String),
    /// The rule corpus did not load in full when the inspection started (#628). The rules are
    /// intact but short, so there is nothing to restore, and the inspection can never be exported
    /// or decided in groups. The words are the refusal's own, remedy included: fix the corpus
    /// and run the inspection again.
    NotLoaded(String),
}

impl CorpusProblem {
    fn into_message(self) -> String {
        match self {
            Self::Unreadable(message) | Self::NotLoaded(message) => message,
        }
    }
}

/// [`load_review_corpus_checked`] with the kind of problem kept, so each caller words the way on.
fn review_corpus_with_problem(
    state: &AppState,
    id: &str,
    run_id: Option<&str>,
) -> (Option<camerata_rules::RuleSet>, Option<CorpusProblem>) {
    match crate::export_rules::rules_for_run(state, id, run_id) {
        Ok(set) if set.is_empty() => (
            Some(set),
            Some(CorpusProblem::Unreadable(
                "The rules this inspection ran with hold no rules, so the rules that raise a \
                 problem to critical at export cannot be checked."
                    .to_string(),
            )),
        ),
        Ok(set) => (Some(set), None),
        Err(refusal) => {
            tracing::warn!(project = id, code = refusal.code(), "{refusal}");
            let problem = match refusal.kind {
                // Unwrapped: "could not be read" is not true of rules that are intact and short.
                crate::run_store::rule_snapshot::RefusalKind::NotLoaded { .. } => {
                    CorpusProblem::NotLoaded(refusal.to_string())
                }
                _ => CorpusProblem::Unreadable(format!(
                    "The rules this inspection ran with could not be read ({refusal}), so the \
                     rules that raise a problem to critical at export cannot be checked."
                )),
            };
            (None, Some(problem))
        }
    }
}

/// The rules the inspection of project `id` made from the run `run_id` ran with (as
/// [`load_review_corpus`] reads them for the current one), and what is wrong with them when they
/// could not be used: not kept, not verifying against the run's pin, holding no rules or short
/// of rules that did not load when the inspection started (#628, in the refusal's own words).
/// Plain words for the reviewer. A caller whose answer feeds a write must not trust the result
/// when a problem comes back.
pub(crate) async fn load_review_corpus_checked(
    state: &AppState,
    id: &str,
    run_id: Option<&str>,
) -> (Option<camerata_rules::RuleSet>, Option<String>) {
    let (set, problem) = review_corpus_with_problem(state, id, run_id);
    (set, problem.map(CorpusProblem::into_message))
}

/// The rules for a decision that must not misjudge which rows the release gate holds: the same
/// rules as [`load_review_corpus`], but any problem ([`load_review_corpus_checked`]) is an error
/// in plain words, never a quiet fallback to fewer rules. A group decision made on rules that
/// read short could overwrite a decision made on a row that a rule raises to critical at export.
pub(crate) async fn load_review_corpus_strict(
    state: &AppState,
    id: &str,
    run_id: Option<&str>,
) -> Result<camerata_rules::RuleSet, String> {
    match review_corpus_with_problem(state, id, run_id) {
        (Some(set), None) => Ok(set),
        // The refusal already says what to do (fix the corpus, inspect again); restoring the
        // rules or deciding rows one at a time would not make this inspection exportable.
        (_, Some(CorpusProblem::NotLoaded(problem))) => {
            Err(format!("{problem} Nothing was recorded."))
        }
        (_, Some(CorpusProblem::Unreadable(problem))) => Err(format!(
            "{problem} Nothing was recorded. Restore the rules the inspection ran with, or decide \
             the rows one at a time."
        )),
        (None, None) => Err("The rules this inspection ran with could not be read.".to_string()),
    }
}

/// [`with_composer`] with the corpus already in hand.
fn with_composer_using(
    state: &AppState,
    id: &str,
    run_id: Option<&str>,
    inspection: Option<&str>,
    corpus: Option<&camerata_rules::RuleSet>,
    compose: impl FnOnce(&ReviewComposer<'_>, bool) -> Response,
) -> Response {
    let project = match guard(state, id) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let shown = match served(state, id, inspection) {
        Ok(Some(s)) => s,
        Ok(None) => return no_inspection(),
        Err(r) => return r,
    };
    let earlier = shown.earlier;
    let shown = shown.entry;
    if let Some(wanted) = run_id.filter(|r| !r.is_empty()) {
        if wanted != shown.id {
            let message = if earlier {
                format!(
                    "This screen is showing inspection {wanted}, and this request is for {}. \
                     Reload.",
                    shown.id
                )
            } else {
                format!(
                    "This screen is showing inspection {wanted}, and the latest is {}. Reload.",
                    shown.id
                )
            };
            return refusal(StatusCode::CONFLICT, "run_changed", message);
        }
    }
    let (_, reviewed) = crate::edits::routes::review_of(state, id, &shown);
    let edits = state.edits.active(id);
    // The verdicts in force for this run: its own, and an earlier run's No that nothing here has
    // answered (marked `carried_from`), so the lane shows the card as the No it still is.
    let verdicts = state.engine_check.verdicts_in_force(id, &shown.id);
    let (links, moved) = moved_sites(state, id, &shown);
    let second_look = state.engine_check.second_look(id, &shown.id);
    let inputs = ReviewInputs {
        run_id: &shown.id,
        engine_version: env!("CARGO_PKG_VERSION"),
        reviewed: &reviewed,
        edits: &edits,
        settings: &project.review,
        scan_model: &project.step_models.audit,
        calibration_model: &project.step_models.calibration,
        fix_model: &project.step_models.fix,
        verdicts: &verdicts,
        moved: &moved,
        links: &links,
        second_look_drawn: &second_look,
        corpus,
    };
    let composer = ReviewComposer::new(&inputs);
    let response = compose(&composer, earlier);
    // Rows the second look drew now are recorded, so they stay drawn. Never on an earlier
    // inspection: it is read only, and reading it writes nothing (#790).
    let added = if earlier {
        Vec::new()
    } else {
        composer.second_look_added()
    };
    if !added.is_empty() {
        if let Err(e) = state.engine_check.add_second_look(id, &shown.id, &added) {
            tracing::warn!(error = %e, "could not record the second look's draw");
        }
    }
    response
}

#[derive(Deserialize)]
pub(crate) struct RunQuery {
    #[serde(default)]
    run_id: Option<String>,
    /// The inspection to serve; none is the latest (#790).
    #[serde(default)]
    inspection: Option<String>,
}

/// `GET /api/projects/:id/review`.
pub(crate) async fn get_shell(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<RunQuery>,
) -> Response {
    // The held counts read the rows a rule raises to critical at export, so the corpus is loaded.
    with_composer(
        &state,
        &id,
        q.run_id.as_deref(),
        q.inspection.as_deref(),
        |c, earlier| {
            let mut shell = c.shell();
            shell.read_only = earlier;
            Json(shell).into_response()
        },
    )
    .await
}

/// `GET /api/projects/:id/review/tree`.
pub(crate) async fn get_tree(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<RunQuery>,
) -> Response {
    with_composer(
        &state,
        &id,
        q.run_id.as_deref(),
        q.inspection.as_deref(),
        |c, _| Json(c.tree()).into_response(),
    )
    .await
}

#[derive(Deserialize)]
pub(crate) struct SitesQuery {
    #[serde(default)]
    run_id: Option<String>,
    #[serde(default)]
    inspection: Option<String>,
    node: String,
    #[serde(default)]
    cursor: Option<String>,
    #[serde(default)]
    limit: Option<usize>,
}

/// `GET /api/projects/:id/review/sites`.
pub(crate) async fn get_sites(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<SitesQuery>,
) -> Response {
    if q.cursor
        .as_deref()
        .is_some_and(|c| decode_cursor(c).is_none())
    {
        return refusal(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_cursor",
            "The cursor is not one this server returned. Start again from the first page.",
        );
    }
    with_composer(
        &state,
        &id,
        q.run_id.as_deref(),
        q.inspection.as_deref(),
        |c, _| match c.sites_page(
            &q.node,
            q.cursor.as_deref(),
            q.limit.unwrap_or(SITES_PAGE_SIZE),
        ) {
            Some(page) => Json(page).into_response(),
            None => refusal(
                StatusCode::NOT_FOUND,
                "unknown_node",
                format!("The tree has no node {}.", q.node),
            ),
        },
    )
    .await
}

#[derive(Deserialize)]
pub(crate) struct QueueQuery {
    #[serde(default)]
    run_id: Option<String>,
    #[serde(default)]
    inspection: Option<String>,
    /// A view flag: list the candidates below the line. Writes nothing.
    #[serde(default)]
    show_below: bool,
    #[serde(default)]
    below_offset: usize,
    #[serde(default)]
    below_limit: Option<usize>,
}

/// `GET /api/projects/:id/review/queue`.
pub(crate) async fn get_queue(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<QueueQuery>,
) -> Response {
    with_composer(
        &state,
        &id,
        q.run_id.as_deref(),
        q.inspection.as_deref(),
        |c, _| {
            Json(c.queue(
                q.show_below,
                q.below_offset,
                q.below_limit.unwrap_or(QUEUE_BELOW_PAGE_SIZE),
            ))
            .into_response()
        },
    )
    .await
}

/// `GET /api/projects/:id/review/engine-check`.
pub(crate) async fn get_engine_check(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<RunQuery>,
) -> Response {
    with_composer(
        &state,
        &id,
        q.run_id.as_deref(),
        q.inspection.as_deref(),
        |c, _| Json(c.engine_check()).into_response(),
    )
    .await
}

/// `POST /api/projects/:id/review/engine-check/:key`: one Yes or No on one sampled row.
pub(crate) async fn post_engine_check_verdict(
    State(state): State<AppState>,
    Path((id, key)): Path<(String, String)>,
    Query(q): Query<InspectionQuery>,
    Json(req): Json<EngineCheckVerdictReq>,
) -> Response {
    if let Err(r) = guard(&state, &id) {
        return r;
    }
    if let Err(r) = writable(&state, &id, q.id()) {
        return r;
    }
    let Some(latest) = state.inspections.latest(&id) else {
        return no_inspection();
    };
    // Only a row of the sample can be judged, and with an answer its card takes.
    let lane_has_it = with_composer_using(&state, &id, Some(&latest.id), None, None, |c, _| {
        let lane = c.engine_check();
        let Some(card) = lane.cards.iter().find(|card| card.site.site_key == key) else {
            return refusal(
                StatusCode::NOT_FOUND,
                "not_in_sample",
                "This row is not in the Engine Check sample for this run.",
            );
        };
        match crate::engine_check::answer_fits_stratum(card.stratum, &req) {
            Ok(()) => StatusCode::OK.into_response(),
            Err(e) => refusal(StatusCode::UNPROCESSABLE_ENTITY, e.code(), e.to_string()),
        }
    });
    if lane_has_it.status() != StatusCode::OK {
        return lane_has_it;
    }
    match state
        .engine_check
        .record(&id, &key, &req, &latest.id, &now())
    {
        Ok(verdict) => Json(verdict).into_response(),
        Err(e) => {
            let status = match e {
                crate::engine_check::EngineCheckStoreError::Corrupt => {
                    StatusCode::SERVICE_UNAVAILABLE
                }
                crate::engine_check::EngineCheckStoreError::Persist(_) => {
                    StatusCode::INTERNAL_SERVER_ERROR
                }
                _ => StatusCode::UNPROCESSABLE_ENTITY,
            };
            refusal(status, e.code(), e.to_string())
        }
    }
}

/// `GET /api/projects/:id/review/export-gate`.
pub(crate) async fn get_export_gate(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<RunQuery>,
) -> Response {
    // The panel lists the rows the gate holds, including rows a rule raises to critical at export.
    // A screen's group action reads this list to leave those rows alone, so a corpus that did not
    // read in full is reported on the gate itself and the screen waits.
    let shown_run = match served(&state, &id, q.inspection.as_deref()) {
        Ok(Some(shown)) => shown.entry.report.run_id,
        // An unknown id is refused below, before anything is composed.
        _ => None,
    };
    let (corpus, problem) = load_review_corpus_checked(&state, &id, shown_run.as_deref()).await;
    with_composer_using(
        &state,
        &id,
        q.run_id.as_deref(),
        q.inspection.as_deref(),
        corpus.as_ref(),
        |c, _| {
            let mut gate = c.export_gate();
            gate.corpus_problem = problem;
            Json(gate).into_response()
        },
    )
}

/// `GET /api/projects/:id/review/tasks` (#936): the Tasks the client package draws and the Task
/// each row is in. The corpus is read as the export gate reads it, so a rule's severity bound
/// agrees with the package.
///
/// The results screen names its rows' inspection with `inspection=<id>` (the scan answer's
/// `inspection_id`), so it reads that inspection's own Tasks even after a newer one landed from
/// another window or the command line. `run_id` pins the read as on every review route; for a
/// report saved before the scan answer carried its inspection id, it may also name the saved run
/// the report came from (`ScanReport::run_id`), which stands for the inspection served only when
/// that is the one inspection recorded for the run. A run recorded more than once ("Run what
/// remains", a second import) does not say which, so the read is refused (`run_changed`) rather
/// than answered with the newer inspection's Tasks.
pub(crate) async fn get_tasks(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<RunQuery>,
) -> Response {
    let (shown_id, shown_run) = match served(&state, &id, q.inspection.as_deref()) {
        Ok(Some(shown)) => (Some(shown.entry.id), shown.entry.report.run_id),
        // An unknown id is refused below, before anything is composed.
        _ => (None, None),
    };
    let wanted = match (q.run_id.as_deref(), &shown_id, &shown_run) {
        (Some(w), Some(inspection), Some(run))
            if !w.is_empty() && w == run && recorded_once(&state, &id, run) =>
        {
            Some(inspection.as_str())
        }
        (w, _, _) => w,
    };
    let (corpus, _problem) = load_review_corpus_checked(&state, &id, shown_run.as_deref()).await;
    with_composer_using(
        &state,
        &id,
        wanted,
        q.inspection.as_deref(),
        corpus.as_ref(),
        |c, _| Json(&*c.tasks()).into_response(),
    )
}

/// Whether exactly one inspection of the project was recorded from the saved run `run_id`, so
/// the run's id names that inspection and no other (#936).
fn recorded_once(state: &AppState, project_id: &str, run_id: &str) -> bool {
    state.inspections.count_run(project_id, run_id) == 1
}

/// `GET /api/projects/:id/review/settings`.
pub(crate) async fn get_settings(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<RunQuery>,
) -> Response {
    with_composer_using(
        &state,
        &id,
        q.run_id.as_deref(),
        q.inspection.as_deref(),
        None,
        |c, _| Json(c.settings()).into_response(),
    )
}

fn invalid_setting(message: impl Into<String>) -> Response {
    refusal(StatusCode::UNPROCESSABLE_ENTITY, "invalid_setting", message)
}

/// The refusal for a budget request outside the bounds the settings validate against, or one
/// whose reasons leave out evidence unverified (design D5: it is always escalated).
#[allow(clippy::result_large_err)]
fn check_budget_req(req: &EscalationBudgetReq) -> Result<(), Response> {
    if !req.rate_per_kloc.is_finite()
        || req.rate_per_kloc < 0.0
        || req.rate_per_kloc > ESCALATION_RATE_MAX
    {
        return Err(invalid_setting(format!(
            "The rate must be between 0 and {ESCALATION_RATE_MAX} escalations per 1,000 lines."
        )));
    }
    if req.floor > ESCALATION_FLOOR_MAX {
        return Err(invalid_setting(format!(
            "The floor must be between 0 and {ESCALATION_FLOOR_MAX}."
        )));
    }
    // Design D5: evidence unverified is always escalated. The release gate holds those rows
    // anyway, so a set that drops it only hides them from the architect's queue.
    if !req
        .over_budget_reasons
        .contains(&EscalationReason::EvidenceUnverified)
    {
        return Err(invalid_setting(
            "The over-budget reasons must include evidence unverified: it is always escalated.",
        ));
    }
    Ok(())
}

/// The line before and after `req`, from the inspection served (the latest without an id) when
/// there is one, and from the settings alone (no candidates) when there is not.
fn budget_outcome_for(
    state: &AppState,
    id: &str,
    inspection: Option<&str>,
    project: &crate::project::Project,
    req: &EscalationBudgetReq,
    applied: bool,
) -> Response {
    match served(state, id, inspection) {
        Err(r) => return r,
        Ok(Some(_)) => {
            // The line has nothing to say about a rule's severity, so it reads no corpus.
            return with_composer_using(state, id, None, inspection, None, |c, _| {
                Json(c.budget_outcome(req, applied)).into_response()
            });
        }
        Ok(None) => {}
    }
    let before = EscalationBudget::compute(
        project.review.escalation_rate_per_kloc,
        project.review.escalation_floor,
        0,
    );
    let after = EscalationBudget::compute(req.rate_per_kloc, req.floor, 0);
    Json(EscalationBudgetOutcome {
        applied,
        before,
        after,
        moved_above: 0,
        moved_below: 0,
    })
    .into_response()
}

/// `POST /api/projects/:id/escalation-budget/preview`: the line for a proposed rate and floor.
/// Writes nothing and calls no model.
pub(crate) async fn preview_escalation_budget(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<InspectionQuery>,
    Json(req): Json<EscalationBudgetReq>,
) -> Response {
    let project = match guard(&state, &id) {
        Ok(p) => p,
        Err(r) => return r,
    };
    if let Err(r) = check_budget_req(&req) {
        return r;
    }
    budget_outcome_for(&state, &id, q.id(), &project, &req, false)
}

/// `POST /api/projects/:id/escalation-budget`: save the rate, floor and over-budget reasons. The
/// next read marks the line again from the stored candidates (design A4); no model is called.
pub(crate) async fn set_escalation_budget(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<InspectionQuery>,
    Json(req): Json<EscalationBudgetReq>,
) -> Response {
    let project = match guard(&state, &id) {
        Ok(p) => p,
        Err(r) => return r,
    };
    // The line re-marks every inspection's review, so a screen on an earlier one changes nothing.
    if let Err(r) = writable(&state, &id, q.id()) {
        return r;
    }
    if let Err(r) = check_budget_req(&req) {
        return r;
    }
    // The outcome is worked out against the settings as they stand BEFORE the write.
    let outcome = budget_outcome_for(&state, &id, None, &project, &req, true);
    let settings = ReviewSettings {
        escalation_rate_per_kloc: req.rate_per_kloc,
        escalation_floor: req.floor,
        over_budget_reasons: req.over_budget_reasons.clone(),
        ..project.review
    };
    match state.projects.set_review_settings(&id, settings) {
        Some(Ok(_)) => outcome,
        Some(Err(message)) => invalid_setting(message),
        None => refusal(StatusCode::NOT_FOUND, "no_project", "no such project"),
    }
}

/// `POST /api/projects/:id/sample-size`.
pub(crate) async fn set_sample_size(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<InspectionQuery>,
    Json(req): Json<SampleSizeReq>,
) -> Response {
    let project = match guard(&state, &id) {
        Ok(p) => p,
        Err(r) => return r,
    };
    if let Err(r) = writable(&state, &id, q.id()) {
        return r;
    }
    if req.sample_size_per_run > SAMPLE_SIZE_MAX {
        return invalid_setting(format!(
            "The sample size must be between 0 and {SAMPLE_SIZE_MAX}."
        ));
    }
    let settings = ReviewSettings {
        sample_size_per_run: req.sample_size_per_run,
        ..project.review
    };
    match state.projects.set_review_settings(&id, settings) {
        Some(Ok(_)) => Json(SampleSizeResp {
            sample_size_per_run: req.sample_size_per_run,
            lane_off: req.sample_size_per_run == 0,
        })
        .into_response(),
        Some(Err(message)) => invalid_setting(message),
        None => refusal(StatusCode::NOT_FOUND, "no_project", "no such project"),
    }
}
