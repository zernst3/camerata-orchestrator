//! The saved runs that sit outside every project (#906, #997), as the Projects home lists them
//! (`GET /api/inspections/outside`).
//!
//! A run of `camerata inspect` over folders no project holds, or a pass of `camerata
//! repeatability`, has no row under any project. The Projects home lists each one with when it
//! started, its repositories, its backend and whether its Claude Code session files remain, and
//! offers "Delete source" (the run's own) and "Import into a project".
//!
//! Pure: the wire shape and the words. No clock, no network. The sentence about the session files
//! is the server's, so the app and `camerata run outside` say the same thing.

use serde::Deserialize;

use crate::saved_inspections::SavedStatus;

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
    /// `cli` (`camerata inspect`), `repeatability` or `cockpit` (the app). Empty when the run's
    /// record could not be read.
    #[serde(default)]
    pub origin: String,
    /// `None` when the run's record could not be read.
    #[serde(default)]
    pub status: Option<SavedStatus>,
    /// Why the run is listed here, in one plain sentence, when there is more to say (#997).
    #[serde(default)]
    pub note: Option<String>,
    /// Whether its Claude Code session files remain, in one sentence.
    #[serde(default)]
    pub session_files_line: String,
    /// Whether "Delete source" is offered: it keeps a list of sessions and is not running.
    #[serde(default)]
    pub can_delete_source: bool,
    /// Whether "Import into a project" is offered: a `camerata inspect` run that is not running.
    #[serde(default)]
    pub can_import: bool,
}

/// The body of `GET /api/inspections/outside`.
#[derive(Debug, Clone, PartialEq, Deserialize, Default)]
pub struct OutsideRuns {
    #[serde(default)]
    pub runs: Vec<OutsideRun>,
}

/// The heading over the list.
pub const HEADING: &str = "Runs outside every project";

/// What the list is, under the heading.
pub const LEDE: &str = "No project lists these runs: they were made on the command line over \
    folders no project holds, or in the app before runs recorded their project and no single \
    project now holds their repositories. Delete source removes the Claude Code session files a \
    run left on this machine. A finished command line run is imported into a project whose \
    repositories are exactly the run's: Import into a project says which repositories that is when \
    no project holds them. Create that project, open it and import the run from its row on the \
    Inspection screen.";

/// What "Import into a project" does on a project's Inspection screen, before it is confirmed.
pub const INTO_THIS_PROJECT: &str = "Camerata will import this run's findings into this project \
    for review. The run's saved files stay as they are.";

/// The project choice that lets the import find the project itself.
pub const MATCHING_PROJECT: &str = "The project whose repositories are the run's";

impl OutsideRun {
    /// "2026-12-01T10:00:00Z on acme/widget: complete. Claude Code subscription, command line."
    /// A run whose record could not be read: "Run run-1." (its note says why).
    pub fn line(&self) -> String {
        let Some(status) = self.status else {
            return format!("Run {}.", self.id);
        };
        let state = match status {
            SavedStatus::Interrupted => "interrupted",
            SavedStatus::Incomplete => "did not finish",
            SavedStatus::Live => "running now",
            SavedStatus::Complete => "complete",
        };
        let origin = match self.origin.as_str() {
            "repeatability" => "repeatability command",
            "rule_proof" => "prove-rule command",
            "cockpit" => "app",
            _ => "command line",
        };
        format!(
            "{} on {}: {state}. {}, {origin}.",
            self.started,
            plain_list(&self.repos),
            self.backend_label
        )
    }
}

/// `a and b`, `a, b and c`: a plain list with no serial comma.
fn plain_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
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
        assert_eq!(
            row.line(),
            "2026-12-01T10:00:00Z on acme/widget: complete. Claude Code subscription, command line."
        );
    }

    #[test]
    fn a_repeatability_pass_over_two_repositories_reads_plainly() {
        let row = run(serde_json::json!({
            "id": "run-2", "started": "2026-12-02T08:00:00Z",
            "repos": ["acme/one", "acme/two", "acme/three"], "backend_label": "API",
            "origin": "repeatability", "status": "incomplete"
        }));
        assert_eq!(
            row.line(),
            "2026-12-02T08:00:00Z on acme/one, acme/two and acme/three: did not finish. API, \
             repeatability command."
        );
        assert!(!row.can_delete_source && !row.can_import);
        let row = run(serde_json::json!({
            "id": "run-4", "started": "2026-12-02T08:00:00Z", "repos": ["acme/one"],
            "backend_label": "Claude Code subscription", "origin": "rule_proof",
            "status": "complete"
        }));
        assert!(
            row.line().ends_with(", prove-rule command."),
            "{}",
            row.line()
        );
    }

    #[test]
    fn a_run_whose_record_cannot_be_read_reads_by_its_id_with_its_note() {
        let row = run(serde_json::json!({
            "id": "run-3",
            "session_files_line": "No Claude Code session file is left of the 1 session listed.",
            "note": "The run record could not be read.",
            "can_delete_source": true
        }));
        assert_eq!(row.line(), "Run run-3.");
        assert_eq!(
            row.note.as_deref(),
            Some("The run record could not be read.")
        );
        assert!(row.can_delete_source && !row.can_import);
    }

    /// #997 item 2: app runs are listed here too, so the heading names no origin.
    #[test]
    fn the_heading_reads_runs_outside_every_project() {
        assert_eq!(HEADING, "Runs outside every project");
    }

    #[test]
    fn an_app_run_reads_as_made_in_the_app_with_its_note() {
        let row = run(serde_json::json!({
            "id": "run-4", "started": "2026-12-03T08:00:00Z", "repos": ["acme/app"],
            "backend_label": "Claude Code subscription", "origin": "cockpit",
            "status": "complete", "note": "No single project holds this run's repositories.",
            "can_delete_source": true
        }));
        assert_eq!(
            row.line(),
            "2026-12-03T08:00:00Z on acme/app: complete. Claude Code subscription, app."
        );
        assert!(row.can_delete_source && !row.can_import);
    }

    #[test]
    fn the_words_have_no_dashes() {
        for text in [HEADING, LEDE, MATCHING_PROJECT] {
            assert!(
                !text.contains('\u{2014}') && !text.contains('\u{2013}'),
                "{text}"
            );
        }
    }
}
