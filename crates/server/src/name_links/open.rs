//! Places that send a message whose name the code doesn't show: `{ name, data }`, `name: kindOf(x)`,
//! `'file/' + kind`. No file is linked by them. Whoever has to know every sender of a message can't
//! leave them out.

use std::sync::OnceLock;

use regex::Regex;

use super::{shapes, Constants, Side};

/// A call that sends messages written as objects, or handed to it by another name.
const SENDS: &str = r#"(?x)(?P<of>[\w$]*)\s*(?:
      \.\s*(?P<how>send|sendEvent|sendMany)
    | \??\.?\[\s*["'](?P<text>send|sendEvent|sendMany)["']\s*\])\s*\(\s*"#;
/// What sends answers, letters or bytes, and no message to a job.
const OTHERS: &str = r"(?i)^(?:res|resp|response|reply|rep|xhr|ws|wss|socket|sock|h|parent|child|worker|process|port)$|mail|sms|push|telegram|slack|resend|sendgrid|twilio|chat|request";
/// A client of messages under another name in this file: `import { inngest as client }`,
/// `const bus = inngest`.
const CLIENTS: &str = r"(?x)\b\w*(?i:inngest|event|bus)\w*\s+as\s+(?P<a>[\w$]+)
    | \b(?:const|let|var)\s+(?P<b>[\w$]+)\s*=\s*(?:new\s+)?[\w$.]*(?i:inngest|event|bus)\w*\s*(?:[;(]|$)
    | \bimport\s+(?P<c>[\w$]+)\s+from\s+\S*(?i:inngest|event|bus)";
/// The sending function taken out of its client: `const { send } = inngest`.
const TAKEN: &str = r"(?x)\{[^{}=]*\b(?:send|sendEvent|sendMany)\b\s*(?::\s*(?P<a>[\w$]+))?[^{}=]*\}\s*=\s*[\w$.]*\w
    | \b(?:const|let|var)\s+(?P<b>[\w$]+)\s*=\s*[\w$.]+\.(?:send|sendEvent|sendMany)\b(?:\.bind\([^)]*\))?\s*(?:;|\n|$)";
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

/// The names that a file gives a client of messages, or what sends for it.
fn names_of(cell: &'static OnceLock<Option<Regex>>, look: &str, text: &str) -> Vec<String> {
    let hits = regex(cell, look).into_iter();
    let hits = hits.flat_map(|look| look.captures_iter(text));
    hits.map(|hit| {
        let names = ["a", "b", "c"].iter().filter_map(|of| hit.name(of));
        let name = names.map(|name| name.as_str().to_string()).next();
        name.unwrap_or_else(|| "send".to_string())
    })
    .collect()
}

/// How sure it is that a call sends messages to jobs.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Client {
    Yes,
    /// Nothing says what it sends.
    Maybe,
    No,
}

/// Whether what is handed to a sending call, from the byte `at`, has a message under a name that
/// the code doesn't show.
fn sends_open(text: &str, at: usize, client: Client, constants: &Constants) -> bool {
    static KEY: OnceLock<Option<Regex>> = OnceLock::new();
    let Some(key) = regex(&KEY, NAME) else {
        return true;
    };
    let inside = &text[at..at + closing(&text[at..])];
    // `step.sendEvent('id', {...})`
    let starts = if inside.starts_with(['\'', '"', '`']) {
        inside
            .split_once(',')
            .map_or("", |(_, rest)| rest.trim_start())
    } else {
        inside
    };
    if !starts.starts_with(['{', '[']) {
        // `client.send(new PutObjectCommand(...))` says what it is.
        let is_command = starts.starts_with("new ") && starts.contains("Command(");
        return client != Client::No && !starts.is_empty() && !is_command;
    }
    let is_name_shown = |name: &regex::Captures<'_>| {
        let end = name.get(0).map_or(0, |name| name.end());
        &name["sign"] == ":" && is_shown(text, at + end, constants)
    };
    let mut names = key.captures_iter(inside).peekable();
    let Some(first) = names.peek() else {
        // `[first, second]` and `{ ...message }` have their names elsewhere.
        let is_elsewhere = starts.starts_with('[') || starts.contains("...");
        return client == Client::Yes || client == Client::Maybe && is_elsewhere;
    };
    // An object with a `name` in what it carries is no message with an open name.
    let has_shown = is_name_shown(first);
    let is_open = names.any(|name| !is_name_shown(&name));
    is_open && (starts.starts_with('[') || !has_shown)
}

/// The bytes at which `text` sends something under a name it doesn't show.
pub(crate) fn senders(text: &str, constants: &Constants) -> Vec<usize> {
    static CALL: OnceLock<Option<Regex>> = OnceLock::new();
    static OTHER: OnceLock<Option<Regex>> = OnceLock::new();
    static CLIENT: OnceLock<Option<Regex>> = OnceLock::new();
    static TAKE: OnceLock<Option<Regex>> = OnceLock::new();
    let mut found = Vec::new();
    let clients = names_of(&CLIENT, CLIENTS, text);
    for hit in regex(&CALL, SENDS)
        .into_iter()
        .flat_map(|call| call.captures_iter(text))
    {
        let Some(whole) = hit.get(0) else {
            continue;
        };
        let how = hit.name("how").or_else(|| hit.name("text"));
        let of = hit.name("of").map_or("", |of| of.as_str());
        let lower = of.to_ascii_lowercase();
        let is_events = how.is_some_and(|how| how.as_str() != "send")
            || clients.iter().any(|client| client == of)
            || ["inngest", "event", "bus"]
                .iter()
                .any(|word| lower.contains(word));
        let client = if is_events {
            Client::Yes
        } else if of.is_empty() || regex(&OTHER, OTHERS).is_none_or(|look| look.is_match(of)) {
            Client::No
        } else {
            Client::Maybe
        };
        if sends_open(text, whole.end(), client, constants) {
            found.push(whole.start());
        }
    }
    // `const { send } = inngest; send(message)`
    let mut taken = names_of(&TAKE, TAKEN, text);
    taken.sort_unstable();
    taken.dedup();
    for name in taken {
        let call = Regex::new(&format!(r"(?:^|[^.\w$]){}\s*\(\s*", regex::escape(&name)));
        for hit in call.iter().flat_map(|call| call.find_iter(text)) {
            if sends_open(text, hit.end(), Client::Yes, constants) {
                found.push(hit.end() - 1);
            }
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
            "import { inngest as client } from './c';\nclient.send(message)",
            "const { send } = inngest;\nawait send(message)",
            "const { send: put } = getClient();\nput(message)",
            "inngest['send'](message)",
            "pipe.send(message)",
            "pipe.send({ ...message, data })",
        ] {
            assert_eq!(senders(text, &constants).len(), 1, "{text}");
        }
        for text in [
            "inngest.send({ name: 'file/uploaded', data: { name: row.name } })",
            "inngest.send({\n  name: PAID,\n  data,\n})",
            "res.send({ ok: true })",
            "res.send(body)",
            "bus.emit('paid', data)",
            "s3.send(new PutObjectCommand({ Key: key }))",
            "mailer.send({ to, subject })",
            "ws.send(message)",
        ] {
            assert!(senders(text, &constants).is_empty(), "{text}");
        }
    }
}
