//! The review shell: the lane switcher and the progress strip (spec section 4).
//!
//! ```text
//! [ Tree 1,204 undecided ] [ Escalations 347 ] [ Engine Check 50 ] [ Flat view ] [ Settings ] [ AI ]
//! Undecided 1,204 of 30,112 . Confirmed 27,900 . Ignored 600 . FP 310 . Tech debt 98 . Held 3
//! ```

use camerata_api_types::review_view::{FixHeadline, LaneCounts, ReviewCounts, TaskHeadline};

use crate::progress::progress_text;
use crate::triage::TriageCounts;

use super::thousands;

/// One lane of the review screen. `1` to `6` switch to them in this order. The AI lane (#759)
/// shows only for a run with AI use ([`lane_can_show`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lane {
    Tree,
    Escalations,
    EngineCheck,
    Flat,
    Settings,
    Ai,
}

impl Lane {
    /// Every lane, in switcher order.
    pub const ALL: [Lane; 6] = [
        Self::Tree,
        Self::Escalations,
        Self::EngineCheck,
        Self::Flat,
        Self::Settings,
        Self::Ai,
    ];

    /// The tab's name.
    pub fn label(self) -> &'static str {
        match self {
            Self::Tree => "Tree",
            Self::Escalations => "Escalations",
            Self::EngineCheck => "Engine Check",
            Self::Flat => "Flat view",
            Self::Settings => "Settings",
            Self::Ai => "AI",
        }
    }

    /// The digit that switches to the lane.
    pub fn digit(self) -> char {
        match self {
            Self::Tree => '1',
            Self::Escalations => '2',
            Self::EngineCheck => '3',
            Self::Flat => '4',
            Self::Settings => '5',
            Self::Ai => '6',
        }
    }

    /// A stable id for element ids and test selectors.
    pub fn slug(self) -> &'static str {
        match self {
            Self::Tree => "tree",
            Self::Escalations => "escalations",
            Self::EngineCheck => "engine-check",
            Self::Flat => "flat",
            Self::Settings => "settings",
            Self::Ai => "ai",
        }
    }

    /// Whether the lane's screen is built. The tabs of a lane that is not show and say so.
    pub fn is_built(self) -> bool {
        matches!(self, Self::Tree | Self::Flat | Self::Ai)
    }
}

/// Whether `lane` can show for the run whose lane counts are `lanes` (`None` while the shell is
/// still loading): every lane but the AI lane always can; the AI lane only for a run with AI use
/// (#759). A switch to a lane that cannot show does nothing.
pub fn lane_can_show(lane: Lane, lanes: Option<&LaneCounts>) -> bool {
    lane != Lane::Ai || lanes.is_some_and(|l| l.ai)
}

/// A tab's hover text.
pub fn tab_title(lane: Lane) -> String {
    match lane {
        Lane::Ai => crate::ai_lane::TAB_HOVER.to_string(),
        _ => format!("Press {} to switch to {}", lane.digit(), lane.label()),
    }
}

/// One tab of the switcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaneTab {
    pub lane: Lane,
    pub label: String,
    /// The count after the label (`1,204 undecided`, `347`), when the tab has one.
    pub count: Option<String>,
    pub active: bool,
}

/// The tabs for the lane counts the shell returned, with `active` marked. The AI tab is there only
/// for a run with AI use.
pub fn lane_tabs(lanes: &LaneCounts, active: Lane) -> Vec<LaneTab> {
    Lane::ALL
        .iter()
        .filter(|&&lane| lane_can_show(lane, Some(lanes)))
        .map(|&lane| {
            let (label, count) = match lane {
                Lane::Tree => (
                    lane.label().to_string(),
                    Some(format!("{} undecided", thousands(lanes.tree_undecided))),
                ),
                Lane::Escalations => (lane.label().to_string(), Some(thousands(lanes.escalations))),
                Lane::EngineCheck if lanes.engine_check_off => {
                    ("Engine Check off".to_string(), None)
                }
                Lane::EngineCheck => (
                    lane.label().to_string(),
                    Some(thousands(lanes.engine_check)),
                ),
                Lane::Flat | Lane::Settings | Lane::Ai => (lane.label().to_string(), None),
            };
            LaneTab {
                lane,
                label,
                count,
                active: lane == active,
            }
        })
        .collect()
}

/// The lane a key switches to: `1` to `6`, only when no text field holds focus and no modifier
/// that changes the press is held. Whether the lane can show for the run is the host's to check
/// ([`lane_can_show`]): `6` does nothing on a run with no AI use.
pub fn lane_for_key(key: &str, ctrl_alt_meta: bool, text_focused: bool) -> Option<Lane> {
    if text_focused || ctrl_alt_meta {
        return None;
    }
    Lane::ALL
        .into_iter()
        .find(|l| key.len() == 1 && key.starts_with(l.digit()))
}

/// The triage tally behind the strip.
pub fn triage_counts(c: &ReviewCounts) -> TriageCounts {
    TriageCounts {
        unresolved: c.unresolved,
        confirmed: c.confirmed,
        ignored: c.ignored,
        tech_debt: c.tech_debt,
        false_positive: c.false_positive,
        merged: c.merged,
    }
}

/// The strip's counts text: the Queue's own words ([`progress_text`]), nothing counted here.
pub fn strip_text(c: &ReviewCounts) -> String {
    progress_text(triage_counts(c))
}

/// `Held 3`, drawn after the counts and red; `None` when nothing is held.
pub fn held_text(c: &ReviewCounts) -> Option<String> {
    (c.held > 0).then(|| format!("Held {}", thousands(c.held)))
}

/// The word for the unit of work the client package counts at its top level (#690), and its
/// plural. Written once here for the app; the report writes the same word in its vocabulary.
pub const TASK: &str = "Task";
pub const TASKS: &str = "Tasks";

/// `1 Fix` or `3 Fixes`, with the count grouped by thousands.
fn count_of(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", thousands(n), if n == 1 { one } else { many })
}

/// The Tasks of the run, in the report's words (#703): `2 Tasks to do: 1 critical and 1 high,
/// covering 3 Fixes`; `None` when no Task is to do. A Task is one thing a developer needs to do
/// and counts once, at the highest severity among its Fixes, so this is the same top level the
/// PDF, the Start here sheet and the tickets state. The Fixes it names are the Fixes to do, each
/// in exactly one Task.
pub fn tasks_text(t: &TaskHeadline, f: &FixHeadline) -> Option<String> {
    if t.total == 0 {
        return None;
    }
    let parts: Vec<String> = [
        ("critical", t.critical),
        ("high", t.high),
        ("medium", t.medium),
        ("low", t.low),
    ]
    .iter()
    .filter(|(_, n)| *n > 0)
    .map(|(sev, n)| format!("{} {sev}", thousands(*n)))
    .collect();
    let by = match parts.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        None => String::new(),
    };
    Some(format!(
        "{} to do: {by}, covering {}",
        count_of(t.total, TASK, TASKS),
        count_of(f.to_do, "Fix", "Fixes")
    ))
}

/// What the tree column says when there is no inspection (spec section 5, "Empty").
pub const NO_INSPECTION: &str = "No inspection to review. Run a scan or open a saved inspection.";

/// The muted banner on an old inspection the group reviewer never read (spec section 5).
pub const NOT_GROUP_REVIEWED: &str =
    "This inspection was not reviewed by the group reviewer. The tree shows the groups the engine made, with no summaries or stage 2 columns.";

/// Whether a run has nothing in it: no sites, so the screens show their empty state.
pub fn is_empty_run(c: &ReviewCounts) -> bool {
    c.total == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::tests::data;

    #[test]
    fn the_tabs_carry_the_counts_the_shell_returned() {
        let lanes = LaneCounts {
            tree_undecided: 1_204,
            escalations: 347,
            engine_check: 50,
            engine_check_off: false,
            flat_rows: 600,
            ai: false,
        };
        let tabs = lane_tabs(&lanes, Lane::Tree);
        let text: Vec<(String, Option<String>, bool)> = tabs
            .iter()
            .map(|t| (t.label.clone(), t.count.clone(), t.active))
            .collect();
        assert_eq!(
            text,
            vec![
                (
                    "Tree".to_string(),
                    Some("1,204 undecided".to_string()),
                    true
                ),
                ("Escalations".to_string(), Some("347".to_string()), false),
                ("Engine Check".to_string(), Some("50".to_string()), false),
                ("Flat view".to_string(), None, false),
                ("Settings".to_string(), None, false),
            ]
        );
    }

    #[test]
    fn the_engine_check_tab_reads_off_when_the_sample_size_is_zero() {
        let lanes = LaneCounts {
            engine_check_off: true,
            ..data().shell.lanes
        };
        let tab = lane_tabs(&lanes, Lane::Tree)
            .into_iter()
            .find(|t| t.lane == Lane::EngineCheck)
            .unwrap();
        assert_eq!(tab.label, "Engine Check off");
        assert_eq!(tab.count, None);
    }

    #[test]
    fn one_to_six_switch_lanes_only_without_a_text_field_or_a_modifier() {
        for (key, lane) in [
            ("1", Lane::Tree),
            ("2", Lane::Escalations),
            ("3", Lane::EngineCheck),
            ("4", Lane::Flat),
            ("5", Lane::Settings),
            ("6", Lane::Ai),
        ] {
            assert_eq!(lane_for_key(key, false, false), Some(lane));
            assert_eq!(
                lane_for_key(key, false, true),
                None,
                "a text field holds focus"
            );
            assert_eq!(
                lane_for_key(key, true, false),
                None,
                "Ctrl, Alt or Cmd is held"
            );
        }
        assert_eq!(lane_for_key("7", false, false), None);
        assert_eq!(lane_for_key("11", false, false), None);
        assert_eq!(lane_for_key("a", false, false), None);
        // The digits are in the order of ALL.
        let digits: String = Lane::ALL.iter().map(|l| l.digit()).collect();
        assert_eq!(digits, "123456");
    }

    #[test]
    fn the_ai_tab_is_sixth_and_shows_only_for_a_run_with_ai_use() {
        let without = data().shell.lanes;
        assert!(!without.ai);
        let labels = |lanes: &LaneCounts| -> Vec<String> {
            lane_tabs(lanes, Lane::Tree)
                .into_iter()
                .map(|t| t.label)
                .collect()
        };
        assert!(!labels(&without).contains(&"AI".to_string()));
        let with = LaneCounts {
            ai: true,
            ..without
        };
        assert_eq!(
            labels(&with),
            vec![
                "Tree",
                "Escalations",
                "Engine Check",
                "Flat view",
                "Settings",
                "AI"
            ]
        );
        let ai = lane_tabs(&with, Lane::Ai)
            .into_iter()
            .find(|t| t.lane == Lane::Ai)
            .unwrap();
        assert!(ai.active);
        assert_eq!(ai.count, None, "the AI lane counts nothing");
        assert_eq!(
            tab_title(Lane::Ai),
            "What the inspection found about the AI in this app."
        );
        assert_eq!(
            tab_title(Lane::EngineCheck),
            "Press 3 to switch to Engine Check"
        );
    }

    #[test]
    fn six_does_nothing_on_a_run_with_no_ai_use() {
        let without = data().shell.lanes;
        let with = LaneCounts {
            ai: true,
            ..without
        };
        let wanted = lane_for_key("6", false, false).unwrap();
        assert!(!lane_can_show(wanted, Some(&without)));
        assert!(!lane_can_show(wanted, None), "not before the shell is read");
        assert!(lane_can_show(wanted, Some(&with)));
        for lane in Lane::ALL.into_iter().filter(|l| *l != Lane::Ai) {
            assert!(lane_can_show(lane, Some(&without)), "{lane:?}");
            assert!(lane_can_show(lane, None), "{lane:?}");
        }
    }

    #[test]
    fn the_strip_is_the_queues_text_and_held_follows_in_its_own_span() {
        let counts = ReviewCounts {
            total: 612,
            unresolved: 187,
            confirmed: 310,
            ignored: 71,
            false_positive: 29,
            tech_debt: 15,
            merged: 0,
            held: 3,
        };
        assert_eq!(
            strip_text(&counts),
            "Undecided 187 of 612 \u{b7} Confirmed 310 \u{b7} Ignored 71 \u{b7} FP 29 \u{b7} Tech debt 15"
        );
        assert_eq!(held_text(&counts).as_deref(), Some("Held 3"));
        assert_eq!(held_text(&ReviewCounts { held: 0, ..counts }), None);
    }

    #[test]
    fn the_fixture_shell_strip_agrees_with_its_own_total() {
        let c = &data().shell.counts;
        assert_eq!(
            triage_counts(c).total(),
            c.total,
            "the strip's total is the shell's"
        );
        assert!(!is_empty_run(c));
        assert!(is_empty_run(&ReviewCounts::default()));
    }

    #[test]
    fn only_the_tree_and_the_flat_lane_are_built_here() {
        let built: Vec<Lane> = Lane::ALL.into_iter().filter(|l| l.is_built()).collect();
        assert_eq!(built, vec![Lane::Tree, Lane::Flat, Lane::Ai]);
        let slugs: Vec<&str> = Lane::ALL.iter().map(|l| l.slug()).collect();
        assert_eq!(
            slugs,
            [
                "tree",
                "escalations",
                "engine-check",
                "flat",
                "settings",
                "ai"
            ]
        );
        assert!(!NO_INSPECTION.contains('\u{2014}'));
        assert!(!NOT_GROUP_REVIEWED.contains('\u{2014}'));
    }
}
