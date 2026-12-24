//! The stale decisions of the inspection served, from one source (#1012).
//!
//! A moved row shows the decision of its old key as stale ([`apply_to`], D10). Three readers ask
//! which stale decision waits on which row: the review screens (the row's `stale_decision` and the
//! shell's counts, composed by [`crate::review_view::ReviewComposer`]), the decision standings of
//! `GET /decisions`, and every route that writes a site decision ([`pending_stale`]: a fresh
//! decision names the stale one it replaces, and a request naming another is refused as
//! `replaces_changed`). They used to build the moved links two ways: the screens from the runs
//! of the live decisions AND the live edits, the routes from the decisions' runs alone. A run
//! history where the two differed (a decision with no run of its own, and an edit on a run that
//! links the move) showed a stale decision on the screen that the route did not know, so every
//! press on that row was refused and the row could never be decided.
//!
//! Now every reader takes the links from [`moved_between`] and the tree and records from the
//! reviewed report ([`crate::kept_review::review`]), and runs [`apply_to`] over them, so
//! what a press sends is what the route checks it against.

use std::collections::{BTreeMap, HashMap, HashSet};

use camerata_api_types::review_view::MovedFromView;

use super::{apply_to, AppliedDecisions};
use crate::onboard::Finding;
use crate::report_export::ReviewedReport;
use crate::review_tree::KeyLink;
use crate::AppState;

/// The earlier runs, by id, that a live decision or a live edit was made on.
pub(crate) fn earlier_runs(state: &AppState, id: &str, latest: &str) -> Vec<String> {
    let mut runs: Vec<String> = state
        .decisions
        .active(id)
        .into_iter()
        .map(|d| d.run_id)
        .chain(state.edits.active(id).into_iter().map(|e| e.run_id))
        .filter(|r| !r.is_empty() && *r != latest)
        .collect();
    runs.sort();
    runs.dedup();
    runs
}

fn by_key(findings: &[Finding]) -> HashMap<&str, &Finding> {
    findings.iter().map(|f| (f.site_key.as_str(), f)).collect()
}

/// The sites that moved between each of `runs` (the [`earlier_runs`]) and `latest` (the inspection
/// served, by id): the key links the stale standing reads, and where each moved site was. The one
/// place the links are built. An old key is linked once, from the first run (by id) that links it.
pub(crate) fn moved_between(
    state: &AppState,
    id: &str,
    latest: &str,
    runs: &[String],
) -> (Vec<KeyLink>, HashMap<String, MovedFromView>) {
    let mut links: Vec<KeyLink> = Vec::new();
    let mut moved: HashMap<String, MovedFromView> = HashMap::new();
    if runs.is_empty() {
        return (links, moved);
    }
    let Some(latest) = state.inspections.get(id, latest) else {
        return (links, moved);
    };
    let new = by_key(&latest.report.findings);
    let mut linked: HashSet<String> = HashSet::new();
    for run in runs {
        let Some(prev) = state.inspections.get(id, run) else {
            continue;
        };
        let old = by_key(&prev.report.findings);
        for link in
            crate::review_tree::match_runs(&prev.report.findings, &latest.report.findings).moved
        {
            if !linked.insert(link.old_key.clone()) {
                continue;
            }
            moved
                .entry(link.new_key.clone())
                .or_insert_with(|| MovedFromView {
                    key: link.old_key.clone(),
                    line: old.get(link.old_key.as_str()).map(|f| f.line),
                    calls: old
                        .get(link.old_key.as_str())
                        .zip(new.get(link.new_key.as_str()))
                        .and_then(|(old, new)| {
                            Some(new.all_calls.as_ref()?.since(old.all_calls.as_ref()?))
                        }),
                });
            links.push(link);
        }
    }
    (links, moved)
}

/// What the decisions say about each site of `shown`, the reviewed report of an inspection
/// ([`crate::kept_review::review`]), with the moved links of that inspection ([`moved_between`]):
/// its own decision, a group decision it is new since, and the stale decision waiting on it. The
/// same [`apply_to`] over the same tree, records and links the review screens compose their rows
/// from.
pub(crate) fn standings_over(shown: &ReviewedReport, links: &[KeyLink]) -> AppliedDecisions {
    let report = shown.report().as_scan_report();
    let Some(tree) = report.tree.as_ref() else {
        return AppliedDecisions::default();
    };
    apply_to(tree, shown.records(), links)
}

/// The stale decision waiting on each moved row, by the row's key: the id of the earlier record
/// the screen shows beside it. Every route that writes a site decision links through it
/// (`post_decisions` and the merge route), so none retires a stale decision silently, and a press
/// that names what its row showed is never refused for a disagreement between two lists.
pub(crate) fn pending_stale(standings: AppliedDecisions) -> BTreeMap<String, String> {
    standings
        .sites
        .into_iter()
        .filter_map(|s| s.stale.map(|d| (s.key, d.decision_id)))
        .collect()
}
