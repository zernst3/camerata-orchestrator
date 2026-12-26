//! The "Saved inspections" screen's list of a project's inspections (#1189), as the server answers
//! it (`GET /api/projects/:id/inspection-history`).
//!
//! Each project lists its inspections, complete ones included, newest first. A row shows the
//! date, the state (complete, stopped, failed or running now), the repositories and the count of
//! major problems (a problem rated critical or high). The list follows the long-lists rule: a
//! count, a search, filters and pages.
//!
//! Pure: the wire shape, the query the screen sends and the words. No clock, no network.

use serde::Deserialize;

/// The screen's heading (the name the navigation map gives the sub-screen).
pub const HEADING: &str = "Saved inspections";

/// The sentence under the heading.
pub const LEDE: &str = "Every inspection of this project, newest first. Open one to read its \
    findings and export it again with the rules it ran.";

/// Placeholder of the search box.
pub const SEARCH_PLACEHOLDER: &str = "Search by repository, state or date";

/// What the list says when the project has no inspection yet.
pub const NONE_YET: &str = "No inspections yet. Each one you run is listed here.";

/// What the list says when the search and filters match nothing.
pub const NO_MATCH: &str = "No inspection matches. Clear the search or the filters.";

/// Where an inspection stands (the server's `HistoryState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryState {
    Complete,
    Stopped,
    Failed,
    Running,
}

impl HistoryState {
    /// Every state, in the order the filter offers them.
    pub const ALL: [HistoryState; 4] = [
        HistoryState::Complete,
        HistoryState::Stopped,
        HistoryState::Failed,
        HistoryState::Running,
    ];

    /// The word the query and the filter use.
    pub fn word(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Stopped => "stopped",
            Self::Failed => "failed",
            Self::Running => "running",
        }
    }

    /// The label a row and the filter show.
    pub fn label(self) -> &'static str {
        match self {
            Self::Complete => "Complete",
            Self::Stopped => "Stopped",
            Self::Failed => "Failed",
            Self::Running => "Running now",
        }
    }
}

/// One row of the list.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct HistoryRow {
    /// The id the screen opens it by.
    pub id: String,
    /// When it started (RFC 3339).
    #[serde(default)]
    pub started: String,
    pub state: HistoryState,
    #[serde(default)]
    pub repos: Vec<String>,
    /// How many major problems it found; `None` for a run that saved no findings.
    #[serde(default)]
    pub major_problems: Option<usize>,
    /// Whether the screen can open it.
    #[serde(default)]
    pub can_open: bool,
    /// Why it cannot be opened, in one sentence.
    #[serde(default)]
    pub why_not_open: Option<String>,
    /// Whether it is the project's latest inspection.
    #[serde(default)]
    pub latest: bool,
    /// Whether a client package was delivered from it.
    #[serde(default)]
    pub packaged: bool,
}

/// How many inspections stand in each state, over the whole list.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct StateCounts {
    #[serde(default)]
    pub complete: usize,
    #[serde(default)]
    pub stopped: usize,
    #[serde(default)]
    pub failed: usize,
    #[serde(default)]
    pub running: usize,
}

impl StateCounts {
    /// How many inspections are in `state`.
    pub fn of(&self, state: HistoryState) -> usize {
        match state {
            HistoryState::Complete => self.complete,
            HistoryState::Stopped => self.stopped,
            HistoryState::Failed => self.failed,
            HistoryState::Running => self.running,
        }
    }
}

/// One page of the list (the body of the route).
#[derive(Debug, Clone, PartialEq, Deserialize, Default)]
pub struct HistoryPage {
    #[serde(default)]
    pub project_id: String,
    /// Every inspection of the project, whatever the filters.
    #[serde(default)]
    pub total: usize,
    /// How many match the search and the filters.
    #[serde(default)]
    pub matching: usize,
    /// The page shown, from 1.
    #[serde(default = "one")]
    pub page: usize,
    #[serde(default)]
    pub per_page: usize,
    /// How many pages the matching rows make.
    #[serde(default = "one")]
    pub pages: usize,
    #[serde(default)]
    pub counts: StateCounts,
    /// Every repository an inspection covered, for the repository filter.
    #[serde(default)]
    pub repos: Vec<String>,
    #[serde(default)]
    pub rows: Vec<HistoryRow>,
}

fn one() -> usize {
    1
}

impl HistoryPage {
    /// The count line over the table: "3 inspections", or "1 of 3 inspections match" while a
    /// search or a filter narrows it.
    pub fn count_line(&self) -> String {
        let noun = |n: usize| if n == 1 { "inspection" } else { "inspections" };
        if self.matching == self.total {
            format!("{} {}", self.total, noun(self.total))
        } else {
            format!(
                "{} of {} {} match",
                self.matching,
                self.total,
                noun(self.total)
            )
        }
    }

    /// "Page 2 of 5".
    pub fn page_line(&self) -> String {
        format!("Page {} of {}", self.page, self.pages)
    }

    pub fn has_previous(&self) -> bool {
        self.page > 1
    }

    pub fn has_next(&self) -> bool {
        self.page < self.pages
    }

    /// The text the empty list shows, when it is empty.
    pub fn empty_text(&self) -> Option<&'static str> {
        if !self.rows.is_empty() {
            None
        } else if self.total == 0 {
            Some(NONE_YET)
        } else {
            Some(NO_MATCH)
        }
    }
}

impl HistoryRow {
    /// "2026-12-02 10:00 UTC" for an RFC 3339 time in UTC; any other text as it is.
    pub fn date_text(&self) -> String {
        match self.started.split_once('T') {
            Some((day, time)) if time.ends_with('Z') && time.len() >= 5 => {
                format!("{day} {} UTC", &time[..5])
            }
            _ => self.started.clone(),
        }
    }

    /// The repositories, one text: "acme/api and acme/web".
    pub fn repos_text(&self) -> String {
        match self.repos.as_slice() {
            [] => "no repositories".to_string(),
            [one] => one.clone(),
            [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
        }
    }

    /// The count of major problems as the table shows it; a dash when no findings were saved.
    pub fn major_text(&self) -> String {
        self.major_problems
            .map_or_else(|| "\u{2013}".to_string(), |n| n.to_string())
    }

    /// The heading over an open inspection: "Inspection of 2026-12-02 10:00 UTC".
    pub fn opened_title(&self) -> String {
        format!("Inspection of {}", self.date_text())
    }

    /// The label of the row's open button.
    pub fn open_label(&self) -> &'static str {
        "Open"
    }
}

/// What the screen asks the server for: the search, the filters and the page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HistoryQuery {
    pub q: String,
    pub state: Option<HistoryState>,
    pub repo: Option<String>,
    pub page: usize,
}

impl HistoryQuery {
    /// The query string of the request (without the `?`), values percent encoded.
    pub fn to_query_string(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if !self.q.trim().is_empty() {
            parts.push(format!("q={}", encode(self.q.trim())));
        }
        if let Some(state) = self.state {
            parts.push(format!("state={}", state.word()));
        }
        if let Some(repo) = self.repo.as_deref().filter(|r| !r.is_empty()) {
            parts.push(format!("repo={}", encode(repo)));
        }
        if self.page > 1 {
            parts.push(format!("page={}", self.page));
        }
        parts.join("&")
    }

    /// Whether a search or a filter narrows the list.
    pub fn narrows(&self) -> bool {
        !self.q.trim().is_empty() || self.state.is_some() || self.repo.is_some()
    }
}

/// Percent encode `text` for a query value.
fn encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(json: serde_json::Value) -> HistoryRow {
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn the_wire_body_reads_as_the_server_sends_it() {
        let page: HistoryPage = serde_json::from_value(serde_json::json!({
            "project_id": "p1", "total": 2, "matching": 2, "page": 1, "per_page": 20, "pages": 1,
            "counts": { "complete": 1, "stopped": 1, "failed": 0, "running": 0 },
            "repos": ["acme/api", "acme/web"],
            "rows": [
                { "id": "insp-a", "run_id": "run-a", "started": "2026-12-02T10:05:00Z",
                  "state": "complete", "repos": ["acme/api"], "major_problems": 3,
                  "can_open": true, "why_not_open": null, "latest": true, "packaged": false },
                { "id": "run-b", "run_id": "run-b", "started": "2026-12-01T09:00:00Z",
                  "state": "stopped", "repos": ["acme/api", "acme/web"], "major_problems": null,
                  "can_open": false, "why_not_open": "It saved no findings.", "latest": false,
                  "packaged": false }
            ]
        }))
        .unwrap();
        assert_eq!(page.rows.len(), 2);
        assert_eq!(page.rows[0].state, HistoryState::Complete);
        assert_eq!(page.rows[1].major_text(), "\u{2013}");
        assert_eq!(page.counts.of(HistoryState::Stopped), 1);
    }

    #[test]
    fn an_open_inspection_is_headed_by_its_date() {
        let r = row(serde_json::json!({
            "id": "insp-a", "run_id": null, "started": "2026-12-02T10:05:00Z",
            "state": "complete", "repos": [], "major_problems": 0,
            "can_open": true, "why_not_open": null, "latest": false, "packaged": false
        }));
        assert_eq!(r.opened_title(), "Inspection of 2026-12-02 10:05 UTC");
    }

    #[test]
    fn the_count_line_names_what_is_shown_and_the_whole() {
        let mut page = HistoryPage {
            total: 3,
            matching: 3,
            ..HistoryPage::default()
        };
        assert_eq!(page.count_line(), "3 inspections");
        page.matching = 1;
        assert_eq!(page.count_line(), "1 of 3 inspections match");
        page.total = 1;
        page.matching = 1;
        assert_eq!(page.count_line(), "1 inspection");
    }

    #[test]
    fn the_page_line_and_the_paging_buttons_follow_the_page() {
        let page = HistoryPage {
            page: 2,
            pages: 3,
            ..HistoryPage::default()
        };
        assert_eq!(page.page_line(), "Page 2 of 3");
        assert!(page.has_previous() && page.has_next());
        let last = HistoryPage {
            page: 3,
            pages: 3,
            ..HistoryPage::default()
        };
        assert!(last.has_previous() && !last.has_next());
        let only = HistoryPage {
            page: 1,
            pages: 1,
            ..HistoryPage::default()
        };
        assert!(!only.has_previous() && !only.has_next());
    }

    #[test]
    fn an_empty_list_says_why_it_is_empty() {
        let none = HistoryPage::default();
        assert_eq!(none.empty_text(), Some(NONE_YET));
        // The list stands on the Inspection screen, so it does not send a person there.
        assert!(!NONE_YET.contains("Inspection screen"), "{NONE_YET}");
        let filtered = HistoryPage {
            total: 4,
            matching: 0,
            ..HistoryPage::default()
        };
        assert_eq!(filtered.empty_text(), Some(NO_MATCH));
    }

    #[test]
    fn a_row_reads_in_plain_words() {
        let r = row(serde_json::json!({
            "id": "i", "started": "2026-12-02T10:05:00Z", "state": "failed",
            "repos": ["acme/api", "acme/web", "acme/docs"], "major_problems": 0
        }));
        assert_eq!(r.date_text(), "2026-12-02 10:05 UTC");
        assert_eq!(r.repos_text(), "acme/api, acme/web and acme/docs");
        assert_eq!(r.major_text(), "0");
        assert_eq!(r.state.label(), "Failed");
        assert!(!r.can_open);
        let odd = row(serde_json::json!({ "id": "i", "started": "last week", "state": "running" }));
        assert_eq!(odd.date_text(), "last week");
        assert_eq!(odd.repos_text(), "no repositories");
    }

    #[test]
    fn the_query_string_carries_only_what_narrows_the_list() {
        assert_eq!(HistoryQuery::default().to_query_string(), "");
        let q = HistoryQuery {
            q: " acme web ".to_string(),
            state: Some(HistoryState::Stopped),
            repo: Some("acme/web".to_string()),
            page: 3,
        };
        assert_eq!(
            q.to_query_string(),
            "q=acme%20web&state=stopped&repo=acme%2Fweb&page=3"
        );
        assert!(q.narrows());
        let paged = HistoryQuery {
            page: 2,
            ..HistoryQuery::default()
        };
        assert_eq!(paged.to_query_string(), "page=2");
        assert!(!paged.narrows());
    }

    #[test]
    fn no_text_uses_a_dash_that_is_not_an_em_dash() {
        for text in [HEADING, LEDE, SEARCH_PLACEHOLDER, NONE_YET, NO_MATCH] {
            assert!(!text.contains('\u{2014}'), "{text}");
        }
        assert!(!HistoryRow::major_text(&row(serde_json::json!({
            "id": "i", "state": "stopped"
        })))
        .contains('\u{2014}'));
    }
}
