//! The numbers on the table's own buttons (#1624): how many rows each status, area, chip, severity
//! and kind and the Engine Check would show, given the filters that are on now.
//!
//! One rule for all of them: **the number on a button is the number of rows the table shows when
//! that button alone is changed.** So the status "Confirmed 12" beside a search says 12 rows match
//! the search and are confirmed. The numbers count the rows read so far; the toolbar says beside
//! them how many are left to read.

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::review_view::{NodeCountsView, ReviewCounts, SiteRow};

use super::state::{TreeIndex, TreeState};
use super::views::{filters_against, tab_of, Chip, Filter, StateTab, ViewState};
use super::{is_outlier, kind_tag_of};
use crate::edits::{ack_state, AckState};
use crate::triage::severity_rank;

/// The numbers beside the filters.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Facets {
    /// The rows the table is over and has read, whatever the filters say.
    pub over: usize,
    /// The rows the view shows.
    pub shown: usize,
    tabs: BTreeMap<&'static str, usize>,
    chips: BTreeMap<Chip, usize>,
    /// The rows shown when Held is on.
    pub held: usize,
    areas: BTreeMap<String, usize>,
    /// Every severity that has a row, worst first.
    pub severities: Vec<(String, usize)>,
    /// Every kind that has a row, by its tag.
    pub kinds: Vec<(String, usize)>,
}

impl Facets {
    pub fn tab(&self, tab: StateTab) -> usize {
        self.tabs.get(tab.slug()).copied().unwrap_or(0)
    }

    /// The rows shown when `chip` is on beside the chips that are on already.
    pub fn chip(&self, chip: Chip) -> usize {
        self.chips.get(&chip).copied().unwrap_or(0)
    }

    /// The rows shown when the area with this node id is the one picked.
    pub fn area(&self, node: &str) -> usize {
        self.areas.get(node).copied().unwrap_or(0)
    }
}

/// The rows shown when the Engine Check filter is on for the sample `keys`.
pub fn engine_check_rows(state: &TreeState, keys: &BTreeSet<String>) -> usize {
    rows_over(state, &state.view)
        .filter(|r| keys.contains(&r.site_key))
        .filter(|r| {
            let mut against = filters_against(&state.view, r).into_iter();
            against.all(|f| f == Filter::EngineCheck)
        })
        .count()
}

/// Count the rows read under the filters of `state`.
pub fn facets(state: &TreeState) -> Facets {
    let view = &state.view;
    let mut out = Facets::default();
    let mut severities: BTreeMap<(u8, String), usize> = BTreeMap::new();
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for row in rows_over(state, view) {
        out.over += 1;
        // Every severity and kind the table has stays in its list, at 0 when the other filters
        // leave none of it, so a choice never vanishes from under the pointer.
        let severity = severities
            .entry((severity_rank(&row.severity), row.severity.clone()))
            .or_default();
        let kind = kinds.entry(kind_tag_of(row).to_string()).or_default();
        let against = filters_against(view, row);
        let passes_but = |f: Filter| against.iter().all(|a| *a == f);
        if against.is_empty() {
            out.shown += 1;
        }
        if passes_but(Filter::Status) {
            for tab in StateTab::ALL.into_iter().filter(|t| t.holds(row)) {
                *out.tabs.entry(tab.slug()).or_default() += 1;
            }
        }
        if against.is_empty() {
            for chip in Chip::ALL.into_iter().filter(|c| c.holds(row)) {
                *out.chips.entry(chip).or_default() += 1;
            }
        }
        if passes_but(Filter::Area) {
            if let Some(area) = row.group_path.first() {
                *out.areas.entry(area.clone()).or_default() += 1;
            }
        }
        if passes_but(Filter::Held) && row.held.is_some() {
            out.held += 1;
        }
        *severity += usize::from(passes_but(Filter::Severity));
        *kind += usize::from(passes_but(Filter::Kind));
    }
    out.severities = severities.into_iter().map(|((_, s), n)| (s, n)).collect();
    out.kinds = kinds.into_iter().collect();
    out
}

/// The rows read that the table is over: those of the button that is on.
fn rows_over<'a>(
    state: &'a TreeState,
    view: &'a ViewState,
) -> impl Iterator<Item = &'a SiteRow> + 'a {
    state
        .loaded
        .values()
        .flat_map(|l| l.rows.iter())
        .map(|r| &**r)
        .filter(move |r| view.is_over(r))
}

/// The tree without what belongs under another button (#1624): the counts of every group are
/// taken down by the rows read that the table is not over, and a group with nothing else in it is
/// no group of this table. With no button above the table the tree is returned as it is.
///
/// The server counts every row of the inspection in its group, also the conventions. A group row
/// that says "12 sites" over 9 rows would be a number that does not match what it is over.
pub fn index_over(index: &TreeIndex, state: &TreeState) -> TreeIndex {
    if state.view.surface.is_none() {
        return index.clone();
    }
    let mut less: BTreeMap<String, NodeCountsView> = BTreeMap::new();
    for (sub, loaded) in &state.loaded {
        for row in loaded.rows.iter().filter(|r| !state.view.is_over(r)) {
            for node in index.path_to(sub) {
                count_row(less.entry(node).or_default(), row);
            }
        }
    }
    if less.is_empty() {
        return index.clone();
    }
    index.with_counts_less(&less)
}

fn count_row(c: &mut NodeCountsView, row: &SiteRow) {
    use camerata_api_types::review_view::Marker;
    let marked = |m: Marker| usize::from(row.markers.contains(&m));
    c.sites += 1;
    c.escalated += marked(Marker::Escalated);
    c.below_the_line += marked(Marker::Candidate);
    c.outliers += usize::from(is_outlier(row));
    c.new_since_decision += marked(Marker::NewSinceDecision);
    c.stale += marked(Marker::Stale);
    c.held += usize::from(row.held.is_some());
    c.decided += usize::from(row.decision.is_some());
    c.open += usize::from(row.decision.is_none());
}

/// The rows the table is over, read or not: every row of the tree less the ones read that belong
/// under another button. `None` while first pages are still coming, when the number would still
/// go down.
pub fn total_over(index: &TreeIndex, state: &TreeState) -> Option<usize> {
    if index.is_empty() || state.feed.pending() > 0 {
        return None;
    }
    let mut total = 0;
    let roots: Vec<String> = index.roots().map(|n| n.id.clone()).collect();
    for sub in roots.iter().flat_map(|r| index.subgroups_under(r)) {
        let loaded = state.loaded.get(&sub).filter(|l| l.first_page_in)?;
        let elsewhere = loaded
            .rows
            .iter()
            .filter(|r| !state.view.is_over(r))
            .count();
        total += loaded.total.max(loaded.rows.len()) - elsewhere;
    }
    Some(total)
}

/// Every row of the inspection, those under another button and those thrown out included, as the
/// tree of groups counts them: known before a single row is read. `None` for no tree.
pub fn rows_in(index: &TreeIndex) -> Option<usize> {
    if index.is_empty() {
        return None;
    }
    let subs = index.roots().flat_map(|r| index.subgroups_under(&r.id));
    let nodes = subs.filter_map(|id| index.node(&id));
    Some(nodes.map(|n| n.counts.sites).sum())
}

/// What the lines above the table need from it to say the same numbers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TableTotals {
    /// The critical and high rows the table is over.
    pub high: usize,
    /// The rows the table is over that the engine threw out itself. The strip counts none of them.
    pub thrown_out: usize,
    /// The rows of the inspection that belong under another button, by status.
    pub elsewhere: ReviewCounts,
}

/// Whether the reviewer ignored `row` and the client has not confirmed the risk.
fn waits_for_the_client(row: &SiteRow) -> bool {
    matches!(ack_state(row), AckState::Needed { .. })
}

impl TableTotals {
    /// `None` while first pages are still coming. A group that could not be read is left out: the
    /// table says so on a line of its own.
    pub fn of(state: &TreeState) -> Option<Self> {
        if state.loaded.is_empty() || state.feed.pending() > 0 {
            return None;
        }
        let mut out = Self::default();
        for row in state.loaded.values().flat_map(|l| l.rows.iter()) {
            let thrown_out = row.thrown_out_reason.is_some();
            if state.view.is_over(row) {
                out.high += usize::from(matches!(row.severity.as_str(), "critical" | "high"));
                out.thrown_out += usize::from(thrown_out);
            } else if !thrown_out {
                let c = &mut out.elsewhere;
                c.total += 1;
                *match tab_of(row) {
                    StateTab::All | StateTab::Unresolved => &mut c.unresolved,
                    StateTab::Confirmed => &mut c.confirmed,
                    StateTab::Ignored => &mut c.ignored,
                    StateTab::FalsePositive => &mut c.false_positive,
                    StateTab::TechDebt => &mut c.tech_debt,
                    StateTab::Merged => &mut c.merged,
                } += 1;
                c.awaiting_client += usize::from(waits_for_the_client(row));
            }
        }
        Some(out)
    }

    /// The server's counts of the whole inspection, down to the rows of the table: a convention
    /// needs no decision, so counted with them "Undecided" could never come to 0. What the
    /// release gate holds stays as the gate says it.
    pub fn of_the_table(&self, all: &ReviewCounts) -> ReviewCounts {
        let less = &self.elsewhere;
        ReviewCounts {
            total: all.total.saturating_sub(less.total),
            unresolved: all.unresolved.saturating_sub(less.unresolved),
            confirmed: all.confirmed.saturating_sub(less.confirmed),
            ignored: all.ignored.saturating_sub(less.ignored),
            awaiting_client: all.awaiting_client.saturating_sub(less.awaiting_client),
            false_positive: all.false_positive.saturating_sub(less.false_positive),
            tech_debt: all.tech_debt.saturating_sub(less.tech_debt),
            merged: all.merged.saturating_sub(less.merged),
            held: all.held,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::tree::state::LoadedSites;
    use crate::tree::tests::data;
    use crate::tree::views::visible_in;
    use crate::triage::KindSurface;
    use camerata_api_types::audit::FindingKind;

    /// Every row of the made-up inspection read.
    fn read_all() -> (TreeIndex, TreeState) {
        let index = TreeIndex::new(&data().tree);
        let mut state = TreeState::default();
        for sub in index.roots().flat_map(|r| index.subgroups_under(&r.id)) {
            let rows: Vec<Arc<SiteRow>> = data()
                .node_rows
                .get(&sub)
                .map(|ix| {
                    ix.iter()
                        .map(|&i| Arc::new(data().rows[i].clone()))
                        .collect()
                })
                .unwrap_or_default();
            state.loaded.insert(
                sub,
                LoadedSites {
                    total: rows.len(),
                    rows,
                    first_page_in: true,
                    ..LoadedSites::default()
                },
            );
        }
        (index, state)
    }

    fn shown_under(state: &TreeState, view: &ViewState) -> usize {
        rows_over(state, view)
            .filter(|r| visible_in(view, r))
            .count()
    }

    #[test]
    fn every_number_is_the_rows_its_button_shows() {
        let (_, mut state) = read_all();
        let some_row = rows_over(&state, &ViewState::default())
            .find(|r| r.held.is_some())
            .expect("a held row")
            .clone();
        for view in [
            ViewState::default(),
            ViewState::over(KindSurface::Queue),
            ViewState {
                query: some_row.rule_id.clone(),
                ..ViewState::default()
            },
            ViewState {
                tab: StateTab::Unresolved,
                held: true,
                ..ViewState::default()
            },
        ] {
            state.set_view(view.clone());
            let f = facets(&state);
            assert_eq!(f.shown, shown_under(&state, &view));
            for tab in StateTab::ALL {
                let pressed = ViewState {
                    tab,
                    ..view.clone()
                };
                assert_eq!(
                    f.tab(tab),
                    shown_under(&state, &pressed),
                    "{tab:?} {view:?}"
                );
            }
            for chip in Chip::ALL {
                let mut pressed = view.clone();
                pressed.chips.insert(chip);
                assert_eq!(f.chip(chip), shown_under(&state, &pressed), "{chip:?}");
            }
            let held = ViewState {
                held: true,
                ..view.clone()
            };
            assert_eq!(f.held, shown_under(&state, &held));
            for (severity, n) in &f.severities {
                let pressed = ViewState {
                    severity: Some(severity.clone()),
                    ..view.clone()
                };
                assert_eq!(*n, shown_under(&state, &pressed), "{severity}");
            }
            for (kind, n) in &f.kinds {
                let pressed = ViewState {
                    kind: Some(kind.clone()),
                    ..view.clone()
                };
                assert_eq!(*n, shown_under(&state, &pressed), "{kind}");
            }
        }
    }

    #[test]
    fn the_statuses_together_are_the_rows_under_all() {
        let (_, state) = read_all();
        let f = facets(&state);
        let one_by_one: usize = StateTab::ALL
            .into_iter()
            .filter(|t| *t != StateTab::All)
            .map(|t| f.tab(t))
            .sum();
        assert_eq!(one_by_one, f.tab(StateTab::All));
        assert_eq!(f.tab(StateTab::All), f.over);
    }

    /// The groups count what the table is over: a convention is in no count of the Queue, and a
    /// group with nothing but conventions is no group of it.
    #[test]
    fn the_groups_count_only_the_rows_the_table_is_over() {
        let (index, mut state) = read_all();
        let observed: camerata_api_types::audit::ConventionObservedKind =
            serde_json::from_value(serde_json::json!({
                "convention_option_id": "o", "convention_label": "One way",
            }))
            .expect("a kind");
        let sub = state.loaded.keys().next().expect("a group").clone();
        let entry = state.loaded.get_mut(&sub).expect("held");
        for row in &mut entry.rows {
            Arc::make_mut(row).kind = Some(FindingKind::ConventionObserved(observed.clone()));
        }
        let turned = entry.rows.len();
        state.set_view(ViewState::over(KindSurface::Queue));
        let over = index_over(&index, &state);
        assert!(over.node(&sub).is_none(), "nothing of it is in the Queue");
        let elsewhere = data().rows.len() - facets(&state).over;
        assert!(elsewhere >= turned && turned > 0);
        let sum = |ix: &TreeIndex| ix.roots().map(|n| n.counts.sites).sum::<usize>();
        assert_eq!(sum(&index) - sum(&over), elsewhere);
        assert_eq!(total_over(&index, &state), Some(facets(&state).over));
        // With no button above the table the tree is the server's.
        state.set_view(ViewState::default());
        assert_eq!(sum(&index_over(&index, &state)), sum(&index));
    }

    #[test]
    fn there_is_no_total_while_a_group_has_not_been_read() {
        let (index, mut state) = read_all();
        assert!(total_over(&index, &state).is_some());
        let sub = state.loaded.keys().next().expect("a group").clone();
        state.loaded.remove(&sub);
        assert_eq!(total_over(&index, &state), None);
    }

    /// The tester's points 5 and 22: 462 rows in the table and 503 in the line above it, of which
    /// 41 were conventions nobody has to decide.
    #[test]
    fn the_line_above_the_table_counts_the_rows_of_the_table() {
        let observed: camerata_api_types::audit::ConventionObservedKind =
            serde_json::from_value(serde_json::json!({
                "convention_option_id": "o", "convention_label": "One way",
            }))
            .expect("a kind");
        let index = TreeIndex::new(&data().tree);
        let mut state = TreeState::default();
        for sub in index.roots().flat_map(|r| index.subgroups_under(&r.id)) {
            let at = data().node_rows.get(&sub).cloned().unwrap_or_default();
            let rows: Vec<_> = at
                .iter()
                .map(|&i| {
                    let mut row = data().rows[i].clone();
                    // Every third row is a convention.
                    if i % 3 == 0 {
                        row.kind = Some(FindingKind::ConventionObserved(observed.clone()));
                    }
                    Arc::new(row)
                })
                .collect();
            let loaded = LoadedSites {
                total: rows.len(),
                rows,
                first_page_in: true,
                ..LoadedSites::default()
            };
            state.loaded.insert(sub, loaded);
        }
        state.view = ViewState::over(KindSurface::Queue);
        let totals = TableTotals::of(&state).expect("every row is read");
        assert!(totals.elsewhere.unresolved > 0, "conventions are undecided");
        let all = &data().shell.counts;
        let said = totals.of_the_table(all);
        let shown = facets(&state);
        assert_eq!(said.total + totals.thrown_out, shown.tab(StateTab::All));
        assert_eq!(
            said.unresolved + totals.thrown_out,
            shown.tab(StateTab::Unresolved)
        );
        assert_eq!(said.confirmed, shown.tab(StateTab::Confirmed));
        assert_eq!(said.ignored, shown.tab(StateTab::Ignored));
        assert_eq!(said.false_positive, shown.tab(StateTab::FalsePositive));
        assert_eq!(said.tech_debt, shown.tab(StateTab::TechDebt));
        assert_eq!(said.held, all.held, "the gate's own number");
        let high = ["critical", "high"].map(|s| {
            let of = shown.severities.iter().find(|(name, _)| name == s);
            of.map_or(0, |(_, n)| *n)
        });
        assert_eq!(totals.high, high.iter().sum::<usize>());
    }
}
