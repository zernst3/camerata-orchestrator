//! Half a reason typed, above the page (decision 6 of the navigation plan): the prompts of the
//! table, the code viewer and the stacked view keep their text here, by project, place and kind of
//! decision ([`camerata_ui_core::kept_text`]).

use crate::cockpit::long_text::LongText;
use camerata_ui_core::kept_text::{HalfTyped, KeptText, KeptTexts, TextOf};
use dioxus::core::ScopeId;
use dioxus::prelude::*;

use super::scan::{use_kept, KeptAbove, Sessions};

/// The texts of every project of this window.
pub(crate) type TextSessions = Sessions<ProjectTexts>;

/// How a prompt was closed without a decision.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Closed {
    /// **Cancel**: what was typed is thrown away.
    ByCancel,
    /// Esc: it is there again when the prompt opens for the same places.
    ByEsc,
}

/// The texts of one project that are typed and not stored.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct ProjectTexts {
    texts: Signal<KeptTexts>,
    /// The inspection the table on the page has read.
    inspection: Signal<String>,
}

impl KeptAbove for ProjectTexts {
    fn new_in(scope: ScopeId) -> Self {
        Self {
            texts: Signal::new_in_scope(KeptTexts::default(), scope),
            inspection: Signal::new_in_scope(String::new(), scope),
        }
    }
}

/// The texts of `project`, for a prompt.
pub(crate) fn use_texts(project: &str) -> ProjectTexts {
    use_kept(Some(project))
}

impl ProjectTexts {
    /// The table on the page shows `inspection`: what is typed from here on was typed in it.
    pub(crate) fn typed_from_here_in(self, inspection: &str) {
        let mut shown = self.inspection;
        if *shown.peek() != inspection {
            shown.set(inspection.to_string());
        }
    }

    /// Keep what the field for `of` holds now. `place` is where, in words.
    pub(crate) fn note(self, of: TextOf, typed: HalfTyped, place: &str) {
        let mut texts = self.texts;
        let inspection = self.inspection.peek().clone();
        texts.write().note(of, typed, &inspection, place);
    }

    pub(crate) fn typed(self, of: &TextOf) -> Option<HalfTyped> {
        // Gone with a table that was mounted alone.
        self.texts.try_peek().ok()?.typed(of).cloned()
    }

    /// The reason a field for `of` opens with.
    pub(crate) fn reason_or(self, of: &TextOf, filled_in: String) -> String {
        self.texts.peek().reason_or(of, filled_in)
    }

    /// **Cancel**, or the decision was stored.
    pub(crate) fn end(self, of: &TextOf) {
        if self.typed(of).is_some() {
            let mut texts = self.texts;
            texts.write().end(of);
        }
    }

    /// A prompt closed: only **Cancel** ends its text.
    pub(crate) fn closed(self, how: Closed, of: Option<TextOf>) {
        if let (Closed::ByCancel, Some(of)) = (how, of) {
            self.end(&of);
        }
    }
}

pub(crate) const COPY_HALF_TYPED: &str = "copy-half-typed";

/// Over an earlier inspection, which is read only: what was typed there and never stored, to copy.
/// Its place may be gone from the newer inspection, so no prompt opens with it any more.
#[component]
pub(crate) fn HalfTypedHere(project_id: String, inspection: String) -> Element {
    let texts = use_texts(&project_id);
    let read = texts.texts.read();
    let typed: Vec<KeptText> = read.typed_in(&inspection).cloned().collect();
    if typed.is_empty() {
        return rsx! {};
    }
    rsx! {
        div { class: "review-read-only half-typed", role: "status",
            p { class: "review-read-only-msg",
                "You began these texts here and did not save them. They are kept until you close the app."
            }
            ul {
                for text in typed {
                    HalfTypedLine { text }
                }
            }
        }
    }
}

/// Under the summary of the package: the ones written for an earlier inspection that the app can't
/// name. They are not offered for this one, and they are not thrown away.
#[component]
pub(crate) fn SummariesLeftOver(summaries: Signal<Vec<String>>) -> Element {
    if summaries.read().is_empty() {
        return rsx! {};
    }
    rsx! {
        div { class: "review-read-only half-typed", role: "status",
            p { class: "review-read-only-msg",
                "You wrote this for an earlier inspection, so it is not in this package. It is kept until you close the app."
            }
            ul {
                for text in summaries() {
                    li {
                        q { LongText { text: text.clone() } }
                        " "
                        CopyText { text, what: "the summary" }
                    }
                }
            }
        }
    }
}

#[component]
fn CopyText(text: String, what: String) -> Element {
    let mut copied = use_signal(|| Option::<bool>::None);
    rsx! {
        button {
            class: "btn-edit-sm",
            "data-control": COPY_HALF_TYPED,
            "aria-label": "Copy {what}",
            onclick: move |_| {
                let text = text.clone();
                spawn(async move {
                    copied.set(Some(crate::source_ui::copy_to_clipboard(&text).await));
                });
            },
            match copied() {
                None => "Copy",
                Some(true) => "Copied",
                Some(false) => "Could not copy",
            }
        }
    }
}

#[component]
fn HalfTypedLine(text: KeptText) -> Element {
    let to_copy = text.to_copy();
    let shown = to_copy.clone();
    let what = format!("{}, {}", text.place, text.of.doing());
    rsx! {
        li {
            span { "{what}: " }
            q { LongText { text: shown } }
            " "
            CopyText { text: to_copy, what: "the text for {what}" }
        }
    }
}
