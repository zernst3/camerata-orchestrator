//! The `inspection-settings/*` gallery states (settings overhaul, work order A), rendered from a
//! project through the real props-only [`InspectionSettingsView`]. Each page is the component
//! alone, under a heading, in the cockpit's card: the same component the inspection start screen,
//! Settings > This project and Review > Settings mount.

use camerata_api_types::model_lock::{
    InspectionModelLock, InspectionRole, LockingInspectionId, ModelChange, RowOrigin,
};
use camerata_api_types::project::{ProjectBackend, ProjectFinder, ReviewSettings, StepModels};
use camerata_ui_core::inspection_settings::{save_error_line, Stage};
use camerata_ui_core::models::{ModelOption, ModelsResp};
use dioxus::prelude::*;

use crate::cockpit::inspection_settings::{InspectionSettingsView, PendingChange};
use crate::cockpit::{ProjectView, StepModelRowsPicture};

use crate::test_harness;

/// The registry the selects list: every model the states name, so each current model is a real
/// option.
fn registry() -> ModelsResp {
    let model = |id: &str, label: &str| ModelOption {
        label: label.to_string(),
        id: id.to_string(),
        provider: "claude".to_string(),
    };
    ModelsResp {
        models: vec![
            model("claude-opus-5-5", "Claude Opus 5.5"),
            model("claude-sonnet-5-5", "Claude Sonnet 5.5"),
            model("claude-haiku-5-5", "Claude Haiku 5.5"),
            model("claude-fable-5-2", "Claude Fable 5.2"),
        ],
        default: "claude-sonnet-5-5".to_string(),
        backend: String::new(),
    }
}

/// A project that has never been inspected, with the settings `edit` leaves it.
pub(crate) fn project(
    edit: impl FnOnce(&mut ReviewSettings, &mut StepModels) -> (ProjectBackend, bool),
) -> ProjectView {
    let mut review = ReviewSettings::for_new_project();
    let mut steps = StepModels::default();
    let (backend, engagement) = edit(&mut review, &mut steps);
    serde_json::from_value(serde_json::json!({
        "id": "p-1",
        "name": "Hearth",
        "repos": ["acme/hearth"],
        "review": review,
        "step_models": steps,
        "backend": backend,
        "client_engagement": engagement,
        "client_name": "",
    }))
    .expect("a project the view reads")
}

/// The Opus recipe, set the way the acceptance test sets it: Agent finder and group review on
/// Opus 5.5, Fix on Haiku 5.5, Duplicate check on Sonnet 5.5, CLI, Client engagement off.
fn recipe() -> ProjectView {
    project(|review, steps| {
        review.finder = ProjectFinder::Agent;
        review.finder_model = "claude-opus-5-5".to_string();
        review.group_review_model = "claude-opus-5-5".to_string();
        review.dup_check_model = "claude-sonnet-5-5".to_string();
        steps.fix = "claude-haiku-5-5".to_string();
        (ProjectBackend::Cli, false)
    })
}

/// The recipe project after its first inspection: every model row is locked. `changed` adds one
/// change by hand.
fn locked(changed: bool) -> ProjectView {
    let mut lock = InspectionModelLock {
        set_by: LockingInspectionId("run-1".to_string()),
        set_on: "2026-12-20".to_string(),
        ..InspectionModelLock::default()
    };
    if changed {
        lock.changes.push(ModelChange {
            role: InspectionRole::GroupReview,
            old_model: "claude-fable-5-2".to_string(),
            new_model: "claude-opus-5-5".to_string(),
            inspections_used: "claude-fable-5-2".to_string(),
            changed_on: "2026-12-22".to_string(),
        });
    }
    let mut value = serde_json::to_value(recipe()).expect("a project serializes");
    value["step_models"] = serde_json::json!({
        "audit": "claude-sonnet-5-5",
        "calibration": "claude-opus-5-5",
        "fix": "claude-haiku-5-5",
    });
    // A locked row is never blank.
    value["review"]["rule_fit_model"] = serde_json::json!("claude-sonnet-5-5");
    value["review"]["clone_judge_model"] = serde_json::json!("claude-haiku-5-5");
    value["inspection_models"] = serde_json::json!(lock);
    serde_json::from_value(value).expect("a locked project")
}

/// The locked project as one inspected before the lock reads: every way a row can say where its
/// model came from, and a change to a row no inspection recorded.
fn locked_older() -> ProjectView {
    let mut value = serde_json::to_value(locked(false)).expect("a project serializes");
    let mut lock: InspectionModelLock =
        serde_json::from_value(value["inspection_models"].clone()).expect("the lock");
    lock.origins = [
        (
            InspectionRole::Audit,
            RowOrigin::Inspection {
                on: "2026-12-21".to_string(),
            },
        ),
        (InspectionRole::Finder, RowOrigin::BuiltInDefault),
        (InspectionRole::Fix, RowOrigin::Calibration),
        (InspectionRole::RuleFit, RowOrigin::Settings),
        (InspectionRole::CloneJudge, RowOrigin::BuiltInDefault),
    ]
    .into_iter()
    .collect();
    lock.changes.push(ModelChange {
        role: InspectionRole::CloneJudge,
        old_model: "claude-sonnet-5-5".to_string(),
        new_model: "claude-haiku-5-5".to_string(),
        inspections_used: "claude-sonnet-5-5".to_string(),
        changed_on: "2026-12-22".to_string(),
    });
    value["inspection_models"] = serde_json::json!(lock);
    serde_json::from_value(value).expect("an older locked project")
}

/// A model id far longer than any display name, for the dialog's wrapping.
const LONG_MODEL: &str =
    "acme-lab/very-long-model-name-with-many-parts-128e-instruct-2026-preview:extended";

/// What one page draws.
#[derive(Clone, PartialEq, Props)]
pub(crate) struct PageProps {
    pub project: ProjectView,
    pub models: Option<ModelsResp>,
    pub run_in_flight: bool,
    pub saved: Option<Stage>,
    pub save_error: Option<String>,
    pub show_unused: bool,
    pub pending: Option<PendingChange>,
    /// Also draw the model rows of the Rules view below.
    pub rules_rows: bool,
}

#[component]
pub(crate) fn InspectionSettingsStatePage(props: PageProps) -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    if props.rules_rows {
        return rsx! {
            div { class: "card review-settings-page",
                h2 { class: "panel-h", "Rules view: models per step" }
                StepModelRowsPicture { project: props.project }
            }
        };
    }
    rsx! {
        div { class: "card review-settings-page",
            h2 { class: "panel-h", "Inspection settings" }
            p { class: "panel-sub",
                "The finder, the models, where it runs and who it is for. Set before the first run."
            }
            InspectionSettingsView {
                project: props.project,
                models: props.models,
                run_in_flight: props.run_in_flight,
                saved: props.saved,
                save_error: props.save_error,
                show_unused: props.show_unused,
                pending: props.pending,
                on_event: move |_| {},
            }
        }
    }
}

/// The page of the state `id` (`inspection-settings/engine`), or `None` for any other id.
pub(crate) fn page_props(id: &str) -> Option<PageProps> {
    let base = PageProps {
        project: recipe(),
        models: Some(registry()),
        run_in_flight: false,
        saved: None,
        save_error: None,
        show_unused: false,
        pending: None,
        rules_rows: false,
    };
    Some(match id {
        "inspection-settings/locked" => PageProps {
            project: locked(false),
            show_unused: true,
            ..base
        },
        "inspection-settings/locked-older" => PageProps {
            project: locked_older(),
            show_unused: true,
            ..base
        },
        "inspection-settings/locked-changed" => PageProps {
            project: locked(true),
            ..base
        },
        "inspection-settings/change-model-dialog" => PageProps {
            project: locked(false),
            pending: Some(PendingChange {
                stage: Stage::GroupReview,
                value: LONG_MODEL.to_string(),
                old_model: "claude-opus-5-5".to_string(),
                new_model: LONG_MODEL.to_string(),
            }),
            ..base
        },
        "inspection-settings/locked-rules-rows" => PageProps {
            project: locked(true),
            rules_rows: true,
            ..base
        },
        "inspection-settings/agent-opus" => PageProps {
            saved: Some(Stage::GroupReview),
            ..base
        },
        "inspection-settings/engine" => PageProps {
            project: project(|review, _| {
                review.finder = ProjectFinder::Engine;
                (ProjectBackend::Api, true)
            }),
            ..base
        },
        "inspection-settings/all-unset" => PageProps {
            project: project(|review, _| {
                review.group_review_model = String::new();
                (ProjectBackend::Api, false)
            }),
            ..base
        },
        "inspection-settings/hidden-rows-shown" => PageProps {
            show_unused: true,
            ..base
        },
        "inspection-settings/cli-client-conflict" => PageProps {
            project: project(|_, _| (ProjectBackend::Cli, true)),
            ..base
        },
        "inspection-settings/run-in-flight" => PageProps {
            run_in_flight: true,
            ..base
        },
        "inspection-settings/save-error" => PageProps {
            save_error: Some(save_error_line(
                Stage::GroupReview,
                "model must not be empty",
            )),
            ..base
        },
        "inspection-settings/non-anthropic-warning" => PageProps {
            project: project(|review, _| {
                review.finder = ProjectFinder::Agent;
                review.finder_model = "claude-opus-5-5".to_string();
                review.group_review_model = "openai/gpt-5".to_string();
                (ProjectBackend::Api, true)
            }),
            ..base
        },
        "inspection-settings/exclusions-listed" => PageProps {
            project: {
                let mut value = serde_json::to_value(recipe()).expect("a project serializes");
                value["scan_exclusions"] =
                    serde_json::json!(["acme-field-data/seeds/**", "acme-api/db/dump.sql"]);
                serde_json::from_value(value).expect("a project with an exclusion list")
            },
            ..base
        },
        "inspection-settings/registry-missing" => PageProps {
            models: None,
            ..base
        },
        _ => return None,
    })
}

/// The full HTML document of the state `id`.
pub(crate) fn render(id: &str) -> String {
    let props =
        page_props(id).unwrap_or_else(|| panic!("{id} is not an inspection-settings state"));
    test_harness::render_props(InspectionSettingsStatePage, props)
}

macro_rules! states {
    ($($name:ident => $id:literal),* $(,)?) => {
        $(fn $name() -> String { render($id) })*
        /// Every state this file renders, with its renderer.
        pub(super) fn states() -> Vec<super::BuiltRenderer> {
            vec![$(($id, $name as fn() -> String)),*]
        }
    };
}

states! {
    agent_opus => "inspection-settings/agent-opus",
    engine => "inspection-settings/engine",
    all_unset => "inspection-settings/all-unset",
    hidden_rows_shown => "inspection-settings/hidden-rows-shown",
    cli_client_conflict => "inspection-settings/cli-client-conflict",
    run_in_flight => "inspection-settings/run-in-flight",
    save_error => "inspection-settings/save-error",
    registry_missing => "inspection-settings/registry-missing",
    non_anthropic_warning => "inspection-settings/non-anthropic-warning",
    exclusions_listed => "inspection-settings/exclusions-listed",
    locked_rows => "inspection-settings/locked",
    locked_changed => "inspection-settings/locked-changed",
    locked_older_rows => "inspection-settings/locked-older",
    change_model_dialog => "inspection-settings/change-model-dialog",
    locked_rules_rows => "inspection-settings/locked-rules-rows",
}
