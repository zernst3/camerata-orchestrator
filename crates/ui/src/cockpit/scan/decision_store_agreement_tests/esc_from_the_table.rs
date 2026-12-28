//! Esc on the results, in the whole window (story C3 of the navigation plan). A reason keeps its
//! text whichever way it closes, and the table is where it was on the way back.

use camerata_ui_core::project_menu::MenuEntry;

use super::*;
use crate::cockpit::esc::tests::{press_esc, Focus};
use crate::cockpit::one_table::PANE_RULE_HUB;
use crate::cockpit::project_menu::tests::on;
use crate::cockpit::project_menu::{entry_mark, tests::MENU_MARK};
use crate::cockpit::tree::{PROMPT_REASON, TREE_REGION_ID};
use crate::cockpit::viewer::FOCUS_LOG;
use crate::cockpit::CockpitShell;

const IGNORE: &str = "site-detail-decide-ignored";
const HALF: &str = "called by refl";

fn window() -> Element {
    crate::features::provide_only(&[]);
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    rsx! { CockpitShell {} }
}

/// The window on the results of the project, with the row of `FIRST` in hand.
async fn on_the_table() -> (Mounted, Server, camerata_test_env::EnvGuard) {
    let (server, env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut page = Mounted::mount_app(window);
    page.until("the projects", |html| html.contains("open-project"))
        .await;
    page.click("open-project");
    page.until("the dialog", |html| html.contains("continue-onboarding"))
        .await;
    page.click("continue-onboarding");
    page.until("the menu", |html| on(html, CockpitView::Menu))
        .await;
    page.click(&entry_mark(MenuEntry::Inspection));
    table_reads(&mut page, 2, 2).await;
    open_row(&mut page, FIRST).await;
    (page, server, env)
}

async fn half_a_reason(page: &mut Mounted) {
    page.click(IGNORE);
    page.until("the prompt", |html| html.contains(PROMPT_REASON))
        .await;
    page.type_text(PROMPT_REASON, HALF);
    page.pump(50).await;
}

/// Press **Ignored** on the row in hand: the reason opens with what was typed before.
async fn assert_the_half_is_there(page: &mut Mounted) {
    if !dioxus_ssr::render(&page.vdom).contains(PROMPT_REASON) {
        page.click(IGNORE);
    }
    page.until("half the reason", |html| {
        html.contains(PROMPT_REASON) && html.contains(HALF)
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn esc_with_a_reason_open_only_closes_the_reason() {
    let (mut page, server, _env) = on_the_table().await;
    // With the focus in the field, whose own Esc closes it, and with the focus lost.
    for focus in [Focus::Field(PROMPT_REASON), Focus::Nowhere] {
        half_a_reason(&mut page).await;
        let html = press_esc(&mut page, focus).await;
        assert!(!html.contains(PROMPT_REASON), "{html}");
        assert!(on(&html, CockpitView::Onboard), "{html}");
        assert_eq!(row_in_hand(&html), Some(FIRST), "{html}");
    }
    assert_the_half_is_there(&mut page).await;
    assert_eq!(server.arrived(), 0, "nothing was decided");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn esc_on_the_table_opens_the_menu_and_enter_returns_to_the_row() {
    let (mut page, _server, _env) = on_the_table().await;
    let html = press_esc(&mut page, Focus::Nowhere).await;
    assert!(on(&html, CockpitView::Menu), "{html}");
    FOCUS_LOG.with(|l| l.borrow_mut().clear());
    page.press_in(MENU_MARK, Key::Enter);
    let html = table_reads(&mut page, 2, 2).await;
    assert_eq!(row_in_hand(&html), Some(FIRST), "{html}");
    page.pump(100).await;
    let focused = FOCUS_LOG.with(|l| l.borrow().clone());
    assert_eq!(focused.last().map(String::as_str), Some(TREE_REGION_ID));
}

/// The prompt is open, another button of the page is on, so no prompt is on the screen: Esc leaves
/// the page at the first press, and the reason is there again.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn esc_with_a_hidden_prompt_goes_up_and_the_reason_is_there_again() {
    let (mut page, server, _env) = on_the_table().await;
    half_a_reason(&mut page).await;
    leave_the_table(&mut page).await;
    let html = press_esc(&mut page, Focus::Nowhere).await;
    assert!(on(&html, CockpitView::Menu), "{html}");
    page.press_in(MENU_MARK, Key::Enter);
    page.until("the results", |html| html.contains(BACK_TO_THE_TABLE))
        .await;
    page.click(BACK_TO_THE_TABLE);
    let html = table_reads(&mut page, 2, 2).await;
    assert_eq!(row_in_hand(&html), Some(FIRST), "{html}");
    page.pump(HANDED_OVER_MS + 50).await;
    assert_the_half_is_there(&mut page).await;
    assert_eq!(server.arrived(), 0, "nothing was decided");
}

/// The rule hub over a page whose prompt is hidden behind another button: Esc closes the hub and
/// touches neither the prompt nor the page.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn esc_over_a_hidden_prompt_closes_only_the_overlay() {
    let (mut page, _server, _env) = on_the_table().await;
    half_a_reason(&mut page).await;
    page.click(PANE_RULE_HUB);
    page.until("the hub", |html| html.contains("rule-hub-modal"))
        .await;
    let html = press_esc(&mut page, Focus::Nowhere).await;
    assert!(!html.contains("rule-hub-modal"), "{html}");
    assert!(on(&html, CockpitView::Onboard), "{html}");
    assert!(html.contains(PROMPT_REASON), "still open under it: {html}");
    assert!(html.contains(HALF), "{html}");
    // The next one is the prompt's, and the one after it goes up.
    let html = press_esc(&mut page, Focus::Nowhere).await;
    assert!(!html.contains(PROMPT_REASON), "{html}");
    let html = press_esc(&mut page, Focus::Nowhere).await;
    assert!(on(&html, CockpitView::Menu), "{html}");
}

/// The settings above the table take Esc themselves, and also when the focus has left them.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_settings_above_the_table_close_before_the_page_is_left() {
    let (mut page, _server, _env) = on_the_table().await;
    page.click(crate::cockpit::review_shell::REVIEW_SETTINGS);
    page.until("the settings", |html| {
        html.contains("review-settings-panel")
    })
    .await;
    let html = press_esc(&mut page, Focus::Nowhere).await;
    assert!(!html.contains("review-settings-panel"), "{html}");
    assert!(on(&html, CockpitView::Onboard), "{html}");
}
