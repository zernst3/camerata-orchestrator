//! A project's limits (#673): `GET` and `POST /api/projects/:id/limits`, and the check a
//! governed run start makes against them.
//!
//! The registry (every limit with its default, help and bounds) is
//! `camerata_api_types::limits`; the project keeps its saved values (`Project::limits`). A run
//! reads them once, at its start: a change saved while a run is going applies from the next run
//! start. A saved value that cannot be read refuses the start with a sentence naming the setting,
//! and never falls back to a default.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use camerata_api_types::limits::{
    LimitKey, Limits, LimitsView, ModelTier, SaveLimitsReq, EFFORT_LEVELS,
};

use crate::run::RunStatus;
use crate::AppState;

fn no_such_project(id: &str) -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(serde_json::json!({ "error": format!("There is no project {id}.") })),
    )
        .into_response()
}

/// What Settings shows for a project: its limits, or the defaults with the refusal sentence when
/// the saved values cannot be read.
#[allow(clippy::disallowed_methods)] // Reviewed: shows the defaults beside the refusal; starts nothing (#673).
fn view_of(project: &crate::project::Project) -> LimitsView {
    let mut view = match project.limits() {
        Ok(limits) => limits.view(),
        Err(why) => LimitsView {
            refused: Some(why.sentence),
            ..Limits::defaults().view()
        },
    };
    // Each tier offers only the levels its model accepts.
    for row in &mut view.tiers {
        if let Some(tier) = ModelTier::from_id(&row.id) {
            row.options = tier_effort_options(tier, camerata_llm::model_registry::accepts_effort);
        }
    }
    view
}

/// The model a tier's effort applies to: the newest catalog model of that family (the catalog
/// lists each family newest first).
fn tier_model(tier: ModelTier) -> Option<&'static str> {
    let prefix = format!("claude-{}-", tier.id());
    camerata_llm::model_registry::CLAUDE_REGISTRY_MODELS
        .iter()
        .map(|e| e.id)
        .find(|id| id.starts_with(&prefix))
}

/// The effort levels a tier's picker offers (#673, round 2 should-fix 6): every level when its
/// model accepts an effort setting, none when it does not (the registry knows no finer split).
/// `accepts` is `camerata_llm::model_registry::accepts_effort`; a test passes its own.
fn tier_effort_options(tier: ModelTier, accepts: impl Fn(&str) -> bool) -> Vec<String> {
    match tier_model(tier) {
        Some(model) if accepts(model) => EFFORT_LEVELS.iter().map(|l| l.to_string()).collect(),
        _ => Vec::new(),
    }
}

/// Check the tier efforts of a save against the levels each tier offers. A tier whose model takes
/// no effort setting has nothing to choose, so its entry is dropped; a level a tier does not
/// offer is refused with a sentence naming the tier, and nothing is saved.
fn check_tier_efforts(
    req: &mut SaveLimitsReq,
    accepts: impl Fn(&str) -> bool,
) -> Result<(), String> {
    for tier in ModelTier::ALL {
        let options = tier_effort_options(tier, &accepts);
        if options.is_empty() {
            req.tier_effort.remove(tier.id());
            continue;
        }
        // A word that is no level at all is refused by `resolve` with its own sentence.
        if let Some(level) = req.tier_effort.get(tier.id()) {
            if EFFORT_LEVELS.contains(&level.as_str()) && !options.iter().any(|o| o == level) {
                return Err(format!(
                    "The {} effort is \"{level}\", which its model does not accept. Choose one of \
                     {}. Nothing was saved.",
                    tier.label(),
                    options.join(", ")
                ));
            }
        }
    }
    Ok(())
}

/// `GET /api/projects/:id/limits`: every limit with its default, help, bounds and saved value.
pub(crate) async fn get_project_limits(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    match state.projects.get(&id) {
        Some(p) => Json(view_of(&p)).into_response(),
        None => no_such_project(&id),
    }
}

/// `POST /api/projects/:id/limits`: save the whole set. Every value is checked first; one out of
/// its bounds is refused (400) with the sentence naming it, and nothing is saved. The per-unit
/// budget is saved as the project's development run spend limit, where the dev loop reads it.
pub(crate) async fn save_project_limits(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(mut req): Json<SaveLimitsReq>,
) -> Response {
    if let Err(why) = check_tier_efforts(&mut req, camerata_llm::model_registry::accepts_effort) {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": why, "setting": "Effort per model tier" })),
        )
            .into_response();
    }
    let limits = match req.resolve() {
        Ok(limits) => limits,
        Err(why) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": why.sentence, "setting": why.setting })),
            )
                .into_response()
        }
    };
    let per_unit_cents = limits.per_unit_budget_dollars().map(|d| d * 100);
    let mut saved = req.to_saved();
    saved.run.remove(LimitKey::PerUnitBudgetDollars.id());
    // The Loop guard is the project's `max_iterations`: one stored value, one place to set it.
    saved.run.remove(LimitKey::LoopGuard.id());
    let loop_guard = limits.loop_guard();
    match state.projects.update(&id, |p| {
        p.limits = saved;
        p.dev_run_spend_limit_cents = per_unit_cents;
        p.set_max_iterations(loop_guard);
    }) {
        Some(p) => Json(view_of(&p)).into_response(),
        None => no_such_project(&id),
    }
}

/// Whether a run in this state holds an agent: planned or working. A run waiting on the owner
/// (a question, a review, sign-off) holds none.
fn holds_an_agent(status: &RunStatus) -> bool {
    matches!(
        status,
        RunStatus::Planned | RunStatus::Executing | RunStatus::Gating
    )
}

/// The refusal for a run start when `running` agents already fill Agents at once.
pub(crate) fn agents_at_once_refusal(limits: &Limits, running: usize) -> Option<String> {
    let cap = limits.agents_at_once();
    (running >= cap).then(|| {
        format!(
            "Not started: {running} of {cap} agents are already running, and Agents at once is \
             {cap} on this project. Wait for one to finish, or raise Agents at once in {}.",
            camerata_api_types::limits::SETTINGS_PLACE
        )
    })
}

/// The limits a governed run start is held to: the open project's, read now (#673). Today every
/// governed run runs under the open project. A saved limit that cannot be read is the refusal
/// sentence naming it.
#[allow(clippy::disallowed_methods)] // Reviewed: with no open project there are no saved limits (#673).
pub(crate) fn run_start_limits(state: &AppState) -> Result<Limits, String> {
    match state.projects.active() {
        Some(project) => project.limits().map_err(|why| why.sentence),
        None => Ok(Limits::defaults()),
    }
}

/// The refusal for a start that `going` (every run not done) leaves no agent slot for.
fn refusal_among(limits: &Limits, going: &[&crate::run::Run]) -> Option<String> {
    let running = going.iter().filter(|r| holds_an_agent(&r.status)).count();
    agents_at_once_refusal(limits, running)
}

/// The check the run start route makes before anything else, so a start past the limit answers
/// 409 with the sentence. `None` = the run may start. The route's run is then created through
/// [`create_run_within_limits`], which checks again under the runs lock.
pub(crate) fn run_start_limits_refusal(state: &AppState) -> Option<String> {
    match run_start_limits(state) {
        Ok(limits) => refusal_among(
            &limits,
            &state.runs.snapshot_active().iter().collect::<Vec<_>>(),
        ),
        Err(sentence) => Some(sentence),
    }
}

/// Create a governed run held to the open project's limits (#673, round 2 must-fix 2). Every
/// path that starts a governed run comes through here: the run start route, the orchestrator
/// chat and the routines (through `start_governed_run`) and a resumed run. The Agents at once
/// count and the run's creation happen under one lock. A refused start is recorded as a run
/// that failed with the sentence; it never reaches an agent. Returns the run id and the
/// refusal, if any.
pub(crate) fn create_run_within_limits(
    state: &AppState,
    story_id: &str,
    mode: &str,
    kind: crate::run::RunKind,
) -> (String, Option<String>) {
    let limits = run_start_limits(state);
    state
        .runs
        .create_unless(story_id, mode, kind, |going| match &limits {
            Ok(limits) => refusal_among(limits, going),
            Err(sentence) => Some(sentence.clone()),
        })
}

#[cfg(test)]
#[path = "project_limits_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "project_limits_run_paths_tests.rs"]
mod run_paths_tests;
