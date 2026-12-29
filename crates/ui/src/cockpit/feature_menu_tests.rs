//! The menu and the screens with parts switched off and on.

use dioxus::prelude::*;

use super::app::shown_view;
use super::{CockpitNav, CockpitScreen, CockpitView};
use crate::features::{provide_only, Feature};

fn render(app: fn() -> Element) -> String {
    let mut vdom = VirtualDom::new(app);
    vdom.rebuild_in_place();
    dioxus_ssr::render(&vdom)
}

/// The labels of the nav's buttons, in order.
fn menu(html: &str) -> Vec<String> {
    html.split("</button>")
        .filter_map(|piece| {
            let button = &piece[piece.rfind("<button")?..];
            let tab = button.contains("cockpit-nav-tab");
            let label = button[button.find('>')? + 1..].trim().to_string();
            tab.then_some(label)
        })
        .collect()
}

fn nav(on: &[Feature]) -> Element {
    provide_only(on);
    use_context_provider(|| Signal::new(CockpitScreen::InProject));
    // A screen remembered from before its part was switched off.
    let view = use_signal(|| CockpitView::Stories);
    rsx! { CockpitNav { view } }
}

#[test]
fn with_every_part_off_the_menu_is_exactly_version_one() {
    let html = render(|| nav(&[]));
    assert_eq!(
        menu(&html),
        [
            "← Projects",
            "Inspection",
            "Rules",
            "Repository Workspace",
            "Docs",
            "Settings"
        ],
        "{html}"
    );
    assert!(
        html.contains("cockpit-nav-tab on\" data-tour=\"nav-onboard\""),
        "a screen that is off shows as Inspection: {html}"
    );
}

#[test]
fn with_every_part_on_the_menu_is_todays() {
    let html = render(|| nav(&Feature::ALL));
    assert_eq!(
        menu(&html),
        [
            "← Projects",
            "Inspection",
            "Governed Development",
            "Rules",
            "Routines",
            "Repository Workspace",
            "Design Canvas",
            "Docs",
            "Settings"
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

fn nav_that_says_its_view() -> Element {
    provide_only(&Feature::ALL);
    use_context_provider(|| Signal::new(CockpitScreen::InProject));
    let view = use_signal(|| CockpitView::Onboard);
    rsx! {
        CockpitNav { view }
    }
}

/// Each tab of the menu turns itself on and the one before it off.
#[tokio::test]
async fn each_tab_of_the_menu_opens_its_own_screen() {
    let mut page = crate::click_harness::Mounted::mount_app(nav_that_says_its_view);
    let labels = menu(&dioxus_ssr::render(&page.vdom));
    assert_eq!(page.listening("click"), labels.len());
    let on = |html: &str| {
        let tab = html.split("</button>").find(|b| b.contains("nav-tab on\""));
        tab.map(|b| b[b.rfind('>').map_or(0, |i| i + 1)..].to_string())
    };
    let mut opened = Vec::new();
    // The first one leaves the project.
    for n in 1..labels.len() {
        page.send_nth("click", n, "");
        page.pump(5).await;
        opened.extend(on(&dioxus_ssr::render(&page.vdom)));
    }
    opened.sort();
    let mut wanted = labels[1..].to_vec();
    wanted.sort();
    assert_eq!(opened, wanted);
}
