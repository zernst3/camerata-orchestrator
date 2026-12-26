//! Inspection's places, the first console on the navigation model (`docs/NAVIGATION_MAP.md`,
//! rulings Q1 and Q3 of #1178 and the owner's decisions of 2026-12-25). The slugs are the
//! `data-screen` and `data-overlay` values and never change once shipped.
//!
//! The Inspection is one table, and every list on it is a view of that table. So a list is never a
//! screen here: only what replaces the table (an earlier inspection, the schedule) is one.

use super::{ConsoleNav, NavPlace, NavScreen};

/// Inspection's screens: the main screen and what stands one step below it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InspectionScreen {
    /// The main screen: the strip, the row of buttons and the one table (`inspection`).
    Inspection,
    /// One earlier inspection, read only, in the same table (`earlier-inspection`).
    EarlierInspection,
    /// Schedule health (`schedule`, ruling Q1).
    Schedule,
    /// The list of every inspection of this project (`saved-inspections`). It goes once the list
    /// is a view of the table (#1599): until then the page of today carries this `data-screen`.
    SavedInspections,
}

/// Inspection's overlays: one for each slot of the strip, the settings and the notices.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InspectionOverlay {
    /// Progress, the spend checkpoint, Stop and what failed (`run-status`).
    Status,
    /// The estimate, the actual cost and the run figures (`run-cost`).
    Cost,
    /// What holds the start, the pre-flight and the button that spends money (`start`).
    Start,
    /// What still holds the package, its text fields and the export (`client-package`).
    ClientPackage,
    /// The whole Inspection settings component (`inspection-settings`, rulings Q3 and Q4).
    InspectionSettings,
    /// Every notice of the notice line (`notices`).
    Notices,
}

/// Inspection's navigation state.
pub type InspectionNav = ConsoleNav<InspectionScreen, InspectionOverlay>;

impl NavPlace for InspectionScreen {
    const ALL: &'static [Self] = &[
        Self::Inspection,
        Self::EarlierInspection,
        Self::Schedule,
        Self::SavedInspections,
    ];

    fn slug(self) -> &'static str {
        match self {
            Self::Inspection => "inspection",
            Self::EarlierInspection => "earlier-inspection",
            Self::Schedule => "schedule",
            Self::SavedInspections => "saved-inspections",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Inspection => "Inspection",
            Self::EarlierInspection => "Earlier inspection",
            Self::Schedule => "Schedule",
            Self::SavedInspections => "Saved inspections",
        }
    }
}

impl NavScreen for InspectionScreen {
    const MAIN: Self = Self::Inspection;
}

impl NavPlace for InspectionOverlay {
    const ALL: &'static [Self] = &[
        Self::Status,
        Self::Cost,
        Self::Start,
        Self::ClientPackage,
        Self::InspectionSettings,
        Self::Notices,
    ];

    fn slug(self) -> &'static str {
        match self {
            Self::Status => "run-status",
            Self::Cost => "run-cost",
            Self::Start => "start",
            Self::ClientPackage => "client-package",
            Self::InspectionSettings => "inspection-settings",
            Self::Notices => "notices",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Status => "Status",
            Self::Cost => "Cost",
            Self::Start => "Start",
            Self::ClientPackage => "Client package",
            Self::InspectionSettings => "Inspection settings",
            Self::Notices => "All notices",
        }
    }
}
