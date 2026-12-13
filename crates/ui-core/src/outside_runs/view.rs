//! The table of runs outside every project (#1135): what it shows by default, how search and the
//! two filters narrow it, the count line over it and the bulk "Delete source".
//!
//! Pure: no clock, no network, no renderer. The Dioxus layer feeds the rows [`visible`] returns to
//! the console's table (which sorts and pages them) and sends the deletes [`bulk_delete_plan`]
//! names.
//!
//! The list can grow past one screen (a state folder can hold hundreds of command line runs, most
//! of them test leftovers), so it follows the long-list rule: a count, search, filters and pages
//! of [`PAGE_SIZE`]. The default view is the complete runs, newest first: the runs worth
//! importing. A run that did not finish, was interrupted, is still running or cannot be read is
//! one filter click away, and the count always says how many runs there are in all.

use super::{OutsideRun, OutsideStatus};

/// Rows on one page of the table.
pub const PAGE_SIZE: usize = 50;

/// What the table shows: a search on repository names, a status and a backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutsideQuery {
    /// Text the repository names must contain, ignoring case. Empty: every run.
    pub search: String,
    /// The one status shown; `None` shows every status.
    pub status: Option<OutsideStatus>,
    /// The one backend (as its plain-words label) shown; `None` shows every backend.
    pub backend: Option<String>,
}

impl Default for OutsideQuery {
    /// The default view: complete runs.
    fn default() -> Self {
        Self {
            search: String::new(),
            status: Some(OutsideStatus::Complete),
            backend: None,
        }
    }
}

/// The runs `query` shows, newest first. A run with no start (an unreadable record) goes last.
pub fn visible<'a>(runs: &'a [OutsideRun], query: &OutsideQuery) -> Vec<&'a OutsideRun> {
    let needle = query.search.trim().to_lowercase();
    let mut shown: Vec<&OutsideRun> = runs
        .iter()
        .filter(|run| query.status.is_none_or(|status| run.status == status))
        .filter(|run| {
            query
                .backend
                .as_ref()
                .is_none_or(|backend| &run.backend_label == backend)
        })
        .filter(|run| {
            needle.is_empty()
                || run
                    .repos
                    .iter()
                    .any(|repo| repo.to_lowercase().contains(&needle))
        })
        .collect();
    // Newest first; an empty start sorts after every date. Ties fall to the id, so the order
    // never depends on how the server listed them.
    shown.sort_by(|a, b| {
        let key = |r: &OutsideRun| (!r.started.is_empty(), r.started.clone(), r.id.clone());
        key(b).cmp(&key(a))
    });
    shown
}

/// The backends the backend filter offers: every distinct label in `runs`, in order.
pub fn backend_options(runs: &[OutsideRun]) -> Vec<String> {
    let labels: std::collections::BTreeSet<&str> = runs
        .iter()
        .map(|run| run.backend_label.as_str())
        .filter(|label| !label.is_empty())
        .collect();
    labels.into_iter().map(str::to_string).collect()
}

/// "3 runs", "1 run".
fn runs_noun(n: usize) -> &'static str {
    if n == 1 {
        "run"
    } else {
        "runs"
    }
}

/// The count line over the table: "12 complete runs, 140 in all". With a search or a backend it
/// says how many match ("1 complete run matches, 140 in all"); with every status it says "140
/// runs".
pub fn count_line(shown: usize, query: &OutsideQuery, total: usize) -> String {
    let noun = runs_noun(shown);
    let phrase = match query.status {
        None => format!("{shown} {noun}"),
        Some(OutsideStatus::Complete) => format!("{shown} complete {noun}"),
        Some(OutsideStatus::Incomplete) => format!("{shown} {noun} that did not finish"),
        Some(OutsideStatus::Interrupted) => format!("{shown} interrupted {noun}"),
        Some(OutsideStatus::Live) => format!("{shown} {noun} running now"),
        Some(OutsideStatus::Unreadable) => format!("{shown} unreadable {noun}"),
    };
    let narrowed = !query.search.trim().is_empty() || query.backend.is_some();
    let verb = match (narrowed, shown) {
        (false, _) => "",
        (true, 1) => " matches",
        (true, _) => " match",
    };
    format!("{phrase}{verb}, {total} in all")
}

/// What a bulk (or single) "Delete source" will do, from the rows selected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeletePlan {
    /// The runs whose session files will be removed, in table order.
    pub run_ids: Vec<String>,
    /// Selected runs left out because no session file is listed for them.
    pub skipped: usize,
}

/// The runs a delete removes: of the `selected` ids, only those still in the `shown` rows (a row
/// the filter now hides is never deleted) that offer "Delete source". A selected row with no
/// session file listed is counted in `skipped`.
pub fn bulk_delete_plan(selected: &[String], shown: &[&OutsideRun]) -> DeletePlan {
    let mut run_ids = Vec::new();
    let mut skipped = 0;
    for run in shown {
        if !selected.contains(&run.id) {
            continue;
        }
        if run.can_delete_source {
            run_ids.push(run.id.clone());
        } else {
            skipped += 1;
        }
    }
    DeletePlan { run_ids, skipped }
}

/// The confirmation before a delete, for `count` runs: the one a single row shows, with the count.
pub fn delete_confirm_line(count: usize) -> String {
    if count == 1 {
        "Camerata will remove the Claude Code session files this run left on this machine. \
         Their prompts hold the client's source. The run's findings, reports and exports stay."
            .to_string()
    } else {
        format!(
            "Camerata will remove the Claude Code session files these {count} runs left on this \
             machine. Their prompts hold the client's source. The runs' findings, reports and \
             exports stay."
        )
    }
}

/// The line after a bulk delete: how many runs were removed and the refusals (run id, reason).
pub fn bulk_result_line(removed: usize, refused: &[(String, String)]) -> String {
    let mut line = if removed == 0 {
        "No run was removed.".to_string()
    } else if removed == 1 {
        "The Claude Code session files of 1 run were removed from this machine. Its findings, \
         reports and any checkout stay."
            .to_string()
    } else {
        format!(
            "The Claude Code session files of {removed} runs were removed from this machine. \
             Their findings, reports and any checkout stay."
        )
    };
    if !refused.is_empty() {
        let n = refused.len();
        let was = if n == 1 { "was" } else { "were" };
        let why: Vec<String> = refused
            .iter()
            .map(|(id, why)| format!("{id}: {why}"))
            .collect();
        line.push_str(&format!(
            " {n} {} {was} not removed: {}",
            runs_noun(n),
            why.join(" ")
        ));
    }
    line
}

#[cfg(test)]
mod tests;
