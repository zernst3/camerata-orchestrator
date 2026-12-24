//! Whether a text says the very fault of a difference (#1776). A row at the same address may be
//! about anything: who may call it, what the page shows when it fails. So one sentence has to hold
//! a sign of the fault, and for a name that is not sent or not given the name as well. Without a
//! sign the difference gets a row of its own.

use camerata_api_types::app_server::What;

use crate::app_server::entries::spells_name;

/// The server does not have it. What it does not have has to be the address.
const LACKS: &[&str] = &[
    "no such",
    "has no",
    "there is no",
    "does not have",
    "doesn't have",
    "does not know",
    "doesn't know",
];
/// The same, said of the address.
const IS_GONE: &[&str] = &[
    "does not exist",
    "doesn't exist",
    "is not registered",
    "is missing",
];

/// The server has the address and not the method.
const REFUSED: &[&str] = &[
    "answers only",
    "only answers",
    "accepts only",
    "only accepts",
    "allows only",
    "only allows",
    "supports only",
    "only supports",
    "does not accept",
    "doesn't accept",
    "does not answer",
    "doesn't answer",
    "does not support",
    "doesn't support",
];

const ADDRESS: &[&str] = &["address", "route", "endpoint", "path", "url", "handler"];
const METHOD: &[&str] = &["get", "post", "put", "patch", "delete", "head", "options"];
/// Words that may stand in front of what a sentence is about.
const FILLING: &[&str] = &[
    "a", "an", "the", "this", "that", "such", "any", "matching", "for", "at", "on", "of", "to",
    "method", "with",
];

/// The app does not send a name.
const LEFT_OUT: &[&str] = &[
    "leaves out",
    "leave out",
    "never sends",
    "never send",
    "does not send",
    "doesn't send",
    "do not send",
    "omits",
    "without",
];

/// The server does not answer with a name.
const NOT_GIVEN: &[&str] = &[
    "does not send",
    "doesn't send",
    "never sends",
    "does not return",
    "doesn't return",
    "never returns",
    "sends another name",
    "returns another name",
    "leaves out",
    "omits",
];

/// The same, said of the answer. These need no word for who sends it.
const NOT_IN_IT: &[&str] = &[
    "not in the answer",
    "not in the response",
    "not in its answer",
    "not in its response",
    "not part of the answer",
    "not part of the response",
];

const APP: &[&str] = &[
    "app",
    "page",
    "client",
    "call",
    "caller",
    "form",
    "screen",
    "component",
    "request",
    "frontend",
];
const SERVER: &[&str] = &[
    "server", "api", "handler", "route", "endpoint", "backend", "answer", "response",
];

/// Whether `text`, without its addresses, says the fault `what` of `names`.
pub(super) fn is_said(text: &str, what: What, names: &[String]) -> bool {
    let sentences = text
        .split(['\n', '!', '?', ';'])
        .flat_map(|line| line.split(". "))
        .map(|s| s.replace('\u{2019}', "'"));
    let mut sentences = sentences.map(Sentence);
    match what {
        // "When" makes the fault what happens then.
        What::MissingAddress => sentences.any(|s| s.has_no_address() && !s.is_a_case()),
        // That both methods are named was checked before.
        What::WrongMethod => sentences.any(|s| {
            let is_a_method = |word: &str| METHOD.contains(&word);
            s.after(REFUSED)
                .is_some_and(|after| about(after, is_a_method))
                || s.ends_with("405")
        }),
        What::NotSent => sentences.any(|s| s.says(LEFT_OUT, names, SERVER)),
        What::NotGiven => sentences.any(|s| {
            s.says(NOT_GIVEN, names, APP) || (s.first(NOT_IN_IT).is_some() && s.holds_all(names))
        }),
    }
}

struct Sentence(String);

impl Sentence {
    fn lower(&self) -> String {
        self.0.to_ascii_lowercase()
    }

    /// Where the first of the signs begins and ends.
    fn first(&self, signs: &[&str]) -> Option<(usize, usize)> {
        let lower = self.lower();
        let at = |sign: &&str| lower.find(*sign).map(|at| (at, at + sign.len()));
        signs.iter().filter_map(at).min()
    }

    fn holds_all(&self, names: &[String]) -> bool {
        let mut parts = names.iter().flat_map(|name| name.split('.'));
        parts.all(|name| spells_name(&self.0, name))
    }

    /// Whether the sentence says one of the signs of these names, and not of somebody in `others`.
    fn says(&self, signs: &[&str], names: &[String], others: &[&str]) -> bool {
        if !self.holds_all(names) {
            return false;
        }
        let Some((start, end)) = self.first(signs) else {
            return false;
        };
        let (before, after) = (&self.0[..start], &self.0[end..]);
        if who(before).is_some_and(|who| others.contains(&who.as_str())) {
            return false;
        }
        let last = |name: &String| name.rsplit('.').next().unwrap_or(name).to_string();
        let ends = names.iter().filter_map(|name| {
            let name = last(name);
            after.find(&name).map(|at| at + name.len())
        });
        match ends.max() {
            // "without checking `customer`" and "does not send `due_on` in the time zone of the
            // reader" are something else.
            Some(end) => {
                let first = names
                    .iter()
                    .filter_map(|name| after.find(&last(name)))
                    .min();
                first.is_some_and(|at| is_small(&after[..at])) && closes(&after[end..])
            }
            // "The server asks for `customer` and the app never sends it."
            None => !self.lower()[start..end].starts_with("without"),
        }
    }

    fn after(&self, signs: &[&str]) -> Option<&str> {
        self.first(signs).map(|(_, end)| &self.0[end..])
    }

    /// Whether the sentence says that the address is not there.
    fn has_no_address(&self) -> bool {
        let is_one = |word: &str| ADDRESS.contains(&word) || METHOD.contains(&word);
        let lacks = self.after(LACKS).is_some_and(|after| about(after, is_one));
        // Its own address was taken out of the text, so the method is the last word before.
        let is_gone = self.first(IS_GONE).is_some_and(|(start, _)| {
            words(&self.0[..start])
                .into_iter()
                .rev()
                .find(|w| !FILLING.contains(&w.as_str()))
                .is_some_and(|word| is_one(&word))
        });
        lacks || is_gone || self.ends_with("404")
    }

    /// Whether a status is the end of a thought: "404 for a deleted invoice" is something else.
    fn ends_with(&self, status: &str) -> bool {
        self.after(&[status]).is_some_and(closes)
    }

    fn is_a_case(&self) -> bool {
        let lower = self.lower();
        let mut words = lower.split(|c: char| !c.is_alphanumeric());
        words.any(|w| matches!(w, "when" | "if" | "unless"))
    }
}

fn words(text: &str) -> Vec<String> {
    let lower = text.to_ascii_lowercase();
    let all = lower.split(|c: char| !c.is_alphanumeric());
    all.filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// Whether the first word after a sign that says anything is one of these, and is not the
/// beginning of another word ("no route guard").
fn about(after: &str, is_one: impl Fn(&str) -> bool) -> bool {
    let words = words(after);
    let mut telling = words
        .iter()
        .skip_while(|w| FILLING.contains(&w.as_str()))
        .map(String::as_str);
    let is_it = telling.next().is_some_and(&is_one);
    let ends = telling.next().is_none_or(|next| {
        is_one(next)
            || FILLING.contains(&next)
            || matches!(next, "and" | "or" | "but" | "so" | "in" | "there" | "here")
    });
    is_it && ends
}

/// The last word that says who does it.
fn who(before: &str) -> Option<String> {
    let lower = before.to_ascii_lowercase();
    let mut words = lower.rsplit(|c: char| !c.is_alphanumeric());
    words
        .find(|w| APP.contains(w) || SERVER.contains(w))
        .map(str::to_string)
}

/// Nothing but an article and marks stands between a sign and its name.
fn is_small(between: &str) -> bool {
    let mut words = between.split(|c: char| !c.is_alphanumeric());
    words.all(|w| {
        matches!(
            w.to_ascii_lowercase().as_str(),
            "" | "the" | "a" | "an" | "its" | "any" | "field" | "name" | "names"
        )
    })
}

/// Whether what follows the names of a sign ends the thought.
fn closes(after: &str) -> bool {
    let after = after.trim_start_matches(['`', '"', '\'']);
    let trimmed = after.trim_start();
    let next = trimmed.split_whitespace().next().unwrap_or_default();
    let next = next.trim_end_matches([',', '.', ':', ')']);
    trimmed.is_empty()
        || trimmed.starts_with([',', '.', ':', ')'])
        || matches!(
            next,
            "and"
                | "but"
                | "so"
                | "although"
                | "because"
                | "while"
                | "which"
                | "to"
                | "from"
                | "at"
        )
        || [
            "in the answer",
            "in the response",
            "in the body",
            "in the request",
        ]
        .iter()
        .any(|end| trimmed.starts_with(end))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str, what: What, names: &[&str]) -> bool {
        let names: Vec<String> = names.iter().map(ToString::to_string).collect();
        is_said(text, what, &names)
    }

    #[test]
    fn a_sentence_without_the_fault_never_takes_a_difference() {
        for (what, names, text) in [
            (
                What::MissingAddress,
                vec![],
                "The page says nothing when POST  fails.",
            ),
            (
                What::MissingAddress,
                vec![],
                "POST  is called twice on a double click.",
            ),
            (
                What::MissingAddress,
                vec![],
                "The app reads `sent_at` from the answer of POST .",
            ),
            (
                What::MissingAddress,
                vec![],
                "The page shows nothing when POST  answers 404.",
            ),
            (
                What::MissingAddress,
                vec![],
                "The answer of POST  does not have `sent_at`.",
            ),
            (
                What::MissingAddress,
                vec![],
                "POST  does not have a check of the caller.",
            ),
            (
                What::MissingAddress,
                vec![],
                "POST  answers 404 for an invoice of another customer.",
            ),
            (
                What::MissingAddress,
                vec![],
                "POST  answers 200 for an invoice that does not exist.",
            ),
            (
                What::MissingAddress,
                vec![],
                "POST  has no limit on how often it is called.",
            ),
            (What::MissingAddress, vec![], "POST  has no route guard."),
            (
                What::WrongMethod,
                vec!["GET", "PATCH"],
                "PUT and PATCH  does not accept `total`.",
            ),
            (
                What::WrongMethod,
                vec!["GET", "PATCH"],
                "PUT and PATCH  may be called by anybody.",
            ),
            (
                What::NotSent,
                vec!["customer"],
                "`customer` is not checked for its length.",
            ),
            (
                What::NotSent,
                vec!["customer"],
                "POST  needs a check that `customer` belongs to the caller.",
            ),
            (
                What::NotSent,
                vec!["customer"],
                "The server saves the invoice without checking `customer`.",
            ),
            (
                What::NotSent,
                vec!["customer"],
                "The server does not send `customer`.",
            ),
            (
                What::NotSent,
                vec!["customer"],
                "The app leaves out `total`. `customer` is long.",
            ),
            (
                What::NotGiven,
                vec!["due_on"],
                "The page shows `due_on` of GET  in the wrong time zone.",
            ),
            (
                What::NotGiven,
                vec!["due_on"],
                "The server does not send `due_on` in the time zone of the reader.",
            ),
            (
                What::NotGiven,
                vec!["due_on"],
                "The app does not send `due_on`.",
            ),
        ] {
            assert!(!said(text, what, &names), "{text}");
        }
    }

    #[test]
    fn a_sentence_with_the_fault_is_one() {
        for (what, names, text) in [
            (
                What::MissingAddress,
                vec![],
                "The app calls POST  and the server has no such address.",
            ),
            (
                What::MissingAddress,
                vec![],
                "POST  does not exist on the server.",
            ),
            (
                What::MissingAddress,
                vec![],
                "The call always ends with 404: nothing answers POST .",
            ),
            (
                What::WrongMethod,
                vec!["GET", "PATCH"],
                "The app sends PUT and the server answers only GET and PATCH there.",
            ),
            (
                What::WrongMethod,
                vec!["GET", "PATCH"],
                "The server does not accept PUT at , it has GET and PATCH.",
            ),
            (
                What::NotSent,
                vec!["customer"],
                "The server asks for `customer` and the app never sends it.",
            ),
            (
                What::NotSent,
                vec!["customer"],
                "The app calls POST  without `customer`.",
            ),
            (
                What::NotSent,
                vec!["customer", "total"],
                "The form leaves out `customer` and `total`, so the server refuses it.",
            ),
            (
                What::NotGiven,
                vec!["due_on"],
                "GET  does not send `due_on`.",
            ),
            (
                What::NotGiven,
                vec!["due_on"],
                "The page reads `due_on`, which is not in the answer of GET .",
            ),
            (
                What::NotGiven,
                vec!["due_on"],
                "The page reads `due_on` of GET , and the server sends another name.",
            ),
        ] {
            assert!(said(text, what, &names), "{text}");
        }
    }
}
