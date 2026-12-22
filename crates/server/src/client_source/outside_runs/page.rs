//! One page of the runs outside every project, by status, backend and search (#1135, #1557).

use super::*;

/// Which runs outside every project a view shows (#1135, #1557): one status (or every status), one
/// backend (or every backend) and a search on the repository names. The app's table and "Delete
/// all matching" send it; the server applies it, so the app never holds more than one page.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutsideFilter {
    /// A status key (`complete`, `incomplete`, `interrupted`, `live`, `unreadable`) or `all`;
    /// absent is `all`.
    #[serde(default)]
    pub status: Option<String>,
    /// The backend in plain words, as a row's `backend_label` says it; absent is every backend.
    #[serde(default)]
    pub backend: Option<String>,
    /// Text a repository name must contain, ignoring case and the spaces around it.
    #[serde(default)]
    pub q: Option<String>,
}

impl OutsideStatus {
    /// The status as a query names it.
    pub fn key(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Incomplete => "incomplete",
            Self::Interrupted => "interrupted",
            Self::Live => "live",
            Self::Unreadable => "unreadable",
        }
    }
}

impl OutsideFilter {
    /// The one status the filter keeps, `None` for every status. A status it does not know is
    /// refused with the reason, never read as every status: "Delete all matching" must never
    /// widen to every run because of a misspelt word.
    pub fn status(&self) -> Result<Option<OutsideStatus>, String> {
        let Some(key) = self.status.as_deref().map(str::trim) else {
            return Ok(None);
        };
        if key.is_empty() || key == "all" {
            return Ok(None);
        }
        [
            OutsideStatus::Complete,
            OutsideStatus::Incomplete,
            OutsideStatus::Interrupted,
            OutsideStatus::Live,
            OutsideStatus::Unreadable,
        ]
        .into_iter()
        .find(|s| s.key() == key)
        .map(Some)
        .ok_or_else(|| {
            format!(
                "The status {key:?} is not one of complete, incomplete, interrupted, live, \
                 unreadable or all."
            )
        })
    }

    /// The rows of `rows` the filter keeps, in their order. Refused as [`Self::status`] is.
    pub fn apply<'a, T>(
        &self,
        rows: &'a [(OutsideRun, T)],
    ) -> Result<Vec<&'a (OutsideRun, T)>, String> {
        let status = self.status()?;
        let backend = self
            .backend
            .as_deref()
            .map(str::trim)
            .filter(|b| !b.is_empty());
        let needle = self
            .q
            .as_deref()
            .map(|q| q.trim().to_lowercase())
            .unwrap_or_default();
        Ok(rows
            .iter()
            .filter(|(run, _)| status.is_none_or(|s| run.status == s))
            .filter(|(run, _)| backend.is_none_or(|b| run.backend_label == b))
            .filter(|(run, _)| {
                needle.is_empty()
                    || run
                        .repos
                        .iter()
                        .any(|repo| repo.to_lowercase().contains(&needle))
            })
            .collect())
    }
}

/// One page of the runs outside every project, as `GET /api/inspections/outside` answers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct OutsidePage {
    /// The page: the matches from `offset`, at most `limit` of them, newest first, each with its
    /// session files.
    pub runs: Vec<OutsideRun>,
    /// Every run outside every project.
    pub total: usize,
    /// The runs the filter matches.
    pub matched: usize,
    /// How many of the matches were started in a project that does not own them here
    /// ([`OutsideRun::other_project`]): what "Delete all matching" names before it deletes.
    #[serde(default)]
    pub matched_other_project: usize,
    /// Where the page starts among the matches.
    pub offset: usize,
    /// Every backend among all the runs, in plain words, for the backend filter.
    pub backends: Vec<String>,
}

/// The page of the runs outside every project that `filter` matches, from `offset`, at most
/// `limit` (every match when `None`). Only the page's rows have their session files read.
/// Blocking.
pub fn outside_page(
    state: &AppState,
    filter: &OutsideFilter,
    offset: usize,
    limit: Option<usize>,
) -> Result<OutsidePage, String> {
    let rows = outside_rows(state);
    let matched = filter.apply(&rows)?;
    let backends: BTreeSet<&str> = rows
        .iter()
        .map(|(run, _)| run.backend_label.as_str())
        .filter(|label| !label.is_empty())
        .collect();
    let page: Vec<&(OutsideRun, PathBuf)> = matched
        .iter()
        .skip(offset)
        .take(limit.unwrap_or(usize::MAX))
        .copied()
        .collect();
    let present = if page.is_empty() {
        None
    } else {
        present_sessions(state)
    };
    Ok(OutsidePage {
        runs: page
            .into_iter()
            .map(|(row, dir)| with_session_files(row.clone(), dir, present.as_ref()))
            .collect(),
        total: rows.len(),
        matched: matched.len(),
        matched_other_project: matched.iter().filter(|(run, _)| run.other_project).count(),
        offset,
        backends: backends.into_iter().map(str::to_string).collect(),
    })
}
