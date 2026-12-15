//! The inspections of a project, newest first: the list behind the "Saved inspections" screen
//! (#1189).
//!
//! `GET /api/projects/:id/inspection-history` answers one page of the project's inspections,
//! complete ones included. A row is one inspection: its date, its state (complete, stopped,
//! failed, or running now), its repositories and its count of major problems (a problem rated
//! critical or high). The list follows the long-lists rule: it says how many inspections there
//! are, takes a search, a state filter and a repository filter, and answers one page at a time.
//!
//! # Where the rows come from
//!
//! - **The inspection store** ([`crate::inspections::InspectionStore`]): every inspection that
//!   produced a report, one row each. A run that was resumed records its report again; the newest
//!   record of a run is its row, so one inspection is one row. The state is read from the report
//!   itself, so it is the same after a restart and after the run's own folder is gone.
//! - **The run store** ([`crate::run_store`]): a saved run of this project that never produced a
//!   report (it was stopped or failed before the first one), so the operator can see that it was
//!   there. Its row cannot be opened, and says why.
//!
//! Nothing here reads the autosaved draft or the project's current scan. A new Propose rules
//! clears the draft and starts a floor scan; the list is the stores' and is not changed by either.
//!
//! The listing is read only: it writes nothing.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::inspections::InspectionEntry;
use crate::onboard::ScanReport;
use crate::run_store::{InspectionStatus, InspectionSummary};
use crate::AppState;

/// How many rows a page holds when the request names no size.
pub const DEFAULT_PER_PAGE: usize = 20;
/// The most rows a page holds, whatever the request asks.
pub const MAX_PER_PAGE: usize = 100;

/// Where an inspection stands, in the words the operator sees.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryState {
    /// Every part ran and nothing is left over.
    Complete,
    /// It stopped before it finished: the spend limit, an outage, or its process went away.
    Stopped,
    /// A part failed, or a repository could not be inspected.
    Failed,
    /// A process works on it right now.
    Running,
}

impl HistoryState {
    /// The word the list shows and the search matches.
    pub fn word(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Stopped => "stopped",
            Self::Failed => "failed",
            Self::Running => "running",
        }
    }

    /// The state a filter names, `None` for a word that is none of them.
    pub fn parse(word: &str) -> Option<Self> {
        match word.trim().to_ascii_lowercase().as_str() {
            "complete" => Some(Self::Complete),
            "stopped" => Some(Self::Stopped),
            "failed" => Some(Self::Failed),
            "running" => Some(Self::Running),
            _ => None,
        }
    }
}

/// The state of an inspection that produced `report`, read from the report alone.
///
/// - No reason to call it unfinished: complete.
/// - Unfinished only because the run stopped early (the spend limit, an outage, parts that did
///   not run): stopped.
/// - Anything else that holds it back (a failed part, an AI review error, a repository not
///   inspected, ids the rule fit left unjudged): failed.
pub fn state_of_report(report: &ScanReport) -> HistoryState {
    use crate::ai_audit::FailureClass;
    if report.incomplete_reasons().is_empty() {
        return HistoryState::Complete;
    }
    let failed_part = report.failed_passes.iter().any(|f| {
        !f.scope_note && !matches!(f.class, FailureClass::SpendLimit | FailureClass::OutageStop)
    });
    let stopped = report.ledger.is_outage_stopped()
        || report.ledger.is_cost_capped()
        || report.failed_passes.iter().any(|f| {
            !f.scope_note && matches!(f.class, FailureClass::SpendLimit | FailureClass::OutageStop)
        });
    if stopped && !failed_part && report.ai_error.is_none() && report.repos_not_inspected.is_empty()
    {
        HistoryState::Stopped
    } else {
        HistoryState::Failed
    }
}

/// How many rows of `report` are major problems: rated critical or high, the severity the exports
/// print. The rows as the inspection found them: a reviewer's later decision does not change it.
pub fn major_problems_of(report: &ScanReport) -> usize {
    report
        .findings
        .iter()
        .filter(|f| {
            matches!(
                crate::severity_bounds::bounded_severity(f, None).as_str(),
                "critical" | "high"
            )
        })
        .count()
}

/// One row of the list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryRow {
    /// The id the app opens it by: the inspection's id (`InspectionEntry::id`); for a run with no
    /// report, the run's id.
    pub id: String,
    /// The saved run it came from, when there is one.
    pub run_id: Option<String>,
    /// When it started (RFC 3339).
    pub started: String,
    pub state: HistoryState,
    /// The repositories it inspected, by name.
    pub repos: Vec<String>,
    /// How many major problems it found; `None` for a run that saved no report.
    pub major_problems: Option<usize>,
    /// Whether the app can open it: only an inspection that saved its report.
    pub can_open: bool,
    /// Why it cannot be opened, in one sentence.
    pub why_not_open: Option<String>,
    /// Whether it is the project's latest inspection (the one the review shows by default).
    pub latest: bool,
    /// Whether a client package was recorded as delivered from it.
    pub packaged: bool,
}

/// The sentence a row with no saved report carries.
pub const NO_REPORT: &str =
    "This inspection stopped before it saved any findings, so there is nothing to open.";

/// The rows of `entries` (newest first, as [`crate::inspections::InspectionStore::list`] gives
/// them) and of `unfinished` saved runs that produced no entry, newest first.
pub fn rows(entries: &[InspectionEntry], unfinished: &[InspectionSummary]) -> Vec<HistoryRow> {
    let latest_id = entries.first().map(|e| e.id.as_str());
    let mut seen_runs: std::collections::HashSet<&str> = std::collections::HashSet::new();
    let mut out: Vec<HistoryRow> = Vec::new();
    for e in entries {
        // One inspection is one row: the newest record of a run is its row.
        if let Some(run) = e.report.run_id.as_deref() {
            if !seen_runs.insert(run) {
                continue;
            }
        }
        out.push(HistoryRow {
            id: e.id.clone(),
            run_id: e.report.run_id.clone(),
            started: e.started_at.clone(),
            state: state_of_report(&e.report),
            repos: e.repos.iter().map(|r| r.repo.clone()).collect(),
            major_problems: Some(major_problems_of(&e.report)),
            can_open: true,
            why_not_open: None,
            latest: latest_id == Some(e.id.as_str()),
            packaged: e.package.is_some(),
        });
    }
    for run in unfinished {
        if seen_runs.contains(run.id.as_str()) {
            continue;
        }
        let state = match run.status {
            InspectionStatus::Complete => HistoryState::Complete,
            InspectionStatus::Interrupted => HistoryState::Stopped,
            InspectionStatus::Incomplete => HistoryState::Failed,
            InspectionStatus::Live => HistoryState::Running,
        };
        out.push(HistoryRow {
            id: run.id.clone(),
            run_id: Some(run.id.clone()),
            started: run.started.clone(),
            state,
            repos: run.repos.clone(),
            major_problems: None,
            can_open: false,
            why_not_open: Some(NO_REPORT.to_string()),
            latest: false,
            packaged: false,
        });
    }
    out.sort_by(|a, b| b.started.cmp(&a.started).then_with(|| b.id.cmp(&a.id)));
    out
}

/// The query of the list route.
#[derive(Debug, Default, Clone, Deserialize)]
pub struct HistoryQuery {
    /// Text the row must hold: a repository, the state word, the date, or the id.
    #[serde(default)]
    pub q: Option<String>,
    /// One state word: `complete`, `stopped`, `failed` or `running`.
    #[serde(default)]
    pub state: Option<String>,
    /// One repository, by name.
    #[serde(default)]
    pub repo: Option<String>,
    /// The page, from 1. A page past the last is the last.
    #[serde(default)]
    pub page: Option<usize>,
    #[serde(default)]
    pub per_page: Option<usize>,
}

/// How many inspections stand in each state, over the whole list.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateCounts {
    pub complete: usize,
    pub stopped: usize,
    pub failed: usize,
    pub running: usize,
}

/// One page of the list, with what the screen needs to say how many there are.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryPage {
    pub project_id: String,
    /// Every inspection of the project, whatever the filters.
    pub total: usize,
    /// How many match the search and the filters.
    pub matching: usize,
    /// The page shown, from 1.
    pub page: usize,
    pub per_page: usize,
    /// How many pages the matching rows make (at least 1).
    pub pages: usize,
    pub counts: StateCounts,
    /// Every repository any inspection covered, for the repository filter.
    pub repos: Vec<String>,
    pub rows: Vec<HistoryRow>,
}

/// The sentence for a state filter that names none of the states.
pub fn unknown_state(word: &str) -> String {
    format!("There is no inspection state \"{word}\". Use complete, stopped, failed or running.")
}

fn matches_search(row: &HistoryRow, needle: &str) -> bool {
    let needle = needle.trim().to_lowercase();
    if needle.is_empty() {
        return true;
    }
    let hay = format!(
        "{} {} {} {}",
        row.repos.join(" "),
        row.state.word(),
        row.started,
        row.id
    )
    .to_lowercase();
    needle.split_whitespace().all(|word| hay.contains(word))
}

/// One page of `all` (newest first) for `query`. A state word that names no state is refused with
/// one sentence rather than answered as "no match".
pub fn page_of(
    project_id: &str,
    all: &[HistoryRow],
    query: &HistoryQuery,
) -> Result<HistoryPage, String> {
    let wanted_state = match query
        .state
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(word) => Some(HistoryState::parse(word).ok_or_else(|| unknown_state(word))?),
        None => None,
    };
    let wanted_repo = query
        .repo
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty());
    let mut counts = StateCounts::default();
    for r in all {
        match r.state {
            HistoryState::Complete => counts.complete += 1,
            HistoryState::Stopped => counts.stopped += 1,
            HistoryState::Failed => counts.failed += 1,
            HistoryState::Running => counts.running += 1,
        }
    }
    let mut repos: Vec<String> = Vec::new();
    for r in all {
        for name in &r.repos {
            if !repos.iter().any(|x| x == name) {
                repos.push(name.clone());
            }
        }
    }
    repos.sort();
    let matching: Vec<&HistoryRow> = all
        .iter()
        .filter(|r| wanted_state.is_none_or(|s| r.state == s))
        .filter(|r| wanted_repo.is_none_or(|w| r.repos.iter().any(|x| x == w)))
        .filter(|r| matches_search(r, query.q.as_deref().unwrap_or("")))
        .collect();
    let per_page = query
        .per_page
        .filter(|n| *n > 0)
        .unwrap_or(DEFAULT_PER_PAGE)
        .min(MAX_PER_PAGE);
    let matching_count = matching.len();
    let pages = matching_count.div_ceil(per_page).max(1);
    let page = query.page.unwrap_or(1).clamp(1, pages);
    let rows = matching
        .into_iter()
        .skip((page - 1) * per_page)
        .take(per_page)
        .cloned()
        .collect::<Vec<_>>();
    Ok(HistoryPage {
        project_id: project_id.to_string(),
        total: all.len(),
        matching: matching_count,
        page,
        per_page,
        pages,
        counts,
        repos,
        rows,
    })
}

/// `GET /api/projects/:id/inspection-history`: one page of the project's inspections.
async fn list_history(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<HistoryQuery>,
) -> Response {
    if state.projects.get(&id).is_none() {
        return refusal(StatusCode::NOT_FOUND, "There is no such project.");
    }
    let entries = state.inspections.list(&id);
    let sets = crate::routes::project_repo_sets(&state);
    let project_id = id.clone();
    let runs = tokio::task::spawn_blocking(move || {
        crate::run_store::list_inspections_in(&crate::run_store::runs_dir(), |record| {
            crate::routes::run_belongs_to_project(&sets, &project_id, record)
        })
    })
    .await
    .unwrap_or_default();
    // A saved run that finished is in the store as an inspection; only a run that did not finish
    // can stand without one.
    let unfinished: Vec<InspectionSummary> = runs
        .into_iter()
        .filter(|r| r.status != InspectionStatus::Complete)
        .collect();
    let all = rows(&entries, &unfinished);
    match page_of(&id, &all, &query) {
        Ok(page) => Json(page).into_response(),
        Err(why) => refusal(StatusCode::BAD_REQUEST, &why),
    }
}

/// `{ ok: false, message }`, the shape the other review routes refuse with.
fn refusal(status: StatusCode, message: &str) -> Response {
    (
        status,
        Json(serde_json::json!({ "ok": false, "message": message })),
    )
        .into_response()
}

/// The route of the list.
pub fn routes() -> Router<AppState> {
    Router::new().route("/api/projects/:id/inspection-history", get(list_history))
}

#[cfg(test)]
mod tests;
