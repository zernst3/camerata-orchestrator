//! The settings of an inspection, in the one overlay (navigation plan D1): the Inspection settings,
//! the choices of the next run and the settings of the review. They are drawn nowhere else on the
//! Inspection page, so no control is on it twice.
//!
//! [`SettingsDoor`] opens them, from the gear, with `S`, from the line "This run" and from a
//! refusal that names a setting. What is typed and not applied is kept (`kept_forms`).

use camerata_api_types::review_view::EscalationBudgetOutcome;
use camerata_ui::review_io::ReviewApi;
use camerata_ui_core::console_nav::{InspectionOverlay, NavPlace};
use camerata_ui_core::settings_place::{SettingsField, SettingsPlace};
use dioxus::prelude::*;

use super::inspection_settings::{with_event, InspectionEvent, InspectionSettingsHost};
use super::overlay::Overlay;
use super::review_settings::ReviewSettingsHost;
use super::review_shell::{applied_message, REVIEW_SETTINGS};
use super::scan::{CHANGE_THIS_RUN, SPEND_LIMIT_ID};
use super::scan_exclusions::EXCLUSIONS_TEXT_ID;
use super::ProjectView;

/// The mark and the id of the gear at the head of the page.
pub(crate) const SETTINGS_GEAR: &str = "inspection-settings-gear";
/// The parts of the overlay that a link can lead to.
const THIS_RUN: &str = "settings-this-run";
const REVIEW: &str = "settings-review";
const WHERE_IT_RUNS: &str = "backend-editor";
pub(crate) const CLIENT_NAME: &str = "inspection-client-name";

/// The forms of the settings that are stored on their own. What the next run is made with depends on
/// them.
pub(crate) const FORMS: [&str; 3] = [CLIENT_NAME_FORM, EXCLUSIONS_FORM, REVIEW_FORM];
pub(crate) const CLIENT_NAME_FORM: &str = "client-name";
pub(crate) const EXCLUSIONS_FORM: &str = "scan-exclusions";
pub(crate) const REVIEW_FORM: &str = "review-settings";
/// Beside the choices of the next run while one of them holds something that is not in use.
pub(crate) const SETTINGS_NOT_SAVED: &str =
    "The settings hold a change that is not saved. It is not in use.";
pub(crate) const SETTINGS_NOT_SAVED_MARK: &str = "settings-not-saved";

/// The settings are open: what they show first, and the id of what opened them.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct SettingsOpen {
    pub at: SettingsPlace,
    pub opened_by: String,
}

/// Opens the settings from anywhere on the page. Whoever provides it draws [`SettingsOverlay`].
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct SettingsDoor {
    open: Signal<Option<SettingsOpen>>,
    /// The review on the page, which has settings of its own once an inspection has a result.
    review: Signal<Option<ReviewApi>>,
    /// The escalation formulas that were applied, counted: the review reads its numbers again.
    applied: Signal<(u32, Option<EscalationBudgetOutcome>)>,
    /// The project as a setting last left it, for everything on the page that reads one.
    project: Signal<Option<ProjectView>>,
}

impl SettingsDoor {
    /// For the component that is about to provide it.
    pub(crate) fn new() -> Self {
        Self {
            open: Signal::new(None),
            review: Signal::new(None),
            applied: Signal::new((0, None)),
            project: Signal::new(None),
        }
    }

    pub(crate) fn open(self, at: SettingsPlace, opened_by: &str) {
        let mut open = self.open;
        open.set(Some(SettingsOpen {
            at,
            opened_by: opened_by.to_string(),
        }));
    }

    pub(crate) fn close(self) {
        let mut open = self.open;
        open.set(None);
    }

    pub(crate) fn is_open(self) -> bool {
        self.open.read().is_some()
    }

    /// The review of `api` is on the page for as long as the calling component is.
    pub(crate) fn use_review(self, api: &ReviewApi) {
        let mut slot = self.review;
        let mine = use_hook(|| {
            slot.set(Some(api.clone()));
            api.clone()
        });
        use_drop(move || {
            let gone = slot.try_peek().is_ok_and(|now| now.as_ref() == Some(&mine));
            if gone {
                slot.set(None);
            }
        });
    }

    /// The project as the settings last left it; `None` while nothing was changed here.
    pub(crate) fn project(self) -> Signal<Option<ProjectView>> {
        self.project
    }

    /// A setting was stored when the settings were not open any more. `change` puts it into the
    /// project the page shows; `then` is the project as it was when the setting was sent. A page
    /// that has gone needs nothing: it reads the project again when it is back.
    pub(crate) fn stored_later(
        self,
        then: ProjectView,
        change: impl FnOnce(ProjectView) -> ProjectView,
    ) {
        let mut project = self.project;
        let Ok(now) = project.try_peek().map(|now| now.clone()) else {
            return;
        };
        let now = now.unwrap_or_else(|| then.clone());
        if now.id == then.id {
            project.set(Some(change(now)));
        }
    }

    /// An escalation formula was applied: the review reads its numbers again, and a toast says what
    /// it did to the line.
    pub(crate) fn formula_applied(
        self,
        toasts: Option<Signal<Vec<crate::toast::Toast>>>,
        outcome: EscalationBudgetOutcome,
    ) {
        if let Some(toasts) = toasts {
            let said = applied_message(&outcome);
            crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, said);
        }
        let mut applied = self.applied;
        let Ok(before) = applied.try_peek().map(|now| now.0) else {
            return;
        };
        applied.set((before + 1, Some(outcome)));
    }

    /// How many formulas were applied, and the last one's outcome.
    pub(crate) fn applied(self) -> (u32, Option<EscalationBudgetOutcome>) {
        self.applied.read().clone()
    }
}

/// Where a setting of `then` is heard of that was stored after the settings had closed.
#[derive(Clone, PartialEq)]
pub(crate) struct HeardLater {
    pub door: SettingsDoor,
    /// The project as it was when the setting was sent.
    pub then: ProjectView,
}

impl HeardLater {
    pub(crate) fn stored(self, event: &InspectionEvent) {
        let change = |project| with_event(project, event);
        self.door.stored_later(self.then, change);
    }
}

/// The element a place of the settings begins with. The keyboard goes there.
fn first_in(at: SettingsPlace) -> Option<&'static str> {
    Some(match at {
        SettingsPlace::Top => return None,
        SettingsPlace::ThisRun => THIS_RUN,
        SettingsPlace::Review => REVIEW,
        SettingsPlace::Field(SettingsField::ClientName) => CLIENT_NAME,
        SettingsPlace::Field(SettingsField::ExcludedFiles) => EXCLUSIONS_TEXT_ID,
        SettingsPlace::Field(SettingsField::WhereItRuns) => WHERE_IT_RUNS,
        SettingsPlace::Field(SettingsField::SpendLimit) => SPEND_LIMIT_ID,
    })
}

#[component]
pub(crate) fn SettingsOverlay(
    door: SettingsDoor,
    /// Blank: whichever project is open.
    project_id: String,
    run_in_flight: bool,
    #[props(default)] on_changed: Option<EventHandler<ProjectView>>,
    /// The choices of the next run, once there are rules to run with.
    #[props(default)]
    this_run: Option<Element>,
) -> Element {
    let Some(open) = (door.open)() else {
        return rsx! {};
    };
    rsx! {
        // A list of one: a link inside the open settings that leads to another place of them, or
        // another project, builds them anew.
        for key in [format!("{project_id} {:?}", open.at)] {
            OpenSettings {
                key: "{key}",
                door,
                open: open.clone(),
                project_id: project_id.clone(),
                run_in_flight,
                on_changed,
                this_run: this_run.clone(),
            }
        }
    }
}

#[component]
fn OpenSettings(
    door: SettingsDoor,
    open: SettingsOpen,
    project_id: String,
    run_in_flight: bool,
    on_changed: Option<EventHandler<ProjectView>>,
    this_run: Option<Element>,
) -> Element {
    let toasts = try_use_context::<Signal<Vec<crate::toast::Toast>>>();
    let review = (door.review)();
    rsx! {
        Overlay {
            slug: InspectionOverlay::InspectionSettings.slug(),
            title: InspectionOverlay::InspectionSettings.title(),
            opened_by: open.opened_by,
            or_to: vec![CHANGE_THIS_RUN, SETTINGS_GEAR, REVIEW_SETTINGS],
            first: first_in(open.at).map(str::to_string),
            on_close: move |()| door.close(),
            InspectionSettingsHost {
                project_id: project_id.clone(),
                run_in_flight,
                on_changed,
                door,
            }
            if let Some(this_run) = this_run {
                section { id: THIS_RUN, class: "settings-part", tabindex: "-1", {this_run} }
            }
            if let Some(api) = review {
                section { id: REVIEW, class: "settings-part", tabindex: "-1", "aria-label": "Review",
                    h3 { class: "scan-section-h", "Review" }
                    ReviewSettingsHost {
                        api,
                        project_id,
                        run_in_flight,
                        door,
                        on_applied: move |outcome| door.formula_applied(toasts, outcome),
                    }
                }
            }
        }
    }
}

/// Beside a refusal that names a setting: the way to that field. Nothing for any other refusal,
/// and nothing where no settings can open.
#[component]
pub(crate) fn OpenTheSetting(
    /// Unique on the page.
    id: String,
    refusal: String,
) -> Element {
    let door = try_use_context::<SettingsDoor>();
    let (Some(door), Some(field)) = (door, SettingsField::named_in(&refusal)) else {
        return rsx! {};
    };
    rsx! {
        button {
            id: "{id}",
            "data-control": "{id}",
            class: "btn-edit-sm open-the-setting",
            onclick: move |_| door.open(SettingsPlace::Field(field), &id),
            {field.link()}
        }
    }
}
