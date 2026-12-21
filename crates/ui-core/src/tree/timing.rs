//! The Tree lane's feed into the review timer (#1544). INTERNAL ONLY, like the timer itself.
//!
//! The Tree lane does not keep a timer of its own: it tells the one [`crate::review_timer`] timer
//! of the results view what the reviewer did, as the Flat view does. This module turns what the
//! Tree knows (its cursor, its site rows, a batch plan and what the server answered) into the
//! timer's terms: a group key ([`group_key`]: repo and rule) and the [`RowRef`]s a decision
//! covers. The Dioxus side only calls these and hands the result to the timer.
//!
//! * Opening a group or a site row: [`group_of_cursor`] names the group the time from then on is
//!   credited to.
//! * A single row decided: [`site_row_ref`].
//! * A group decision (Confirm all, Ignore all, False positive all, Tech debt all, a place
//!   ruling): [`batch_rows`], the rows the commit wrote, so the timer splits the time across them.
//! * The rows that kept their own decision, applied afterwards: [`rows_of_keys`].
//! * A decision made in the site detail (a merge, a ruling on a thrown-out row):
//!   [`times_decision`] says whether it is one the timer records.

use camerata_api_types::decisions::DecisionState;
use camerata_api_types::review_view::SiteRow;

use super::batch::BatchPlan;
use super::state::{TreeIndex, TreeRef, TreeState};
use crate::review_timer::{group_key, RowRef};

/// One site row, as the timer is told about it. The row's site key is the Flat view's
/// `finding_key` of the same finding, so a row decided in either lane is one entry of the log.
pub fn site_row_ref(row: &SiteRow) -> RowRef {
    RowRef {
        row_key: row.site_key.clone(),
        group_key: group_key(&row.repo, &row.rule_id),
    }
}

/// The group the cursor has opened: the site row's own, or for a node the group of its first
/// loaded site (a sub-group's rows share one rule; a larger node is credited to the rule the
/// reviewer meets first). `None` while nothing under the node is loaded yet.
pub fn group_of_cursor(cursor: &TreeRef, state: &TreeState, index: &TreeIndex) -> Option<String> {
    match cursor {
        TreeRef::Site { node, key } => state.site(node, key).map(|r| site_row_ref(r).group_key),
        TreeRef::Node(id) => index
            .subgroups_under(id)
            .iter()
            .filter_map(|sub| state.loaded.get(sub))
            .find_map(|loaded| loaded.rows.first())
            .map(|r| site_row_ref(r).group_key),
    }
}

/// The group of `key` in `plan`: the one the plan read for it. A key the plan never read (it
/// cannot happen for a key the plan wrote) is kept in its repo, under the node, so its time is
/// still recorded and never dropped.
fn group_in_plan(plan: &BatchPlan, key: &str) -> String {
    plan.groups.get(key).cloned().unwrap_or_else(|| {
        let repo = key.split('\u{0}').next().unwrap_or_default();
        group_key(repo, &plan.node)
    })
}

/// `keys` as the timer's rows, each in the group the plan read for it. Duplicates are dropped.
pub fn rows_of_keys(plan: &BatchPlan, keys: &[String]) -> Vec<RowRef> {
    let mut out: Vec<RowRef> = Vec::new();
    for key in keys {
        if out.iter().all(|r| &r.row_key != key) {
            out.push(RowRef {
                row_key: key.clone(),
                group_key: group_in_plan(plan, key),
            });
        }
    }
    out
}

/// The site keys the group record of a committed `plan` decided: what the plan wrote, less the
/// rows the server answered kept their own decision (`kept_own`: the record did not change them).
/// Undoing the record takes these back.
pub fn record_keys(plan: &BatchPlan, kept_own: &[String]) -> Vec<String> {
    plan.keys
        .iter()
        .filter(|k| !kept_own.contains(k))
        .cloned()
        .collect()
}

/// The site key of the held head a place decision also ruled on by name, in its own record
/// (#1200), when the plan has one.
pub fn head_keys(plan: &BatchPlan) -> Vec<String> {
    plan.head_by_name
        .iter()
        .map(|(key, _)| key.clone())
        .collect()
}

/// Every row a committed group decision decided, for the timer: the group record's rows and the
/// head ruled on by name beside it. One decision event, so the timer splits its time across them.
pub fn batch_rows(plan: &BatchPlan, kept_own: &[String]) -> Vec<RowRef> {
    let mut keys = record_keys(plan, kept_own);
    keys.extend(head_keys(plan));
    rows_of_keys(plan, &keys)
}

/// Whether a decision written from the site detail is one the timer records. Putting a row the
/// engine threw out back into review is not a decision on it: the row is open again.
pub fn times_decision(state: &DecisionState) -> bool {
    !matches!(state, DecisionState::EngineRestored)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use camerata_api_types::decisions::DecisionState;

    use super::*;
    use crate::review_timer::{Moment, ReviewTimer};
    use crate::tree::batch::batch_plan;
    use crate::tree::tests::data;

    fn rows_of_rule(n: usize) -> Vec<SiteRow> {
        let first = data()
            .rows
            .iter()
            .find(|r| r.held.is_none() && r.decision.is_none() && !r.decided_alone)
            .expect("a plain row");
        (0..n)
            .map(|i| {
                let mut r = first.clone();
                r.site_key = format!("acme/portal\u{0}src/a.rs\u{0}{i:016x}\u{0}0");
                r.repo = "acme/portal".to_string();
                r.rule_id = "RULE-A".to_string();
                r.markers.clear();
                r.stage2 = None;
                r.needs_own_decision = false;
                r.carries.clear();
                r.carried_by = None;
                r
            })
            .collect()
    }

    #[test]
    fn a_site_row_is_timed_under_its_repo_and_rule_by_its_site_key() {
        let row = rows_of_rule(1).remove(0);
        let r = site_row_ref(&row);
        assert_eq!(r.row_key, row.site_key);
        assert_eq!(r.group_key, group_key("acme/portal", "RULE-A"));
    }

    #[test]
    fn a_batch_times_every_row_it_wrote_and_not_the_rows_that_kept_their_own_decision() {
        let rows = rows_of_rule(4);
        let plan = batch_plan(
            "sub:RULE-A/0",
            &DecisionState::Confirmed,
            &rows,
            &BTreeSet::new(),
        );
        assert_eq!(plan.keys.len(), 4, "{plan:?}");
        let kept = vec![rows[1].site_key.clone()];
        let timed = batch_rows(&plan, &kept);
        let keys: Vec<&str> = timed.iter().map(|r| r.row_key.as_str()).collect();
        assert_eq!(
            keys,
            vec![
                rows[0].site_key.as_str(),
                rows[2].site_key.as_str(),
                rows[3].site_key.as_str()
            ]
        );
        assert!(timed
            .iter()
            .all(|r| r.group_key == group_key("acme/portal", "RULE-A")));
    }

    #[test]
    fn a_batch_splits_its_time_across_its_rows_in_the_one_timer() {
        let rows = rows_of_rule(4);
        let plan = batch_plan(
            "sub:RULE-A/0",
            &DecisionState::Confirmed,
            &rows,
            &BTreeSet::new(),
        );
        let at = |ms: u64| Moment::new(ms, 1_700_000_000_000 + ms);
        let mut timer = ReviewTimer::default();
        timer.open_group(&group_key("acme/portal", "RULE-A"), at(0));
        timer.activity(at(30_000));
        timer.decided(&batch_rows(&plan, &[]), at(40_000));
        let log = timer.log();
        assert_eq!(log.review_rows.len(), 4);
        for r in &rows {
            assert_eq!(log.review_rows[&r.site_key].review_decision_ms, 10_000);
        }
    }

    #[test]
    fn a_place_plan_times_carried_rules_in_the_carriers_repo() {
        let mut carrier = rows_of_rule(1).remove(0);
        let carried = data()
            .rows
            .iter()
            .find_map(|r| r.carries.first().cloned())
            .expect("the fixture has a carried rule");
        let mut carried = carried;
        carried.held = None;
        carried.needs_own_decision = false;
        carried.decided_alone = false;
        carried.decision = None;
        carried.rule_id = "RULE-B".to_string();
        carried.site_key = "acme/portal\u{0}src/a.rs\u{0}carried\u{0}0".to_string();
        carrier.place_id = "p1".to_string();
        carrier.carries = vec![carried.clone()];
        let plan =
            crate::tree::place::place_plan(&carrier, &DecisionState::Confirmed, &BTreeSet::new());
        let timed = batch_rows(&plan, &[]);
        assert_eq!(timed.len(), 2, "{plan:?}");
        assert_eq!(
            timed[1],
            RowRef {
                row_key: carried.site_key.clone(),
                group_key: group_key("acme/portal", "RULE-B"),
            }
        );
    }

    #[test]
    fn a_held_head_ruled_on_by_name_is_timed_with_the_place_record() {
        let rows = rows_of_rule(2);
        let mut plan = batch_plan(
            "sub:RULE-A/0",
            &DecisionState::Confirmed,
            &rows[..1],
            &BTreeSet::new(),
        );
        plan.groups
            .insert(rows[1].site_key.clone(), group_key("acme/portal", "RULE-H"));
        plan.head_by_name = Some((
            rows[1].site_key.clone(),
            crate::tree::batch::PlanRule {
                rule_id: "RULE-H".to_string(),
                severity: "high".to_string(),
                kind: "defect",
            },
        ));
        assert_eq!(record_keys(&plan, &[]), vec![rows[0].site_key.clone()]);
        assert_eq!(head_keys(&plan), vec![rows[1].site_key.clone()]);
        let timed = batch_rows(&plan, &[]);
        assert_eq!(timed.len(), 2);
        assert_eq!(timed[1].group_key, group_key("acme/portal", "RULE-H"));
    }

    #[test]
    fn a_key_the_plan_never_read_is_still_timed_in_its_repo() {
        let plan = batch_plan(
            "sub:RULE-A/0",
            &DecisionState::Confirmed,
            &[],
            &BTreeSet::new(),
        );
        let rows = rows_of_keys(&plan, &["me/api\u{0}x.rs\u{0}ff\u{0}0".to_string()]);
        assert_eq!(rows[0].group_key, group_key("me/api", "sub:RULE-A/0"));
    }

    #[test]
    fn the_cursor_opens_the_group_of_its_site_or_of_the_first_site_under_its_node() {
        let index = TreeIndex::new(&data().tree);
        let mut state = TreeState::default();
        let sub = index
            .subgroups_under(&index.roots().next().expect("a root").id)
            .first()
            .cloned()
            .expect("a sub-group");
        assert_eq!(
            group_of_cursor(&TreeRef::Node(sub.clone()), &state, &index),
            None,
            "nothing loaded yet: no group"
        );
        let page = data().sites_page(&sub, None, 500).expect("a page");
        state.apply_page(&page);
        let first = page.rows.first().expect("a site");
        let want = group_key(&first.repo, &first.rule_id);
        assert_eq!(
            group_of_cursor(&TreeRef::Node(sub.clone()), &state, &index),
            Some(want.clone())
        );
        let root = index.roots().next().expect("a root").id.clone();
        assert_eq!(
            group_of_cursor(&TreeRef::Node(root), &state, &index),
            Some(want.clone()),
            "a larger node opens the group of the first site under it"
        );
        let last = page.rows.last().expect("a site");
        assert_eq!(
            group_of_cursor(
                &TreeRef::Site {
                    node: sub,
                    key: last.site_key.clone()
                },
                &state,
                &index
            ),
            Some(group_key(&last.repo, &last.rule_id))
        );
    }

    #[test]
    fn putting_a_thrown_out_row_back_is_not_a_timed_decision() {
        assert!(!times_decision(&DecisionState::EngineRestored));
        assert!(times_decision(&DecisionState::FalsePositive));
        assert!(times_decision(&DecisionState::MergedInto("k".to_string())));
    }

    /// The Flat view and the Tree name a finding alike, so a row timed in one lane and then in
    /// the other is one entry of the one log: switching lanes neither resets nor doubles it.
    #[test]
    fn a_row_timed_in_the_tree_and_in_the_flat_view_is_one_entry_of_the_one_log() {
        let row = rows_of_rule(1).remove(0);
        let flat: crate::triage::FindingView = serde_json::from_value(serde_json::json!({
            "repo": row.repo, "path": row.path, "line": row.line, "rule_id": row.rule_id,
            "severity": row.severity, "snippet": row.snippet, "detail": "",
            "site_key": row.site_key,
        }))
        .expect("a finding");
        assert_eq!(RowRef::of(&flat), site_row_ref(&row));
        let at = |ms: u64| Moment::new(ms, 1_700_000_000_000 + ms);
        let mut timer = ReviewTimer::default();
        timer.open_group(&site_row_ref(&row).group_key, at(0));
        timer.decided(&[site_row_ref(&row)], at(20_000)); // in the Tree
        timer.decided(&[RowRef::of(&flat)], at(25_000)); // again, in the Flat view
        let log = timer.log();
        assert_eq!(log.review_rows.len(), 1);
        assert_eq!(log.review_rows[&row.site_key].review_decision_ms, 25_000);
        assert_eq!(log.total_active_ms(), 25_000);
    }
}
