//! The menu of a project and the screens with parts switched off and on.

use dioxus::prelude::*;

use super::app::shown_view;
use super::project_menu::tests::{entries, MenuAlone};
use super::{CockpitScreen, CockpitView};
use crate::features::{provide_only, Feature};

fn render(app: fn() -> Element) -> String {
    let mut vdom = VirtualDom::new(app);
    vdom.rebuild_in_place();
    dioxus_ssr::render(&vdom)
}

fn menu(on: &[Feature]) -> Element {
    provide_only(on);
    rsx! { MenuAlone {} }
}

#[test]
fn with_every_part_off_the_menu_is_exactly_version_one() {
    let html = render(|| menu(&[]));
    assert_eq!(
        entries(&html),
        [
            "Inspection",
            "Rules",
            "Repository Workspace",
            "Docs",
            "Settings",
            "Back to Projects"
        ],
        "{html}"
    );
}

/// Routines has no entry, also while its part is on (#288).
#[test]
fn with_every_part_on_the_menu_has_every_console() {
    let html = render(|| menu(&Feature::ALL));
    assert_eq!(
        entries(&html),
        [
            "Inspection",
            "Governed Development",
            "Rules",
            "Repository Workspace",
            "Design Canvas",
            "Docs",
            "Settings",
            "Back to Projects"
        ],
        "{html}"
    );
}

fn off_views() -> Element {
    provide_only(&[]);
    for view in [
        CockpitView::Stories,
        CockpitView::Routines,
        CockpitView::Design,
    ] {
        assert!(shown_view(view) == CockpitView::Onboard);
    }
    for view in [
        CockpitView::Menu,
        CockpitView::Onboard,
        CockpitView::Rules,
        CockpitView::Workspace,
        CockpitView::Docs,
        CockpitView::Credentials,
    ] {
        assert!(shown_view(view) == view);
    }
    rsx! { "checked" }
}

#[test]
fn a_saved_screen_that_is_off_opens_inspection() {
    assert!(render(off_views).contains("checked"));
}

fn gated_controls(on: &[Feature]) -> Element {
    provide_only(on);
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    rsx! {
        crate::cockpit::uow::CiRulesPanel { repos: vec!["me/api".to_string()], rules: Vec::new() }
        crate::cockpit::scan::DeepReportExportPanel { project_id: "p1".to_string(), soc2_enabled: false }
        crate::walkthrough::GuidedSwitch {}
    }
}

#[test]
fn a_panel_of_a_part_that_is_off_draws_nothing() {
    let off = render(|| gated_controls(&[]));
    assert!(!off.contains("<button"), "{off}");
    let on = render(|| gated_controls(&Feature::ALL));
    assert!(on.contains("deep-export-panel"), "{on}");
}

fn home_off() -> Element {
    provide_only(&[]);
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(CockpitScreen::Projects));
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    rsx! { super::ProjectsHome {} }
}

#[test]
fn the_projects_home_offers_no_new_app_while_that_is_off() {
    let html = render(home_off);
    assert!(html.contains("Create a project"), "{html}");
    assert!(!html.contains("Create an app"), "{html}");
}
