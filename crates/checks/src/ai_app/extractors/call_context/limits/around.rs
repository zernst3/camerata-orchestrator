//! A time limit put around the call: an abort signal a timer fires, `asyncio.wait_for`, a
//! `timeout` block, a race against a timer or a helper that by its name sets one.

use tree_sitter::Node;

use super::options::{Number, Reader, Shown};
use super::State;
use crate::ai_app::extractors::tools_and_stores::names::{Bound, Resolved};
use crate::ai_app::extractors::tools_and_stores::syntax::Syntax;
use crate::extract::ecma_walk::{descendants, is_function_like, named_children};

/// Words in the name of a helper, a block or a decorator that may set a time limit.
const TIME_WORDS: &[&str] = &[
    "timeout", "deadline", "race", "abort", "limit", "limited", "timed", "timebox", "cancel",
    "after", "bounded", "within",
];

/// What an abort signal says: set when a timer fires it, open when it is someone else's.
pub(crate) fn signal<'t, S: Syntax>(reader: &Reader<'_, 't, S>, value: Node<'t>) -> State {
    signal_at(reader, value, value, 0)
}

fn signal_at<'t, S: Syntax>(
    reader: &Reader<'_, 't, S>,
    value: Node<'t>,
    option: Node<'t>,
    hops: usize,
) -> State {
    let open = || {
        State::Open(
            "a signal can stop the call, and the code does not show whether a timer fires it"
                .to_string(),
        )
    };
    if hops > 4 {
        return open();
    }
    let inner = S::inner(value);
    let timed = descendants(inner).into_iter().any(|n| {
        reader.step(1);
        S::is_call(n) && S::callee(n).is_some_and(|c| reader.compact(c) == "AbortSignal.timeout")
    });
    if timed {
        return State::Set(reader.at(option));
    }
    let (holder, is_signal) = match S::member_parts(inner, reader.source) {
        Some((object, "signal")) => (S::inner(object), true),
        _ => (inner, false),
    };
    if !S::is_identifier(holder) {
        return open();
    }
    let name = reader.text(holder);
    let Resolved::One(index) = reader.names.resolve(name, holder.start_byte()) else {
        return open();
    };
    let decl = reader.names.decl(index);
    let Bound::Value(made) = &decl.bound else {
        return open();
    };
    if !is_signal {
        return signal_at(reader, *made, option, hops + 1);
    }
    // `setTimeout(() => controller.abort(), 9000)` anywhere the controller is used.
    let fired_by_a_timer = reader.names.uses(index).iter().any(|node| {
        reader.step(1);
        let aborts = matches!(S::member_of(*node, reader.source), Some((_, "abort")));
        aborts && inside_a_timer(reader, *node)
    });
    if fired_by_a_timer {
        State::Set(reader.at(option))
    } else {
        open()
    }
}

fn inside_a_timer<'t, S: Syntax>(reader: &Reader<'_, 't, S>, node: Node<'t>) -> bool {
    let mut current = node.parent();
    while let Some(n) = current {
        reader.step(1);
        if S::is_call(n) && reader.callee_name(n) == "setTimeout" {
            return true;
        }
        current = n.parent();
    }
    false
}

/// The time limit something around `call` puts on it, up to the function the call is in.
pub(crate) fn around<'t, S: Syntax>(reader: &Reader<'_, 't, S>, call: Node<'t>) -> State {
    let mut node = call;
    let mut left_function = false;
    while let Some(parent) = node.parent() {
        reader.step(1);
        match parent.kind() {
            "arguments" | "argument_list" => {
                if let Some(wrapper) = parent.parent().filter(|w| S::is_call(*w)) {
                    match wrapped(reader, wrapper) {
                        State::Absent => {}
                        state => return state,
                    }
                    node = wrapper;
                    continue;
                }
            }
            "with_statement" => {
                for item in descendants(parent)
                    .into_iter()
                    .filter(|n| n.kind() == "with_item")
                    .filter(|n| n.end_byte() <= call.start_byte())
                {
                    match block(reader, item) {
                        State::Absent => {}
                        state => return state,
                    }
                }
            }
            "decorated_definition" => {
                let named = named_children(parent)
                    .into_iter()
                    .filter(|n| n.kind() == "decorator")
                    .any(|n| says_time(reader.text(n)));
                if named {
                    return State::Open(
                        "a decorator on the function may set a time limit".to_string(),
                    );
                }
                return State::Absent;
            }
            _ => {}
        }
        let is_function =
            is_function_like(parent) || matches!(parent.kind(), "function_definition" | "lambda");
        if is_function {
            // A function handed straight to a helper is still inside that helper's call.
            let handed_over = parent
                .parent()
                .is_some_and(|p| matches!(p.kind(), "arguments" | "argument_list"));
            let decorated = parent
                .parent()
                .is_some_and(|p| p.kind() == "decorated_definition");
            if left_function || !(handed_over || decorated) {
                return State::Absent;
            }
            left_function = true;
        }
        node = parent;
    }
    State::Absent
}

/// What a call around the model call does to its time.
fn wrapped<'t, S: Syntax>(reader: &Reader<'_, 't, S>, wrapper: Node<'t>) -> State {
    let name = reader.callee_name(wrapper);
    if name == "wait_for" {
        let limit = match reader.keyword(wrapper, "timeout") {
            Shown::Absent => reader.positional(wrapper, 1),
            other => other,
        };
        return match limit {
            Shown::Value(value) => match reader.number(value, false) {
                Number::Limit => State::Set(reader.at(value)),
                Number::Off => State::Absent,
                Number::Open(why) => State::Open(why),
            },
            Shown::Absent => State::Absent,
            Shown::Hidden(why) => State::Open(why),
        };
    }
    if says_time(&name) {
        return State::Open(
            "the call is handed to a helper that may stop it after a time".to_string(),
        );
    }
    State::Absent
}

/// `async with asyncio.timeout(9):` and its like.
fn block<'t, S: Syntax>(reader: &Reader<'_, 't, S>, item: Node<'t>) -> State {
    let Some(call) = descendants(item).into_iter().find(|n| S::is_call(*n)) else {
        return State::Absent;
    };
    let name = reader.callee_name(call);
    if !says_time(&name) {
        return State::Absent;
    }
    match reader.positional(call, 0) {
        Shown::Value(value) if reader.number(value, false) == Number::Limit => {
            State::Set(reader.at(value))
        }
        _ => State::Open("a block around the call may stop it after a time".to_string()),
    }
}

/// Whether one of the words of a name is a word for a time limit.
fn says_time(name: &str) -> bool {
    words(name).iter().any(|w| TIME_WORDS.contains(&w.as_str()))
}

/// The words of a name in lowercase: `withTimeout` and `with_timeout` are `with`, `timeout`.
pub(crate) fn words(name: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut before_lower = false;
    for c in name.chars() {
        let starts = c.is_ascii_uppercase() && before_lower;
        if (!c.is_ascii_alphanumeric() || starts) && !word.is_empty() {
            out.push(std::mem::take(&mut word));
        }
        if c.is_ascii_alphanumeric() {
            word.push(c.to_ascii_lowercase());
        }
        before_lower = c.is_ascii_lowercase();
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}
