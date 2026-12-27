//! The filter buttons over the inspection's one table (#1624), as pure logic.
//!
//! ```text
//! [ Queue 460 ] [ Conventions 39 ] [ No convention 1 ] [ Not assessed 1 ] [ Rule options 65 ]
//! ```
//!
//! The page shows one list, and one [`InspectionView`] says what is in it. This registry is the
//! only place that knows which buttons there are, what each is called, what it holds and what a
//! press on a row there means: the button row, the palette and the page read it, so a button can
//! not be drawn in one and missing in the other.
//!
//! The findings of an inspection are split over four of the views ([`KindSurface`]), each finding
//! in one. The number on a button is the rows its list shows, which is not always the findings of
//! its kind: a convention with exceptions is a row of the conventions, and its exceptions are
//! findings of the Queue ([`ViewCounts::of_lists`]). The rule options and the patterns are not
//! findings (a rule, a comparison of services).

use crate::adopt::{adoptable_conventions, split_rules};
use crate::triage::{surface_counts, FindingView, KindSurface};

/// What the one table of the Inspection page shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum InspectionView {
    /// The defects and deviations: the rows that are triaged. An inspection opens here.
    #[default]
    Queue,
    /// The conventions the code follows, each to adopt or skip.
    Conventions,
    /// The rules the code is split on, each to rule on.
    NoConvention,
    /// The rules that could not be judged. Nothing is decided here.
    NotAssessed,
    /// The rules with more than one option, each with the option it was judged against.
    RuleOptions,
    /// Where the services of a project with several repositories differ. An observation.
    Patterns,
}

/// What a tick (or a decision key) on a row of a view stands for. A page that shows one table for
/// several things must never let a tick made for one of them reach the action of another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TickMeans {
    /// A finding, for a triage decision.
    Triage,
    /// A rule, for the decision on its standard. Never a triage decision.
    Rule,
    /// The view has nothing to tick.
    Nothing,
}

impl InspectionView {
    /// Every view, in the order of the buttons.
    pub const ALL: [InspectionView; 6] = [
        Self::Queue,
        Self::Conventions,
        Self::NoConvention,
        Self::NotAssessed,
        Self::RuleOptions,
        Self::Patterns,
    ];

    /// The button's words.
    pub fn label(self) -> &'static str {
        match self {
            Self::Queue => KindSurface::Queue.label(),
            Self::Conventions => KindSurface::Conventions.label(),
            Self::NoConvention => KindSurface::NoConvention.label(),
            Self::NotAssessed => KindSurface::NotAssessed.label(),
            Self::RuleOptions => "Rule options",
            Self::Patterns => "Patterns across services",
        }
    }

    /// A stable id for element ids and test selectors.
    pub fn slug(self) -> &'static str {
        match self {
            Self::Queue => "queue",
            Self::Conventions => "conventions",
            Self::NoConvention => "no-convention",
            Self::NotAssessed => "not-assessed",
            Self::RuleOptions => "rule-options",
            Self::Patterns => "patterns",
        }
    }

    /// What the button shows, for its tooltip.
    pub fn tip(self) -> &'static str {
        match self {
            Self::Queue => "The findings to triage: defects and deviations.",
            Self::Conventions => {
                "The conventions the code follows. Nothing is wrong here: adopt them or skip them."
            }
            Self::NoConvention => {
                "The rules the code is split on. Accept an option or leave it to the client."
            }
            Self::NotAssessed => "The rules that could not be judged, and why.",
            Self::RuleOptions => {
                "Every rule with more than one option, also those with no findings: which option each was judged against and why."
            }
            Self::Patterns => {
                "Where the services of this project differ on a rule. An observation, in no count."
            }
        }
    }

    /// What a tick on a row of this view stands for.
    pub fn tick_means(self) -> TickMeans {
        match self {
            Self::Queue => TickMeans::Triage,
            Self::Conventions | Self::NoConvention | Self::RuleOptions => TickMeans::Rule,
            Self::NotAssessed | Self::Patterns => TickMeans::Nothing,
        }
    }

    /// The kinds of findings the view holds, when it holds findings.
    pub fn surface(self) -> Option<KindSurface> {
        match self {
            Self::Queue => Some(KindSurface::Queue),
            Self::Conventions => Some(KindSurface::Conventions),
            Self::NoConvention => Some(KindSurface::NoConvention),
            Self::NotAssessed => Some(KindSurface::NotAssessed),
            Self::RuleOptions | Self::Patterns => None,
        }
    }

    /// The view that holds the findings of `surface`.
    pub fn of_surface(surface: KindSurface) -> Self {
        match surface {
            KindSurface::Queue => Self::Queue,
            KindSurface::Conventions => Self::Conventions,
            KindSurface::NoConvention => Self::NoConvention,
            KindSurface::NotAssessed => Self::NotAssessed,
        }
    }

    /// The digit that switches to the view: its place in the row.
    pub fn digit(self) -> char {
        match self {
            Self::Queue => '1',
            Self::Conventions => '2',
            Self::NoConvention => '3',
            Self::NotAssessed => '4',
            Self::RuleOptions => '5',
            Self::Patterns => '6',
        }
    }
}

/// How many rows each view holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ViewCounts {
    pub queue: usize,
    pub conventions: usize,
    pub no_convention: usize,
    pub not_assessed: usize,
    pub rule_options: usize,
    /// `None` for a project of one repository: there is nothing to compare, and no button.
    pub patterns: Option<usize>,
}

impl ViewCounts {
    /// The rows each list of `findings` shows. The rule options and the patterns are counted by
    /// their own lists.
    ///
    /// The conventions and the split rules are listed by rule: a convention is a row whether it
    /// was observed clean or only through its exceptions, which stay in the Queue.
    pub fn of_lists(findings: &[FindingView]) -> Self {
        Self {
            conventions: adoptable_conventions(findings).len(),
            no_convention: split_rules(findings).len(),
            ..Self::of_surfaces(&surface_counts(findings))
        }
    }

    /// The Queue's number: the rows its table is over.
    ///
    /// The table also has the rows the engine threw out itself, among them those a reviewer
    /// restored and still has to decide, and the rows a reviewer added. `findings`, the report's
    /// list, has none of them. So the table's own number counts once it has `read` every row, and
    /// until then the number of rows `in_tree`, less those the report puts under another button.
    /// The report's own number stands only until the tree is there.
    pub fn with_table(
        mut self,
        findings: &[FindingView],
        read: Option<usize>,
        in_tree: Option<usize>,
    ) -> Self {
        let elsewhere = || {
            let reported = Self::of_surfaces(&surface_counts(findings)).queue;
            findings.len() - reported
        };
        if let Some(rows) = read.or_else(|| in_tree.map(|all| all.saturating_sub(elsewhere()))) {
            self.queue = rows;
        }
        self
    }

    /// The counts of the four kinds of findings, as `surface_counts` returns them.
    pub fn of_surfaces(counts: &[(KindSurface, usize)]) -> Self {
        let of = |s: KindSurface| {
            counts
                .iter()
                .find(|(surface, _)| *surface == s)
                .map_or(0, |(_, n)| *n)
        };
        Self {
            queue: of(KindSurface::Queue),
            conventions: of(KindSurface::Conventions),
            no_convention: of(KindSurface::NoConvention),
            not_assessed: of(KindSurface::NotAssessed),
            rule_options: 0,
            patterns: None,
        }
    }

    /// The rows of `view`; `None` when it has no button on this inspection.
    pub fn of(&self, view: InspectionView) -> Option<usize> {
        match view {
            InspectionView::Queue => Some(self.queue),
            InspectionView::Conventions => Some(self.conventions),
            InspectionView::NoConvention => Some(self.no_convention),
            InspectionView::NotAssessed => Some(self.not_assessed),
            InspectionView::RuleOptions => Some(self.rule_options),
            InspectionView::Patterns => self.patterns,
        }
    }
}

/// The buttons of this inspection with their numbers, in order.
pub fn view_buttons(counts: &ViewCounts) -> Vec<(InspectionView, usize)> {
    InspectionView::ALL
        .into_iter()
        .filter_map(|v| counts.of(v).map(|n| (v, n)))
        .collect()
}

/// The view to show: `wanted`, or the Queue when this inspection has no button for it (the
/// patterns of the project before, on a project of one repository).
pub fn view_to_show(wanted: InspectionView, counts: &ViewCounts) -> InspectionView {
    if counts.of(wanted).is_some() {
        wanted
    } else {
        InspectionView::Queue
    }
}

/// The view a key switches to: `1` to `6`, only when no text field holds the focus and no
/// modifier is held, and only to a view that has a button.
pub fn view_for_key(
    key: &str,
    ctrl_alt_meta: bool,
    text_focused: bool,
    counts: &ViewCounts,
) -> Option<InspectionView> {
    if text_focused || ctrl_alt_meta {
        return None;
    }
    InspectionView::ALL
        .into_iter()
        .find(|v| key.len() == 1 && key.starts_with(v.digit()))
        .filter(|v| counts.of(*v).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn counts(patterns: Option<usize>) -> ViewCounts {
        ViewCounts {
            rule_options: 65,
            patterns,
            ..ViewCounts::of_surfaces(&[
                (KindSurface::Queue, 460),
                (KindSurface::Conventions, 39),
                (KindSurface::NoConvention, 1),
                (KindSurface::NotAssessed, 2),
            ])
        }
    }

    #[test]
    fn every_view_has_its_own_name_id_and_digit() {
        let labels: BTreeSet<&str> = InspectionView::ALL.iter().map(|v| v.label()).collect();
        let slugs: BTreeSet<&str> = InspectionView::ALL.iter().map(|v| v.slug()).collect();
        let digits: BTreeSet<char> = InspectionView::ALL.iter().map(|v| v.digit()).collect();
        assert_eq!(labels.len(), 6);
        assert_eq!(slugs.len(), 6);
        assert_eq!(digits.len(), 6);
    }

    #[test]
    fn an_inspection_opens_on_the_queue_and_the_button_is_called_queue() {
        assert_eq!(InspectionView::default(), InspectionView::Queue);
        assert_eq!(InspectionView::Queue.label(), "Queue");
        assert_eq!(view_buttons(&counts(None))[0], (InspectionView::Queue, 460));
    }

    #[test]
    fn the_patterns_have_a_button_only_with_several_repositories() {
        let one: Vec<_> = view_buttons(&counts(None)).iter().map(|b| b.0).collect();
        assert_eq!(one, InspectionView::ALL[..5]);
        let several: Vec<_> = view_buttons(&counts(Some(0))).iter().map(|b| b.0).collect();
        assert_eq!(several, InspectionView::ALL);
    }

    /// The findings themselves add up to the total. A convention known only through its exceptions
    /// is one row more: it is listed with the conventions, and its exceptions are in the Queue.
    #[test]
    fn a_button_counts_the_rows_of_its_list_and_every_finding_is_under_one() {
        let row = |rule: &str, more: serde_json::Value| -> FindingView {
            let mut row = serde_json::json!({
                "repo": "acme/portal", "path": "src/a.rs", "line": 1, "rule_id": rule,
                "severity": "info", "snippet": "", "detail": "",
            });
            for (k, v) in more.as_object().expect("an object") {
                row[k] = v.clone();
            }
            serde_json::from_value(row).expect("a finding")
        };
        let deviation = serde_json::json!({
            "kind": "deviation", "convention_option_id": "a", "convention_label": "The usual way",
            "assessed_sites": 11, "deviating_sites": 2,
        });
        let findings = [
            row("R-1", serde_json::json!({ "kind": "defect" })),
            row("R-2", deviation.clone()),
            row("R-2", deviation),
            row(
                "R-3",
                serde_json::json!({ "kind": "convention_observed", "convention_option_id": "x",
                    "convention_label": "Another way" }),
            ),
            row(
                "R-4",
                serde_json::json!({ "kind": "no_convention", "observed_options": [] }),
            ),
        ];
        let by_kind = surface_counts(&findings);
        assert_eq!(
            by_kind.iter().map(|(_, n)| n).sum::<usize>(),
            findings.len()
        );
        let counts = ViewCounts::of_lists(&findings);
        assert_eq!((counts.queue, counts.no_convention), (3, 1));
        assert_eq!(
            counts.conventions, 2,
            "R-3, and R-2 with its two exceptions"
        );
        assert_eq!(counts.not_assessed, 0);

        // Two rows more in the tree than in the report: the Queue's, said before a row is read.
        assert_eq!(counts.with_table(&findings, None, None).queue, 3);
        let in_tree = Some(findings.len() + 2);
        assert_eq!(counts.with_table(&findings, None, in_tree).queue, 5);
        assert_eq!(counts.with_table(&findings, Some(6), in_tree).queue, 6);
    }

    #[test]
    fn a_surface_and_its_view_name_each_other() {
        for surface in KindSurface::all() {
            let view = InspectionView::of_surface(surface);
            assert_eq!(view.surface(), Some(surface));
            assert_eq!(view.label(), surface.label());
        }
    }

    #[test]
    fn only_the_queue_takes_triage_ticks() {
        for view in InspectionView::ALL {
            assert_eq!(
                view.tick_means() == TickMeans::Triage,
                view == InspectionView::Queue,
                "{}",
                view.label()
            );
        }
    }

    #[test]
    fn a_view_without_a_button_shows_the_queue() {
        let one_repo = counts(None);
        assert_eq!(
            view_to_show(InspectionView::Patterns, &one_repo),
            InspectionView::Queue
        );
        assert_eq!(
            view_to_show(InspectionView::RuleOptions, &one_repo),
            InspectionView::RuleOptions
        );
    }

    #[test]
    fn a_digit_switches_only_outside_a_text_field_and_only_to_a_button_that_is_there() {
        let one_repo = counts(None);
        assert_eq!(
            view_for_key("2", false, false, &one_repo),
            Some(InspectionView::Conventions)
        );
        assert_eq!(view_for_key("2", true, false, &one_repo), None);
        assert_eq!(view_for_key("2", false, true, &one_repo), None);
        assert_eq!(view_for_key("6", false, false, &one_repo), None);
        assert_eq!(view_for_key("22", false, false, &one_repo), None);
        assert_eq!(view_for_key("c", false, false, &one_repo), None);
    }
}
