//! The `scan/*` gallery state (#1115): an inspection that did not start because a pinned tool's
//! install changed after Camerata installed it (#709), drawn through the real failure banner with
//! its "Reinstall ruff" button.

use dioxus::prelude::*;

use crate::cockpit::scan::ScanJobFailedBanner;
use crate::test_harness;

#[derive(Clone, PartialEq, Props)]
struct PageProps {
    message: String,
}

#[component]
fn RefusalPage(props: PageProps) -> Element {
    rsx! {
        div { class: "card review-settings-page",
            ScanJobFailedBanner { message: Some(props.message) }
        }
    }
}

/// The start refused on a ruff install with a file added next to its program.
fn tool_changed_refusal() -> String {
    let refusal = camerata_api_types::tool_reinstall::added_sentence(
        "ruff",
        "pinned/ruff-0.17.5/ruff-x86_64-apple-darwin/ruff-plugin.so",
    );
    test_harness::render_props(
        RefusalPage,
        PageProps {
            message: format!(
                "this inspection did not start: ruff 0.17.5 could not be provisioned: {}. \
                 Nothing was sent to a model.",
                refusal.trim_end_matches('.')
            ),
        },
    )
}

/// Every state this file renders, with its renderer.
pub(super) fn states() -> Vec<super::BuiltRenderer> {
    vec![(
        "scan/tool-changed-refusal",
        tool_changed_refusal as fn() -> String,
    )]
}
