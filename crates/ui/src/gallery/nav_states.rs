//! The `nav/*` gallery states (#1253, #1514): the project menu, and the bar over a console with a
//! long project name and with the run chip.

use crate::cockpit::nav_page::{NavPage, NavPageProps};
use crate::cockpit::CockpitView;
use crate::test_harness;

fn page(name: &str, view: CockpitView, parts: Option<(usize, usize)>) -> String {
    let name = name.to_string();
    test_harness::render_props(NavPage, NavPageProps { name, view, parts })
}

fn project_menu() -> String {
    page("Acme Portal", CockpitView::Menu, None)
}

/// The name gives way: Back, the console and the chip stay whole.
fn console_breadcrumb() -> String {
    let name = "Acme Portal for the regional clinics and their billing partners, second phase";
    page(name, CockpitView::Workspace, Some((14, 40)))
}

/// Every state this file renders, with its renderer.
pub(super) fn states() -> Vec<super::BuiltRenderer> {
    vec![
        ("nav/project-menu", project_menu as fn() -> String),
        ("nav/console-breadcrumb", console_breadcrumb),
    ]
}
