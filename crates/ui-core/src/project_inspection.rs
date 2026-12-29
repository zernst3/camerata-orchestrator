//! What the Projects screen says of a project's inspections: the badge and the number of
//! repositories on its card, and the dialog that asks about an unfinished draft.
//!
//! A project holds no repository and nothing onboarded until its onboarding is completed, while
//! its inspections are kept by the server from the first run on. So the card reads both: with an
//! inspection it says so, and counts the repositories of the inspection it names.
//!
//! Pure: the words and the count, from the counts the server answers.

use camerata_api_types::project_inspections::ProjectInspections;

/// The badge while the server has not answered yet.
pub const READING: &str = "looking for inspections";

/// The badge when the inspections could not be read: the card does not claim there are none.
pub const UNREADABLE: &str = "inspections could not be read";

/// The badge of a project with no inspection and nothing onboarded.
pub const NOT_ONBOARDED: &str = "not yet onboarded";

/// The inspection a project's card names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectionStand {
    /// The one that runs now.
    Running,
    /// The newest complete one.
    Complete,
    /// None is complete: the newest one that saved findings.
    InPart,
    /// Every one stopped before it saved any findings.
    NotFinished,
}

impl InspectionStand {
    /// The inspection to name, with its number of repositories; `None` when the project has none.
    fn named(of: &ProjectInspections) -> Option<(Self, usize)> {
        [
            (Self::Running, of.running),
            (Self::Complete, of.complete),
            (Self::InPart, of.in_part),
            (Self::NotFinished, of.not_finished),
        ]
        .into_iter()
        .find_map(|(stand, repos)| repos.map(|n| (stand, n)))
    }

    /// Where the inspections of a project stand; `None` when it has none.
    pub fn of(of: &ProjectInspections) -> Option<Self> {
        Self::named(of).map(|(stand, _)| stand)
    }

    /// The words of the badge on the project's card.
    pub fn badge(self) -> &'static str {
        match self {
            Self::Running => "inspection running",
            Self::Complete => "inspected",
            Self::InPart => "inspected in part",
            Self::NotFinished => "inspection not finished",
        }
    }
}

/// How many repositories the card counts: the project's own, or while it holds none, the ones of
/// the inspection the card names.
pub fn repo_count(project_repos: usize, inspections: Option<&ProjectInspections>) -> usize {
    match inspections.and_then(InspectionStand::named) {
        Some((_, inspected)) if project_repos == 0 => inspected,
        _ => project_repos,
    }
}

/// The dialog over a project whose onboarding draft waits: its heading, and where the project's
/// inspections stand. What its buttons do is [`START_OVER`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DraftDialog {
    pub heading: &'static str,
    pub stand: &'static str,
}

/// The button that throws the unfinished draft away, in the dialog over an opened project and on the
/// results screen. It was called "Start over", which read as if everything went.
pub const SET_UP_ANEW: &str = "Set up a new inspection";
/// The same button after the first press.
pub const SET_UP_ANEW_CONFIRM: &str = "Confirm: set up a new inspection";
/// What the button leaves, beside it on the results screen and in [`START_OVER`].
pub const EARLIER_ARE_KEPT: &str = "Your earlier inspections and decisions are kept.";
/// Beside the button instead of [`EARLIER_ARE_KEPT`], while a decision is only in the draft that it
/// would throw away. **Complete onboarding** throws the draft away too.
pub const ANEW_WAITS: &str = "A decision of yours is not stored yet. A new set up or Complete \
    onboarding would lose it. Both buttons open when the server has stored it or you have taken it \
    back.";

/// What **Set up a new inspection** throws away and what it does not touch, in the dialog. A decision
/// that waits for the server outlives it in the open app. After a restart only the draft has it,
/// until the results are opened.
pub const START_OVER: &str =
    "Continue where you left off, or set up a new inspection. Your earlier \
    inspections and decisions are kept. A new inspection starts without the rules you ticked, the \
    option you chose for a rule, your own rules that are not saved yet and the time the review \
    timer counted. One decision can go with them: one that could not be saved before Camerata was \
    last closed is only in this draft. To keep it, continue first.";

impl DraftDialog {
    /// The dialog for a project with these inspections (`None`: they could not be read). A running
    /// inspection is said first, and an older one that can be opened is named beside it.
    pub fn of(inspections: Option<&ProjectInspections>) -> Self {
        let none = ProjectInspections::default();
        let of = inspections.unwrap_or(&none);
        let (heading, stand) = match (of.running, of.complete, of.in_part) {
            (Some(_), Some(_), _) => (
                "An inspection is running",
                "An inspection of this project is running now and goes on. An earlier complete \
                 one is in the list of saved inspections.",
            ),
            (Some(_), None, Some(_)) => (
                "An inspection is running",
                "An inspection of this project is running now and goes on. An earlier one that is \
                 not complete is in the list of saved inspections.",
            ),
            (Some(_), None, None) => (
                "An inspection is running",
                "An inspection of this project is running now and goes on.",
            ),
            (None, Some(_), _) => (
                "This project has an inspection",
                "A complete inspection of this project is in the list of saved inspections.",
            ),
            (None, None, Some(_)) => (
                "This project has an inspection",
                "An inspection of this project that is not complete is in the list of saved \
                 inspections.",
            ),
            (None, None, None) => (
                "Onboarding in progress",
                "This project has an onboarding you didn't finish.",
            ),
        };
        Self { heading, stand }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stands(
        running: Option<usize>,
        complete: Option<usize>,
        in_part: Option<usize>,
        not_finished: Option<usize>,
    ) -> ProjectInspections {
        ProjectInspections {
            running,
            complete,
            in_part,
            not_finished,
        }
    }

    #[test]
    fn the_card_names_one_inspection_and_counts_its_repositories() {
        for (of, badge, repos) in [
            (
                stands(Some(4), Some(3), Some(2), Some(1)),
                "inspection running",
                4,
            ),
            (stands(None, Some(3), Some(2), Some(1)), "inspected", 3),
            (stands(None, None, Some(2), Some(1)), "inspected in part", 2),
            (
                stands(None, None, None, Some(1)),
                "inspection not finished",
                1,
            ),
        ] {
            assert_eq!(InspectionStand::of(&of).unwrap().badge(), badge);
            assert_eq!(repo_count(0, Some(&of)), repos, "{badge}");
            assert_eq!(repo_count(7, Some(&of)), 7, "the project's own count first");
        }
        assert_eq!(InspectionStand::of(&ProjectInspections::default()), None);
        assert_eq!(repo_count(0, Some(&ProjectInspections::default())), 0);
        assert_eq!(repo_count(0, None), 0);
    }

    #[test]
    fn the_dialog_says_that_one_runs_and_still_names_an_older_complete_one() {
        let dialog = |of: &ProjectInspections| DraftDialog::of(Some(of));
        let both = dialog(&stands(Some(1), Some(3), None, None));
        assert_eq!(both.heading, "An inspection is running");
        assert!(both.stand.contains("running now"), "{}", both.stand);
        assert!(both.stand.contains("earlier complete"), "{}", both.stand);
        let part = dialog(&stands(Some(1), None, Some(1), None)).stand;
        assert!(part.contains("not complete"), "{part}");
        let alone = dialog(&stands(Some(1), None, None, Some(1))).stand;
        assert!(!alone.contains("earlier"), "{alone}");

        let has = "This project has an inspection";
        assert_eq!(dialog(&stands(None, Some(1), None, None)).heading, has);
        assert_eq!(dialog(&stands(None, None, Some(1), None)).heading, has);
        let none = "Onboarding in progress";
        assert_eq!(dialog(&stands(None, None, None, Some(1))).heading, none);
        assert_eq!(DraftDialog::of(None).heading, none);
    }

    #[test]
    fn start_over_says_what_goes_and_what_stays() {
        for part in [
            "rules you ticked",
            "option you chose for a rule",
            "own rules that are not saved yet",
            "review timer",
            EARLIER_ARE_KEPT,
            "could not be saved before Camerata was last closed",
        ] {
            assert!(START_OVER.contains(part), "{part}: {START_OVER}");
        }
        assert!(START_OVER.contains("or set up a new inspection"));
        assert!(!ANEW_WAITS.contains('\u{2014}') && !ANEW_WAITS.contains("  "));
        // One that the server refused in the open app is kept.
        assert!(!START_OVER.contains("decisions that could not be saved yet"));
        assert!(!START_OVER.contains('\u{2014}') && !START_OVER.contains("  "));
    }
}
