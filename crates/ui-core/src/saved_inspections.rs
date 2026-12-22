//! The saved inspections of the open project, as the scan screen offers them.
//!
//! Every cockpit scan is saved as a run (see the server's run store). When the app is closed or
//! crashes in the middle of one, or a part failed, the run stays on disk. The scan screen lists
//! them (`GET /api/inspections`) and offers the newest unfinished one with "Run what remains":
//! "This inspection was interrupted" when its process is gone, "This inspection did not finish"
//! when it ended with a part left. Zach's rule: any interruption should cost minutes, never the
//! run.
//!
//! Pure: the wire shape, which saved inspection to offer, and the words. No clock, no network.

use serde::Deserialize;

pub use camerata_api_types::inspection_estimate::EstimateKind;

/// Where a saved inspection stands (the server's `InspectionStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SavedStatus {
    Complete,
    /// Ended with a failed part, a part that did not run, or a refused export.
    Incomplete,
    /// Its process is gone before it finished.
    Interrupted,
    /// A process works on it right now.
    Live,
}

/// One saved inspection (one row of `GET /api/inspections`).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SavedInspection {
    pub id: String,
    /// When it started (RFC 3339).
    #[serde(default)]
    pub started: String,
    #[serde(default)]
    pub repos: Vec<String>,
    pub status: SavedStatus,
    /// `cli` or `cockpit`: where it was started.
    #[serde(default)]
    pub origin: String,
    #[serde(default)]
    pub remaining_parts: usize,
    #[serde(default)]
    pub estimate_usd: f64,
    /// `estimate_usd` is the cost ([`EstimateKind::Known`]), the priced lower bound of the cost
    /// ([`EstimateKind::AtLeast`]), or not a figure at all ([`EstimateKind::NotKnown`], #1124).
    /// A missing kind reads as not known: the offer never shows a figure it cannot vouch for.
    #[serde(default)]
    pub estimate_kind: EstimateKind,
    /// Whether this screen can resume it: unfinished, started here and on this build.
    #[serde(default)]
    pub resumable_here: bool,
    #[serde(default)]
    pub reasons: Vec<String>,
    /// The first 12 characters of the commit of the build it was started on; `None` when the
    /// run recorded none.
    #[serde(default)]
    pub started_on_build: Option<String>,
    /// The folder the build it was started on was made in, when recorded.
    #[serde(default)]
    pub built_from: Option<String>,
    /// Started on another build than this one: "Run what remains" is refused here (the build
    /// that starts an inspection must finish it).
    #[serde(default)]
    pub other_build: bool,
    /// The server's refusal for [`Self::other_build`], in plain words, naming the folder when
    /// it is known.
    #[serde(default)]
    pub build_refusal: Option<String>,
    /// Whether "Delete source" is offered on this row (#889): no project owns the run and it kept
    /// a list of Claude Code sessions, whose prompts hold the client's source.
    #[serde(default)]
    pub can_delete_source: bool,
    /// Whether "Import into a project" is offered on this row (#906): a `camerata inspect` run no
    /// process works on that is not imported yet. The import into the open project refuses, with
    /// the reason, a run that is not complete.
    #[serde(default)]
    pub can_import: bool,
    /// The spend limit it was saved with, in US dollars (`None` for none): what **Start again on
    /// this build** fills its limit field with (#927).
    #[serde(default)]
    pub spend_limit_usd: Option<f64>,
}

/// The body of `GET /api/inspections`.
#[derive(Debug, Clone, PartialEq, Deserialize, Default)]
pub struct SavedInspections {
    /// The project the list is of: the one an import from this screen goes into. `None` when no
    /// project is open.
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub inspections: Vec<SavedInspection>,
    /// What the move of saved runs out of the cache folder did on this machine (issue 342).
    #[serde(default)]
    pub state_folder: StateFolder,
}

/// The move of saved runs from the cache folder an earlier version used into the app data folder
/// (issue 342), as the scan screen reports it: how many runs moved lately, and the runs left in
/// both folders because their contents differ (neither copy is touched; a person picks one).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Default)]
pub struct StateFolder {
    /// Saved runs moved in the last 7 days.
    #[serde(default)]
    pub runs_moved: usize,
    #[serde(default)]
    pub runs_in_both: Vec<RunInBoth>,
}

/// A saved run whose id is in both folders with different contents.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RunInBoth {
    pub run_id: String,
    /// The app data folder's copy, then the cache folder's.
    #[serde(default)]
    pub locations: Vec<String>,
}

impl StateFolder {
    /// The heading over the runs in both folders.
    pub const ATTENTION_HEADING: &'static str = "Saved runs that need attention";
    /// What to do about them, in plain words.
    pub const ATTENTION_TEXT: &'static str = "These saved runs are in two folders with different \
        contents, so neither copy was moved or changed. Keep the copy you want and delete the \
        other by hand.";

    /// Nothing to say.
    pub fn is_empty(&self) -> bool {
        self.runs_moved == 0 && self.runs_in_both.is_empty()
    }

    /// The one line about the move, when runs moved lately.
    pub fn moved_line(&self) -> Option<String> {
        match self.runs_moved {
            0 => None,
            1 => Some(
                "1 saved run was moved from the cache folder to the app data folder this week."
                    .to_string(),
            ),
            n => Some(format!(
                "{n} saved runs were moved from the cache folder to the app data folder this week."
            )),
        }
    }
}

impl RunInBoth {
    /// The run and both its locations, for the list.
    pub fn line(&self) -> String {
        format!("{} is in {}", self.run_id, self.locations.join(" and in "))
    }
}

/// What the scan screen shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Offer {
    /// The newest unfinished inspection this screen can resume.
    pub offered: Option<SavedInspection>,
    /// The others worth listing: older unfinished ones, ones another place must resume, and ones
    /// running now. Newest first. A complete inspection is never listed.
    pub others: Vec<SavedInspection>,
    /// Every saved run the screen offers "Delete source" on, newest first, whatever its status
    /// (#889). A run can be here and in `others`: that list is about finishing it, this one about
    /// removing the Claude Code session files it left.
    pub deletable: Vec<SavedInspection>,
    /// Every saved command line run the screen offers "Import into a project" on that is not in
    /// [`Self::deletable`] (a row there carries its own import), newest first (#906). A complete
    /// run is listed nowhere else, so without this it would have no row.
    pub importable: Vec<SavedInspection>,
}

impl Offer {
    /// The heading over [`Offer::importable`].
    pub const IMPORT_HEADING: &'static str = "Command line runs to import into this project";
}

impl SavedInspection {
    /// True for an inspection that is unfinished (interrupted or incomplete).
    pub fn is_unfinished(&self) -> bool {
        matches!(
            self.status,
            SavedStatus::Interrupted | SavedStatus::Incomplete
        )
    }

    /// The headline over the offer.
    pub fn headline(&self) -> &'static str {
        match self.status {
            SavedStatus::Interrupted => "This inspection was interrupted",
            SavedStatus::Incomplete => "This inspection did not finish",
            SavedStatus::Live => "This inspection is running",
            SavedStatus::Complete => "This inspection is complete",
        }
    }

    /// One plain sentence: when it started, on what, and what finishing it costs.
    pub fn summary(&self) -> String {
        let repos = if self.repos.is_empty() {
            "no repositories".to_string()
        } else {
            self.repos.join(", ")
        };
        let parts = self.remaining_parts;
        let noun = if parts == 1 { "part" } else { "parts" };
        if self.other_build {
            // Nothing of it carries over to this build: no cost of finishing it, no stored work.
            return format!(
                "Started {} on {repos}. {parts} {noun} remain.",
                self.started
            );
        }
        // A cost that is not known reads as not known, never as a dollar figure (#1124, #576).
        let cost = match self.estimate_kind {
            EstimateKind::Known => format!(
                "finishing it should cost about ${:.2} more",
                self.estimate_usd
            ),
            EstimateKind::AtLeast => format!(
                "finishing it should cost at least ${:.2} more",
                self.estimate_usd
            ),
            EstimateKind::NotKnown => "the cost of finishing it is not known".to_string(),
        };
        format!(
            "Started {} on {repos}. {parts} {noun} remain; {cost}. Work already paid for is not \
             sent again.",
            self.started
        )
    }

    /// The line a listed inspection gets.
    pub fn list_line(&self) -> String {
        let state = match self.status {
            SavedStatus::Interrupted => "interrupted",
            SavedStatus::Incomplete => "did not finish",
            SavedStatus::Live => "running now",
            SavedStatus::Complete => "complete",
        };
        let repos = self.repos.join(", ");
        if self.is_unfinished() {
            format!(
                "{} on {repos}: {state}, {} remaining",
                self.started, self.remaining_parts
            )
        } else {
            format!("{} on {repos}: {state}", self.started)
        }
    }

    /// "Started on build 1a2b3c4d5e6f", for every unfinished inspection whose build is recorded.
    pub fn started_on_line(&self) -> Option<String> {
        if !self.is_unfinished() {
            return None;
        }
        self.started_on_build
            .as_deref()
            .map(|build| format!("Started on build {build}"))
    }

    /// The refusal shown in place of "Run what remains" for an inspection another build started.
    pub fn other_build_refusal(&self) -> Option<String> {
        (self.is_unfinished() && self.other_build).then(|| {
            self.build_refusal.clone().unwrap_or_else(|| {
                "This inspection was started on another build and cannot be continued on this \
                 build. The build that starts an inspection must finish it."
                    .to_string()
            })
        })
    }

    /// What "Start again on this build"'s spend limit field holds when it opens (#927): the limit
    /// the inspection was saved with, in dollars ("25", "12.50"), or blank for none (blank is no
    /// limit, as on the scan screen).
    pub fn start_again_limit_text(&self) -> String {
        match self.spend_limit_usd {
            Some(usd) if usd.is_finite() && usd.fract() == 0.0 => format!("{usd:.0}"),
            Some(usd) if usd.is_finite() => format!("{usd:.2}"),
            _ => String::new(),
        }
    }

    /// Whether this screen offers "Start again on this build": an unfinished cockpit inspection
    /// another build started (the app holds the request it was started with).
    pub fn can_start_again_here(&self) -> bool {
        self.is_unfinished() && self.other_build && self.origin == "cockpit"
    }

    /// For an unfinished inspection another place must resume, where that is.
    pub fn resume_elsewhere(&self) -> Option<String> {
        (self.is_unfinished() && !self.resumable_here && !self.other_build).then(|| {
            format!(
                "Started from the command line: resume it with camerata inspect --resume {}",
                self.id
            )
        })
    }
}

/// Decide what to show for `all` (any order). The newest unfinished inspection this screen can
/// resume, or start again on this build when another build started it, is offered; every other
/// unfinished or running one is listed, newest first. A live inspection is never offered.
pub fn offer(mut all: Vec<SavedInspection>) -> Offer {
    all.sort_by(|a, b| b.started.cmp(&a.started).then_with(|| b.id.cmp(&a.id)));
    let deletable: Vec<SavedInspection> = all
        .iter()
        .filter(|r| r.can_delete_source && r.status != SavedStatus::Live)
        .cloned()
        .collect();
    let importable: Vec<SavedInspection> = all
        .iter()
        .filter(|r| r.can_import && r.status != SavedStatus::Live && !r.can_delete_source)
        .cloned()
        .collect();
    let offered_at = all
        .iter()
        .position(|r| r.is_unfinished() && (r.resumable_here || r.can_start_again_here()));
    let offered = offered_at.map(|i| all.remove(i));
    let others = all
        .into_iter()
        .filter(|r| r.is_unfinished() || r.status == SavedStatus::Live)
        .collect();
    Offer {
        offered,
        others,
        deletable,
        importable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, started: &str, status: SavedStatus) -> SavedInspection {
        SavedInspection {
            id: id.to_string(),
            started: started.to_string(),
            repos: vec!["acme/api".to_string()],
            status,
            origin: "cockpit".to_string(),
            remaining_parts: 3,
            estimate_usd: 0.5,
            estimate_kind: EstimateKind::Known,
            resumable_here: matches!(status, SavedStatus::Interrupted | SavedStatus::Incomplete),
            reasons: Vec::new(),
            started_on_build: Some("aaaaaaaaaaaa".to_string()),
            built_from: None,
            other_build: false,
            build_refusal: None,
            can_delete_source: false,
            can_import: false,
            spend_limit_usd: None,
        }
    }

    /// A cockpit row started on another build, as the server lists it.
    fn other_build_row(id: &str, started: &str) -> SavedInspection {
        SavedInspection {
            resumable_here: false,
            started_on_build: Some("1a2b3c4d5e6f".to_string()),
            built_from: Some("/Users/auditor/camerata-scan-acme".to_string()),
            other_build: true,
            build_refusal: Some(
                "This inspection was started on build 1a2b3c4d5e6f and cannot be continued on \
                 this build (aaaaaaaaaaaa). The build that starts an inspection must finish it."
                    .to_string(),
            ),
            ..row(id, started, SavedStatus::Interrupted)
        }
    }

    /// #889: a run no project owns that kept Claude Code sessions is offered "Delete source", even
    /// when it is complete (a complete run is otherwise never listed); a live one never is.
    #[test]
    fn a_run_with_sessions_to_delete_is_listed_for_delete_source_whatever_its_status() {
        let mut complete = row("done", "2026-10-28T10:00:00Z", SavedStatus::Complete);
        complete.can_delete_source = true;
        let mut live = row("live", "2026-10-29T10:00:00Z", SavedStatus::Live);
        live.can_delete_source = true;
        let plain = row("plain", "2026-10-30T10:00:00Z", SavedStatus::Complete);
        let offer = offer(vec![complete, live, plain]);
        let ids: Vec<&str> = offer.deletable.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["done"]);
        assert!(offer.others.iter().all(|r| r.id != "done"));
    }

    /// #906: a command line run not yet imported has a row with "Import into a project" whatever
    /// its status, even complete and with no Claude Code sessions (an API run); a live one never
    /// does, and a run with sessions carries its import in its "Delete source" row.
    #[test]
    fn a_run_to_import_is_listed_once_whatever_its_status() {
        let mut api = row("api", "2026-10-28T10:00:00Z", SavedStatus::Complete);
        api.can_import = true;
        let mut live = row("live", "2026-10-29T10:00:00Z", SavedStatus::Live);
        live.can_import = true;
        let mut sessions = row("sessions", "2026-10-30T10:00:00Z", SavedStatus::Complete);
        sessions.can_import = true;
        sessions.can_delete_source = true;
        let plain = row("plain", "2026-10-31T10:00:00Z", SavedStatus::Complete);
        let offer = offer(vec![api, live, sessions, plain]);
        let ids: Vec<&str> = offer.importable.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["api"]);
        let deletable: Vec<&str> = offer.deletable.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(deletable, ["sessions"]);
    }

    /// The list's project is read from the body; an older server's body has none.
    #[test]
    fn the_list_says_which_project_it_is_of() {
        let body: SavedInspections =
            serde_json::from_str(r#"{"project_id":"p1","inspections":[]}"#).unwrap();
        assert_eq!(body.project_id.as_deref(), Some("p1"));
        let body: SavedInspections = serde_json::from_str(r#"{"inspections":[]}"#).unwrap();
        assert_eq!(body.project_id, None);
    }

    #[test]
    fn every_unfinished_row_says_which_build_started_it() {
        let interrupted = row("a", "t", SavedStatus::Interrupted);
        assert_eq!(
            interrupted.started_on_line().as_deref(),
            Some("Started on build aaaaaaaaaaaa")
        );
        assert_eq!(row("b", "t", SavedStatus::Complete).started_on_line(), None);
        let mut unknown = row("c", "t", SavedStatus::Incomplete);
        unknown.started_on_build = None;
        assert_eq!(unknown.started_on_line(), None);
    }

    /// An inspection another build started is still the one offered (it is the newest unfinished
    /// one), but to start again on this build, never to run what remains; it does not claim the
    /// work already paid for carries over, and it is not sent to the command line.
    #[test]
    fn an_inspection_another_build_started_is_offered_to_start_again_only() {
        let offer = offer(vec![
            row("old", "2026-10-27T10:00:00Z", SavedStatus::Incomplete),
            other_build_row("new", "2026-10-29T10:00:00Z"),
        ]);
        let offered = offer.offered.expect("the newest unfinished one is offered");
        assert_eq!(offered.id, "new");
        assert!(offered.can_start_again_here());
        assert!(!offered.resumable_here);
        assert!(
            !offered.summary().contains("not sent again"),
            "{}",
            offered.summary()
        );
        assert_eq!(offered.resume_elsewhere(), None);
        assert_eq!(offer.others.len(), 1);
        assert!(!offer.others[0].can_start_again_here());

        // One the command line started on another build: listed, and neither resumed nor
        // started again here.
        let mut cli = other_build_row("cli-1", "2026-10-29T10:00:00Z");
        cli.origin = "cli".to_string();
        assert!(!cli.can_start_again_here());
        let offer = super::offer(vec![cli]);
        assert!(offer.offered.is_none());
    }

    #[test]
    fn the_build_fields_parse_and_default_when_absent() {
        let parsed: SavedInspection = serde_json::from_value(serde_json::json!({
            "id": "r1", "status": "interrupted", "origin": "cockpit",
            "started_on_build": "1a2b3c4d5e6f", "built_from": "/Users/auditor/camerata-scan-acme",
            "other_build": true, "resumable_here": false,
            "build_refusal": "This inspection was started on build 1a2b3c4d5e6f"
        }))
        .unwrap();
        assert!(parsed.other_build);
        assert_eq!(parsed.started_on_build.as_deref(), Some("1a2b3c4d5e6f"));
        assert_eq!(
            parsed.built_from.as_deref(),
            Some("/Users/auditor/camerata-scan-acme")
        );
        let old: SavedInspection = serde_json::from_value(serde_json::json!({
            "id": "r1", "status": "interrupted"
        }))
        .unwrap();
        assert!(!old.other_build);
        assert_eq!(old.started_on_build, None);
        assert_eq!(old.build_refusal, None);
    }

    #[test]
    fn the_newest_unfinished_inspection_is_offered_and_the_others_are_listed() {
        let offer = offer(vec![
            row("a", "2026-10-27T10:00:00Z", SavedStatus::Incomplete),
            row("c", "2026-10-29T10:00:00Z", SavedStatus::Interrupted),
            row("b", "2026-10-28T10:00:00Z", SavedStatus::Complete),
            row("d", "2026-10-28T12:00:00Z", SavedStatus::Interrupted),
        ]);
        assert_eq!(offer.offered.as_ref().map(|r| r.id.as_str()), Some("c"));
        let listed: Vec<&str> = offer.others.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(listed, vec!["d", "a"], "newest first, no complete one");
    }

    #[test]
    fn a_running_inspection_is_listed_and_never_offered() {
        let offer = offer(vec![
            row("live", "2026-10-29T10:00:00Z", SavedStatus::Live),
            row("old", "2026-10-28T10:00:00Z", SavedStatus::Interrupted),
        ]);
        assert_eq!(offer.offered.as_ref().map(|r| r.id.as_str()), Some("old"));
        assert_eq!(offer.others.len(), 1);
        assert_eq!(offer.others[0].id, "live");
        assert!(offer.others[0].list_line().contains("running now"));

        let only_live = super::offer(vec![row("live", "2026-10-29T10:00:00Z", SavedStatus::Live)]);
        assert!(only_live.offered.is_none());
    }

    #[test]
    fn an_inspection_another_place_must_resume_is_listed_with_where() {
        let mut cli = row("cli-1", "2026-10-29T10:00:00Z", SavedStatus::Interrupted);
        cli.origin = "cli".to_string();
        cli.resumable_here = false;
        let offer = offer(vec![cli]);
        assert!(offer.offered.is_none(), "this screen cannot resume it");
        let line = offer.others[0].resume_elsewhere().expect("says where");
        assert!(line.contains("camerata inspect --resume cli-1"), "{line}");
    }

    #[test]
    fn nothing_saved_or_everything_complete_offers_nothing() {
        assert_eq!(offer(Vec::new()), Offer::default());
        let done = offer(vec![row(
            "x",
            "2026-10-29T10:00:00Z",
            SavedStatus::Complete,
        )]);
        assert_eq!(done, Offer::default());
    }

    #[test]
    fn the_words_say_interrupted_or_did_not_finish() {
        let interrupted = row("a", "t", SavedStatus::Interrupted);
        let incomplete = row("b", "t", SavedStatus::Incomplete);
        assert_eq!(interrupted.headline(), "This inspection was interrupted");
        assert_eq!(incomplete.headline(), "This inspection did not finish");
        let summary = interrupted.summary();
        assert!(summary.contains("3 parts remain"), "{summary}");
        assert!(summary.contains("$0.50"), "{summary}");
        assert!(!summary.contains('\u{2014}'), "{summary}");
        let mut one = interrupted;
        one.remaining_parts = 1;
        assert!(one.summary().contains("1 part remain"), "{}", one.summary());
    }

    /// #1124: a cost that is not known reads as not known. The server sends `estimate_usd: 0.0`
    /// for an unpriced run, with `estimate_kind` "not_known"; the offer must not turn that 0 into
    /// "$0.00".
    #[test]
    fn an_unknown_cost_reads_as_not_known_never_as_a_dollar_figure() {
        let body = serde_json::json!({
            "inspections": [{
                "id": "r1",
                "started": "2026-10-29T10:00:00Z",
                "repos": ["acme/one"],
                "status": "interrupted",
                "origin": "cockpit",
                "remaining_parts": 4,
                "estimate_usd": 0.0,
                "estimate_kind": "not_known",
                "resumable_here": true,
                "reasons": []
            }]
        });
        let parsed: SavedInspections = serde_json::from_value(body).unwrap();
        let summary = parsed.inspections[0].summary();
        assert!(!summary.contains("$0.00"), "{summary}");
        assert!(!summary.contains('$'), "{summary}");
        assert_eq!(
            summary,
            "Started 2026-10-29T10:00:00Z on acme/one. 4 parts remain; the cost of finishing it \
             is not known. Work already paid for is not sent again."
        );
    }

    /// The twin of the test above: a cost that really is zero still reads as $0.00.
    #[test]
    fn a_real_zero_cost_still_reads_as_zero_dollars() {
        let body = serde_json::json!({
            "inspections": [{
                "id": "r1",
                "started": "2026-10-29T10:00:00Z",
                "repos": ["acme/one"],
                "status": "interrupted",
                "origin": "cockpit",
                "remaining_parts": 4,
                "estimate_usd": 0.0,
                "estimate_kind": "known",
                "resumable_here": true,
                "reasons": []
            }]
        });
        let parsed: SavedInspections = serde_json::from_value(body).unwrap();
        let summary = parsed.inspections[0].summary();
        assert!(
            summary.contains("should cost about $0.00 more"),
            "{summary}"
        );
    }

    /// #1124, the owner's ruling: a partly known cost reads "at least", as the resume plan does,
    /// and the figure is the priced lower bound.
    #[test]
    fn a_partly_known_cost_reads_at_least_as_the_resume_plan_does() {
        let body = serde_json::json!({
            "inspections": [{
                "id": "r1",
                "started": "2026-10-29T10:00:00Z",
                "repos": ["acme/one"],
                "status": "interrupted",
                "origin": "cockpit",
                "remaining_parts": 4,
                "estimate_usd": 2.5,
                "estimate_kind": "at_least",
                "resumable_here": true,
                "reasons": []
            }]
        });
        let parsed: SavedInspections = serde_json::from_value(body).unwrap();
        assert_eq!(
            parsed.inspections[0].summary(),
            "Started 2026-10-29T10:00:00Z on acme/one. 4 parts remain; finishing it should cost at \
             least $2.50 more. Work already paid for is not sent again."
        );
    }

    /// #1124, fail closed: a listing with no `estimate_kind` (an older server) reads as not known,
    /// never as the $0.00 it carries.
    #[test]
    fn a_listing_with_no_estimate_kind_reads_as_not_known() {
        let body = serde_json::json!({
            "inspections": [{
                "id": "r1",
                "started": "2026-10-29T10:00:00Z",
                "repos": ["acme/one"],
                "status": "interrupted",
                "origin": "cockpit",
                "remaining_parts": 4,
                "estimate_usd": 0.0,
                "resumable_here": true,
                "reasons": []
            }]
        });
        let parsed: SavedInspections = serde_json::from_value(body).unwrap();
        let summary = parsed.inspections[0].summary();
        assert!(
            summary.contains("the cost of finishing it is not known"),
            "{summary}"
        );
        assert!(!summary.contains('$'), "{summary}");
    }

    /// #1124, fail closed: a kind this build does not know reads as not known.
    #[test]
    fn an_unrecognized_estimate_kind_reads_as_not_known() {
        let body = serde_json::json!({
            "inspections": [{
                "id": "r1",
                "started": "2026-10-29T10:00:00Z",
                "repos": ["acme/one"],
                "status": "interrupted",
                "origin": "cockpit",
                "remaining_parts": 4,
                "estimate_usd": 0.0,
                "estimate_kind": "probably",
                "resumable_here": true,
                "reasons": []
            }]
        });
        let parsed: SavedInspections = serde_json::from_value(body).unwrap();
        let summary = parsed.inspections[0].summary();
        assert!(
            summary.contains("the cost of finishing it is not known"),
            "{summary}"
        );
        assert!(!summary.contains('$'), "{summary}");
    }

    #[test]
    fn the_wire_body_parses_as_the_server_sends_it() {
        let body = serde_json::json!({
            "project_id": "p1",
            "inspections": [{
                "id": "20261029T161803Z-9c402a",
                "started": "2026-10-29T16:18:03Z",
                "repos": ["acme/one"],
                "status": "interrupted",
                "origin": "cockpit",
                "remaining_parts": 7,
                "estimate_usd": 0.12,
                "resumable_here": true,
                "reasons": []
            }]
        });
        let parsed: SavedInspections = serde_json::from_value(body).unwrap();
        assert_eq!(parsed.inspections.len(), 1);
        assert_eq!(parsed.inspections[0].status, SavedStatus::Interrupted);
        assert!(parsed.inspections[0].resumable_here);
    }

    /// Issue 342: the move's notice and the runs in both folders come with the list; a server
    /// that sends neither reads as nothing to say.
    #[test]
    fn the_state_folder_notice_parses_and_reads_in_plain_words() {
        let body = serde_json::json!({
            "inspections": [],
            "state_folder": {
                "runs_moved": 3,
                "runs_in_both": [{
                    "run_id": "r-1",
                    "locations": [
                        "/Users/auditor/Library/Application Support/camerata/runs/r-1",
                        "/Users/auditor/Library/Caches/camerata/runs/r-1"
                    ]
                }]
            }
        });
        let parsed: SavedInspections = serde_json::from_value(body).unwrap();
        let folder = &parsed.state_folder;
        assert_eq!(
            folder.moved_line().unwrap(),
            "3 saved runs were moved from the cache folder to the app data folder this week."
        );
        assert_eq!(
            folder.runs_in_both[0].line(),
            "r-1 is in /Users/auditor/Library/Application Support/camerata/runs/r-1 and in \
             /Users/auditor/Library/Caches/camerata/runs/r-1"
        );
        let empty: SavedInspections =
            serde_json::from_value(serde_json::json!({ "inspections": [] })).unwrap();
        assert!(empty.state_folder.is_empty());
        assert_eq!(empty.state_folder.moved_line(), None);
    }

    /// #927: "Start again on this build"'s limit field opens on the saved limit, in dollars, and
    /// blank (no limit) when there was none or the saved figure is not a number.
    #[test]
    fn the_start_again_field_opens_on_the_saved_limit() {
        let with = |usd: Option<f64>| SavedInspection {
            spend_limit_usd: usd,
            ..row("r1", "2026-10-29T10:00:00Z", SavedStatus::Incomplete)
        };
        assert_eq!(with(Some(25.0)).start_again_limit_text(), "25");
        assert_eq!(with(Some(12.5)).start_again_limit_text(), "12.50");
        assert_eq!(with(Some(0.333)).start_again_limit_text(), "0.33");
        assert_eq!(with(None).start_again_limit_text(), "");
        assert_eq!(with(Some(f64::NAN)).start_again_limit_text(), "");
        assert_eq!(with(Some(f64::INFINITY)).start_again_limit_text(), "");
        // The saved figure arrives as the list's `spend_limit_usd`; an older server omits it.
        let row_json = |limit: Option<serde_json::Value>| {
            let mut v = serde_json::json!({
                "id": "r1", "started": "2026-10-29T10:00:00Z", "repos": ["acme/api"],
                "status": "incomplete", "origin": "cockpit", "remaining_parts": 3,
                "estimate_usd": 0.5, "resumable_here": true, "reasons": [],
                "started_on_build": "aaaaaaaaaaaa", "built_from": null, "other_build": true,
                "build_refusal": null
            });
            if let Some(limit) = limit {
                v["spend_limit_usd"] = limit;
            }
            serde_json::from_value::<SavedInspection>(v).unwrap()
        };
        assert_eq!(
            row_json(Some(serde_json::json!(5.0))).start_again_limit_text(),
            "5"
        );
        assert_eq!(row_json(None).spend_limit_usd, None);
    }
}
