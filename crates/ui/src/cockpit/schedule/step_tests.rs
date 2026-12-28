//! Schedule is a step below the Inspection (navigation plan D8, #1511): it has a name of its own in
//! the bar, and every way back leads to the button that opened it.

use camerata_ui_core::project_menu::MenuEntry;

use crate::cockpit::esc::tests::{press_esc, Focus};
use crate::cockpit::project_menu::entry_mark;
use crate::cockpit::project_menu::tests::{
    acme_opened, focused, on, ready, server_with, window, window_v1,
};
use crate::cockpit::scan::MARK_SCHEDULE_HEALTH;
use crate::cockpit::top_bar::{CRUMB_CONSOLE, CRUMB_PROJECT, NAV_BACK};
use crate::cockpit::CockpitView;

const SCHEDULE: &str = "data-screen=\"schedule\"";

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn schedule_opens_and_back_returns_focus() {
    let server = server_with(ready()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = acme_opened(window).await;
    page.click(&entry_mark(MenuEntry::Inspection));
    for way_back in ["Back", "the breadcrumb", "Esc"] {
        page.until("the Inspection", |h| h.contains(MARK_SCHEDULE_HEALTH))
            .await;
        page.click(MARK_SCHEDULE_HEALTH);
        let html = page.until("Schedule", |h| h.contains(SCHEDULE)).await;
        assert!(html.contains("scheduler-entry"), "{html}");
        assert!(!html.contains("onboard-title"), "in place of it: {html}");
        assert!(
            html.contains(">Schedule</span>"),
            "the name in the bar: {html}"
        );
        focused();
        match way_back {
            "Back" => page.click(NAV_BACK),
            "Esc" => {
                press_esc(&mut page, Focus::Nowhere).await;
            }
            _ => page.click(CRUMB_CONSOLE),
        }
        page.until("the Inspection", |html| on(html, CockpitView::Onboard))
            .await;
        assert_eq!(
            focused().first().map(String::as_str),
            Some(MARK_SCHEDULE_HEALTH),
            "{way_back}"
        );
    }
    // Two levels up at once leaves it too: the Inspection opens on its own page next time.
    page.click(MARK_SCHEDULE_HEALTH);
    page.until("Schedule", |h| h.contains(SCHEDULE)).await;
    page.click(CRUMB_PROJECT);
    page.until("the menu", |html| on(html, CockpitView::Menu))
        .await;
    page.click(&entry_mark(MenuEntry::Inspection));
    let html = page
        .until("the Inspection", |h| h.contains("onboard-title"))
        .await;
    assert!(!html.contains(SCHEDULE), "{html}");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn no_button_while_the_part_is_off() {
    let server = server_with(ready()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = acme_opened(window_v1).await;
    page.click(&entry_mark(MenuEntry::Inspection));
    let html = page
        .until("the Inspection", |h| h.contains("onboard-title"))
        .await;
    assert!(!html.contains(MARK_SCHEDULE_HEALTH), "{html}");
}
