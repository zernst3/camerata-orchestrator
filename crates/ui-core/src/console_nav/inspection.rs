//! Inspection's places, the first console on the navigation model (`docs/NAVIGATION_MAP.md`,
//! rulings Q1 to Q3). The slugs are the `data-screen` and `data-overlay` values and never change
//! once shipped.

use super::{ConsoleNav, NavPlace, NavScreen};

/// Inspection's screens: the main screen and its sub-screens, in menu order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InspectionScreen {
    /// The main screen: the tiles, Start, preflight and the run (`inspection`).
    Inspection,
    /// The findings table and its views (`review-findings`).
    ReviewFindings,
    /// The export and package checks (`client-package`).
    ClientPackage,
    /// Earlier inspections of this project (`saved-inspections`).
    SavedInspections,
    /// Schedule health (`schedule`, ruling Q1).
    Schedule,
    /// Today's rule and repository steps until the Rules console takes them (`choose-rules`,
    /// interim, ruling Q2).
    ChooseRules,
}

/// Inspection's overlays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InspectionOverlay {
    /// The whole Inspection settings component, from the Models tile (`inspection-settings`,
    /// rulings Q3 and Q4).
    InspectionSettings,
    /// Project and source, from the Project tile (`project-settings`, ruling Q3).
    ProjectSettings,
}

/// Inspection's navigation state.
pub type InspectionNav = ConsoleNav<InspectionScreen, InspectionOverlay>;

impl NavPlace for InspectionScreen {
    const ALL: &'static [Self] = &[
        Self::Inspection,
        Self::ReviewFindings,
        Self::ClientPackage,
        Self::SavedInspections,
        Self::Schedule,
        Self::ChooseRules,
    ];

    fn slug(self) -> &'static str {
        match self {
            Self::Inspection => "inspection",
            Self::ReviewFindings => "review-findings",
            Self::ClientPackage => "client-package",
            Self::SavedInspections => "saved-inspections",
            Self::Schedule => "schedule",
            Self::ChooseRules => "choose-rules",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Inspection => "Inspection",
            Self::ReviewFindings => "Review findings",
            Self::ClientPackage => "Client package",
            Self::SavedInspections => "Saved inspections",
            Self::Schedule => "Schedule",
            Self::ChooseRules => "Choose rules",
        }
    }
}

impl NavScreen for InspectionScreen {
    const MAIN: Self = Self::Inspection;
}

impl NavPlace for InspectionOverlay {
    const ALL: &'static [Self] = &[Self::InspectionSettings, Self::ProjectSettings];

    fn slug(self) -> &'static str {
        match self {
            Self::InspectionSettings => "inspection-settings",
            Self::ProjectSettings => "project-settings",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::InspectionSettings => "Inspection settings",
            Self::ProjectSettings => "Project quick settings",
        }
    }
}
