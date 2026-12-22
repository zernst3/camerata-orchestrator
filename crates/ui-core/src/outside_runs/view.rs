//! The table of runs outside every project (#1135, #1557): the query the server is asked for, the
//! count and page lines over it, and the deletes the owner picks from it.
//!
//! Pure: no clock, no network, no renderer. The Dioxus layer sends [`query_pairs`] to
//! `GET /api/inspections/outside`, shows the page of rows the server answers with, and sends the
//! deletes [`bulk_delete_plan`] and [`delete_runs_plan`] name.
//!
//! The list can hold thousands of runs (the owner's machine held about 12,000 leftover test runs),
//! so the server filters, counts and pages it (#1557): the app never holds more than one page.
//! The default view is the complete runs, newest first: the runs worth importing. A run that did
//! not finish, was interrupted, is still running or cannot be read is one filter click away, and
//! the count always says how many runs match and how many there are in all.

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

impl OutsideQuery {
    /// The filter alone, as `GET /api/inspections/outside` and "Delete all matching" name it:
    /// `status` (a status key, or `all`), and `backend` and `q` when they are set.
    pub fn filter_pairs(&self) -> Vec<(&'static str, String)> {
        let mut pairs = vec![(
            "status",
            self.status.map_or("all", OutsideStatus::key).to_string(),
        )];
        if let Some(backend) = &self.backend {
            pairs.push(("backend", backend.clone()));
        }
        let search = self.search.trim();
        if !search.is_empty() {
            pairs.push(("q", search.to_string()));
        }
        pairs
    }

    /// The filter as the JSON body of "Delete all matching".
    pub fn filter_json(&self) -> serde_json::Value {
        let map: serde_json::Map<String, serde_json::Value> = self
            .filter_pairs()
            .into_iter()
            .map(|(k, v)| (k.to_string(), serde_json::Value::String(v)))
            .collect();
        serde_json::Value::Object(map)
    }
}

/// The query string of one page: the filter, then where the page starts and its size.
pub fn query_pairs(query: &OutsideQuery, offset: usize) -> Vec<(&'static str, String)> {
    let mut pairs = query.filter_pairs();
    pairs.push(("offset", offset.to_string()));
    pairs.push(("limit", PAGE_SIZE.to_string()));
    pairs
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
/// runs". `matched` is how many runs the server found for the query, not the rows on the page.
pub fn count_line(matched: usize, query: &OutsideQuery, total: usize) -> String {
    let noun = runs_noun(matched);
    let phrase = match query.status {
        None => format!("{matched} {noun}"),
        Some(OutsideStatus::Complete) => format!("{matched} complete {noun}"),
        Some(OutsideStatus::Incomplete) => format!("{matched} {noun} that did not finish"),
        Some(OutsideStatus::Interrupted) => format!("{matched} interrupted {noun}"),
        Some(OutsideStatus::Live) => format!("{matched} {noun} running now"),
        Some(OutsideStatus::Unreadable) => format!("{matched} unreadable {noun}"),
    };
    let narrowed = !query.search.trim().is_empty() || query.backend.is_some();
    let verb = match (narrowed, matched) {
        (false, _) => "",
        (true, 1) => " matches",
        (true, _) => " match",
    };
    format!("{phrase}{verb}, {total} in all")
}

/// The line under the table: which rows of the matches this page holds ("Rows 51 to 100 of
/// 11,323"). Empty when nothing matches.
pub fn page_line(offset: usize, shown: usize, matched: usize) -> String {
    if shown == 0 || matched == 0 {
        return String::new();
    }
    format!(
        "Rows {} to {} of {}",
        offset + 1,
        offset + shown,
        thousands(matched)
    )
}

/// Where the previous page starts, when there is one.
pub fn previous_offset(offset: usize) -> Option<usize> {
    (offset > 0).then(|| offset.saturating_sub(PAGE_SIZE))
}

/// Where the next page starts, when there is one.
pub fn next_offset(offset: usize, shown: usize, matched: usize) -> Option<usize> {
    let next = offset + shown;
    (shown > 0 && next < matched).then_some(next)
}

/// `n` with a comma between each group of three digits: "11,323".
pub fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// What a bulk (or single) "Delete source" will do, from the rows selected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeletePlan {
    /// The runs whose session files will be removed, in table order.
    pub run_ids: Vec<String>,
    /// Selected runs left out because no session file is listed for them.
    pub skipped: usize,
}

/// The runs a "Delete source" removes: of the `selected` ids, only those in the `shown` rows (a
/// row the page no longer holds is never deleted) that offer "Delete source". A selected row with
/// no session file listed is counted in `skipped`.
pub fn bulk_delete_plan(selected: &[String], shown: &[OutsideRun]) -> DeletePlan {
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

/// The runs a "Delete runs" removes: of the `selected` ids, only those in the `shown` rows that
/// the server says can be deleted (no process is working on them), in table order.
pub fn delete_runs_plan(selected: &[String], shown: &[OutsideRun]) -> Vec<String> {
    shown
        .iter()
        .filter(|run| selected.contains(&run.id) && run.can_delete_run)
        .map(|run| run.id.clone())
        .collect()
}

/// The confirmation before a "Delete source", for `count` runs: the one a single row shows, with
/// the count.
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

/// How many of the runs `run_ids` in the `shown` rows were started in a project that does not own
/// them here ([`OutsideRun::other_project`]).
pub fn other_project_count(run_ids: &[String], shown: &[OutsideRun]) -> usize {
    shown
        .iter()
        .filter(|run| run.other_project && run_ids.contains(&run.id))
        .count()
}

/// The sentence of a delete's confirmation, with the space before it, that says how many of its
/// `count` runs may be real runs of a project in another data folder. Empty when none is.
fn other_project_sentence(count: usize, other: usize) -> String {
    let who = match (count, other) {
        (_, 0) => return String::new(),
        (1, _) => "It was".to_string(),
        (_, 1) => "1 of them was".to_string(),
        (_, n) => format!("{} of them were", thousands(n)),
    };
    format!(
        " {who} started in a project and may belong to a project in another Camerata data folder."
    )
}

/// The confirmation before "Delete runs" for `count` selected runs, `other` of them started in a
/// project that does not own them here.
pub fn delete_runs_confirm_line(count: usize, other: usize) -> String {
    let warning = other_project_sentence(count, other);
    if count == 1 {
        return format!(
            "Camerata will delete this run from this machine: the saved run folder, with its \
             findings and reports, and the Claude Code session files listed for it.{warning} This \
             cannot be undone."
        );
    }
    format!(
        "Camerata will delete these {count} runs from this machine: each saved run folder, with \
         its findings and reports, and the Claude Code session files listed for it.{warning} This \
         cannot be undone."
    )
}

/// The confirmation before "Delete all matching": the count the server found and the filter, in
/// words, and how many of them (`other`) were started in a project that does not own them here. The
/// delete is refused if the count is no longer the same when it runs.
pub fn delete_all_confirm_line(matched: usize, other: usize, query: &OutsideQuery) -> String {
    let what = count_line(matched, query, matched);
    let what = what
        .rsplit_once(", ")
        .map_or(what.clone(), |(head, _)| head.to_string());
    let warning = other_project_sentence(matched, other);
    format!(
        "Camerata will delete every run this view matches ({what}) from this machine: each saved \
         run folder, with its findings and reports, and the Claude Code session files listed for \
         it.{warning} This cannot be undone."
    )
}

/// The line after a bulk "Delete source": how many runs were removed and the refusals (run id,
/// reason).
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
    push_refusals(&mut line, refused);
    line
}

/// The line after "Delete runs" or "Delete all matching": how many runs were deleted and the
/// refusals (run id, reason).
pub fn deleted_runs_line(deleted: usize, refused: &[(String, String)]) -> String {
    let mut line = match deleted {
        0 => "No run was deleted.".to_string(),
        1 => "1 run was deleted from this machine.".to_string(),
        n => format!("{} runs were deleted from this machine.", thousands(n)),
    };
    push_refusals(&mut line, refused);
    line
}

fn push_refusals(line: &mut String, refused: &[(String, String)]) {
    if refused.is_empty() {
        return;
    }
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

#[cfg(test)]
mod tests;
