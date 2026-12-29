//! The review read model's routes (review UI spec sections 4 to 10; work order WO9c).
//!
//! - `GET /api/projects/:id/review`: the shell (counts, lanes, the escalation line, the export gate).
//! - `GET /api/projects/:id/review/tree`: nodes, counts and markers; never a site (U1).
//! - `GET /api/projects/:id/review/sites?node=&cursor=&limit=`: one node's sites, 500 at a time.
//! - `GET /api/projects/:id/review/queue?show_below=&below_offset=&below_limit=`: the escalations;
//!   `show_below` is a view flag and writes nothing (U5).
//! - `GET /api/projects/:id/review/engine-check` and `POST .../review/engine-check/:key`.
//! - `GET /api/projects/:id/review/export-gate`: what the release gate refuses.
//! - `GET /api/projects/:id/review/framework-references`: the framework references of the
//!   inspection's rule snapshot, by rule and by row (#762).
//! - `GET /api/projects/:id/review/settings`.
//! - `POST /api/projects/:id/escalation-budget/preview`: the line for a proposed rate and floor;
//!   writes nothing. `POST /api/projects/:id/escalation-budget`: the same, and saves the setting.
//! - `POST /api/projects/:id/sample-size`.
//!
//! Request and response types are in `camerata_api_types::review_view`, shared with the UI. Every
//! view is composed from the reviewed report by [`crate::review_view::ReviewComposer`], over the
//! review kept between requests ([`crate::kept_review`]). Every route takes an `inspection` query
//! (#790): without it the latest inspection is served, with it the inspection it names; an earlier
//! one is read only ([`crate::served_inspection`]). A `run_id` query that is not the inspection
//! served answers 409 `run_changed`, so a screen never mixes two runs.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use camerata_api_types::project::ReviewSettings;
use camerata_api_types::review::{EscalationBudget, EscalationReason};
use camerata_api_types::review_view::{
    EngineCheckVerdictReq, EscalationBudgetOutcome, EscalationBudgetReq, ReviewViewError,
    SampleSizeReq, SampleSizeResp, ESCALATION_FLOOR_MAX, ESCALATION_RATE_MAX,
    QUEUE_BELOW_PAGE_SIZE, SAMPLE_SIZE_MAX, SITES_PAGE_SIZE,
};
use serde::Deserialize;

use crate::review_view::{decode_cursor, ReviewComposer};
use crate::served_inspection::{served_name, writable, InspectionQuery};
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
        .route(
            "/api/projects/:id/review/framework-references",
            get(get_framework_references),
        )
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
    if state.checks.is_corrupt(id) {
        return Err(crate::checks::routes::corrupt_response());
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

/// What is wrong with the rules an inspection ran with, in plain words for the reviewer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CorpusProblem {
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
    pub(crate) fn into_message(self) -> String {
        match self {
            Self::Unreadable(message) | Self::NotLoaded(message) => message,
        }
    }
}

/// The rules the review screens, the decision routes and the release gate read for the inspection
/// of project `id` made from the run `run_id` (the current one, or an earlier one opened by its
/// id, #790): the rules it ran with (its run's snapshot, #560), never the live library. And what is
/// wrong with them when they could not be used: not kept, not verifying against the run's pin,
/// holding no rules or short of rules that did not load when the inspection started (#628, in the
/// refusal's own words). A caller whose answer feeds a write must not trust the result when a
/// problem comes back.
///
/// One loader, so the screens, the routes and the release gate agree on which rows are critical at
/// export (#611). The kept review asks it on every read ([`crate::kept_review`]). A rule's bounds
/// ride on each row, and an inspection without verified rules shows none (its export refuses with
/// the reason).
pub(crate) fn review_corpus_with_problem(
    state: &AppState,
    id: &str,
    run_id: Option<&str>,
) -> (Option<Arc<camerata_rules::RuleSet>>, Option<CorpusProblem>) {
    match crate::export_rules::shared_rules_for_run(state, id, run_id) {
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

/// What the strict corpus loader's caller is about to do, so a refusal says what was not
/// recorded or planned and the way on in that caller's own words.
#[derive(Clone, Copy)]
enum StrictCorpusUse {
    Decision,
    Remediation,
}

/// The rules for a decision that must not misjudge which rows the release gate holds: the same
/// rules as [`review_corpus_with_problem`], but any problem is an error in plain words, never a
/// quiet fallback to fewer rules. A group decision made on rules that read short could overwrite a
/// decision made on a row that a rule raises to critical at export.
pub(crate) async fn load_review_corpus_strict(
    state: &AppState,
    id: &str,
    run_id: Option<&str>,
) -> Result<camerata_rules::RuleSet, String> {
    load_review_corpus_strict_for(state, id, run_id, StrictCorpusUse::Decision).await
}

/// [`load_review_corpus_strict`] for the remediation work set, which words the refusal in its own
/// terms: no remediation work was planned, never a decision recorded or a row decided by name.
pub(crate) async fn load_review_corpus_strict_for_remediation(
    state: &AppState,
    id: &str,
    run_id: Option<&str>,
) -> Result<camerata_rules::RuleSet, String> {
    load_review_corpus_strict_for(state, id, run_id, StrictCorpusUse::Remediation).await
}

async fn load_review_corpus_strict_for(
    state: &AppState,
    id: &str,
    run_id: Option<&str>,
    purpose: StrictCorpusUse,
) -> Result<camerata_rules::RuleSet, String> {
    match review_corpus_with_problem(state, id, run_id) {
        (Some(set), None) => Ok(Arc::unwrap_or_clone(set)),
        (_, Some(problem)) => Err(strict_corpus_error(problem, purpose)),
        (None, None) => Err(match purpose {
            StrictCorpusUse::Decision => {
                "The rules this inspection ran with could not be read.".to_string()
            }
            StrictCorpusUse::Remediation => {
                "The rules this inspection ran with could not be read. \
                 No remediation work was planned."
                    .to_string()
            }
        }),
    }
}

/// The refusal's words for `purpose`: the snapshot's own reason, then what was not done and the
/// way on for that caller.
fn strict_corpus_error(problem: CorpusProblem, purpose: StrictCorpusUse) -> String {
    match (problem, purpose) {
        // The refusal already says what to do (fix the corpus, inspect again); restoring the
        // rules or deciding rows one at a time would not make this inspection exportable.
        (CorpusProblem::NotLoaded(problem), StrictCorpusUse::Decision) => {
            format!("{problem} Nothing was recorded.")
        }
        (CorpusProblem::NotLoaded(problem), StrictCorpusUse::Remediation) => {
            format!("{problem} No remediation work was planned.")
        }
        (CorpusProblem::Unreadable(problem), StrictCorpusUse::Decision) => format!(
            "{problem} Nothing was recorded. Restore the rules the inspection ran with, or decide \
             the rows one at a time."
        ),
        (CorpusProblem::Unreadable(problem), StrictCorpusUse::Remediation) => format!(
            "{problem} No remediation work was planned. Restore the rules the inspection ran \
             with, then plan again."
        ),
    }
}

/// Run `compose` on the review of the inspection served ([`crate::kept_review`]). Refuses with the
/// route's answer when the project, a store or the inspection is not there, or `run_id` is not the
/// inspection served.
fn with_review(
    state: &AppState,
    id: &str,
    run_id: Option<&str>,
    inspection: Option<&str>,
    compose: impl FnOnce(&ReviewComposer<'_>, Shown) -> Response,
) -> Response {
    if let Err(r) = guard(state, id) {
        return r;
    }
    let shown = match served_name(state, id, inspection) {
        Ok(Some(s)) => s,
        Ok(None) => return no_inspection(),
        Err(r) => return r,
    };
    let earlier = shown.earlier;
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
    // The inspection was there a moment ago: it went with its project.
    let Some(review) = crate::kept_review::review(state, id, &shown.id) else {
        return no_inspection();
    };
    let corpus_problem = review.corpus_problem();
    let (response, added) = review.compose(|composer| {
        let shown = Shown {
            earlier,
            corpus_problem,
        };
        let response = compose(composer, shown);
        // Rows the second look drew now are recorded, so they stay drawn. Never on an earlier
        // inspection: it is read only, and reading it writes nothing (#790).
        let added = if earlier {
            Vec::new()
        } else {
            composer.second_look_added()
        };
        (response, added)
    });
    if !added.is_empty() {
        if let Err(e) = state.engine_check.add_second_look(id, &shown.id, &added) {
            tracing::warn!(error = %e, "could not record the second look's draw");
        }
    }
    response
}

/// What a view needs to know about the inspection beside its review.
struct Shown {
    /// Whether it is an earlier inspection, read only (#790).
    earlier: bool,
    /// What is wrong with the rules it ran with, when they could not be used.
    corpus_problem: Option<String>,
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
    with_review(
        &state,
        &id,
        q.run_id.as_deref(),
        q.inspection.as_deref(),
        |c, shown| {
            let mut shell = c.shell();
            shell.read_only = shown.earlier;
            Json(shell).into_response()
        },
    )
}

/// `GET /api/projects/:id/review/tree`.
pub(crate) async fn get_tree(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<RunQuery>,
) -> Response {
    with_review(
        &state,
        &id,
        q.run_id.as_deref(),
        q.inspection.as_deref(),
        |c, _| Json(c.tree()).into_response(),
    )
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
    with_review(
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
    with_review(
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
}

/// `GET /api/projects/:id/review/engine-check`.
pub(crate) async fn get_engine_check(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<RunQuery>,
) -> Response {
    with_review(
        &state,
        &id,
        q.run_id.as_deref(),
        q.inspection.as_deref(),
        |c, _| Json(c.engine_check()).into_response(),
    )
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
    let lane_has_it = with_review(&state, &id, Some(&latest.id), None, |c, _| {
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
    with_review(
        &state,
        &id,
        q.run_id.as_deref(),
        q.inspection.as_deref(),
        |c, shown| {
            let mut gate = c.export_gate();
            gate.corpus_problem = shown.corpus_problem;
            Json(gate).into_response()
        },
    )
}

/// `GET /api/projects/:id/review/framework-references` (#762): the framework references the rule
/// snapshot of the served inspection holds, by rule and by row, with the fixed disclaimer. Never
/// the current library. Rules that cannot be used are read as the export gate reads them, and the
/// problem rides on the answer (its maps empty), so a screen says the references could not be
/// read instead of showing every finding as unmapped.
pub(crate) async fn get_framework_references(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<RunQuery>,
) -> Response {
    with_review(
        &state,
        &id,
        q.run_id.as_deref(),
        q.inspection.as_deref(),
        |c, shown| {
            let mut view = c.framework_references();
            if shown.corpus_problem.is_some() {
                // Nothing read from rules that cannot be used is shown as a mapping.
                view.rules.clear();
                view.sites.clear();
                view.problem = shown.corpus_problem;
            }
            Json(view).into_response()
        },
    )
}

/// `GET /api/projects/:id/review/settings`.
pub(crate) async fn get_settings(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<RunQuery>,
) -> Response {
    with_review(
        &state,
        &id,
        q.run_id.as_deref(),
        q.inspection.as_deref(),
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
    match served_name(state, id, inspection) {
        Err(r) => return r,
        Ok(Some(_)) => {
            return with_review(state, id, None, inspection, |c, _| {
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
