//! The export button, with the warning about texts that would make the client's file sound like a
//! certificate and the window that lists them (Zach, 2026-12-25).
//!
//! Pressing the button first asks the server which texts hold such a word and wait for the
//! reviewer. With none, the export runs. With some, a warning stands under the button: "Review the
//! texts" opens the window, where each text is shown with its place and can be edited or accepted,
//! alone or all at once; "Export anyway" exports as it is. Nothing here blocks an export.

use crate::cockpit::long_text::RuleWords;
use camerata_api_types::review_view::{ClientTextChoice, ClientTextsReq, WordToChange, WordsLeft};
use camerata_ui_core::export_panel as words;
use dioxus::prelude::*;

use super::tree::{run_to_the_end_of, LeftBehind, ShellRefresh};
use camerata_ui::app_folder::use_app_folder;
use camerata_ui::review_io::ReviewApi;

/// The element id of the window, which takes the keyboard when it opens.
pub(crate) const WINDOW_ID: &str = "export-words-window";

/// What a write of the window was about, for a reviewer who has left it.
const PLACE: &str = "The texts of the export";

/// The marks of the controls. As constants, not as texts in the markup: a fixed text there is part
/// of the template, which the click tests never see.
pub(crate) mod control {
    pub(crate) const REVIEW: &str = "export-words-review";
    pub(crate) const ANYWAY: &str = "export-words-anyway";
    pub(crate) const EXPORT_NOW: &str = "export-words-export";
    pub(crate) const ACCEPT_ALL: &str = "export-words-accept-all";
    pub(crate) const INPUT: &str = "export-words-input";
    pub(crate) const SAVE: &str = "export-words-save";
    pub(crate) const EDIT: &str = "export-words-edit";
    pub(crate) const ACCEPT: &str = "export-words-accept";
}

/// The export button of a package the gate lets through.
#[component]
pub(crate) fn ExportButton(
    project_id: String,
    inspection: Option<String>,
    /// An export is running.
    busy: bool,
    /// Run the export.
    export: Callback<()>,
) -> Element {
    // Read the context outside the hook: a hook may not be called inside another hook's closure.
    let shared = try_use_context::<ReviewApi>();
    let folder = use_app_folder();
    let api = use_hook(|| {
        shared.unwrap_or_else(|| {
            ReviewApi::http_for(
                &crate::bff_base(),
                project_id.clone(),
                inspection.as_deref(),
                folder,
            )
        })
    });
    let refresh = try_use_context::<ShellRefresh>();
    let mut waiting = use_signal(Vec::<WordToChange>::new);
    let mut asked = use_signal(|| false);
    let mut open = use_signal(|| false);
    let mut working = use_signal(|| false);
    let mut error = use_signal(|| Option::<String>::None);

    let press = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            working.set(true);
            spawn(async move {
                // A list that cannot be read is no reason to hold the export: the answer to the
                // export names the places that are left.
                let found = api.reads.words_to_change().await.unwrap_or_default();
                working.set(false);
                asked.set(!found.words_to_change.is_empty());
                waiting.set(found.words_to_change);
                if !asked() {
                    export.call(());
                }
            });
        }
    };
    let go = Callback::new(move |()| {
        open.set(false);
        asked.set(false);
        export.call(());
    });
    let left_behind = use_hook(LeftBehind::here);
    // An export reads these texts, so the write runs to its end and an export waits for it.
    let choose = Callback::new(move |texts: Vec<ClientTextChoice>| {
        let api = api.clone();
        working.set(true);
        error.set(None);
        let req = ClientTextsReq {
            texts,
            by: String::new(),
        };
        run_to_the_end_of(
            &project_id,
            async move { api.writes.post_client_texts(req).await },
            move |answer| {
                match answer {
                    Ok(left) => {
                        waiting.set(left.words_to_change);
                        // The table shows a changed text too.
                        if let Some(mut refresh) = refresh {
                            refresh.0 += 1;
                        }
                    }
                    Err(e) => error.set(Some(e.message)),
                }
                working.set(false);
            },
            move |answer| {
                left_behind.hear(PLACE, answer.map(|_| ()).map_err(|e| e.message));
            },
        );
    });
    let count = waiting.read().len();
    rsx! {
        button {
            class: "btn-run",
            "data-tour": camerata_ui_core::walkthrough::target::EXPORT_PACKAGE,
            "data-control": super::scan::EXPORT_CONTROL,
            disabled: busy || working(),
            onclick: press,
            if busy { "Exporting\u{2026}" } else { {words::HEADING} }
        }
        if asked() && count > 0 {
            div { class: "export-words", role: "alert", id: "export-words",
                p { class: "export-words-head", {words::words_warning(count)} }
                div { class: "queue-prompt-actions",
                    button {
                        class: "btn-run export-words-review",
                        "data-control": control::REVIEW,
                        onclick: move |_| open.set(true),
                        "Review the texts"
                    }
                    button {
                        class: "btn-edit-sm export-words-anyway",
                        "data-control": control::ANYWAY,
                        disabled: busy || working(),
                        onclick: move |_| go.call(()),
                        "Export anyway"
                    }
                }
            }
        }
        if open() {
            WordsWindow {
                waiting: waiting.read().clone(),
                working: working(),
                error: error(),
                on_choose: choose,
                on_export: go,
                on_close: move |()| open.set(false),
            }
        }
    }
}

/// The window: every text that waits, each with where it is, to edit or accept.
#[component]
pub(crate) fn WordsWindow(
    waiting: Vec<WordToChange>,
    working: bool,
    error: Option<String>,
    on_choose: Callback<Vec<ClientTextChoice>>,
    on_export: Callback<()>,
    on_close: Callback<()>,
) -> Element {
    // Take the keyboard when it opens, so Esc closes it and no key reaches the page under it.
    use_effect(|| {
        super::viewer::focus_element(WINDOW_ID);
        super::viewer::stop_second_clicks();
    });
    let none = waiting.is_empty();
    let all: Vec<ClientTextChoice> = waiting.iter().map(accept).collect();
    rsx! {
        div { class: "rule-modal-overlay",
            div {
                class: "rule-modal export-words-window",
                id: "{WINDOW_ID}",
                tabindex: "0",
                role: "dialog",
                "aria-modal": "true",
                "aria-label": words::WORDS_TITLE,
                onkeydown: move |e| {
                    e.stop_propagation();
                    if e.key() == Key::Escape {
                        on_close.call(());
                    }
                },
                crate::cockpit::esc::EscLayer { on_close: move |()| on_close.call(()) }
                div { class: "rule-modal-head",
                    span { class: "rule-modal-title", {words::WORDS_TITLE} }
                    button {
                        class: "rule-modal-close",
                        "aria-label": "Close",
                        onclick: move |_| on_close.call(()),
                        "\u{2715}"
                    }
                }
                p { class: "section-hint",
                    if none { {words::WORDS_NONE_LEFT} } else { {words::WORDS_HINT} }
                }
                if let Some(error) = error {
                    p { class: "export-words-error", role: "alert", RuleWords { text: error } }
                }
                ul { class: "export-words-list",
                    for w in waiting {
                        WordItem { key: "{w.text}", word: w, working, on_choose }
                    }
                }
                div { class: "queue-prompt-actions",
                    if none {
                        button {
                            class: "btn-run export-words-export",
                            "data-one-click": "true",
                            "data-control": control::EXPORT_NOW,
                            onclick: move |_| on_export.call(()),
                            "Export now"
                        }
                    } else {
                        button {
                            class: "btn-run export-words-accept-all",
                            "data-control": control::ACCEPT_ALL,
                            disabled: working,
                            onclick: move |_| on_choose.call(all.clone()),
                            "Accept all"
                        }
                    }
                    button {
                        class: "btn-edit-sm",
                        onclick: move |_| on_close.call(()),
                        "Close"
                    }
                }
            }
        }
    }
}

fn accept(word: &WordToChange) -> ClientTextChoice {
    ClientTextChoice {
        shown: word.text.clone(),
        new: None,
    }
}

/// One text of the window.
#[component]
fn WordItem(
    word: WordToChange,
    working: bool,
    on_choose: Callback<Vec<ClientTextChoice>>,
) -> Element {
    // The text being written, while it is edited.
    let mut draft = use_signal(|| Option::<String>::None);
    let name = word.field.label();
    let place = words::word_place(&word);
    let (text, accepted) = (word.text.clone(), accept(&word));
    let same = draft
        .read()
        .as_deref()
        .is_none_or(|d| d.trim().is_empty() || d.trim() == text.trim());
    let shown = text.clone();
    rsx! {
        li { class: "export-words-item",
            p { class: "export-words-place",
                "{name} "
                span { class: "export-words-where", "{place}" }
            }
            if let Some(value) = draft() {
                textarea {
                    class: "queue-reason-input export-words-input",
                    "data-control": control::INPUT,
                    rows: "6",
                    "aria-label": "{name}, {place}",
                    value: "{value}",
                    oninput: move |e| draft.set(Some(e.value())),
                    onkeydown: move |e| {
                        e.stop_propagation();
                        if e.key() == Key::Escape {
                            draft.set(None);
                        }
                    },
                }
                div { class: "queue-prompt-actions",
                    button {
                        class: "btn-run export-words-save",
                        "data-one-click": "true",
                        "data-control": control::SAVE,
                        disabled: working || same,
                        onclick: move |_| {
                            on_choose
                                .call(vec![ClientTextChoice { shown: shown.clone(), new: draft() }]);
                        },
                        "Save"
                    }
                    button {
                        class: "btn-edit-sm",
                        onclick: move |_| draft.set(None),
                        "Cancel"
                    }
                }
            } else {
                p { class: "export-words-text",
                    for (i, (part, marked)) in words::marked(&word.text, &word.word).into_iter().enumerate() {
                        if marked {
                            mark { key: "{i}", "{part}" }
                        } else {
                            span { key: "{i}", "{part}" }
                        }
                    }
                }
                div { class: "queue-prompt-actions",
                    button {
                        class: "btn-edit-sm export-words-edit",
                        "data-control": control::EDIT,
                        disabled: working,
                        "aria-label": "Edit {name}, {place}",
                        onclick: move |_| draft.set(Some(text.clone())),
                        "Edit"
                    }
                    button {
                        class: "btn-edit-sm export-words-accept",
                        "data-one-click": "true",
                        "data-control": control::ACCEPT,
                        disabled: working,
                        "aria-label": "Accept {name}, {place}",
                        onclick: move |_| on_choose.call(vec![accepted.clone()]),
                        "Accept"
                    }
                }
            }
        }
    }
}

/// The places of the package just saved that hold such a word nobody changed or accepted.
#[component]
pub(crate) fn WordsLeftNote(left: WordsLeft) -> Element {
    let more = left.total.saturating_sub(left.first.len());
    rsx! {
        div { class: "export-words", role: "status", id: "export-words-left",
            p { class: "export-words-head", {words::words_left(left.total)} }
            ul { class: "export-words-list",
                for (i, w) in left.first.into_iter().enumerate() {
                    li { key: "{i}", class: "export-words-item",
                        p { class: "export-words-place", "{w.file}, {w.location}" }
                        p { class: "export-words-text", "{w.around}" }
                    }
                }
            }
            if more > 0 {
                p { class: "section-hint", "And {more} more." }
            }
        }
    }
}

#[cfg(test)]
#[path = "export_words_tests.rs"]
mod tests;
