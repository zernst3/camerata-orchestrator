//! The saved runs that sit outside every project (#906, #1135, #1557), as the Projects home lists
//! them (`GET /api/inspections/outside`).
//!
//! A run no project owns (it records no project and no project imported it) has no row under any
//! project: a run of `camerata inspect`, a pass of `camerata repeatability`, or an app run saved
//! without a project (the leftovers of test runs among them). The Projects home lists them in one
//! table, one page at a time: when each started, its repositories, its status, its backend and its
//! session files, with "Delete source" (the run's own), "Import into a project" and the selection
//! for "Delete runs" on each row. [`view`] holds the table's query, count, pages and deletes.
//!
//! Pure: the wire shape and the words. No clock, no network. The sentence about the session files
//! is the server's, so the app and `camerata run outside` say the same thing.

use serde::Deserialize;

pub mod view;

/// Where a listed run stands. The first four are the saved run's own state; `Unreadable` is a run
/// folder whose record (`run.json`) cannot be read but that keeps a list of Claude Code sessions
/// (#997): it is listed so its sessions can be found and deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutsideStatus {
    Complete,
    /// Ended with a failed part, a part that did not run, or a refused export.
    Incomplete,
    /// Its process is gone before it finished.
    Interrupted,
    /// A process works on it right now.
    Live,
    /// The run record cannot be read.
    Unreadable,
}

impl OutsideStatus {
    /// Every status, in the order the status filter lists them.
    pub const ALL: [OutsideStatus; 5] = [
        Self::Complete,
        Self::Incomplete,
        Self::Interrupted,
        Self::Live,
        Self::Unreadable,
    ];

    /// The status as the server names it in a query (`status=incomplete`).
    pub fn key(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Incomplete => "incomplete",
            Self::Interrupted => "interrupted",
            Self::Live => "live",
            Self::Unreadable => "unreadable",
        }
    }

    /// The status in plain words, as the table's cell and the filter show it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Incomplete => "did not finish",
            Self::Interrupted => "interrupted",
            Self::Live => "running now",
            Self::Unreadable => "unreadable",
        }
    }
}

/// The note on a run whose record cannot be read (#997).
pub const UNREADABLE_NOTE: &str = "run record could not be read";

/// Whether a run's Claude Code session files remain (the server's `SessionFiles`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Default)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SessionFiles {
    /// The run lists no session.
    #[default]
    None,
    /// The run's list names `listed` sessions; `left` still have a file (`None`: no Claude Code
    /// folder to look in).
    Listed {
        listed: usize,
        #[serde(default)]
        left: Option<usize>,
    },
    /// The list exists and cannot be read.
    Unreadable {
        #[serde(default)]
        why: String,
    },
}

/// One run (one row of `GET /api/inspections/outside`).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct OutsideRun {
    pub id: String,
    /// When it started (RFC 3339).
    #[serde(default)]
    pub started: String,
    #[serde(default)]
    pub repos: Vec<String>,
    /// The backend in plain words ("Claude Code subscription", "API").
    #[serde(default)]
    pub backend_label: String,
    /// `cli` (`camerata inspect`), `repeatability`, or `cockpit` (an app run saved without a
    /// project).
    #[serde(default)]
    pub origin: String,
    pub status: OutsideStatus,
    /// Whether its Claude Code session files remain, as numbers.
    #[serde(default)]
    pub session_files: SessionFiles,
    /// Whether its Claude Code session files remain, in one sentence.
    #[serde(default)]
    pub session_files_line: String,
    /// Whether "Delete source" is offered: it keeps a list of sessions and is not running.
    #[serde(default)]
    pub can_delete_source: bool,
    /// Whether "Import into a project" is offered: a `camerata inspect` run that is not running.
    #[serde(default)]
    pub can_import: bool,
    /// Whether "Delete runs" may take it (the server's flag): no process is working on it.
    #[serde(default)]
    pub can_delete_run: bool,
    /// Whether the run was started in a project that does not own it in this data folder (the
    /// server's flag): it may be a real run of a project in another one.
    #[serde(default)]
    pub other_project: bool,
}

/// The body of `GET /api/inspections/outside`: one page of the runs the query matches, newest
/// first, with the counts the table shows.
#[derive(Debug, Clone, PartialEq, Deserialize, Default)]
pub struct OutsideRuns {
    /// The page.
    #[serde(default)]
    pub runs: Vec<OutsideRun>,
    /// Every run outside every project.
    #[serde(default)]
    pub total: usize,
    /// The runs the query matches (the page is part of them).
    #[serde(default)]
    pub matched: usize,
    /// How many of the matches were started in a project that does not own them here
    /// ([`OutsideRun::other_project`]).
    #[serde(default)]
    pub matched_other_project: usize,
    /// Where the page starts among the matches.
    #[serde(default)]
    pub offset: usize,
    /// Every backend among all the runs, in plain words, for the backend filter.
    #[serde(default)]
    pub backends: Vec<String>,
}

/// The heading over the list.
pub const HEADING: &str = "Runs outside every project";

/// What the list is, under the heading: two short sentences.
pub const LEDE: &str = "Saved runs no project in this data folder owns, from the command \
    line or the app. Import a complete command line run into a project with the same repositories.";

/// The warning under it when a run the table matches was started in a project that is not here.
pub const OTHER_PROJECT_WARNING: &str =
    "A run started in a project that is not here may belong to \
    a project in another Camerata data folder. Deleting it here deletes it there too.";

/// What "Import into a project" does on a project's Inspection screen, before it is confirmed.
pub const INTO_THIS_PROJECT: &str = "Camerata will import this run's findings into this project \
    for review. The run's saved files stay as they are.";

/// The project choice that lets the import find the project itself.
pub const MATCHING_PROJECT: &str = "The project whose repositories are the run's";

impl OutsideRun {
    /// The repositories cell: the names joined with a comma, or the note when the record could
    /// not be read (it names no repository).
    pub fn repos_cell(&self) -> String {
        if self.status == OutsideStatus::Unreadable && self.repos.is_empty() {
            return UNREADABLE_NOTE.to_string();
        }
        self.repos.join(", ")
    }

    /// How many session files remain on this machine: the count the "Session files" column shows
    /// and sorts on. `None` when it is not known (the list cannot be read, or there is no Claude
    /// Code folder to look in).
    pub fn session_files_count(&self) -> Option<usize> {
        match &self.session_files {
            SessionFiles::None => Some(0),
            SessionFiles::Listed { left, .. } => *left,
            SessionFiles::Unreadable { .. } => None,
        }
    }

    /// The "Project" cell: empty for a run that records no project, else where its project may be.
    pub fn project_cell(&self) -> &'static str {
        if self.other_project {
            "may be in another data folder"
        } else {
            ""
        }
    }

    /// The origin in plain words.
    pub fn origin_label(&self) -> &'static str {
        match self.origin.as_str() {
            "repeatability" => "repeatability command",
            "cockpit" => "app",
            _ => "command line",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(json: serde_json::Value) -> OutsideRun {
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn the_wire_shape_reads_the_servers_row() {
        let body: OutsideRuns = serde_json::from_value(serde_json::json!({ "runs": [{
            "id": "run-1", "started": "2026-12-01T10:00:00Z", "repos": ["acme/widget"],
            "backend": "cli", "backend_label": "Claude Code subscription", "origin": "cli",
            "status": "complete",
            "session_files": { "state": "listed", "listed": 2, "left": 2 },
            "session_files_line": "Claude Code session files remain on this machine: 2 of the 2 sessions listed.",
            "can_delete_source": true, "can_import": true
        }]}))
        .unwrap();
        assert_eq!(body.runs.len(), 1);
        let row = &body.runs[0];
        assert!(row.can_delete_source && row.can_import);
        assert_eq!(row.status, OutsideStatus::Complete);
        assert_eq!(row.repos_cell(), "acme/widget");
        assert_eq!(row.origin_label(), "command line");
    }

    #[test]
    fn a_repeatability_pass_over_three_repositories_reads_plainly() {
        let row = run(serde_json::json!({
            "id": "run-2", "started": "2026-12-02T08:00:00Z",
            "repos": ["acme/one", "acme/two", "acme/three"], "backend_label": "API",
            "origin": "repeatability", "status": "incomplete"
        }));
        assert_eq!(row.repos_cell(), "acme/one, acme/two, acme/three");
        assert_eq!(row.origin_label(), "repeatability command");
        assert_eq!(row.status.label(), "did not finish");
        assert!(!row.can_delete_source && !row.can_import);
    }

    /// #997 item 1: a run whose record cannot be read has no repositories, no backend and no
    /// start; the row says why, in its own words.
    #[test]
    fn an_unreadable_run_reads_with_the_note_and_no_repositories() {
        let row = run(serde_json::json!({
            "id": "run-3", "status": "unreadable",
            "session_files_line": "Claude Code session files remain on this machine: 1 of the 1 session listed.",
            "can_delete_source": true
        }));
        assert_eq!(row.status, OutsideStatus::Unreadable);
        assert_eq!(row.status.label(), "unreadable");
        assert_eq!(row.repos_cell(), "run record could not be read");
        assert!(row.can_delete_source && !row.can_import);
    }

    #[test]
    fn every_status_has_its_own_label() {
        let labels: std::collections::BTreeSet<_> =
            OutsideStatus::ALL.iter().map(|s| s.label()).collect();
        assert_eq!(labels.len(), OutsideStatus::ALL.len());
    }

    /// #1135: the intro is two short sentences.
    #[test]
    fn the_intro_is_two_short_sentences() {
        let sentences: Vec<&str> = LEDE
            .split_inclusive('.')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        assert_eq!(sentences.len(), 2, "{LEDE}");
        for sentence in sentences {
            assert!(sentence.split_whitespace().count() <= 16, "{sentence}");
        }
    }

    #[test]
    fn the_words_have_no_dashes() {
        for text in [
            HEADING,
            LEDE,
            OTHER_PROJECT_WARNING,
            MATCHING_PROJECT,
            INTO_THIS_PROJECT,
            UNREADABLE_NOTE,
        ] {
            assert!(
                !text.contains('\u{2014}') && !text.contains('\u{2013}'),
                "{text}"
            );
        }
    }
}
