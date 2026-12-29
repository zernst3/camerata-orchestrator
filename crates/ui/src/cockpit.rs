//! The enterprise / architect surface: the single-pane cockpit.
//!
//! Where the consumer app-builder surface is a calm, guided, one-decision-per-screen
//! wizard (the human is led), the cockpit is a dense control surface (the human
//! steers a fleet). It is the UI realization of `docs/UI_DESIGN.md` section 2: three
//! panes on one screen, nothing opens a separate window.
//!
//! - LEFT: the story spine (every story + its lifecycle status) and a NEEDS YOU queue.
//! - CENTER: a stage that swaps by the selected story's status, with a live status
//!   strip showing the governed fleet and the gate activity.
//! - RIGHT: an inspector that binds to the selection (the gate's enforced rules).
//!
//! Wiring: the spine and the inspector rules are fetched from the BFF
//! (`camerata-server`) over HTTP (`/api/stories`, `/api/rules`), not read in-process,
//! the same client/server split that makes the server cloud-hostable. The fleet and
//! gate-activity panels are still representative; live execution + a status stream are
//! the next phase (the same path `worktracker-demo` / `po-demo` exercise).

pub(crate) use dioxus::prelude::*;

// Chorale (crates.io, headless table) backs the brownfield audit-findings and
// proposed-rules tables — the surfaces where the data genuinely scales.
// `pub(crate) use` so submodules inherit these via `use super::*;`.
pub(crate) use chorale_core::{
    BadgeVariant, BadgeVariantMap, CellValue, ColumnDef, ColumnId, FilterKind, FilterValue,
    PaginationMode, RenderKind, RowId, TableState, Theme,
};
pub(crate) use chorale_dioxus::{use_table, RowCellRenderer, RowCellRenderers, RowClass, Table};

use crate::server_line::sent;
/// The canonical wire shapes for the project's L3-review / per-step-model / stall-threshold
/// config, straight from the shared `camerata-api-types` leaf (Phase G cleanup — these were
/// hand-maintained UI mirrors before; the api-types versions are the very structs the server
/// serializes, so defaults can never drift again). The `*View` names are kept so the many
/// existing call sites read unchanged.
use camerata_api_types::project::L3ReviewConfig as L3ReviewView;
use camerata_api_types::project::ProjectBackend;
use camerata_api_types::project::StallThresholds as StallThresholdsView;
use camerata_api_types::project::StepModels as StepModelsView;
use camerata_api_types::project::{ReviewOnError, ReviewTier, MAX_L3_FIX_ROUNDS};
use camerata_api_types::OTHER_DATA_FOLDER;
use camerata_ui::app_folder::{use_app_folder, use_app_folder_copy, AppFolder};
use camerata_ui_core::backend::ProjectBackendExt;

// Run/event display helpers now live in the framework-agnostic core (RUST-HEADLESS-CORE-1);
// re-exported so the cockpit and its submodules (live_run, scan) call sites are unchanged.
pub(crate) use camerata_ui_core::run::{
    format_idle, live_event_style, run_is_cancellable, run_stall_banner_visible,
};

pub(crate) mod ask;
mod decide_guard;
mod decision_cards;
pub(crate) mod engine_check;
pub(crate) mod esc;
pub(crate) mod export_gate;
pub(crate) mod export_words;
pub(crate) mod framework_refs;
mod freshness;
pub(crate) mod help;
mod inspection_history;
pub(crate) mod inspection_settings;
pub(crate) mod kept_forms;
pub(crate) mod kept_texts;
mod keys_hint;
pub mod live_run;
#[cfg(feature = "liveview-review")]
#[path = "liveview.rs"]
pub(crate) mod liveview;
pub(crate) mod long_text;
pub(crate) mod nav_page;
mod old_screens;
pub(crate) mod one_table;
mod outside_runs;
pub(crate) mod overlay;
mod palette;
mod pane_context;
mod place_viewer;
pub(crate) mod queue;
mod remediation;
mod review;
mod review_findings;
pub(crate) mod review_settings;
pub(crate) mod review_shell;
#[cfg(test)]
mod review_stub;
pub(crate) mod rule_reader;
pub mod rules;
mod saved_inspections;
pub mod scan;
pub(crate) mod scan_exclusions;
pub(crate) mod schedule;
pub(crate) mod settings_overlay;
pub(crate) mod site_detail;
mod stack;
/// Two decisions in quick succession never leave a review screen on the older answer.
#[cfg(test)]
mod stale_read_tests;
pub mod table;
#[cfg(test)]
mod tour_targets;
pub(crate) mod tree;
mod undo_clock;
pub mod uow;
pub mod viewer;

pub use live_run::*;
pub use rules::*;
pub use scan::*;
pub use table::*;
pub use uow::*;

// Split out of this file (#278, pure moves); glob-imported so every child's `use super::*`
// and every `cockpit::` path keeps resolving.
mod app;
mod app_updates;
mod bff;
mod docs_view;
#[cfg(test)]
mod feature_menu_tests;
mod project_editors;
mod project_menu;
mod project_views;
mod projects_home;
mod run_chip;
mod runs;
mod settings;
mod settings_view;
mod top_bar;

use app::*;
use app_updates::*;
use bff::*;
use docs_view::*;
use project_editors::*;
use project_views::*;
use projects_home::*;
use runs::*;
use settings_view::*;

// The moved items that were reachable from outside this module keep their `cockpit::` paths.
pub use app::CockpitShell;
// No code path names `cockpit::CockpitApp` any more, but docs do (`credentials.rs`).
#[allow(unused_imports)]
pub use app::CockpitApp;
pub(crate) use app::{CockpitScreen, CockpitView};
pub(crate) use bff::{
    apply_model_profile, preview_model_profile, set_project_backend, set_project_client_engagement,
    set_project_step_model, set_project_vision_enabled,
};
pub(crate) use project_views::ProjectView;
pub(crate) use runs::{rerun_investigation_run, BeginInvestigationOutcome};

#[cfg(test)]
mod tests;

#[cfg(test)]
mod project_home_tests;

#[cfg(test)]
mod projects_home_delivery_click_tests;

#[cfg(test)]
mod import_toast_tests;

#[cfg(test)]
mod continue_restore_tests;

#[cfg(test)]
mod window_folder_tests;
