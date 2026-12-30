//! The choices of the next inspection: the line on the page that says them, and the controls in
//! the settings (ruling Q4). Both read what is kept for the project ([`super::run_choices`]).

use camerata_api_types::project::ProjectFinder;
use camerata_ui_core::scan::inspection_run::this_run_line;
use camerata_ui_core::settings_place::SettingsPlace;
use dioxus::prelude::*;

use super::run_choices::use_run_choices;
use super::{fetch_feature_flags, InspectionRunControls};
use crate::cockpit::kept_forms::use_unsaved;
use crate::cockpit::settings_overlay::{
    SettingsDoor, FORMS, SETTINGS_NOT_SAVED, SETTINGS_NOT_SAVED_MARK,
};

/// The mark and the id of the link beside the line.
pub(in crate::cockpit) const CHANGE_THIS_RUN: &str = "change-this-run";

/// The controls. The pre-flight on the page closes by itself when a choice changes.
#[component]
pub(in crate::cockpit) fn ThisRunSettings(
    project_id: String,
    finder: ProjectFinder,
    recommended_mode: String,
    busy: bool,
) -> Element {
    let mut choices = use_run_choices(&project_id);
    let flags = use_resource(fetch_feature_flags);
    let soc2 = flags.read().as_ref().is_some_and(|f| f.soc2);
    let now = choices.get();
    rsx! {
        InspectionRunControls {
            finder,
            checks: now.checks,
            on_checks: move |c| choices.change(|r| r.checks = c),
            run_mode: now.mode.clone().unwrap_or(recommended_mode.clone()),
            recommended_mode,
            on_run_mode: move |m: String| choices.change(|r| r.mode = Some(m)),
            full_ticked: now.full,
            on_full: move |v| choices.change(|r| r.full = v),
            spend_limit: now.spend_limit.clone(),
            on_spend_limit: move |v: String| choices.change(|r| r.spend_limit = v),
            deep_available: soc2 && now.checks.uses_a_model(),
            deep: now.deep,
            on_deep: move |v| choices.change(|r| r.deep = v),
            busy,
        }
    }
}

/// What the next inspection does, in one line, with the way to change it.
#[component]
pub(in crate::cockpit) fn ThisRunLine(
    project_id: String,
    finder: ProjectFinder,
    recommended_mode: String,
) -> Element {
    let now = use_run_choices(&project_id).get();
    let door = try_use_context::<SettingsDoor>();
    // Read: a form of the settings is there once they were open, so this is drawn again when they
    // close.
    let is_open = door.is_some_and(SettingsDoor::is_open);
    let unsaved = use_unsaved(&project_id, &FORMS) && !is_open;
    let mode = now.mode.clone().unwrap_or(recommended_mode);
    let line = this_run_line(
        finder,
        now.checks,
        now.full,
        &mode,
        &now.spend_limit,
        now.deep,
    );
    rsx! {
        p {
            class: "this-run-line",
            "data-tour": camerata_ui_core::walkthrough::target::SPEND_LIMIT,
            strong { "This run: " }
            "{line} "
            if let Some(door) = door {
                button {
                    id: CHANGE_THIS_RUN,
                    "data-control": CHANGE_THIS_RUN,
                    class: "btn-edit-sm",
                    onclick: move |_| door.open(SettingsPlace::ThisRun, CHANGE_THIS_RUN),
                    "Change"
                }
            }
            if unsaved {
                span { class: "form-not-saved", role: "status", "data-control": SETTINGS_NOT_SAVED_MARK, {SETTINGS_NOT_SAVED} }
            }
        }
    }
}
