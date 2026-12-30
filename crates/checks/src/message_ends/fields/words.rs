//! What is wrong with a part of a message, in words.

use super::compare::Wrong;
use super::rows::EACH;
use super::{Path, What};

/// `order.id`, or the place of a whole value: `value 2`.
pub(in crate::message_ends) fn path(path: &Path) -> String {
    match path.fields.as_slice() {
        [] => format!("value {}", path.value + 1),
        fields => {
            // `text` in each of `all`
            let mut lists = fields.split(|field| field == EACH).rev().peekable();
            let last = lists.next().unwrap_or_default();
            let mut words = match last {
                [] => String::new(),
                last => format!("`{}`", last.join(".")),
            };
            while let Some(list) = lists.next() {
                words += if words.is_empty() {
                    "each of "
                } else {
                    " in each of "
                };
                match (list, lists.peek()) {
                    ([], None) => words += &format!("value {}", path.value + 1),
                    ([], Some(_)) => words += "its lists",
                    (list, _) => words += &format!("`{}`", list.join(".")),
                }
            }
            words
        }
    }
}

fn what(what: What) -> &'static str {
    match what {
        What::Text => "a text",
        What::Number => "a number",
        What::Truth => "true or false",
        What::List => "a list",
        What::Function => "a function",
        What::Fields => "an object",
        What::TextOrList => "a text or a list",
    }
}

/// The sentence after the name of the message. `reads` and `gives` are places.
pub(in crate::message_ends) fn sentence(
    wrong: Wrong,
    (part, name): (&Path, Option<&str>),
    instead: Option<&str>,
    (reads, gives): (&str, &str),
) -> String {
    let part = match name.filter(|name| part.fields.is_empty() && !name.is_empty()) {
        Some(name) => format!("{} (`{name}`)", path(part)),
        None => path(part),
    };
    let mut line = match wrong {
        Wrong::NotGiven => {
            format!("{part} is read in {reads}, and no sender gives it, in {gives}.")
        }
        Wrong::LeftOut => format!("{part} is read in {reads}, and it is not given in {gives}."),
        Wrong::OtherKind(given, needed) => format!(
            "{part} is {} in {gives}, and {reads} takes {}.",
            what(given),
            what(needed)
        ),
        Wrong::TooMany => {
            format!("{gives} gives {part}, and the receiver in {reads} fails with so many values.")
        }
        Wrong::NotTaken => {
            let name = name.unwrap_or_default();
            format!("`{name}` is given in {gives}, and the receiver in {reads} takes no value of that name.")
        }
        Wrong::NotAnswered => {
            format!("{gives} waits for an answer, and the receiver in {reads} takes no function to give it with.")
        }
    };
    if let Some(instead) = instead {
        line += &format!(" `{instead}` is given, and it is not read there.");
    }
    line
}
