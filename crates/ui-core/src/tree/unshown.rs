//! A group decision never decides a critical, a high or an unsure row the reviewer was not shown
//! (#1624; the owner's ruling of 21 December, found.md 46).
//!
//! A decision on a rule group covers its critical, high and unsure rows (#611): the reviewer is
//! shown them in the group. The table opens with every group closed, and one press on such a
//! group's button confirmed rows whose text had never been on the screen. So a press is a decision
//! only when every one of those rows is on the table, in an open group and past every filter. When
//! one is not, the press shows them and decides nothing; the next press raises the prompt, which
//! names each of them.

use std::collections::BTreeSet;
use std::sync::Arc;

use camerata_api_types::decisions::Scope;
use camerata_api_types::review_view::SiteRow;

use super::batch::BatchPlan;
use super::order::ReviewOrder;
use super::state::{SitesRequest, TreeIndex, TreeRef, TreeState};
use super::thousands;
use super::views::{filters_against, reveal, visible_in, Filter, StateTab, ViewState};

/// One critical, high or unsure row a group decision covers, as the prompt names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MajorRow {
    pub site_key: String,
    pub severity: String,
    pub rule_id: String,
    /// `path:line`.
    pub place: String,
    pub headline: String,
}

impl MajorRow {
    pub fn of(row: &SiteRow) -> Self {
        Self {
            site_key: row.site_key.clone(),
            severity: row.severity.clone(),
            rule_id: row.rule_id.clone(),
            place: format!("{}:{}", row.path, row.line),
            headline: row.headline.clone(),
        }
    }
}

/// The sub-group a row of `node` is listed under: `node` itself when it lists rows (a place two
/// rules cover is in the groups of both), else the row's own.
fn sub_of(index: &TreeIndex, node: &str, row: &SiteRow) -> Option<String> {
    if index.holds_sites(node) {
        Some(node.to_string())
    } else {
        row.group_path.last().cloned()
    }
}

/// Whether the table has `row` of the group `node` on it now, as a row of that group: read, in an
/// open group and past every filter. A list without groups shows no row as one of a group: they
/// stand between the rows of every other, and nothing says which the decision would cover.
pub fn is_shown(index: &TreeIndex, state: &TreeState, node: &str, row: &SiteRow) -> bool {
    let Some(sub) = sub_of(index, node, row) else {
        return false;
    };
    let sub = sub.as_str();
    let read = state.site(sub, &row.site_key);
    read.is_some_and(|r| visible_in(&state.view, r))
        && state.order.grouped()
        && index.path_to(sub).iter().all(|n| state.is_open(n))
}

/// The critical, high and unsure rows `plan` would write that are not on the table. `rows` are
/// the rows the plan was made from, every one of the group, as the server has them now.
pub fn unshown<'a>(
    index: &TreeIndex,
    state: &TreeState,
    rows: &'a [SiteRow],
    plan: &BatchPlan,
) -> Vec<&'a SiteRow> {
    let keys: BTreeSet<&String> = plan.keys.iter().collect();
    rows.iter()
        .filter(|r| r.needs_own_decision && keys.contains(&r.site_key))
        .filter(|r| !is_shown(index, state, &plan.node, r))
        .collect()
}

/// Put the group `node` with `rows` of it on the table: the table goes to the order with groups,
/// the filters that hide one of the rows are cleared, their groups open, and a row past the pages
/// read so far is added. Returns the reads the opened groups ask for.
pub fn show(
    state: &mut TreeState,
    index: &TreeIndex,
    node: &str,
    rows: &[&SiteRow],
) -> Vec<SitesRequest> {
    state.set_view(view_that_shows(&state.view, rows));
    if !state.order.grouped() {
        state.set_order(index, ReviewOrder::CategoryFirst);
    }
    let mut requests = state.open_path(index, node);
    state.cursor = Some(TreeRef::Node(node.to_string()));
    for row in rows {
        let Some(sub) = sub_of(index, node, row) else {
            continue;
        };
        requests.extend(state.open_path(index, &sub));
        let entry = state.loaded.entry(sub).or_default();
        if !entry.rows.iter().any(|r| r.site_key == row.site_key) {
            entry.rows.push(Arc::new((*row).clone()));
            entry.total = entry.total.max(entry.rows.len());
        }
    }
    requests
}

/// `view` changed as little as shows every one of `rows`. Rows of several statuses are shown
/// together under All.
fn view_that_shows(view: &ViewState, rows: &[&SiteRow]) -> ViewState {
    let mut next = view.clone();
    for row in rows {
        let status_hides = filters_against(&next, row).contains(&Filter::Status);
        let changed_status = next.tab != view.tab;
        next = reveal(&next, row).0;
        if status_hides && changed_status {
            next.tab = StateTab::All;
        }
    }
    if rows.iter().any(|r| !visible_in(&next, r)) {
        next.tab = StateTab::All;
    }
    next
}

/// The critical, high and unsure rows of `node` that kept their own decision when the group's was
/// made: what "Apply to them too" would replace. From the rows read. The moments are whole
/// seconds, so a row decided in the same second is named: one too many is better than one that is
/// replaced unnamed.
pub fn kept_major(index: &TreeIndex, state: &TreeState, node: &str) -> Vec<MajorRow> {
    let Some(group) = index.node(node).and_then(|n| n.decision.as_ref()) else {
        return Vec::new();
    };
    let mut seen = BTreeSet::new();
    index
        .subgroups_under(node)
        .iter()
        .filter_map(|sub| state.loaded.get(sub))
        .flat_map(|held| held.rows.iter())
        .filter(|r| {
            let own = r.decision.as_ref();
            r.needs_own_decision
                && own.is_some_and(|d| d.scope == Scope::Site && d.decided_at <= group.decided_at)
                && seen.insert(r.site_key.clone())
        })
        .map(|r| MajorRow::of(r))
        .collect()
}

/// What the reviewer reads when a press on a group in a list without groups showed the group and
/// decided nothing.
pub const GROUP_SHOWN_FIRST: &str = "Nothing is decided yet. The table was not in groups. It is \
     now, and this group is open: read its rows, then press again.";

/// What the reviewer reads when a press showed rows and decided nothing.
pub fn unshown_line(n: usize) -> String {
    if n == 1 {
        "Nothing is decided yet. 1 critical, high or unsure row of this group was not on the \
         table. It is open now: read it, then press again."
            .to_string()
    } else {
        format!(
            "Nothing is decided yet. {} critical, high or unsure rows of this group were not on \
             the table. They are open now: read them, then press again.",
            thousands(n)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::batch::batch_plan;
    use crate::tree::tests::data;
    use camerata_api_types::decisions::DecisionState;

    /// A group with two or more rows the gate needs a decision on, which a decision covers.
    fn group() -> (TreeIndex, String, Vec<SiteRow>) {
        let index = TreeIndex::new(&data().tree);
        let subs: Vec<String> = index
            .roots()
            .flat_map(|r| index.subgroups_under(&r.id))
            .collect();
        for sub in subs {
            let Some(at) = data().node_rows.get(&sub) else {
                continue;
            };
            let mut rows: Vec<SiteRow> = at.iter().map(|&i| data().rows[i].clone()).collect();
            if rows.len() < 3 || !sub.starts_with("sub:") {
                continue;
            }
            for row in rows.iter_mut().take(2) {
                row.needs_own_decision = true;
                row.decided_alone = false;
                row.held = None;
                row.decision = None;
                row.markers.clear();
                if let Some(s) = row.stage2.as_mut() {
                    s.outlier_reason = None;
                }
                row.severity = "critical".into();
            }
            rows[2].needs_own_decision = false;
            return (index, sub, rows);
        }
        panic!("the fixture has a group of three rows");
    }

    fn plan(sub: &str, rows: &[SiteRow]) -> BatchPlan {
        batch_plan(sub, &DecisionState::Confirmed, rows, &BTreeSet::new())
    }

    /// The defect: the group is closed, its critical rows were never on screen, and the press
    /// went straight to the decision.
    #[test]
    fn a_closed_group_has_its_critical_rows_unshown_and_a_press_shows_them() {
        let (index, sub, rows) = group();
        let plan = plan(&sub, &rows);
        let mut state = TreeState::default();
        let not_shown = unshown(&index, &state, &rows, &plan);
        assert_eq!(not_shown.len(), 2, "both, and not the row that needs none");
        let _ = show(&mut state, &index, &sub, &not_shown);
        assert!(index.path_to(&sub).iter().all(|n| state.is_open(n)));
        assert!(unshown(&index, &state, &rows, &plan).is_empty());
    }

    #[test]
    fn a_filter_that_hides_a_critical_row_is_cleared_by_the_press() {
        let (index, sub, mut rows) = group();
        let plan = plan(&sub, &rows);
        let mut state = TreeState::default();
        let all: Vec<&SiteRow> = rows.iter().collect();
        let _ = show(&mut state, &index, &sub, &all);
        assert!(unshown(&index, &state, &rows, &plan).is_empty());
        for view in [
            ViewState {
                query: "zzzz-not-here".into(),
                ..ViewState::default()
            },
            ViewState {
                severity: Some("low".into()),
                ..ViewState::default()
            },
            ViewState {
                tab: StateTab::Confirmed,
                ..ViewState::default()
            },
        ] {
            state.set_view(view.clone());
            let not_shown = unshown(&index, &state, &rows, &plan);
            assert_eq!(not_shown.len(), 2, "{view:?}");
            let _ = show(&mut state, &index, &sub, &not_shown);
            assert!(unshown(&index, &state, &rows, &plan).is_empty(), "{view:?}");
        }
        // Rows of two statuses are only seen together under All.
        rows.truncate(2);
        let decided = data().rows.iter().find_map(|r| r.decision.clone());
        rows[1].decision = decided;
        let both: Vec<&SiteRow> = rows.iter().collect();
        let hiding = ViewState {
            tab: StateTab::TechDebt,
            ..ViewState::default()
        };
        let next = view_that_shows(&hiding, &both);
        assert!(both.iter().all(|r| visible_in(&next, r)));
    }

    /// Review of PR 1846, must-fix 3. In Flat and in Critical first every row read counted as
    /// shown, so a group was decided at the first press. The table goes to its groups first.
    #[test]
    fn in_a_list_without_groups_no_row_is_shown_as_one_of_the_group() {
        let (index, sub, rows) = group();
        let plan = plan(&sub, &rows);
        for order in [ReviewOrder::Flat, ReviewOrder::CriticalFirst] {
            let mut state = TreeState::default();
            let all: Vec<&SiteRow> = rows.iter().collect();
            let _ = show(&mut state, &index, &sub, &all);
            state.set_order(&index, order);
            assert_eq!(unshown(&index, &state, &rows, &plan).len(), 2, "{order:?}");
            let _ = show(&mut state, &index, &sub, &all);
            assert!(state.order.grouped(), "{order:?}");
            assert_eq!(state.cursor, Some(TreeRef::Node(sub.clone())));
            assert!(unshown(&index, &state, &rows, &plan).is_empty());
        }
    }

    /// A row past the first page read is not on the table, whatever the search says of it.
    #[test]
    fn a_row_past_the_first_page_is_shown_with_a_search_on() {
        let (index, sub, rows) = group();
        let plan = plan(&sub, &rows);
        let mut state = TreeState::default();
        let _ = show(&mut state, &index, &sub, &[&rows[0]]);
        state.set_view(ViewState {
            query: rows[0].path.clone(),
            ..ViewState::default()
        });
        let not_shown = unshown(&index, &state, &rows, &plan);
        assert_eq!(not_shown.len(), 1, "the one no page has brought");
        assert_eq!(not_shown[0].site_key, rows[1].site_key);
        let _ = show(&mut state, &index, &sub, &not_shown);
        assert!(unshown(&index, &state, &rows, &plan).is_empty());
    }

    /// "Apply to them too" replaced decisions on critical rows and gave only their number.
    #[test]
    fn the_major_rows_that_kept_their_own_decision_are_named() {
        let (_, sub, mut rows) = group();
        let mut tree = data().tree.clone();
        let own = data().rows.iter().find_map(|r| r.decision.clone());
        let mut own = own.expect("a decided row");
        own.scope = Scope::Site;
        own.decided_at = "2026-11-04T08:00:00Z".into();
        let node = tree.nodes.iter_mut().find(|n| n.id == sub);
        node.expect("the group").decision =
            Some(camerata_api_types::review_view::NodeDecisionSummary {
                id: "dec-1".into(),
                state: DecisionState::Confirmed,
                reason: "one pattern".into(),
                decided_at: "2026-11-04T09:00:00Z".into(),
                covered: 1,
                left_out: 2,
                kept_own: 2,
            });
        let index = TreeIndex::new(&tree);
        // One critical row and one that is not kept theirs; another was decided after the group.
        // A decision of the same second is counted as earlier.
        rows[0].decision = Some(own.clone());
        rows[2].decision = Some(own.clone());
        own.decided_at = "2026-11-04T10:00:00Z".into();
        rows[1].decision = Some(own);
        let mut state = TreeState::default();
        let all: Vec<&SiteRow> = rows.iter().collect();
        let _ = show(&mut state, &index, &sub, &all);
        assert_eq!(
            kept_major(&index, &state, &sub),
            vec![MajorRow::of(&rows[0])]
        );
        let same_second = rows[1].decision.as_mut().expect("its decision");
        same_second.decided_at = "2026-11-04T09:00:00Z".into();
        let mut state = TreeState::default();
        let all: Vec<&SiteRow> = rows.iter().collect();
        let _ = show(&mut state, &index, &sub, &all);
        assert_eq!(kept_major(&index, &state, &sub).len(), 2);
    }

    #[test]
    fn the_line_counts_the_rows_in_words() {
        assert!(unshown_line(1).contains("1 critical, high or unsure row of this group was"));
        assert!(unshown_line(12).contains("12 critical, high or unsure rows"));
        assert!(unshown_line(12).starts_with("Nothing is decided yet."));
    }
}
