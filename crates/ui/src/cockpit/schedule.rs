//! The Schedule screen, one step below the Inspection (#505, #794, #1511): whether scheduled
//! inspections can run. It holds the **Scheduler entry** row (#794); the other rows (API key,
//! read access, spend limit, last checked, next due) are #505's.
//!
//! The view takes no project: the scheduler entry is one per Mac, so every project shows the same
//! row.

use dioxus::prelude::*;

mod scheduler_entry;

/// The Schedule health view.
#[component]
pub(crate) fn ScheduleHealthView() -> Element {
    rsx! {
        div { class: "repo-health",
            p { class: "scan-section-h", "Schedule health" }
            scheduler_entry::SchedulerEntryRow {}
        }
    }
}

#[cfg(test)]
#[path = "schedule/scheduler_entry_click_tests.rs"]
mod scheduler_entry_click_tests;

#[cfg(test)]
mod step_tests;
