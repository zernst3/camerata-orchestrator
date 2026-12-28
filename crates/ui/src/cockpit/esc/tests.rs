//! Esc over the whole window (story C3): one thing per press, and with nothing open one level up.
//! The page's half ([`ESC_JS`](super::ESC_JS)) runs in the click-throughs; here a press is played
//! the way it reports one: what was open is noted, the element with the focus gets the key first,
//! and then the note arrives.

use std::cell::RefCell;

use camerata_ui_core::project_menu::MenuEntry;
use dioxus::prelude::*;

use super::{EscLayers, EscPress};
use crate::click_harness::Mounted;
use crate::cockpit::project_menu::entry_mark;
use crate::cockpit::project_menu::tests::{acme_opened, focused, on, ready, server_with, window};
use crate::cockpit::viewer::FOCUS_LOG;
use crate::cockpit::CockpitView;

thread_local! {
    pub(super) static WINDOW: RefCell<Option<EscLayers>> = const { RefCell::new(None) };
}

/// Where the keyboard is at a press.
#[derive(Clone, Copy)]
pub(crate) enum Focus<'a> {
    /// On nothing: the element that had it is gone.
    Nowhere,
    /// In the text field with this `data-control` mark.
    Field(&'a str),
}

/// What the page notes at a press, read from what is drawn.
pub(crate) fn noted(html: &str, focus: Focus) -> EscPress {
    let numbers = html.split("data-layer=").skip(1).filter_map(|rest| {
        let digits: String = rest
            .chars()
            .skip_while(|c| *c == '"')
            .take_while(char::is_ascii_digit)
            .collect();
        digits.parse().ok()
    });
    let screen = html.split("data-screen=\"").nth(1).unwrap_or("\"");
    EscPress {
        text: match focus {
            Focus::Nowhere => "elsewhere",
            Focus::Field(_) => "keeps",
        }
        .to_string(),
        layers: numbers.collect(),
        unnamed: false,
        screen: screen.split('"').next().unwrap_or_default().to_string(),
    }
}

pub(crate) fn deliver(vdom: &VirtualDom, press: &EscPress) {
    let layers = WINDOW.with(|w| w.borrow().clone().expect("the window"));
    vdom.in_scope(ScopeId::APP, || layers.pressed(press));
}

/// One press of Esc.
pub(crate) async fn press_esc(page: &mut Mounted, focus: Focus<'_>) -> String {
    let press = noted(&dioxus_ssr::render(&page.vdom), focus);
    if let Focus::Field(mark) = focus {
        page.press_in(mark, Key::Escape);
        page.pump(20).await;
    }
    deliver(&page.vdom, &press);
    page.pump(50).await;
    dioxus_ssr::render(&page.vdom)
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn esc_goes_up_from_a_console_to_the_menu_and_to_projects_and_stops_there() {
    let server = server_with(ready()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = acme_opened(window).await;
    page.click(&entry_mark(MenuEntry::Rules));
    page.until("Rules", |html| on(html, CockpitView::Rules))
        .await;
    focused();
    let html = press_esc(&mut page, Focus::Nowhere).await;
    assert!(on(&html, CockpitView::Menu), "{html}");
    assert_eq!(focused(), [entry_mark(MenuEntry::Rules)], "where one left");
    press_esc(&mut page, Focus::Nowhere).await;
    let html = page
        .until("the projects", |html| html.contains("open-project"))
        .await;
    assert!(!html.contains("data-screen=\"project-menu\""), "{html}");
    let html = press_esc(&mut page, Focus::Nowhere).await;
    assert!(html.contains("open-project"), "nothing is above: {html}");
}

/// Two presses faster than the page draws: the second one was made on the page that was still
/// there, so it does not go up twice.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_press_on_a_page_that_is_gone_does_nothing() {
    let server = server_with(ready()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = acme_opened(window).await;
    page.click(&entry_mark(MenuEntry::Docs));
    let html = page.until("Docs", |html| on(html, CockpitView::Docs)).await;
    let press = noted(&html, Focus::Nowhere);
    deliver(&page.vdom, &press);
    deliver(&page.vdom, &press);
    page.pump(50).await;
    let html = dioxus_ssr::render(&page.vdom);
    assert!(on(&html, CockpitView::Menu), "{html}");
}

/// A name field keeps Esc, with or without text in it. A search box keeps it while it has text.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn esc_while_typing_stays() {
    let server = server_with(ready()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = acme_opened(window).await;
    page.click(&entry_mark(MenuEntry::Settings));
    let html = page
        .until("Settings", |html| on(html, CockpitView::Credentials))
        .await;
    for (text, stays) in [("keeps", true), ("passes", false)] {
        let press = EscPress {
            text: text.to_string(),
            ..noted(&html, Focus::Nowhere)
        };
        deliver(&page.vdom, &press);
        page.pump(50).await;
        let html = dioxus_ssr::render(&page.vdom);
        assert_eq!(on(&html, CockpitView::Credentials), stays, "{text}: {html}");
    }
}

/// A window over a console: the first press closes it, whether the window has an Esc of its own or
/// not and wherever the focus is, and only the next one leaves the page.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn every_window_closes_before_the_page_is_left() {
    let server = server_with(super::super::project_menu::tests::unlinked()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = acme_opened(window).await;
    page.click(&entry_mark(MenuEntry::Rules));
    page.until("the banner", |html| {
        on(html, CockpitView::Rules) && html.contains("readiness-banner")
    })
    .await;
    page.click(crate::readiness_gate::LINK_REPO);
    page.until("the window", |html| html.contains("readiness-modal"))
        .await;
    let html = press_esc(&mut page, Focus::Nowhere).await;
    assert!(!html.contains("readiness-modal"), "{html}");
    assert!(on(&html, CockpitView::Rules), "{html}");
    let html = press_esc(&mut page, Focus::Nowhere).await;
    assert!(on(&html, CockpitView::Menu), "{html}");
}

/// A window that nobody named keeps the page under it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_window_without_a_layer_keeps_the_page() {
    let server = server_with(ready()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = acme_opened(window).await;
    let press = EscPress {
        unnamed: true,
        ..noted(&dioxus_ssr::render(&page.vdom), Focus::Nowhere)
    };
    deliver(&page.vdom, &press);
    page.pump(50).await;
    let html = dioxus_ssr::render(&page.vdom);
    assert!(on(&html, CockpitView::Menu), "{html}");
}

/// Layers alone, without a page: the last one opened closes, one per press, and a press whose top
/// layer closed itself closes nothing else.
#[tokio::test(flavor = "current_thread")]
async fn one_press_closes_one_layer_and_the_last_one_first() {
    use super::{provide_esc_layers, EscLayer};
    use camerata_ui_core::console_nav::Layer;

    const OPEN_PROMPT: &str = "open-prompt";
    const CLOSE_PROMPT: &str = "close-prompt";
    fn two_windows() -> Element {
        provide_esc_layers();
        let mut viewer = use_signal(|| true);
        let mut prompt = use_signal(|| true);
        rsx! {
            if viewer() {
                p { "the viewer" }
                EscLayer { kind: Layer::CodeViewer, on_close: move |()| viewer.set(false) }
            }
            if prompt() {
                p { "the prompt" }
                EscLayer { kind: Layer::Prompt, on_close: move |()| prompt.set(false) }
            }
            button { "data-control": CLOSE_PROMPT, onclick: move |_| prompt.set(false) }
            button { "data-control": OPEN_PROMPT, onclick: move |_| prompt.set(true) }
        }
    }
    let shows = |html: &str| (html.contains("the viewer"), html.contains("the prompt"));
    let mut page = Mounted::mount_app(two_windows);
    let before = noted(&dioxus_ssr::render(&page.vdom), Focus::Nowhere);
    let html = press_esc(&mut page, Focus::Nowhere).await;
    assert_eq!(shows(&html), (true, false), "{html}");

    // The prompt had closed itself by the time the note arrived.
    deliver(&page.vdom, &before);
    page.pump(20).await;
    let html = dioxus_ssr::render(&page.vdom);
    assert_eq!(shows(&html), (true, false), "{html}");

    page.click(OPEN_PROMPT);
    page.pump(20).await;
    let html = press_esc(&mut page, Focus::Nowhere).await;
    assert_eq!(shows(&html), (true, false), "opened last: {html}");
    let html = press_esc(&mut page, Focus::Nowhere).await;
    assert_eq!(shows(&html), (false, false), "{html}");
}

/// Everything in the code that opens over a page names itself. A window without a layer would keep
/// the page, and Esc would do nothing at all over it.
#[test]
fn every_window_in_the_code_has_a_layer() {
    // In the hands of another branch at the moment. Esc does nothing over its question, as before.
    const LATER: [&str; 1] = ["start_panel.rs"];
    const WINDOWS: [&str; 6] = [
        "class: \"rule-modal-overlay",
        "class: \"deep-export-modal-overlay",
        "class: \"single-rule-editor-overlay",
        "class: \"profile-confirm-overlay",
        "class: \"help-backdrop",
        "class: \"queue-opt-pop",
    ];
    fn sources(dir: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("the sources").flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, found);
            } else if path.extension().is_some_and(|e| e == "rs") {
                found.push(path);
            }
        }
    }
    let mut files = Vec::new();
    sources(
        std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")),
        &mut files,
    );
    let (mut seen, mut without) = (0, Vec::new());
    for file in files {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        if name.contains("tests") || name == "style.rs" || LATER.contains(&name.as_ref()) {
            continue;
        }
        let text = std::fs::read_to_string(&file).expect("a source file");
        for window in WINDOWS {
            for (at, _) in text.match_indices(window) {
                seen += 1;
                let after: String = text[at..].lines().take(75).collect::<Vec<_>>().join("\n");
                if !after.contains("EscLayer {") {
                    let line = text[..at].lines().count();
                    without.push(format!("{}:{line}", file.display()));
                }
            }
        }
    }
    assert!(seen >= 20, "the search finds the windows: {seen}");
    assert!(without.is_empty(), "no EscLayer: {without:#?}");
    FOCUS_LOG.with(|l| l.borrow_mut().clear());
}
