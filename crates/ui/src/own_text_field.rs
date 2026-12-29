//! A text field that keeps its own text: the app reads what is typed and never writes it back.
//!
//! An ordinary field shows the text the app holds, and the app draws that text again a moment after
//! each key. Such a redraw can come late and bring an older text. For a field that says how much
//! money a run may spend, that is a number nobody meant. Here there is no such redraw: the text on
//! screen is the one that was typed. Only a text the app chose itself (another project's limit) is
//! put in, by a new field.

use std::cell::RefCell;
use std::rc::Rc;

use dioxus::prelude::*;

/// The text of the field as the app knows it, and which field on screen shows it.
struct Shown {
    /// The last text typed, or the one the app put in.
    text: String,
    /// The text the field began with, and its number: a new number is a new field.
    first: String,
    field: u32,
}

#[component]
pub(crate) fn OwnTextField(
    #[props(default)] id: Option<&'static str>,
    #[props(default)] class: Option<&'static str>,
    /// The `data-control` mark the tests and the walkthrough find it by.
    #[props(default)]
    control: Option<&'static str>,
    #[props(default)] placeholder: Option<&'static str>,
    #[props(default)] inputmode: Option<&'static str>,
    #[props(default)] disabled: bool,
    /// The text the app holds. It is put in the field only when it is not what was typed last.
    text: String,
    on_text: EventHandler<String>,
) -> Element {
    let shown = use_hook(|| {
        Rc::new(RefCell::new(Shown {
            text: text.clone(),
            first: text.clone(),
            field: 0,
        }))
    });
    let (field, first) = {
        let mut shown = shown.borrow_mut();
        if shown.text != text {
            shown.text = text.clone();
            shown.first = text;
            shown.field += 1;
        }
        (shown.field, shown.first.clone())
    };
    rsx! {
        for (field , first) in [(field, first)] {
            input {
                key: "{field}",
                id,
                class,
                "data-control": control,
                r#type: "text",
                placeholder,
                inputmode,
                initial_value: "{first}",
                disabled,
                oninput: {
                    let shown = shown.clone();
                    move |e: FormEvent| {
                        shown.borrow_mut().text = e.value();
                        on_text.call(e.value());
                    }
                },
            }
        }
    }
}

#[cfg(test)]
#[path = "own_text_field_tests.rs"]
mod tests;
