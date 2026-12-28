//! The project menu and the bar on top (#1253): opening a project, the menu's entries and keys,
//! the breadcrumb, and what stays while a person goes from one to the other. The window is mounted
//! whole, over a stand-in server.

use camerata_ui_core::console_nav::NavPlace;
use camerata_ui_core::project_menu::MenuEntry;
use dioxus::prelude::*;
use serde_json::{json, Value};
use wiremock::matchers::{any, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::super::top_bar::{
    screen_slug, use_nav_here, view_of, OpenProject, TopBar, CRUMB_PROJECT, CRUMB_PROJECTS,
    NAV_BACK,
};
use super::super::viewer::FOCUS_LOG;
use super::super::{CockpitScreen, CockpitShell, CockpitView};
use super::{entry_mark, tour_target, ProjectMenu, MENU};
use crate::click_harness::Mounted;
use crate::features::{provide_only, Feature};

/// The mark of the menu, which takes the keys.
pub(in crate::cockpit) const MENU_MARK: &str = MENU;

/// The menu alone, for a test of what it draws.
#[component]
pub(in crate::cockpit) fn MenuAlone() -> Element {
    use_context_provider(|| Signal::new(CockpitScreen::InProject));
    let view = use_signal(|| CockpitView::Menu);
    let project = use_signal(|| OpenProject {
        id: "p1".to_string(),
        name: "Acme".to_string(),
    });
    let nav = use_nav_here(view, project);
    rsx! { ProjectMenu { nav, project } }
}

/// The titles of the menu's entries, in order.
pub(in crate::cockpit) fn entries(html: &str) -> Vec<String> {
    let buttons = html.split("project-menu-entry").skip(1);
    buttons
        .map(|button| {
            let title = &button[button.find("<span").expect("a title")..];
            let from = title.find('>').expect("the tag's end") + 1;
            title[from..title.find("</span>").expect("its end")].to_string()
        })
        .collect()
}

/// What the app around the shell gives the Settings screen.
pub(in crate::cockpit) fn provide_for_settings() {
    use_context_provider(|| crate::loading::BombeEnabled(Signal::new(false)));
    use_context_provider(|| crate::loading::BombePreview(Signal::new(false)));
    crate::provider_safety::provide_provider_policy_context();
}

fn window_with(on: &[Feature]) -> Element {
    provide_only(on);
    provide_for_settings();
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    rsx! { CockpitShell {} }
}

pub(in crate::cockpit) fn window() -> Element {
    window_with(&Feature::ALL)
}

pub(in crate::cockpit) fn window_v1() -> Element {
    window_with(&[])
}

/// A server with the projects Acme and Beta. Acme is open, and `readiness` is its folder's state.
pub(in crate::cockpit) async fn server_with(readiness: Value) -> MockServer {
    let server = MockServer::start().await;
    let project = |id: &str, name: &str| json!({ "id": id, "name": name, "repos": ["me/a"], "onboarded": ["me/a"], "client_name": "" });
    let (acme, beta) = (project("p1", "Acme"), project("p2", "Beta"));
    for (at, body) in [
        ("/api/projects", json!([acme, beta])),
        ("/api/projects/active", acme),
        ("/api/projects/p1/readiness", readiness),
        ("/api/usage", json!({ "total_cost_usd": 1.25, "calls": 3 })),
    ] {
        Mock::given(method("GET"))
            .and(path(at))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(&server)
            .await;
    }
    Mock::given(method("POST"))
        .and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "ok": true })))
        .mount(&server)
        .await;
    Mock::given(any())
        .respond_with(ResponseTemplate::new(404))
        .with_priority(9)
        .mount(&server)
        .await;
    server
}

pub(in crate::cockpit) fn ready() -> Value {
    json!({ "ok": true, "readiness": "ready", "repos": [
        { "repo": "me/a", "resolved": true, "path": "/work/a" }
    ] })
}

pub(in crate::cockpit) fn unlinked() -> Value {
    json!({ "ok": true, "readiness": "unlinked", "repos": [
        { "repo": "me/a", "resolved": false, "path": null }
    ] })
}

pub(in crate::cockpit) fn on(html: &str, view: CockpitView) -> bool {
    html.contains(&format!("data-screen=\"{}\"", screen_slug(view)))
}

/// The window with Acme opened from Projects.
pub(in crate::cockpit) async fn acme_opened(app: fn() -> Element) -> Mounted {
    let mut page = Mounted::mount_app(app);
    page.until("the projects", |html| html.contains("open-project"))
        .await;
    // Beta was drawn last.
    page.click_nth_last("open-project", 1);
    page.until("the menu of Acme", |html| {
        on(html, CockpitView::Menu) && html.contains("<h1 class=\"h1\">Acme</h1>")
    })
    .await;
    page
}

async fn press(page: &mut Mounted, key: Key) {
    page.press_in(MENU, key);
    page.pump(50).await;
}

pub(in crate::cockpit) fn focused() -> Vec<String> {
    FOCUS_LOG.with(|l| std::mem::take(&mut *l.borrow_mut()))
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn opening_a_project_lands_on_its_menu() {
    let server = server_with(ready()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    focused();
    let _page = acme_opened(window).await;
    assert_eq!(focused(), [entry_mark(MenuEntry::Inspection)]);
}

#[test]
fn the_menu_lists_the_consoles_that_are_on_and_back_in_order() {
    fn menu() -> Element {
        provide_only(&[Feature::GovernedDevelopment]);
        rsx! { MenuAlone {} }
    }
    let mut vdom = VirtualDom::new(menu);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    let want = [
        "Inspection",
        "Governed Development",
        "Rules",
        "Repository Workspace",
        "Docs",
        "Settings",
        "Back to Projects",
    ];
    assert_eq!(entries(&html), want, "{html}");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn each_menu_item_opens_the_view_its_tab_opened() {
    let server = server_with(ready()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = acme_opened(window).await;
    for entry in MenuEntry::ALL.iter().copied() {
        let Some(view) = view_of(entry) else {
            continue;
        };
        page.click(&entry_mark(entry));
        let html = page.until("the console", |html| on(html, view)).await;
        assert!(!on(&html, CockpitView::Menu), "one level at a time: {html}");
        page.click(CRUMB_PROJECT);
        page.until("the menu", |html| on(html, CockpitView::Menu))
            .await;
    }
    page.click(&entry_mark(MenuEntry::BackToProjects));
    page.until("the projects", |html| html.contains("open-project"))
        .await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn arrow_keys_move_focus_and_enter_opens() {
    let server = server_with(ready()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = acme_opened(window_v1).await;
    focused();
    for (key, to) in [
        (Key::ArrowUp, MenuEntry::Inspection),
        (Key::End, MenuEntry::BackToProjects),
        (Key::ArrowDown, MenuEntry::BackToProjects),
        (Key::Home, MenuEntry::Inspection),
        (Key::ArrowDown, MenuEntry::Rules),
    ] {
        press(&mut page, key).await;
        assert_eq!(focused(), [entry_mark(to)]);
    }
    press(&mut page, Key::Character("x".to_string())).await;
    assert!(focused().is_empty(), "a letter does nothing");
    press(&mut page, Key::Enter).await;
    page.until("Rules", |html| on(html, CockpitView::Rules))
        .await;
    // On the way back the entry the person left by has the focus, and the keys go on from there.
    focused();
    page.click(NAV_BACK);
    page.until("the menu", |html| on(html, CockpitView::Menu))
        .await;
    assert_eq!(focused(), [entry_mark(MenuEntry::Rules)]);
    press(&mut page, Key::ArrowDown).await;
    assert_eq!(focused(), [entry_mark(MenuEntry::RepositoryWorkspace)]);
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_breadcrumb_goes_to_projects_and_to_the_menu() {
    let server = server_with(ready()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = acme_opened(window).await;
    let html = dioxus_ssr::render(&page.vdom);
    assert!(
        !html.contains(&format!("\"{CRUMB_PROJECT}\"")),
        "the menu is where the person is: {html}"
    );
    page.click(&entry_mark(MenuEntry::Rules));
    let html = page
        .until("Rules", |html| on(html, CockpitView::Rules))
        .await;
    let crumbs = &html[html.find("top-bar-crumbs").expect("the breadcrumb")..];
    let crumbs = &crumbs[..crumbs.find("</nav>").expect("its end")];
    let at = |text: &str| crumbs.find(&format!(">{text}<")).expect(text);
    assert!(
        at("Projects") < at("Acme") && at("Acme") < at("Rules"),
        "{crumbs}"
    );

    page.click(CRUMB_PROJECT);
    page.until("the menu", |html| on(html, CockpitView::Menu))
        .await;
    page.click(&entry_mark(MenuEntry::Docs));
    page.until("Docs", |html| on(html, CockpitView::Docs)).await;
    focused();
    page.click(CRUMB_PROJECTS);
    page.until("the projects", |html| html.contains("open-project"))
        .await;
    page.pump(100).await;
    assert_eq!(
        focused(),
        [super::super::projects_home::open_button_id("p1")],
        "the card the person came from"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_usage_meter_shows_on_the_menu_and_on_a_console() {
    let server = server_with(ready()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = acme_opened(window).await;
    let meters = |html: &str| html.matches("class=\"usage-meter-wrap").count();
    let html = page.until("the meter", |html| meters(html) > 0).await;
    assert_eq!(meters(&html), 1, "{html}");
    page.click(&entry_mark(MenuEntry::Docs));
    let html = page.until("Docs", |html| on(html, CockpitView::Docs)).await;
    assert_eq!(meters(&html), 1, "{html}");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn no_tab_row_inside_a_project() {
    let server = server_with(ready()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = acme_opened(window).await;
    let html = dioxus_ssr::render(&page.vdom);
    assert!(!html.contains("cockpit-nav"), "{html}");
    page.click(&entry_mark(MenuEntry::Settings));
    let html = page
        .until("Settings", |html| on(html, CockpitView::Credentials))
        .await;
    assert!(!html.contains("cockpit-nav"), "{html}");
}

#[test]
fn the_tour_targets_sit_on_the_menu_items() {
    use camerata_ui_core::walkthrough::target;
    let mut vdom = VirtualDom::new(MenuAlone);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    for (entry, id) in [
        (MenuEntry::Inspection, target::NAV_ONBOARD),
        (MenuEntry::Settings, target::SETTINGS),
    ] {
        assert_eq!(tour_target(entry), Some(id));
        let mark = format!("id=\"{}\"", entry_mark(entry));
        let button = &html[html.find(&mark).expect("the entry")..];
        let tag = &button[..button.find('>').expect("the tag's end")];
        assert!(tag.contains(&format!("data-tour=\"{id}\"")), "{tag}");
    }
}

/// The paused notice took the place of every console while a repository was not linked. Now each
/// console opens, and the banner over it leads to the link.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn no_console_is_replaced_by_the_paused_notice() {
    let server = server_with(unlinked()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = acme_opened(window).await;
    let html = page
        .until("the banner", |html| html.contains("readiness-banner"))
        .await;
    assert!(
        !html.contains("readiness-modal"),
        "nothing opens by itself: {html}"
    );
    for (entry, shows) in [
        (MenuEntry::Inspection, "onboard-title"),
        (MenuEntry::GovernedDevelopment, "govdev"),
        (MenuEntry::Rules, ">Rules<"),
        (MenuEntry::DesignCanvas, "design-canvas"),
        (MenuEntry::Settings, ">Settings<"),
    ] {
        page.click(&entry_mark(entry));
        let html = page.until("the console", |html| html.contains(shows)).await;
        assert!(html.contains("readiness-banner"), "{html}");
        assert!(!html.contains("cockpit-notice"), "{html}");
        page.click(NAV_BACK);
        page.until("the menu", |html| on(html, CockpitView::Menu))
            .await;
    }
}

/// Another project opened on the Rules screen is the one the bar and the menu name.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_bar_names_the_project_that_is_open_now() {
    let server = server_with(ready()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = acme_opened(window).await;
    let beta =
        json!({ "id": "p2", "name": "Beta", "repos": [], "onboarded": [], "client_name": "" });
    Mock::given(method("GET"))
        .and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(beta))
        .with_priority(1)
        .mount(&server)
        .await;
    page.click(&entry_mark(MenuEntry::Rules));
    page.until("the projects", |html| html.contains("open-p2"))
        .await;
    page.click("open-p2");
    page.until("Beta in the bar", |html| {
        let bar = &html[html.find("top-bar-crumbs").unwrap_or(0)..];
        bar[..bar.find("</nav>").unwrap_or(0)].contains(">Beta<")
    })
    .await;
}

/// The bar without a server: nothing is drawn as a console that is off, and Routines, which no
/// entry leads to, still has its name and the way up.
#[test]
fn the_bar_over_a_console_without_an_entry_still_leads_up() {
    fn bar() -> Element {
        provide_only(&Feature::ALL);
        use_context_provider(|| Signal::new(CockpitScreen::InProject));
        let view = use_signal(|| CockpitView::Routines);
        let project = use_signal(OpenProject::default);
        let nav = use_nav_here(view, project);
        rsx! { TopBar { nav } }
    }
    let mut vdom = VirtualDom::new(bar);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains(">Routines<"), "{html}");
    assert!(html.contains(CRUMB_PROJECTS), "{html}");
}

/// What each console holds while a folder is not linked, as the owner settled it on December 26,
/// 2026: writing rules into the repository, everything that edits, builds, tests or ships the source
/// of a unit of work, and publishing a design. The Inspection holds its start
/// (`results_open_from_the_menu_although_a_folder_is_not_linked`).
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn without_the_folder_each_console_holds_only_what_needs_it() {
    use crate::cockpit::uow::{GovDevSel, GovernedDevPage};
    use crate::delivery_notice::{CTRL_EMIT_LOCAL, CTRL_PUBLISH_DESIGN};
    use camerata_ui_core::readiness::ScanBlock;

    fn consoles(unlinked: &[&str]) -> Element {
        use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
        let unlinked: Vec<String> = unlinked.iter().map(|r| r.to_string()).collect();
        let block = use_memo(move || {
            (!unlinked.is_empty()).then(|| ScanBlock {
                unlinked: unlinked.clone(),
                ..Default::default()
            })
        });
        use_context_provider(|| block);
        use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
        use_context_provider(|| Signal::new(GovDevSel::Uow("CAM-1".to_string())));
        rsx! {
            GovernedDevPage {}
            super::super::rules::EmitControl { project_id: "p1" }
            crate::design::tests::OneNodeOfADesign {}
        }
    }
    let server = server_with(ready()).await;
    let nodes = json!({ "nodes": [{ "story_id": "root-1", "publish_repos": ["me/a"] }] });
    let units = json!({ "uows": [{ "id": "CAM-1", "stage": "intake", "authoring": false }] });
    for (at, body) in [("/api/designs/root-1/nodes", nodes), ("/api/uows", units)] {
        Mock::given(method("GET"))
            .and(path(at))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(&server)
            .await;
    }
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let off = |html: &str| -> Vec<String> {
        let tags = html.split("<button").skip(1);
        let tags = tags.map(|b| &b[..b.find('>').expect("the tag's end")]);
        tags.filter(|tag| tag.contains("disabled"))
            .map(|tag| {
                let mark = tag.split("data-control=\"").nth(1).unwrap_or("no mark");
                mark.split('"').next().unwrap_or_default().to_string()
            })
            .collect()
    };
    let drawn = async |app: fn() -> Element| {
        let mut page = Mounted::mount_app(app);
        page.until("the design and the unit of work", |html| {
            html.contains("Publishes 1 node") && html.contains("<fieldset")
        })
        .await;
        page.pump(300).await;
        dioxus_ssr::render(&page.vdom)
    };
    let unit_is_off = |html: &str| {
        let unit = &html[html.find("<fieldset").expect("the unit of work")..];
        unit[..unit.find('>').expect("the tag's end")].contains("disabled")
    };
    let linked = drawn(|| consoles(&[])).await;
    let held = drawn(|| consoles(&["me/a"])).await;
    let more: Vec<_> = {
        let before = off(&linked);
        let all = off(&held).into_iter();
        all.filter(|mark| !before.contains(mark)).collect()
    };
    assert_eq!(more, [CTRL_EMIT_LOCAL, CTRL_PUBLISH_DESIGN], "{held}");
    assert!(!unit_is_off(&linked), "{linked}");
    assert!(unit_is_off(&held), "{held}");
    assert_eq!(
        held.matches("me/a is not linked to a folder on this computer")
            .count(),
        3,
        "each says why: {held}"
    );
    // A folder that is missing for another repository holds nothing of this design.
    let other = drawn(|| consoles(&["me/other"])).await;
    assert!(
        !off(&other).contains(&CTRL_PUBLISH_DESIGN.to_string()),
        "{other}"
    );
}
