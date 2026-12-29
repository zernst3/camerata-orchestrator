//! The undo bar and the notice of the site detail. They stand in the pane of the row, and by
//! themselves when a write took the row out of the table: an answered check leaves the filter
//! "Check open", and its Undo must not leave with it.

use dioxus::prelude::*;

use super::{DetailBanner, DetailEvent, DetailNotice, DetailPanel};

/// The `data-control` mark of the bar's button.
pub(crate) const DETAIL_UNDO: &str = "site-detail-undo";

/// The undo bar in its slot.
#[component]
pub(crate) fn UndoSlot(undo: Option<DetailBanner>, on_event: Callback<DetailEvent>) -> Element {
    rsx! {
        div { class: "site-detail-undo-slot",
            if let Some(banner) = undo {
                div {
                    class: if banner.seconds_left.is_some() { "pane-undo site-detail-undo" } else { "pane-undo site-detail-undo spent" },
                    // Only the words are announced; the countdown beside them is not.
                    span { class: "pane-undo-msg", role: "status", title: "{banner.message}",
                        "{banner.message}"
                        if banner.seconds_left.is_none() && !banner.undone {
                            span { class: "visually-hidden", "Undo no longer available" }
                        }
                    }
                    button {
                        class: "btn-edit-sm pane-undo-btn",
                        "data-control": DETAIL_UNDO,
                        disabled: banner.seconds_left.is_none(),
                        onclick: move |_| on_event.call(DetailEvent::Undo),
                        "{banner.button}"
                    }
                    span { class: "pane-undo-left", aria_hidden: "true", "{banner.seconds_left.unwrap_or(0)}s" }
                }
            } else {
                div { class: "pane-undo pane-kept", aria_hidden: "true",
                    span { class: "pane-undo-msg", "data-label": "Undo" }
                    button { class: "btn-edit-sm pane-undo-btn", tabindex: "-1", "data-label": "Undo" }
                    span { class: "pane-undo-left", "data-label": "5s" }
                }
            }
        }
    }
}

/// What the last write or undo has to say, if anything.
#[component]
pub(crate) fn NoticeLine(notice: Option<DetailNotice>) -> Element {
    rsx! {
        if let Some(notice) = notice {
            p {
                class: if notice.warn { "site-detail-notice warn" } else { "site-detail-notice" },
                role: if notice.warn { "alert" } else { "status" },
                "{notice.text}"
            }
        }
    }
}

/// The pane when no row is in hand: what is left of the last write, if anything.
#[component]
pub(crate) fn AfterTheRow(panel: DetailPanel, on_event: Callback<DetailEvent>) -> Element {
    rsx! {
        if panel.undo.is_some() {
            UndoSlot { undo: panel.undo.clone(), on_event }
        }
        NoticeLine { notice: panel.notice.clone() }
    }
}
