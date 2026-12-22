//! The run status chip (#1514, story S6 of #1178): in the project's tab bar, so a running, paused
//! or failed inspection is seen from every tab. What it says is
//! `camerata_ui_core::run_status`; the run session above the tabs has the facts, so the chip and
//! the Inspection page read one poll.

use camerata_ui_core::run_status::RunStatus;
use dioxus::prelude::*;

pub(crate) const RUN_STATUS_CHIP_ID: &str = "run-status-chip";

/// The chip, drawn from props. `on_open` goes to the Inspection page, where Stop and the approval
/// of a pause are.
#[component]
pub(crate) fn RunStatusChip(status: Option<RunStatus>, on_open: EventHandler<()>) -> Element {
    let Some(status) = status else {
        return rsx! {};
    };
    rsx! {
        // The announcement is the wrapper's: a button that is itself a status is no button to a
        // screen reader.
        div {
            id: RUN_STATUS_CHIP_ID,
            class: "run-status",
            role: "status",
            "data-status": status.slug(),
            button {
                class: "run-status-chip",
                r#type: "button",
                title: "Open the inspection",
                onclick: move |_| on_open.call(()),
                span { class: "run-status-dot", "aria-hidden": "true" }
                "{status.label()}"
            }
        }
    }
}
