//! Places that send a message whose name the code doesn't show: `{ name, data }`, `name: kindOf(x)`,
//! `'file/' + kind`. No file is linked by them. Whoever has to know every sender of a message can't
//! leave them out.

use std::sync::OnceLock;

use regex::Regex;

use super::{shapes, Constants, Side};

/// A call that sends messages written as objects, or handed to it by another name.
const SENDS: &str = r"(?P<of>[\w$]*)\s*\.\s*(?P<how>send|sendEvent|sendMany)\s*\(\s*";
/// The key that names the message.
const NAME: &str = r"\bname\s*(?P<sign>[:,}\]])\s*";

fn regex(cell: &'static OnceLock<Option<Regex>>, text: &str) -> Option<&'static Regex> {
    cell.get_or_init(|| Regex::new(text).ok()).as_ref()
}

/// Whether what stands at `at` is one name the code shows: a text or a known constant, whole.
fn is_shown(text: &str, at: usize, constants: &Constants) -> bool {
    let rest = &text[at..];
    let Some(sign) = rest.chars().next() else {
        return false;
    };
    let end = if matches!(sign, '\'' | '"' | '`') {
        let Some(end) = rest[1..].find(sign) else {
            return false;
        };
        // A template with open parts is found by its texts.
        end + 2
    } else {
        let is_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$' | '.');
        let end = rest.find(|c| !is_name(c)).unwrap_or(rest.len());
        let constant = &rest[..end];
        let root = constant.split('.').next().unwrap_or_default();
        let is_handed = matches!(
            root,
            "req"
                | "request"
                | "body"
                | "event"
                | "input"
                | "params"
                | "props"
                | "job"
                | "msg"
                | "message"
                | "payload"
                | "data"
                | "args"
                | "options"
                | "opts"
                | "ctx"
                | "this"
                | "self"
        );
        let is_known = !constants.texts_of(constant).is_empty() && !is_handed;
        if constant.is_empty() || !(is_known || constant.contains("env.")) {
            return false;
        }
        end
    };
    let after = rest[end..].trim_start();
    after.is_empty()
        || after.starts_with([',', '}', ')', ']', ';'])
        || after.starts_with("as ")
        || after.starts_with("//")
}

/// The bytes at which `text` sends something under a name it doesn't show.
pub(crate) fn senders(text: &str, constants: &Constants) -> Vec<usize> {
    static CALL: OnceLock<Option<Regex>> = OnceLock::new();
    static KEY: OnceLock<Option<Regex>> = OnceLock::new();
    let mut found = Vec::new();
    for hit in regex(&CALL, SENDS)
        .into_iter()
        .flat_map(|call| call.captures_iter(text))
    {
        let (Some(whole), Some(key)) = (hit.get(0), regex(&KEY, NAME)) else {
            continue;
        };
        let rest = &text[whole.end()..];
        let inside = &rest[..closing(rest)];
        let of = hit
            .name("of")
            .map_or("", |of| of.as_str())
            .to_ascii_lowercase();
        let is_events = &hit["how"] != "send"
            || ["inngest", "event", "bus"]
                .iter()
                .any(|word| of.contains(word));
        // `step.sendEvent('id', {...})`
        let starts = if inside.starts_with(['\'', '"', '`']) {
            inside
                .split_once(',')
                .map_or("", |(_, rest)| rest.trim_start())
        } else {
            inside
        };
        if starts.starts_with(['{', '[']) {
            let mut names = key.captures_iter(inside).peekable();
            if names.peek().is_none() {
                if is_events {
                    found.push(whole.start());
                }
                continue;
            }
            let is_open = names.any(|name| {
                let end = name.get(0).map_or(0, |name| name.end());
                &name["sign"] != ":" || !is_shown(text, whole.end() + end, constants)
            });
            // An object with a `name` in what it carries is no message with an open name.
            let has_shown = key.captures_iter(inside).next().is_some_and(|name| {
                let end = name.get(0).map_or(0, |name| name.end());
                &name["sign"] == ":" && is_shown(text, whole.end() + end, constants)
            });
            if is_open && (starts.starts_with('[') || !has_shown) {
                found.push(whole.start());
            }
        } else if is_events && !starts.is_empty() {
            found.push(whole.start());
        }
    }
    for shape in shapes::open()
        .iter()
        .filter(|shape| shape.side == Side::Sends)
    {
        for hit in shape.find.captures_iter(text) {
            if let Some(next) = hit.name("next") {
                if !is_shown(text, next.start(), constants) {
                    found.push(next.start());
                }
            }
        }
    }
    found.sort_unstable();
    found.dedup();
    found
}

/// The byte of the bracket that closes a call, from behind the one that opens it.
fn closing(text: &str) -> usize {
    let mut depth = 0;
    for (at, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => return at,
            ')' => depth -= 1,
            _ => {}
        }
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_the_code_does_not_show_is_an_open_sender() {
        let files = [("a.ts".to_string(), "const PAID = 'order/paid';".to_string())];
        let constants = Constants::read(&files);
        for text in [
            "inngest.send({ name: 'file/' + kind, data })",
            "inngest.send({ name, data })",
            "inngest.send({ data: { a: 1 }, name: eventNameFor(x) })",
            "inngest.send({ name: req.body.name, data })",
            "inngest.send({ name: ['file', 'uploaded'].join('/') })",
            "inngest.send(message)",
            "step.sendEvent('x', { name: kind })",
            "inngest.send([{ name: 'a/b' }, { name: kind }])",
            "bus.emit(kind, data)",
            "mailQueue.add(`a` + b, data)",
        ] {
            assert_eq!(senders(text, &constants).len(), 1, "{text}");
        }
        for text in [
            "inngest.send({ name: 'file/uploaded', data: { name: row.name } })",
            "inngest.send({\n  name: PAID,\n  data,\n})",
            "res.send({ ok: true })",
            "res.send(body)",
            "bus.emit('paid', data)",
        ] {
            assert!(senders(text, &constants).is_empty(), "{text}");
        }
    }
}
