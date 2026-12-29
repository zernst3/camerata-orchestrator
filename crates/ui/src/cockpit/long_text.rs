//! How a long text from data shows: its first sentence and a button for the rest, or the first few
//! lines of a list and a button for the others. What is cut where is pure
//! (`camerata_ui_core::long_text`); this draws it.
//!
//! The whole text is always in the page, closed or open, and **Copy** takes it as it was written.
//! The id of a rule in it opens that rule ([`super::rule_reader`]).

use camerata_ui_core::long_text::{
    folded, paragraphs, pieces, show_all_items_label, show_all_label, shown_while_closed, Folded,
    Joint, Paragraph, Piece, SHOW_LESS,
};
use dioxus::prelude::*;

use super::rule_reader::RuleRef;

/// The `data-control` marks of the button that opens and closes, and of **Copy**.
pub(crate) const LONG_TOGGLE: &str = "long-text-toggle";
pub(crate) const LONG_COPY: &str = "long-text-copy";

/// `text` with its rule ids as links, all of it. No element of its own around it. This is for what
/// the app itself says: a refusal, a warning, an error, an offer. It names what happened and what to
/// do, so none of it is ever behind a press.
#[component]
pub(crate) fn RuleWords(text: String) -> Element {
    rsx! {
        for piece in pieces(&text) {
            match piece {
                Piece::Text(words) => rsx! { "{words}" },
                Piece::Rule(rule_id) => rsx! { RuleRef { rule_id } },
            }
        }
    }
}

/// A text that a rule, a model, a tool or a person wrote; what the app says itself is
/// [`RuleWords`]. A short one shows as it is; a long one shows its first sentence, and the
/// button shows the rest in paragraphs. Phrasing elements only, so it may stand in a `p`; not in a
/// `button`, because it has buttons itself.
#[component]
pub(crate) fn LongText(
    text: ReadSignal<String>,
    /// Drawn open, for the gallery.
    #[props(default)]
    starts_open: bool,
) -> Element {
    let cut = use_memo(move || folded(&text.read()));
    // The text it was opened on: another text in the same place starts closed.
    let mut opened = use_signal(|| starts_open.then(|| text.peek().clone()));
    let open = opened.read().as_ref() == Some(&*text.read());
    let Some(Folded {
        lead,
        joint,
        mut rest,
        words,
    }) = cut()
    else {
        return rsx! { RuleWords { text: text() } };
    };
    let goes_on = matches!(joint, Joint::Space | Joint::Nothing)
        .then(|| rest.first_mut().map(|p| std::mem::take(&mut p.text)))
        .flatten();
    let gap = if joint == Joint::Space { " " } else { "" };
    rsx! {
        span { class: "long-text", "data-open": "{open}",
            span { class: "long-par",
                RuleWords { text: lead }
                if let Some(more) = goes_on {
                    span { class: "long-more", hidden: !open,
                        RuleWords { text: "{gap}{more}" }
                    }
                }
                if joint != Joint::Sentence && !open {
                    span { aria_hidden: "true", "\u{2026}" }
                }
            }
            span { class: "long-controls",
                button {
                    r#type: "button",
                    class: "long-toggle",
                    "data-control": LONG_TOGGLE,
                    "aria-expanded": "{open}",
                    onclick: move |e| {
                        e.stop_propagation();
                        opened.set((!open).then(|| text.peek().clone()));
                    },
                    if open {
                        {SHOW_LESS}
                    } else {
                        "{show_all_label(words)}"
                    }
                }
                CopyWhole { text }
            }
            span { class: "long-rest", hidden: !open,
                for (i , par) in rest.into_iter().enumerate() {
                    ParagraphView { key: "{i}", par }
                }
            }
        }
    }
}

/// A text in its paragraphs, all of it: for a window that is there to be read.
#[component]
pub(crate) fn WholeText(text: String) -> Element {
    rsx! {
        span { class: "long-text", "data-open": "true",
            for (i , par) in paragraphs(&text).into_iter().enumerate() {
                ParagraphView { key: "{i}", par }
            }
        }
    }
}

#[component]
fn ParagraphView(par: Paragraph) -> Element {
    rsx! {
        if !par.text.is_empty() {
            span { class: "long-par", RuleWords { text: par.text } }
        }
        if !par.items.is_empty() {
            span { class: "long-items", role: "list",
                for (i , item) in par.items.into_iter().enumerate() {
                    span { key: "{i}", class: "long-item", role: "listitem", RuleWords { text: item } }
                }
            }
        }
    }
}

/// **Copy**: the whole text, open or closed, as it was written.
#[component]
fn CopyWhole(text: ReadSignal<String>) -> Element {
    let mut copied = use_signal(|| Option::<(String, bool)>::None);
    let said = match &*copied.read() {
        Some((of, true)) if *of == *text.read() => "Copied",
        Some((of, false)) if *of == *text.read() => "Could not copy",
        _ => "Copy",
    };
    rsx! {
        button {
            r#type: "button",
            class: "long-toggle",
            "data-control": LONG_COPY,
            title: "Copy the whole text",
            onclick: move |e| {
                e.stop_propagation();
                let whole = text.peek().clone();
                async move {
                    let done = camerata_ui::platform::current().copy_text(&whole).await;
                    copied.set(Some((whole, done)));
                }
            },
            span { role: "status", "{said}" }
        }
    }
}

/// Lines the app says itself, such as the notes of an inspection: all of them, one below the other.
#[component]
pub(crate) fn WholeList(items: Vec<String>) -> Element {
    rsx! {
        span { class: "long-list", role: "list",
            for (i , item) in items.into_iter().enumerate() {
                span { key: "{i}", class: "long-item", role: "listitem", RuleWords { text: item } }
            }
        }
    }
}

/// Lines from data, such as files or reasons: the first few show, and the button shows the others.
#[component]
pub(crate) fn LongList(
    items: ReadSignal<Vec<String>>,
    /// The class of each line.
    #[props(default)]
    item_class: String,
) -> Element {
    let mut opened = use_signal(|| Option::<Vec<String>>::None);
    let open = opened.read().as_ref() == Some(&*items.read());
    let all = items.read().len();
    let first = shown_while_closed(all);
    let whole = use_memo(move || items.read().join("\n"));
    rsx! {
        span { class: "long-list", role: "list", "data-open": "{open}",
            for (i , item) in items.read().iter().enumerate() {
                span {
                    key: "{i}",
                    class: "long-item {item_class}",
                    role: "listitem",
                    hidden: i >= first && !open,
                    LongText { text: item.clone() }
                }
            }
        }
        if first < all {
            span { class: "long-controls",
                button {
                    r#type: "button",
                    class: "long-toggle",
                    "data-control": LONG_TOGGLE,
                    "aria-expanded": "{open}",
                    onclick: move |e| {
                        e.stop_propagation();
                        let next = if open { None } else { Some(items.peek().clone()) };
                        opened.set(next);
                    },
                    if open {
                        {SHOW_LESS}
                    } else {
                        "{show_all_items_label(all)}"
                    }
                }
                CopyWhole { text: whole }
            }
        }
    }
}

/// Lines that hold controls of their own, such as the places of a rule: the first few show, and the
/// button shows the others. It stays open while lines come and go.
#[component]
pub(crate) fn FoldedItems(items: Vec<Element>) -> Element {
    let mut open = use_signal(|| false);
    let all = items.len();
    let first = shown_while_closed(all);
    rsx! {
        ul {
            for (i , item) in items.into_iter().enumerate() {
                li { key: "{i}", hidden: i >= first && !open(), {item} }
            }
        }
        if first < all {
            div { class: "long-controls",
                button {
                    r#type: "button",
                    class: "long-toggle",
                    "data-control": LONG_TOGGLE,
                    "aria-expanded": "{open}",
                    onclick: move |_| open.toggle(),
                    if open() {
                        {SHOW_LESS}
                    } else {
                        "{show_all_items_label(all)}"
                    }
                }
            }
        }
    }
}

/// A block that opens and closes under a title that always shows, with how much is in it.
#[component]
pub(crate) fn FoldedBlock(
    class: String,
    title: String,
    count: String,
    /// Drawn open, for the gallery.
    #[props(default)]
    starts_open: bool,
    children: Element,
) -> Element {
    let mut open = use_signal(|| starts_open);
    rsx! {
        div { class: "{class}", "data-open": "{open}",
            button {
                r#type: "button",
                class: "long-block-head",
                "data-control": LONG_TOGGLE,
                "aria-expanded": "{open}",
                onclick: move |_| open.toggle(),
                span { aria_hidden: "true", if open() { "\u{25BE}" } else { "\u{25B8}" } }
                span { class: "long-block-title", "{title}" }
                span { class: "long-block-count", "{count}" }
            }
            div { class: "long-block-body", hidden: !open(), {children} }
        }
    }
}

/// The words of a drawn page as one reads them with every text opened: no marks, no buttons of a
/// fold, one space between paragraphs. Characters stay escaped.
#[cfg(test)]
pub(crate) fn words_shown(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let ends = if rest.starts_with("<span class=\"long-controls\"") {
            "</button></span>"
        } else if rest.starts_with("<span aria-hidden=\"true\">\u{2026}") {
            "</span>"
        } else {
            ">"
        };
        let end = rest.find(ends).map_or(rest.len(), |i| i + ends.len());
        if !rest.starts_with("</") && !rest.starts_with("<span class=\"long-more\"") {
            let apart = ["long-", "<p", "<div", "<li"];
            if apart.iter().any(|a| rest[..end].contains(a)) {
                out.push(' ');
            }
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
#[path = "long_text_tests.rs"]
mod tests;
