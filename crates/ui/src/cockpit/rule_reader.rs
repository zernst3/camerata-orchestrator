//! A rule read from its id in another text: the rule library's own words in a window over whatever
//! is on the screen. It only shows; nothing can be chosen or changed in it.

use std::sync::atomic::{AtomicU64, Ordering};

use dioxus::prelude::*;

use super::long_text::WholeText;
use super::overlay::Overlay;
use super::rules::fetch_corpus_rules;
use super::viewer::focus_element;

/// The `data-control` mark of an id that opens its rule.
pub(crate) const RULE_REF: &str = "rule-ref";
/// The id of the window's frame: it can stand over the settings, which have a frame too.
pub(crate) const RULE_PANEL: &str = "rule-text-panel";
/// What the window says for an id the library does not have, and when it can't be read.
pub(crate) const NOT_IN_LIBRARY: &str = "This rule isn't in the rule library.";
pub(crate) const LIBRARY_UNREAD: &str =
    "The rule library could not be read. Close this and open the rule again.";

/// The rules open for reading, the last one on top, and the id of the link the first came from.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct Reading {
    rules: Vec<String>,
    opened_by: String,
}

/// The door to the window. Without one (a component drawn alone) an id is plain text.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct RuleReader(Signal<Reading>);

/// Make the door for everything under this component.
pub(crate) fn provide_rule_reader() -> RuleReader {
    let reading = use_signal(Reading::default);
    use_context_provider(|| RuleReader(reading))
}

/// The id of a rule in a text.
#[component]
pub(crate) fn RuleRef(rule_id: String) -> Element {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let Some(RuleReader(mut reading)) = try_use_context::<RuleReader>() else {
        return rsx! { "{rule_id}" };
    };
    let id = use_hook(|| format!("rule-ref-{}", NEXT.fetch_add(1, Ordering::Relaxed)));
    rsx! {
        button {
            id: "{id}",
            r#type: "button",
            class: "rule-ref",
            "data-control": RULE_REF,
            title: "Read this rule",
            onclick: {
                let rule_id = rule_id.clone();
                move |e: MouseEvent| {
                    e.stop_propagation();
                    let mut now = reading.write();
                    if now.rules.is_empty() {
                        now.opened_by = id.clone();
                    } else {
                        // The link goes with the rule it is in; the window keeps the keyboard.
                        focus_element(RULE_PANEL);
                    }
                    now.rules.push(rule_id.clone());
                }
            },
            "{rule_id}"
        }
    }
}

/// The window, drawn once per page. **Back** and Esc go back to the rule before it, and from the
/// first one to where it was opened.
#[component]
pub(crate) fn RuleReaderWindow() -> Element {
    let RuleReader(mut reading) = use_context::<RuleReader>();
    let shown = use_memo(move || reading.read().rules.last().cloned());
    let Some(rule_id) = shown() else {
        return rsx! {};
    };
    rsx! {
        Overlay {
            slug: "rule-text",
            title: rule_id.clone(),
            opened_by: reading.peek().opened_by.clone(),
            ids: (RULE_PANEL, "rule-text-back"),
            on_close: move |()| {
                reading.write().rules.pop();
                if !reading.peek().rules.is_empty() {
                    focus_element(RULE_PANEL);
                }
            },
            RuleWordsOf { rule_id }
        }
    }
}

/// The library's words for one rule.
#[component]
fn RuleWordsOf(rule_id: String) -> Element {
    // Read when the first rule opens and kept while the window is open.
    let library = use_resource(fetch_corpus_rules);
    let read = library.read();
    let Some(answer) = &*read else {
        return rsx! { p { class: "rule-modal-note", role: "status", "Reading the rule\u{2026}" } };
    };
    let Some(rules) = answer else {
        return rsx! { p { class: "rule-modal-note", role: "alert", {LIBRARY_UNREAD} } };
    };
    let Some(rule) = rules.iter().find(|r| r.id == rule_id) else {
        return rsx! { p { class: "rule-modal-note", role: "status", {NOT_IN_LIBRARY} } };
    };
    rsx! {
        div { class: "rule-reader", "data-rule": "{rule.id}",
            h3 { class: "rule-reader-title", "{rule.title}" }
            for option in rule.options.iter() {
                section { key: "{option.id}", class: "rule-modal-section",
                    if rule.options.len() > 1 {
                        p { class: "rule-reader-option",
                            "{option.label}"
                            if rule.default_option.as_ref() == Some(&option.id) {
                                span { class: "rule-opt-default-badge", "default" }
                            }
                        }
                    }
                    WholeText { text: option.directive.clone() }
                    if !option.why.is_empty() {
                        p { class: "rule-modal-label", "Why" }
                        WholeText { text: option.why.clone() }
                    }
                }
            }
            if let Some(why) = rule.decision_why.as_ref().filter(|w| !w.is_empty()) {
                section { class: "rule-modal-section",
                    p { class: "rule-modal-label", "Why it is a rule" }
                    WholeText { text: why.clone() }
                }
            }
        }
    }
}
