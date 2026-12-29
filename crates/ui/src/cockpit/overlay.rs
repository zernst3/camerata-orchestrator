//! The one frame of everything that opens over a screen of a console (navigation plan D1): the
//! backdrop, the title, **Back** at the bottom left and Esc. The keyboard stays inside while it is
//! open and goes back to what opened it.
//!
//! Which overlay is open is the owner's of the frame. The frame says which one it is
//! (`data-overlay`, the slug of the navigation model).

use dioxus::prelude::*;

use super::esc::{EscLayer, PASSES_ESC};
use super::viewer::{focus_element, focus_first_there, focus_when_there};

/// The id of **Back**, the last stop of the keyboard in the frame.
pub(crate) const OVERLAY_BACK: &str = "overlay-back";
/// The id of the frame, which has the keyboard when it opens.
pub(crate) const OVERLAY_PANEL: &str = "overlay-panel";
/// The two stops around the content: Tab off either end comes in again at the other.
const BEFORE: &str = "overlay-before";
const AFTER: &str = "overlay-after";

#[component]
pub(crate) fn Overlay(
    /// The slug of the place.
    slug: &'static str,
    title: String,
    /// The id of what opened it: the keyboard goes back there.
    opened_by: String,
    /// Where the keyboard goes when that is not there any more, the first of these that is: what
    /// was changed here can take away the button that led here.
    #[props(default)]
    or_to: Vec<&'static str>,
    /// What the keyboard goes on to from the frame, as soon as it is there.
    #[props(default)]
    first: Option<String>,
    /// The ids of the frame and of **Back**, for a frame that can stand over another one.
    #[props(default = (OVERLAY_PANEL, OVERLAY_BACK))]
    ids: (&'static str, &'static str),
    on_close: Callback<()>,
    children: Element,
) -> Element {
    let close = use_callback(move |()| on_close.call(()));
    let (panel, back) = ids;
    use_effect(move || {
        focus_element(panel);
        if let Some(first) = &first {
            focus_when_there(first);
        }
    });
    use_drop(move || {
        let ids: Vec<&str> = std::iter::once(opened_by.as_str()).chain(or_to).collect();
        focus_first_there(&ids, false);
    });
    // Text marked with the mouse from inside to the outside ends in a click on the backdrop, which
    // is no press on it.
    let mut pressed_inside = use_hook(|| CopyValue::new(false));
    rsx! {
        div {
            class: "rule-modal-overlay nav-overlay",
            "data-overlay": slug,
            "data-esc": PASSES_ESC,
            onmousedown: move |_| pressed_inside.set(false),
            onclick: move |_| {
                if !pressed_inside.replace(false) {
                    close.call(());
                }
            },
            section {
                id: panel,
                class: "nav-overlay-panel",
                role: "dialog",
                "aria-modal": "true",
                "aria-label": "{title}",
                tabindex: "-1",
                onmousedown: move |e| {
                    pressed_inside.set(true);
                    e.stop_propagation();
                },
                onclick: move |e| e.stop_propagation(),
                // A window like the others: `Layer::Overlay` is for one the navigation itself holds.
                EscLayer { on_close: close }
                span {
                    "data-control": BEFORE,
                    tabindex: "0",
                    onfocus: move |_| focus_element(back),
                }
                h2 { class: "nav-overlay-title", "{title}" }
                div { class: "nav-overlay-body", {children} }
                div { class: "nav-overlay-foot",
                    button {
                        id: back,
                        "data-control": OVERLAY_BACK,
                        class: "btn-secondary",
                        title: "Back (Esc)",
                        onclick: move |_| close.call(()),
                        "\u{2190} Back"
                    }
                }
                span {
                    "data-control": AFTER,
                    tabindex: "0",
                    onfocus: move |_| focus_element(panel),
                }
            }
        }
    }
}

/// The frame over a page, for the gallery, with the choices of a run in it.
#[component]
pub(crate) fn OverlayPage(slug: &'static str, title: String, children: Element) -> Element {
    super::esc::provide_esc_layers();
    rsx! {
        Overlay { slug, title, opened_by: "", on_close: move |()| {}, {children} }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::click_harness::Mounted;
    use crate::cockpit::viewer::FOCUS_LOG;

    const DOOR: &str = "the-door";

    fn page() -> Element {
        super::super::esc::provide_esc_layers();
        let mut open = use_signal(|| false);
        rsx! {
            button { id: DOOR, "data-control": DOOR, onclick: move |_| open.set(true), "Open" }
            if open() {
                Overlay {
                    slug: "inspection-settings",
                    title: "Settings",
                    opened_by: DOOR,
                    or_to: vec!["the-page"],
                    on_close: move |()| open.set(false),
                    p { "inside" }
                }
            }
        }
    }

    fn went_to() -> Vec<String> {
        FOCUS_LOG.with(|l| std::mem::take(&mut *l.borrow_mut()))
    }

    #[tokio::test(flavor = "current_thread")]
    async fn the_overlay_keeps_the_focus_inside_and_gives_it_back() {
        let mut page = Mounted::mount_app(page);
        went_to();
        page.click(DOOR);
        let html = page.until("the overlay", |h| h.contains("inside")).await;
        assert!(html.contains("aria-modal=\"true\""), "{html}");
        page.pump(20).await;
        assert_eq!(went_to(), [OVERLAY_PANEL], "the keyboard comes in");
        // Tab off the last stop comes in again at the frame, and Shift Tab off the first one at
        // Back.
        page.focus(AFTER);
        page.pump(20).await;
        assert_eq!(went_to(), [OVERLAY_PANEL]);
        page.focus(BEFORE);
        page.pump(20).await;
        assert_eq!(went_to(), [OVERLAY_BACK]);
        page.click(OVERLAY_BACK);
        page.until("the page alone", |h| !h.contains("inside"))
            .await;
        assert_eq!(
            went_to(),
            [format!("{DOOR} or the-page")],
            "and goes back to what opened it, or on to the page"
        );
    }
}
