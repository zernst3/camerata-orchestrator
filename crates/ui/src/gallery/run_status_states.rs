//! The `run-status/*` gallery states (#1514): the chip in the project's tab bar while an
//! inspection runs, waits at its spend limit or failed.

use camerata_ui_core::run_status::RunStatus;
use dioxus::prelude::*;

use crate::cockpit::RunStatusChip;
use crate::test_harness;

#[derive(Clone, PartialEq, Props)]
struct PageProps {
    status: RunStatus,
}

/// The tab bar's own frame around the chip.
#[component]
fn RunStatusPage(props: PageProps) -> Element {
    rsx! {
        div { class: "cockpit-nav",
            button { class: "cockpit-nav-tab", "Inspection" }
            button { class: "cockpit-nav-tab on", "Settings" }
            RunStatusChip { status: Some(props.status), on_open: move |()| {} }
        }
    }
}

fn page(status: RunStatus) -> String {
    test_harness::render_props(RunStatusPage, PageProps { status })
}

fn running() -> String {
    page(RunStatus::Running {
        parts: Some((12, 40)),
    })
}

fn paused() -> String {
    page(RunStatus::Paused)
}

fn failed() -> String {
    page(RunStatus::Failed)
}

/// Every state this file renders, with its renderer.
pub(super) fn states() -> Vec<super::BuiltRenderer> {
    vec![
        ("run-status/running", running as fn() -> String),
        ("run-status/paused", paused),
        ("run-status/failed", failed),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_state_says_where_the_run_stands_in_a_status_region_with_a_button() {
        for (html, slug, label) in [
            (running(), "running", "Inspection running: 12 of 40 parts"),
            (paused(), "paused", "Paused at the spend limit"),
            (failed(), "failed", "Inspection failed"),
        ] {
            assert!(html.contains("id=\"run-status-chip\""), "{html}");
            assert!(html.contains("role=\"status\""), "{html}");
            assert!(html.contains(&format!("data-status=\"{slug}\"")), "{html}");
            let button = html.split("run-status-chip\" type=\"button\"").nth(1);
            assert!(button.is_some_and(|b| b.contains(label)), "{html}");
        }
    }
}
