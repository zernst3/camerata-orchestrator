//! Where the row of a conversation stands in the project's latest inspection.
//!
//! A row is the same finding when it has the same key, or when it moved to another key since the
//! inspection the last question was asked on ([`crate::review_tree::match_runs`], the one matching
//! decisions go by too). The moved rows of an inspection are worked out once and only when a
//! conversation's key is not there any more.

use std::collections::HashMap;
use std::sync::Arc;

use camerata_api_types::row_chat::{ChatRow, RowChat, RowPlace};

use super::locked;
use crate::kept_review::KeptReview;
use crate::onboard::Finding;
use crate::stamped::Stamp;
use crate::AppState;

/// The rows of an earlier inspection that have another key in the latest: old key to new key.
type Moved = Arc<HashMap<String, String>>;

/// What was worked out for one project, good while the inspections stand as they did.
#[derive(Debug)]
pub(super) struct Links {
    stamp: Stamp,
    by_earlier: HashMap<String, Moved>,
}

/// The rows of the project's latest inspection, as the review screen shows them.
pub(crate) struct Latest {
    pub id: String,
    review: Arc<KeptReview>,
    at: HashMap<String, usize>,
}

impl Latest {
    pub(crate) fn of(state: &AppState, project: &str) -> Option<Self> {
        let id = state.inspections.named(project, None)?.id;
        let review = crate::kept_review::review(state, project, &id)?;
        let rows = review.reviewed().report().findings.iter().enumerate();
        let at = rows.map(|(i, f)| (f.site_key.clone(), i)).collect();
        Some(Self { id, review, at })
    }

    pub(crate) fn row(&self, key: &str) -> Option<&Finding> {
        let i = *self.at.get(key)?;
        self.review.reviewed().report().findings.get(i)
    }
}

pub(crate) fn chat_row(f: &Finding) -> ChatRow {
    ChatRow {
        key: f.site_key.clone(),
        rule_id: f.rule_id.clone(),
        severity: f.severity.clone(),
        repo: f.repo.clone(),
        path: f.path.clone(),
        line: f.line,
    }
}

/// The row of `chat` in `latest`.
pub(crate) fn finding_of<'a>(
    state: &AppState,
    project: &str,
    latest: &'a Latest,
    chat: &RowChat,
) -> Option<&'a Finding> {
    if let Some(f) = latest.row(&chat.row.key) {
        return Some(f);
    }
    let asked_on = &chat.exchanges.last()?.inspection;
    let moved = moved_since(state, project, asked_on, &latest.id);
    latest.row(moved.get(&chat.row.key)?)
}

pub(crate) fn place(
    state: &AppState,
    project: &str,
    latest: Option<&Latest>,
    chat: &RowChat,
) -> RowPlace {
    let Some(latest) = latest else {
        return RowPlace::default();
    };
    let found = finding_of(state, project, latest, chat);
    let mut before = chat.exchanges.iter().rev();
    let earlier = before.find(|e| e.inspection != latest.id).map(|e| {
        let started = state.inspections.started_at(project, &e.inspection);
        started.unwrap_or_default()
    });
    RowPlace {
        earlier,
        ..place_of(latest, found)
    }
}

/// Where `found` stands, with nothing asked about it on an earlier inspection.
pub(crate) fn place_of(latest: &Latest, found: Option<&Finding>) -> RowPlace {
    let group = found.and_then(|f| f.group_path.get(2).cloned());
    RowPlace {
        row: found.map(chat_row),
        node_id: group.unwrap_or_default(),
        inspection: latest.id.clone(),
        earlier: None,
    }
}

fn moved_since(state: &AppState, project: &str, earlier: &str, latest: &str) -> Moved {
    if earlier == latest {
        return Moved::default();
    }
    // The stamp first: a change after this line is seen by the next read.
    let stamp = state.inspections.stamp();
    let fresh = || Links {
        stamp,
        by_earlier: HashMap::new(),
    };
    let mut links = locked(&state.row_chats.links);
    let kept = links.entry(project.to_string()).or_insert_with(fresh);
    if kept.stamp != stamp {
        *kept = fresh();
    }
    if let Some(moved) = kept.by_earlier.get(earlier) {
        return moved.clone();
    }
    let runs = state
        .inspections
        .get(project, earlier)
        .zip(state.inspections.get(project, latest));
    let moved: Moved = Arc::new(runs.map_or_else(HashMap::new, |(old, new)| {
        crate::review_tree::match_runs(&old.report.findings, &new.report.findings)
            .moved
            .into_iter()
            .map(|l| (l.old_key, l.new_key))
            .collect()
    }));
    kept.by_earlier.insert(earlier.to_string(), moved.clone());
    moved
}
