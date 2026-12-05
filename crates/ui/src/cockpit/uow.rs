use super::*;

// The renderer-free Governed-Development state machine (poll / change-detection state +
// pull cache) and its pure helpers. This module is the thin Dioxus adapter over it: it
// holds ONE `GlobalSignal<GovDevState>` (see `GOV_DEV_STATE`) and drives every mutation
// through `apply(GovDevMsg::…)`.
use camerata_ui_core::govdev::{assignee_label, GovDevMsg, GovDevState};

mod api_git;
mod ci_rules;
mod decisions_review;
mod dev_controls;
mod development_phase;
mod governed_page;
mod intake_phase;
mod investigation_phase;
mod issue_panel;
mod panel;
mod persistence;
mod phase_chat;
mod pr_controls;
mod review_api;
mod runs_api;
mod step_run_controls;
mod story_authoring;
mod types;
mod work_items;

// Children holding `#[component]`s re-export with `pub`: the Dioxus props derive emits a `pub`
// helper trait per component, which `cockpit.rs` re-exports through `pub use uow::*;` as before.
pub(in crate::cockpit) use api_git::*;
pub use ci_rules::*;
pub use decisions_review::*;
pub use dev_controls::*;
pub use development_phase::*;
pub(in crate::cockpit) use governed_page::*;
pub use intake_phase::*;
pub use investigation_phase::*;
pub use issue_panel::*;
pub use panel::*;
pub(in crate::cockpit) use persistence::*;
pub(in crate::cockpit) use phase_chat::*;
pub use pr_controls::*;
pub(in crate::cockpit) use review_api::*;
pub(in crate::cockpit) use runs_api::*;
pub use step_run_controls::*;
pub use story_authoring::*;
pub(in crate::cockpit) use types::*;
pub(crate) use work_items::*;

#[cfg(test)]
mod tests;
