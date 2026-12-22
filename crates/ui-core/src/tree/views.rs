//! The review table's state tabs, chips and search (#1137): which rows the table shows.
//!
//! One pure judgment, [`visible_in`], answers "does this view show this row". A jump to another
//! finding asks [`reveal`] for the view that does, so the reviewer lands on the row and not on a
//! tab or a filter that hides it. Nothing here draws.

use std::collections::BTreeSet;

use camerata_api_types::decisions::DecisionState;
use camerata_api_types::review_view::{Marker, SiteRow};

/// One tab: a decision state, or Held, or every row.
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
    /// The release gate refuses these until they are decided.
    Held,
}

impl StateTab {
    /// Every tab, in the order they are drawn.
    pub const ALL: [StateTab; 8] = [
        Self::All,
        Self::Unresolved,
        Self::Confirmed,
        Self::Ignored,
        Self::FalsePositive,
        Self::TechDebt,
        Self::Merged,
        Self::Held,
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
            Self::Held => "Held",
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
            Self::Held => "held",
        }
    }

    /// Whether `row` belongs under this tab.
    pub fn holds(self, row: &SiteRow) -> bool {
        match self {
            Self::All => true,
            Self::Held => row.held.is_some(),
            other => other == tab_of(row),
        }
    }
}

/// The state tab a row sits under by its own decision (never Held or All: Held is a second
/// way to find a row, not a state of it).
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
    Outlier,
    PossibleDuplicate,
    PossibleFalsePositive,
}

impl Chip {
    pub const ALL: [Chip; 4] = [
        Self::Escalated,
        Self::Outlier,
        Self::PossibleDuplicate,
        Self::PossibleFalsePositive,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Escalated => "Escalated",
            Self::Outlier => "Outliers",
            Self::PossibleDuplicate => "Possible duplicates",
            Self::PossibleFalsePositive => "Possible false positives",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::Escalated => "escalated",
            Self::Outlier => "outlier",
            Self::PossibleDuplicate => "duplicate",
            Self::PossibleFalsePositive => "false-positive",
        }
    }

    fn marker(self) -> Marker {
        match self {
            Self::Escalated => Marker::Escalated,
            Self::Outlier => Marker::Outlier,
            Self::PossibleDuplicate => Marker::PossibleDuplicate,
            Self::PossibleFalsePositive => Marker::PossibleFalsePositive,
        }
    }

    pub fn holds(self, row: &SiteRow) -> bool {
        row.markers.contains(&self.marker())
    }
}

/// What the table shows: a tab, the chips on, and the words typed in the search box.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ViewState {
    pub tab: StateTab,
    pub chips: BTreeSet<Chip>,
    /// Empty shows every row. Otherwise every word must appear, in any order, in the row's rule
    /// id, file, headline or detail (case ignored).
    pub query: String,
}

impl ViewState {
    /// Nothing narrows the view.
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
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

/// Whether `view` shows `row`.
pub fn visible_in(view: &ViewState, row: &SiteRow) -> bool {
    view.tab.holds(row)
        && view.chips.iter().all(|c| c.holds(row))
        && matches_query(row, &view.query)
}

/// The view a jump to `row` should land on: `view` itself when it already shows the row, else the
/// least change that does. A tab that hides the row becomes the row's own tab; a chip the row
/// does not carry and a search that does not match it are cleared. Returns the new view and
/// whether anything changed.
pub fn reveal(view: &ViewState, row: &SiteRow) -> (ViewState, bool) {
    if visible_in(view, row) {
        return (view.clone(), false);
    }
    let mut next = view.clone();
    if !next.tab.holds(row) {
        next.tab = if StateTab::Held == next.tab {
            StateTab::All
        } else {
            tab_of(row)
        };
    }
    next.chips.retain(|c| c.holds(row));
    if !matches_query(row, &next.query) {
        next.query.clear();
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
                .filter(|t| !matches!(t, StateTab::All | StateTab::Held) && t.holds(&r))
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
            tab: StateTab::Held,
            ..ViewState::default()
        };
        assert!(visible_in(&held_view, &held));
        assert!(!visible_in(&held_view, &decided));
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
        };
        assert!(!visible_in(&hiding, &decided));
        let (next, changed) = reveal(&hiding, &decided);
        assert!(changed);
        assert!(visible_in(&next, &decided), "the row shows after the jump");
        assert_eq!(next.tab, tab_of(&decided), "the tab became the row's own");
        assert!(next.query.is_empty(), "the search that hid it is cleared");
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
    fn a_jump_out_of_the_held_tab_goes_to_all_so_the_row_still_shows() {
        let plain = row_where(|r| r.held.is_none());
        let held_tab = ViewState {
            tab: StateTab::Held,
            ..ViewState::default()
        };
        let (next, _) = reveal(&held_tab, &plain);
        assert!(visible_in(&next, &plain));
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
