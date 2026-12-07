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
use camerata_api_types::limits::{LimitKey, Limits, LimitsView, SaveLimitsReq};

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
fn view_of(project: &crate::project::Project) -> LimitsView {
    match project.limits() {
        Ok(limits) => limits.view(),
        Err(why) => LimitsView {
            refused: Some(why.sentence),
            ..Limits::defaults().view()
        },
    }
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
    Json(req): Json<SaveLimitsReq>,
) -> Response {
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
    match state.projects.update(&id, |p| {
        p.limits = saved;
        p.dev_run_spend_limit_cents = per_unit_cents;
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

/// The check a governed run start makes against the open project's limits, read now (#673).
/// Today every governed run runs under the open project, so every run holding an agent counts.
/// `None` = the run may start.
pub(crate) fn run_start_limits_refusal(state: &AppState) -> Option<String> {
    let limits = match state.projects.active() {
        Some(project) => match project.limits() {
            Ok(limits) => limits,
            Err(why) => return Some(why.sentence),
        },
        None => Limits::defaults(),
    };
    let running = state
        .runs
        .snapshot_active()
        .iter()
        .filter(|r| holds_an_agent(&r.status))
        .count();
    agents_at_once_refusal(&limits, running)
}

#[cfg(test)]
#[path = "project_limits_tests.rs"]
mod tests;
