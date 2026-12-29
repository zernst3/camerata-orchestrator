//! One severity for several rows of a group: [`set`] writes it and [`take_back`] undoes it.
//!
//! Each row gets an ordinary severity edit. The edits are written together or not at all and name
//! the write they belong to ([`Edit::group`]), so one undo takes them all back. Nothing here is
//! special to the review screen: whoever sets one severity on the rows of a group calls these two.
//!
//! The request names the rows as its sender saw them. The rows a group decision leaves alone stay
//! out here too (held, merged, a critical, high or unsure row of a rule or an area, and one that is
//! an outlier of its group). A row that was decided is covered: its decision stays.

use std::collections::{BTreeMap, BTreeSet};

use axum::http::StatusCode;
use camerata_api_types::decisions::DecisionState;
use camerata_api_types::edits::{
    group_changed_words, Edit, EditField, EditGroupDiscarded, GroupSeverityRecorded,
    GroupSeverityReq,
};
use camerata_rules::RuleSet;

use super::routes::{draft_for, rows_of};
use super::{EditCtx, EditStoreError};
use crate::onboard::Finding;
use crate::release_gate::{holds, needs_decision};
use crate::report_export::ReviewedReport;
use crate::AppState;

/// Why nothing was written.
#[derive(Debug)]
pub(crate) enum Refused {
    /// There is no inspection to edit.
    NoInspection,
    /// The rules the inspection ran with could not be read, so nobody can say which rows a group
    /// may cover.
    Corpus(String),
    /// The group is not in the latest inspection.
    UnknownGroup,
    /// It names no row, or every one has the severity already.
    NothingToChange,
    /// A rule or an area makes no row critical or high.
    NotForARule,
    /// The rows are not as the sender saw them, each with what it is now.
    Changed(Vec<String>),
    Store(EditStoreError),
}

impl Refused {
    /// The status, the code and the words of the refusal; a store's own are the store's.
    pub fn parts(&self) -> (StatusCode, &'static str, String) {
        let unprocessable = StatusCode::UNPROCESSABLE_ENTITY;
        match self {
            Self::NoInspection => (
                StatusCode::CONFLICT,
                "no_inspection",
                "This project has no completed inspection to edit. Run an audit first.".into(),
            ),
            Self::Corpus(why) => (
                StatusCode::SERVICE_UNAVAILABLE,
                "corpus_unavailable",
                why.clone(),
            ),
            Self::UnknownGroup => (
                StatusCode::NOT_FOUND,
                "unknown_node",
                "This group is not in the latest inspection.".into(),
            ),
            Self::NothingToChange => (
                unprocessable,
                "no_change",
                "Every row it names has that severity already.".into(),
            ),
            Self::NotForARule => (
                unprocessable,
                "raise_needs_its_group",
                "A rule or an area cannot make rows critical or high. Do it on the row or in its \
                 own group."
                    .into(),
            ),
            Self::Changed(rows) => (
                StatusCode::CONFLICT,
                "group_changed",
                group_changed_words(rows),
            ),
            Self::Store(e) => (super::routes::status_of(e), e.code(), e.to_string()),
        }
    }
}

/// Set one severity on the rows `req` names, all of them or none.
pub(crate) async fn set(
    state: &AppState,
    id: &str,
    req: &GroupSeverityReq,
    now: &str,
) -> Result<GroupSeverityRecorded, Refused> {
    let latest = state.inspections.latest(id).ok_or(Refused::NoInspection)?;
    let corpus =
        crate::routes::load_review_corpus_strict(state, id, latest.report.run_id.as_deref())
            .await
            .map_err(Refused::Corpus)?;
    // Read before the review, so an edit made after it is noticed when this one is written.
    let live = newest_edits(&state.edits.active(id));
    let review = crate::kept_review::review(state, id, &latest.id).ok_or(Refused::NoInspection)?;
    let (sealed, reviewed) = (review.sealed(), review.reviewed());
    let node = req.node.trim();
    let tree = reviewed.report().tree.as_ref();
    let tree = tree
        .filter(|t| t.is_decidable(node) && !t.is_split_origin(node))
        .ok_or(Refused::UnknownGroup)?;
    let severity = req.severity.trim().to_ascii_lowercase();
    super::validate_value(EditField::Severity, &severity).map_err(Refused::Store)?;
    let own_group = needs_decision::is_fix_scope(node);
    if !own_group && matches!(severity.as_str(), "critical" | "high") {
        return Err(Refused::NotForARule);
    }
    let members: BTreeSet<String> = tree.batch_members(node).into_iter().collect();
    let left_alone = left_alone(reviewed, own_group, &corpus);
    let stale: BTreeSet<&str> = reviewed
        .stale_edits()
        .iter()
        .map(|s| s.edit.id.as_str())
        .collect();

    let mut changed = Vec::new();
    let mut drafts = Vec::new();
    let mut named = BTreeSet::new();
    for seen in &req.rows {
        let key = seen.key.trim();
        if !named.insert(key) {
            continue;
        }
        let Some((sealed_row, row)) =
            rows_of(sealed, reviewed, key).filter(|_| members.contains(key))
        else {
            changed.push("a row is not in this group any more".to_string());
            continue;
        };
        let newest = live.get(key).map(String::as_str);
        let shown = newest.filter(|id| !stale.contains(id)).unwrap_or_default();
        if let Some(why) = left_alone.get(key) {
            changed.push(format!("{} {why}", place(row)));
        } else if !row.severity.eq_ignore_ascii_case(seen.severity.trim()) || shown != seen.edit {
            changed.push(format!("{} is {} now", place(row), row.severity));
        } else if !row.severity.eq_ignore_ascii_case(&severity) {
            let draft = draft_for(
                sealed_row,
                row,
                EditField::Severity,
                &severity,
                &req.reason,
                &req.by,
                &req.run_id,
            );
            drafts.push((draft, newest.map(str::to_string)));
        }
    }
    if !changed.is_empty() {
        return Err(Refused::Changed(changed));
    }
    if drafts.is_empty() {
        return Err(Refused::NothingToChange);
    }
    let ctx = EditCtx {
        run_id: &latest.id,
        now,
    };
    match state.edits.record_together(id, drafts, ctx) {
        Ok(edits) => Ok(GroupSeverityRecorded {
            group: edits[0].group.clone().unwrap_or_default(),
            edits,
        }),
        Err(EditStoreError::EditedMeanwhile) => Err(Refused::Changed(Vec::new())),
        Err(e) => Err(Refused::Store(e)),
    }
}

/// Take the edits of one write back, all of them or none. A row that was edited again since keeps
/// the later severity; the answer names it.
pub(crate) fn take_back(
    state: &AppState,
    id: &str,
    group: &str,
    now: &str,
) -> Result<EditGroupDiscarded, EditStoreError> {
    let edits = state.edits.discard_together(id, group, now)?;
    let live = newest_edits(&state.edits.active(id));
    let latest = state.inspections.latest(id);
    let review = latest.and_then(|l| crate::kept_review::review(state, id, &l.id));
    let later = |e: &&Edit| live.get(&e.key).is_some_and(|newest| *newest > e.id);
    let edited_since = edits
        .iter()
        .filter(later)
        .map(|e| {
            let rows = review.as_ref().map(|r| &r.reviewed().report().findings);
            let row = rows.and_then(|rows| rows.iter().find(|f| f.site_key == e.key));
            row.map_or_else(|| "a row".to_string(), place)
        })
        .collect();
    Ok(EditGroupDiscarded {
        edits,
        edited_since,
    })
}

/// The newest severity edit of each row, by its key.
fn newest_edits(active: &[Edit]) -> BTreeMap<String, String> {
    active
        .iter()
        .filter(|e| e.field == EditField::Severity)
        .map(|e| (e.key.clone(), e.id.clone()))
        .collect()
}

fn place(f: &Finding) -> String {
    format!("{}:{}", f.path, f.line)
}

/// The rows one severity for a group never touches, with why.
fn left_alone(
    reviewed: &ReviewedReport,
    own_group: bool,
    corpus: &RuleSet,
) -> BTreeMap<String, &'static str> {
    let findings = &reviewed.report().findings;
    let mut out = BTreeMap::new();
    let shown = crate::xlsx_export::shown_major_site_ids_of(reviewed, Some(corpus));
    let major = needs_decision::needs_own_decision_keys(findings, &shown.keys);
    if own_group {
        let nodes = reviewed.report().tree.iter().flat_map(|t| &t.nodes);
        for outlier in nodes.flat_map(|n| &n.outliers) {
            if major.contains(outlier.key.as_str()) {
                let why = "is critical, high or unsure and an outlier now";
                out.insert(outlier.key.clone(), why);
            }
        }
    } else {
        let why = "is critical, high or unsure now";
        out.extend(major.iter().map(|key| (key.clone(), why)));
    }
    for (key, reasons) in holds::hold_set_with(reviewed, Some(corpus)).reasons {
        if reasons.iter().any(|(why, _)| !why.needs_own_decision()) {
            out.insert(key, "is held now");
        }
    }
    for f in findings {
        let record = reviewed.record_in_force(&f.site_key);
        if record.is_some_and(|d| matches!(d.state, DecisionState::MergedInto(_))) {
            out.insert(f.site_key.clone(), "is merged into another row now");
        }
    }
    out
}
