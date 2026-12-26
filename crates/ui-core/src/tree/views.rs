//! The review table's state tabs, areas, chips and search (#1137, #1789): which rows the table shows.
//!
//! One pure judgment, [`visible_in`], answers "does this view show this row". A jump to another
//! finding asks [`reveal`] for the view that does, so the reviewer lands on the row and not on a
//! tab or a filter that hides it. Nothing here draws.

use std::collections::BTreeSet;
use std::sync::Arc;

use camerata_api_types::areas;
use camerata_api_types::decisions::DecisionState;
use camerata_api_types::review_view::{Marker, SiteRow};

use crate::triage::{surface_of_kind, KindSurface};

use super::kind_tag_of;
use super::state::{TreeIndex, TreeState};

/// One tab: a decision state, or every row. Held is not one of them: it is a filter of its own
/// ([`ViewState::held`]), so "held and unresolved" can be asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum StateTab {
    /// Every row.
    #[default]
    All,
    /// No decision yet (a row put back from the engine's thrown-out set counts: it is held until
    /// a ruling, so it still needs one).
    Unresolved,
    Confirmed,
    Ignored,
    FalsePositive,
    TechDebt,
    Merged,
}

impl StateTab {
    /// Every tab, in the order they are drawn.
    pub const ALL: [StateTab; 7] = [
        Self::All,
        Self::Unresolved,
        Self::Confirmed,
        Self::Ignored,
        Self::FalsePositive,
        Self::TechDebt,
        Self::Merged,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Unresolved => "Unresolved",
            Self::Confirmed => "Confirmed",
            Self::Ignored => "Ignored",
            Self::FalsePositive => "False positive",
            Self::TechDebt => "Tech debt",
            Self::Merged => "Merged",
        }
    }

    /// A stable id for element ids and test selectors.
    pub fn slug(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Unresolved => "unresolved",
            Self::Confirmed => "confirmed",
            Self::Ignored => "ignored",
            Self::FalsePositive => "false-positive",
            Self::TechDebt => "tech-debt",
            Self::Merged => "merged",
        }
    }

    /// Whether `row` belongs under this tab.
    pub fn holds(self, row: &SiteRow) -> bool {
        match self {
            Self::All => true,
            other => other == tab_of(row),
        }
    }
}

/// The state tab a row sits under by its own decision (never All).
pub fn tab_of(row: &SiteRow) -> StateTab {
    match row.decision.as_ref().map(|d| &d.state) {
        None | Some(DecisionState::EngineRestored) => StateTab::Unresolved,
        Some(DecisionState::Confirmed) => StateTab::Confirmed,
        Some(DecisionState::Ignored) => StateTab::Ignored,
        Some(DecisionState::FalsePositive) => StateTab::FalsePositive,
        Some(DecisionState::TechDebtNow | DecisionState::TechDebtLater) => StateTab::TechDebt,
        Some(DecisionState::MergedInto(_)) => StateTab::Merged,
    }
}

/// A chip: a mark a row must carry to show. Chips narrow the tab; with more than one on, a row
/// must carry every one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Chip {
    Escalated,
    /// A candidate for the reviewer's attention that the budget left below the line.
    Candidate,
    Outlier,
    PossibleDuplicate,
    PossibleFalsePositive,
}

impl Chip {
    pub const ALL: [Chip; 5] = [
        Self::Escalated,
        Self::Candidate,
        Self::Outlier,
        Self::PossibleDuplicate,
        Self::PossibleFalsePositive,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Escalated => "Escalated",
            Self::Candidate => "Below the line",
            Self::Outlier => "Outliers",
            Self::PossibleDuplicate => "Possible duplicates",
            Self::PossibleFalsePositive => "Possible false positives",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::Escalated => "escalated",
            Self::Candidate => "below-the-line",
            Self::Outlier => "outlier",
            Self::PossibleDuplicate => "duplicate",
            Self::PossibleFalsePositive => "false-positive",
        }
    }

    fn marker(self) -> Marker {
        match self {
            Self::Escalated => Marker::Escalated,
            Self::Candidate => Marker::Candidate,
            Self::Outlier => Marker::Outlier,
            Self::PossibleDuplicate => Marker::PossibleDuplicate,
            Self::PossibleFalsePositive => Marker::PossibleFalsePositive,
        }
    }

    pub fn holds(self, row: &SiteRow) -> bool {
        row.markers.contains(&self.marker())
    }
}

/// What the table shows: a tab, one area or all, the chips on, and the words typed in the search
/// box. A row must pass every one of them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ViewState {
    pub tab: StateTab,
    pub chips: BTreeSet<Chip>,
    /// Empty shows every row. Otherwise every word must appear, in any order, in the row's rule
    /// id, file, headline or detail (case ignored).
    pub query: String,
    /// The node id of the one area shown (`cat:ai`), or every area.
    pub area: Option<String>,
    /// The kinds of rows the table is over: what the button above it says (#1624). `None` is
    /// every row of the inspection (a table with no buttons above it). It is not a filter the
    /// reviewer set in the table, so Clear filters keeps it and it does not narrow the view.
    pub surface: Option<KindSurface>,
    /// Only the rows the release gate refuses until they are decided, whatever their status.
    pub held: bool,
    /// Only the rows of this severity (`high`).
    pub severity: Option<String>,
    /// Only the rows of this kind, by its tag (`defect`, `unspecified`).
    pub kind: Option<String>,
    /// Only the rows of this Engine Check sample, by site key.
    pub engine_check: Option<Arc<BTreeSet<String>>>,
}

impl ViewState {
    /// A view of one kind of rows, with nothing narrowed.
    pub fn over(surface: KindSurface) -> Self {
        Self {
            surface: Some(surface),
            ..Self::default()
        }
    }

    /// Nothing narrows the view.
    pub fn is_default(&self) -> bool {
        *self == self.cleared()
    }

    /// The view with every filter off, over the same rows.
    pub fn cleared(&self) -> Self {
        Self {
            surface: self.surface,
            ..Self::default()
        }
    }

    /// Whether `row` is of the kind the table is over.
    pub fn is_over(&self, row: &SiteRow) -> bool {
        self.surface.is_none_or(|s| surface_of_row(row) == s)
    }

    /// Whether a filter is on whose rows only the server can release: the hold, a chip's mark and
    /// the sample are its to change, not the decision's.
    pub fn follows_the_server(&self) -> bool {
        self.held || self.engine_check.is_some() || !self.chips.is_empty()
    }
}

/// The button a row belongs under, by its kind and nothing else.
pub fn surface_of_row(row: &SiteRow) -> KindSurface {
    surface_of_kind(row.kind.as_ref())
}

/// One area of the tree, as the table's area filter shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AreaChoice {
    /// The area's node id, what [`ViewState::area`] holds.
    pub node: String,
    pub label: String,
    /// The findings that still need a decision. A row the engine ruled out is not one of them,
    /// though the Unresolved tab lists it.
    pub open: usize,
    pub sites: usize,
}

/// The areas of the tree in the order of the one list, each with how many findings are open. The
/// counts are the server's for the whole inspection, also while rows are still being read.
pub fn area_choices(index: &TreeIndex) -> Vec<AreaChoice> {
    let mut nodes: Vec<_> = index.roots().collect();
    nodes.sort_by_key(|n| areas::rank_of_node_id(&n.id));
    nodes
        .into_iter()
        .map(|n| AreaChoice {
            node: n.id.clone(),
            label: n.label.clone(),
            open: n.counts.open,
            sites: n.counts.sites,
        })
        .collect()
}

/// [`area_choices`] over the rows of the button that is on: the rows read that belong under
/// another button are taken out of the server's counts, so an area's number is the number of open
/// rows the table has for it.
pub fn area_choices_in(index: &TreeIndex, state: &TreeState) -> Vec<AreaChoice> {
    let mut choices = area_choices(index);
    if state.view.surface.is_none() {
        return choices;
    }
    for row in state.loaded.values().flat_map(|l| l.rows.iter()) {
        if state.view.is_over(row) {
            continue;
        }
        let area = row.group_path.first();
        if let Some(choice) = choices.iter_mut().find(|c| Some(&c.node) == area) {
            choice.sites = choice.sites.saturating_sub(1);
            choice.open = choice
                .open
                .saturating_sub(usize::from(row.decision.is_none()));
        }
    }
    choices
}

/// Whether `row` is in the area with the node id `area`.
fn in_area(row: &SiteRow, area: &str) -> bool {
    row.group_path.first().is_some_and(|node| node == area)
}

/// Whether the search words all appear in the row.
pub fn matches_query(row: &SiteRow, query: &str) -> bool {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return true;
    }
    let hay = format!(
        "{} {}:{} {} {}",
        row.rule_id, row.path, row.line, row.headline, row.detail
    )
    .to_lowercase();
    words.iter().all(|w| hay.contains(w.as_str()))
}

/// One filter of the view, for the judgments that ask which of them hides a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    Status,
    Held,
    Chips,
    Severity,
    Kind,
    EngineCheck,
    Search,
    Area,
}

/// The filters of `view` that `row` does not pass. A row on another button's list is not asked
/// here ([`ViewState::is_over`]).
pub fn filters_against(view: &ViewState, row: &SiteRow) -> Vec<Filter> {
    [
        (Filter::Status, view.tab.holds(row)),
        (Filter::Held, !view.held || row.held.is_some()),
        (Filter::Chips, view.chips.iter().all(|c| c.holds(row))),
        (
            Filter::Severity,
            view.severity.as_ref().is_none_or(|s| *s == row.severity),
        ),
        (
            Filter::Kind,
            view.kind.as_deref().is_none_or(|k| k == kind_tag_of(row)),
        ),
        (
            Filter::EngineCheck,
            view.engine_check
                .as_ref()
                .is_none_or(|keys| keys.contains(&row.site_key)),
        ),
        (
            Filter::Area,
            view.area.as_deref().is_none_or(|area| in_area(row, area)),
        ),
        (Filter::Search, matches_query(row, &view.query)),
    ]
    .into_iter()
    .filter(|(_, passes)| !passes)
    .map(|(filter, _)| filter)
    .collect()
}

/// Whether `view` shows `row`.
pub fn visible_in(view: &ViewState, row: &SiteRow) -> bool {
    // The same tests as `filters_against`, cheapest first and stopping at the first that fails:
    // this runs for every row of the inspection on every draw.
    view.is_over(row)
        && view.tab.holds(row)
        && (!view.held || row.held.is_some())
        && view.severity.as_ref().is_none_or(|s| *s == row.severity)
        && view.kind.as_deref().is_none_or(|k| k == kind_tag_of(row))
        && view.area.as_deref().is_none_or(|area| in_area(row, area))
        && view.chips.iter().all(|c| c.holds(row))
        && view
            .engine_check
            .as_ref()
            .is_none_or(|keys| keys.contains(&row.site_key))
        && matches_query(row, &view.query)
}

/// The view a jump to `row` should land on: `view` itself when it already shows the row, else the
/// least change that does. A tab that hides the row becomes the row's own tab; every other filter
/// the row does not pass is cleared. Returns the new view and whether anything changed. A row of
/// another button's list has no such view: ask [`ViewState::is_over`] first.
pub fn reveal(view: &ViewState, row: &SiteRow) -> (ViewState, bool) {
    if visible_in(view, row) {
        return (view.clone(), false);
    }
    let mut next = view.clone();
    for filter in filters_against(view, row) {
        match filter {
            Filter::Status => next.tab = tab_of(row),
            Filter::Held => next.held = false,
            Filter::Chips => next.chips.retain(|c| c.holds(row)),
            Filter::Severity => next.severity = None,
            Filter::Kind => next.kind = None,
            Filter::EngineCheck => next.engine_check = None,
            Filter::Search => next.query.clear(),
            Filter::Area => next.area = None,
        }
    }
    (next, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::review_fixtures::dataset_base;

    fn rows() -> Vec<SiteRow> {
        dataset_base().rows
    }

    fn row_where(f: impl Fn(&SiteRow) -> bool) -> SiteRow {
        rows().into_iter().find(f).expect("a fixture row")
    }

    #[test]
    fn the_default_view_shows_every_row() {
        let view = ViewState::default();
        assert!(view.is_default());
        assert!(rows().iter().all(|r| visible_in(&view, r)));
    }

    #[test]
    fn every_row_sits_under_exactly_one_state_tab() {
        for r in rows() {
            let under: Vec<_> = StateTab::ALL
                .iter()
                .filter(|t| !matches!(t, StateTab::All) && t.holds(&r))
                .collect();
            assert_eq!(under.len(), 1, "{} sits under {under:?}", r.site_key);
        }
    }

    #[test]
    fn a_tab_shows_only_its_own_rows_and_held_shows_the_held_ones() {
        let unresolved = ViewState {
            tab: StateTab::Unresolved,
            ..ViewState::default()
        };
        let decided = row_where(|r| r.decision.is_some() && r.held.is_none());
        assert!(!visible_in(&unresolved, &decided));
        let held = row_where(|r| r.held.is_some());
        let held_view = ViewState {
            held: true,
            ..ViewState::default()
        };
        assert!(visible_in(&held_view, &held));
        assert!(!visible_in(&held_view, &decided));
    }

    /// Held is a filter beside the status, so the two can be asked together (#1624).
    #[test]
    fn held_goes_together_with_a_status() {
        let held_open = row_where(|r| r.held.is_some() && r.decision.is_none());
        let open_only = row_where(|r| r.held.is_none() && r.decision.is_none());
        let both = ViewState {
            tab: StateTab::Unresolved,
            held: true,
            ..ViewState::default()
        };
        assert!(visible_in(&both, &held_open));
        assert!(!visible_in(&both, &open_only));
        let elsewhere = ViewState {
            tab: StateTab::Confirmed,
            ..both
        };
        assert!(!visible_in(&elsewhere, &held_open));
    }

    #[test]
    fn severity_kind_and_the_sample_each_show_only_their_own_rows() {
        let all = rows();
        let high = row_where(|r| r.severity == "high");
        let by_severity = ViewState {
            severity: Some("high".into()),
            ..ViewState::default()
        };
        assert!(all
            .iter()
            .all(|r| visible_in(&by_severity, r) == (r.severity == "high")));
        // A row that came with no kind can be asked for by name.
        let mut no_kind = high.clone();
        no_kind.kind = None;
        let by_kind = ViewState {
            kind: Some("unspecified".into()),
            ..ViewState::default()
        };
        assert!(visible_in(&by_kind, &no_kind));
        let defect = row_where(|r| kind_tag_of(r) == "defect");
        assert!(!visible_in(&by_kind, &defect));
        let sample = ViewState {
            engine_check: Some(Arc::new([high.site_key.clone()].into())),
            ..ViewState::default()
        };
        assert!(all
            .iter()
            .all(|r| visible_in(&sample, r) == (r.site_key == high.site_key)));
    }

    /// What the button above the table says is not a filter of the table: it stays when the
    /// filters are cleared, and it alone does not make the table "narrowed".
    #[test]
    fn the_button_above_the_table_is_kept_when_the_filters_are_cleared() {
        let queue = ViewState::over(KindSurface::Queue);
        assert!(queue.is_default());
        let mut narrowed = queue.clone();
        narrowed.query = "words".into();
        narrowed.held = true;
        assert!(!narrowed.is_default());
        assert_eq!(narrowed.cleared(), queue);
    }

    #[test]
    fn every_row_is_under_exactly_one_button() {
        for r in rows() {
            let under = KindSurface::all()
                .into_iter()
                .filter(|s| visible_in(&ViewState::over(*s), &r))
                .count();
            assert_eq!(under, 1, "{}", r.site_key);
        }
    }

    #[test]
    fn a_view_shows_a_row_exactly_when_no_filter_is_against_it() {
        let outlier = row_where(|r| r.markers.contains(&Marker::Outlier));
        let view = ViewState {
            tab: tab_of(&outlier),
            chips: [Chip::Outlier].into(),
            severity: Some(outlier.severity.clone()),
            ..ViewState::default()
        };
        for r in rows() {
            assert_eq!(visible_in(&view, &r), filters_against(&view, &r).is_empty());
        }
    }

    #[test]
    fn a_chip_narrows_and_two_chips_need_both() {
        let outlier = row_where(|r| r.markers.contains(&Marker::Outlier));
        let one = ViewState {
            chips: [Chip::Outlier].into(),
            ..ViewState::default()
        };
        assert!(visible_in(&one, &outlier));
        let plain = row_where(|r| r.markers.is_empty());
        assert!(!visible_in(&one, &plain));
        let both = ViewState {
            chips: [Chip::Outlier, Chip::Escalated].into(),
            ..ViewState::default()
        };
        let only_outlier = row_where(|r| {
            r.markers.contains(&Marker::Outlier) && !r.markers.contains(&Marker::Escalated)
        });
        assert!(!visible_in(&both, &only_outlier));
    }

    #[test]
    fn search_needs_every_word_in_any_order_and_ignores_case() {
        let r = rows().remove(0);
        let word = r.rule_id.to_uppercase();
        let view = |q: &str| ViewState {
            query: q.to_string(),
            ..ViewState::default()
        };
        assert!(visible_in(&view(&word), &r));
        assert!(visible_in(
            &view(&format!("  {} {}", r.path, word.to_lowercase())),
            &r
        ));
        assert!(!visible_in(&view(&format!("{word} zzzz-not-here")), &r));
    }

    #[test]
    fn a_jump_to_a_hidden_row_switches_the_tab_and_clears_what_hides_it() {
        let decided = row_where(|r| r.decision.is_some() && r.held.is_none());
        let hiding = ViewState {
            tab: StateTab::Unresolved,
            chips: [Chip::Escalated].into(),
            query: "zzzz-not-here".into(),
            area: Some("cat:not-its-area".into()),
            held: true,
            kind: Some("no-such-kind".into()),
            severity: Some("no-such-severity".into()),
            engine_check: Some(Arc::new(BTreeSet::new())),
            ..ViewState::default()
        };
        assert!(!visible_in(&hiding, &decided));
        let (next, changed) = reveal(&hiding, &decided);
        assert!(changed);
        assert!(visible_in(&next, &decided), "the row shows after the jump");
        assert_eq!(next.tab, tab_of(&decided), "the tab became the row's own");
        assert!(next.query.is_empty(), "the search that hid it is cleared");
        assert_eq!(next.area, None, "the area that hid it is cleared");
    }

    #[test]
    fn an_area_shows_only_its_own_rows_together_with_the_tab_the_chips_and_the_search() {
        let all = rows();
        let area = row_where(|r| r.markers.contains(&Marker::Outlier) && r.decision.is_none())
            .group_path[0]
            .clone();
        let in_view = |view: &ViewState| -> Vec<SiteRow> {
            let shown = all.iter().filter(|r| visible_in(view, r));
            shown.cloned().collect()
        };
        let only = ViewState {
            area: Some(area.clone()),
            ..ViewState::default()
        };
        assert!(!only.is_default());
        let of_area = in_view(&only);
        assert!(!of_area.is_empty() && of_area.len() < all.len());
        assert!(of_area.iter().all(|r| r.group_path[0] == area));

        let narrow = ViewState {
            tab: StateTab::Unresolved,
            chips: [Chip::Outlier].into(),
            ..only
        };
        let narrowed = in_view(&narrow);
        assert!(!narrowed.is_empty() && narrowed.len() < of_area.len());
        assert!(narrowed.iter().all(|r| r.group_path[0] == area
            && r.decision.is_none()
            && r.markers.contains(&Marker::Outlier)));
        let search = ViewState {
            query: narrowed[0].path.clone(),
            ..narrow
        };
        assert!(in_view(&search).contains(&narrowed[0]));
        assert!(in_view(&search).len() <= narrowed.len());
    }

    /// The number on each area is the number of rows the Unresolved tab shows in it.
    #[test]
    fn every_area_says_how_many_findings_are_open_in_it() {
        let data = dataset_base();
        let index = TreeIndex::new(&data.tree);
        let choices = area_choices(&index);
        let roots: BTreeSet<&str> = index.roots().map(|n| n.id.as_str()).collect();
        assert_eq!(choices.len(), roots.len());
        for choice in &choices {
            let view = ViewState {
                tab: StateTab::Unresolved,
                area: Some(choice.node.clone()),
                ..ViewState::default()
            };
            let shown = data.rows.iter().filter(|r| visible_in(&view, r)).count();
            assert_eq!(choice.open, shown, "{}", choice.label);
        }
        assert!(choices.iter().any(|c| c.open > 0 && c.open < c.sites));
    }

    #[test]
    fn a_jump_inside_the_area_keeps_it() {
        let row = row_where(|r| r.decision.is_some());
        let view = ViewState {
            tab: StateTab::Unresolved,
            area: Some(row.group_path[0].clone()),
            ..ViewState::default()
        };
        let (next, changed) = reveal(&view, &row);
        assert!(changed);
        assert_eq!(next.area, view.area);
    }

    #[test]
    fn a_jump_to_a_visible_row_changes_nothing() {
        let r = rows().remove(0);
        let view = ViewState::default();
        let (next, changed) = reveal(&view, &r);
        assert!(!changed);
        assert_eq!(next, view);
    }

    #[test]
    fn a_jump_to_a_row_that_is_not_held_turns_held_off_and_keeps_the_status() {
        let plain = row_where(|r| r.held.is_none());
        let held = ViewState {
            held: true,
            ..ViewState::default()
        };
        let (next, _) = reveal(&held, &plain);
        assert!(visible_in(&next, &plain));
        assert!(!next.held);
        assert_eq!(next.tab, StateTab::All);
    }

    #[test]
    fn a_chip_the_row_does_not_carry_is_dropped_and_one_it_carries_stays() {
        let outlier = row_where(|r| {
            r.markers.contains(&Marker::Outlier) && !r.markers.contains(&Marker::Escalated)
        });
        let view = ViewState {
            chips: [Chip::Outlier, Chip::Escalated].into(),
            ..ViewState::default()
        };
        let (next, changed) = reveal(&view, &outlier);
        assert!(changed);
        assert_eq!(next.chips, [Chip::Outlier].into());
    }
}
