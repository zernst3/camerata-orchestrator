//! The `nav/*` gallery states (#1253, #1514): the project menu, the bar over a console with a long
//! project name and with the run chip, and the overlay over a page.

use camerata_ui_core::settings_place::SettingsField;
use dioxus::prelude::*;

use crate::cockpit::nav_page::{NavPage, NavPageProps, RunShown};
use crate::cockpit::overlay::OverlayPage;
use crate::cockpit::CockpitView;
use crate::test_harness;

fn page(name: &str, view: CockpitView, run: RunShown) -> String {
    let name = name.to_string();
    test_harness::render_props(NavPage, NavPageProps { name, view, run })
}

fn project_menu() -> String {
    page("Acme Portal", CockpitView::Menu, RunShown::None)
}

/// The name gives way: Back, the console and the chip stay whole.
fn console_breadcrumb() -> String {
    let name = "Acme Portal for the regional clinics and their billing partners, second phase";
    page(name, CockpitView::Workspace, RunShown::Running(14, 40))
}

fn chip_paused() -> String {
    page("Acme Portal", CockpitView::Rules, RunShown::Paused)
}

fn chip_failed() -> String {
    page("Acme Portal", CockpitView::Menu, RunShown::Failed)
}

/// The frame with more in it than fits, so that the title and **Back** are seen to stay.
fn settings_overlay() -> String {
    fn over_a_page((): ()) -> Element {
        rsx! {
            OverlayPage { slug: "inspection-settings", title: "Inspection settings",
                for part in ["Finder and models", "Where it runs", "Engagement", "This run"] {
                    section { class: "settings-part",
                        h3 { class: "scan-section-h", "{part}" }
                        for field in [SettingsField::ClientName, SettingsField::SpendLimit] {
                            div { class: "audit-model-row",
                                button { class: "btn-edit-sm", {field.link()} }
                            }
                        }
                    }
                }
            }
        }
    }
    test_harness::render_props(over_a_page, ())
}

/// Every state this file renders, with its renderer.
pub(super) fn states() -> Vec<super::BuiltRenderer> {
    vec![
        ("nav/project-menu", project_menu as fn() -> String),
        ("nav/console-breadcrumb", console_breadcrumb),
        ("nav/chip-paused", chip_paused),
        ("nav/chip-failed", chip_failed),
        ("nav/settings-overlay", settings_overlay),
    ]
}
