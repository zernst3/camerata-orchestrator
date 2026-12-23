//! Whether a row of the report is about the same thing as a difference (#1776): the same address,
//! the same method and the same kind of difference. The reviewer may say so, and it may be wrong
//! or be talked into it, so its word alone takes no difference out of the report.
//!
//! In doubt the answer is no. A problem that stands there twice is better than one that is lost.

use std::collections::BTreeMap;

use camerata_api_types::app_server::{Difference, Entry, Place, RepoLists, Saved, What};

use crate::app_server::entries::{holds_name, spells_name};
use crate::app_server::fit::{says_nothing, Parts};
use crate::app_server::review::sheet::Reported;
use crate::app_server::{address, entries};

type Repos = BTreeMap<String, Saved<RepoLists>>;

const METHODS: [&str; 5] = ["GET", "POST", "PUT", "PATCH", "DELETE"];

/// What a text says about something the app leaves out, and nothing about an answer it reads.
const SENDING: &[&str] = &[
    "leaves out",
    "without",
    "asks for",
    "needs",
    "requires",
    "refuses",
    "expects",
];

/// What a text says about something the app reads.
const READING: &[&str] = &["read", "answer", "respon", "return", "show"];

/// Whether `row` reports `d`.
pub fn is_about(row: &Reported, d: &Difference, repos: &Repos) -> bool {
    let stands = stands(row, d, repos);
    if stands == Stands::AtAnother {
        return false;
    }
    let (named, words) = addresses_in(&row.text);
    let own_lines = stands == Stands::AtIt;
    let telling: Vec<&str> = address::words(&d.address)
        .filter(|w| !says_nothing(w))
        .collect();
    let says_the_words = !telling.is_empty()
        && telling
            .iter()
            .all(|word| entries::words_of(word).all(|part| holds_name(&words, part)));
    let to = d.compared_with.as_ref().map(|to| to.address.as_str());
    let is_it = |a: &String| {
        same_address(a, &d.address)
            || (d.what != What::MissingAddress && to.is_some_and(|to| same_address(a, to)))
    };
    let the_closest = |a: &String| to.is_some_and(|to| same_address(a, to));
    let its_address = if named.is_empty() {
        match d.what {
            What::MissingAddress => own_lines && says_the_words,
            What::WrongMethod => own_lines,
            What::NotSent | What::NotGiven => {
                own_lines || (stands == Stands::Elsewhere && says_the_words)
            }
        }
    } else {
        named.iter().any(is_it) && named.iter().all(|a| is_it(a) || the_closest(a))
    };
    its_address && its_method(&words, d, own_lines, repos) && its_kind(&words, d)
}

/// Where a row stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stands {
    /// On the lines of the call or of the address of the server, and of no other one.
    AtIt,
    /// On them, and on the ones of another call or address too.
    Shared,
    /// On the lines of another call or address.
    AtAnother,
    /// Where the lists have none.
    Elsewhere,
}

fn stands(row: &Reported, d: &Difference, repos: &Repos) -> Stands {
    let on =
        |place: &Place| place.path == row.path && (place.line..=place.end_line).contains(&row.line);
    // The closest address is another one than the missing one.
    let to = d
        .compared_with
        .as_ref()
        .filter(|_| d.what != What::MissingAddress);
    let at_call = row.repo == d.repo && on(&d.place);
    let at_server = row.repo == d.server && to.is_some_and(|to| on(&to.place));
    let entries = repos.get(&row.repo).and_then(Saved::read);
    let mut there = entries
        .iter()
        .flat_map(|lists| &lists.entries)
        .filter(|e| on(e.place()));
    let another = there.any(|entry| match entry {
        Entry::Call(call) => {
            row.repo != d.repo
                || call.place != d.place
                || call.address.get() != Some(&d.address)
                || call.method.get() != d.method.as_ref()
        }
        Entry::Route(route) => !to.is_some_and(|to| {
            row.repo == d.server
                && route.place == to.place
                && route.method.get() == to.method.as_ref()
        }),
        _ => false,
    });
    match (at_call || at_server, another) {
        (true, false) => Stands::AtIt,
        (true, true) => Stands::Shared,
        (false, true) => Stands::AtAnother,
        (false, false) => Stands::Elsewhere,
    }
}

/// Whether the methods a row names are the ones of the difference. One that names none can only
/// mean the difference when its place says so or when the address has no other method.
fn its_method(words: &str, d: &Difference, own_lines: bool, repos: &Repos) -> bool {
    let named: Vec<&str> = entries::words_of(words)
        .filter(|w| METHODS.contains(w))
        .collect();
    let own = |m: &&str| d.method.as_deref() == Some(*m);
    let to = d.compared_with.as_ref().and_then(|to| to.method.as_deref());
    match d.what {
        What::WrongMethod => {
            let servers = |m: &&str| d.names.iter().any(|name| name == m);
            named.iter().any(own)
                && named.iter().any(servers)
                && named.iter().all(|m| own(m) || servers(m))
        }
        What::MissingAddress => named.iter().all(|m| own(m) || to == Some(*m)),
        What::NotSent | What::NotGiven if named.is_empty() => {
            own_lines || !has_another_method(d, repos)
        }
        What::NotSent | What::NotGiven => named.iter().all(own),
    }
}

fn has_another_method(d: &Difference, repos: &Repos) -> bool {
    let entries = [&d.repo, &d.server]
        .into_iter()
        .filter_map(|repo| repos.get(repo).and_then(Saved::read))
        .flat_map(|lists| &lists.entries);
    let to = d.compared_with.as_ref();
    entries.into_iter().any(|entry| match entry {
        Entry::Call(call) => {
            let there = call.address.get();
            there.is_some_and(|a| same_address(a, &d.address))
                && call.method.get() != d.method.as_ref()
        }
        // Its own address may be only the end of the whole one.
        Entry::Route(route) => {
            let there = route.address.get();
            let whole = to.map_or(d.address.as_str(), |to| to.address.as_str());
            there.is_some_and(|a| Parts::of(whole).ends_with(&Parts::of(a)))
                && route.method.get() != to.and_then(|to| to.method.as_ref())
        }
        _ => false,
    })
}

/// Whether a row says what differs, and not something else about the same address.
fn its_kind(words: &str, d: &Difference) -> bool {
    let says = |cues: &[&str]| cues.iter().any(|cue| words.contains(cue));
    let names = || {
        d.names
            .iter()
            .flat_map(|name| name.split('.'))
            .all(|name| spells_name(words, name))
    };
    match d.what {
        // The two methods say it already.
        What::WrongMethod => true,
        What::MissingAddress => !says(SENDING),
        What::NotSent => names() && (says(SENDING) || !says(READING)),
        What::NotGiven => names() && (says(READING) || !says(SENDING)),
    }
}

/// The addresses a text names, and the text without them. A name in an address
/// (`/orders/{status}`) says nothing about the names that are sent.
fn addresses_in(text: &str) -> (Vec<String>, String) {
    let begins = |before: Option<char>| {
        before.is_none_or(|c| c.is_whitespace() || matches!(c, '`' | '"' | '\'' | '(' | '\u{201c}'))
    };
    let ends =
        |c: char| c.is_whitespace() || matches!(c, '`' | '"' | '\'' | ',' | ';' | ')' | '\u{201d}');
    let (mut found, mut rest) = (Vec::new(), String::new());
    let mut left = text;
    let mut before = None;
    while let Some(c) = left.chars().next() {
        if c != '/' || !begins(before) {
            rest.push(c);
            before = Some(c);
            left = &left[c.len_utf8()..];
            continue;
        }
        let end = left.find(ends).unwrap_or(left.len());
        let written = left[..end].trim_end_matches(['.', ':', '!', '?']);
        before = Some(' ');
        rest.push(' ');
        left = &left[end..];
        // What cannot be read as an address stays as it is and fits none.
        let read = address::normal(written).unwrap_or_else(|_| written.to_string());
        let parts = Parts::of(&read);
        if parts.shows_a_word() && !parts.names_a_file() {
            found.push(read);
        }
    }
    (found, rest)
}

/// Whether two written addresses are one: the same words and parameters behind a beginning every
/// server may have. A number stands for a parameter.
fn same_address(a: &str, b: &str) -> bool {
    fn segments(address: &str) -> Vec<String> {
        address
            .split('/')
            .filter(|s| !s.is_empty())
            .map(str::to_lowercase)
            .skip_while(|s| says_nothing(s))
            .collect()
    }
    let one = |a: &String, b: &String| {
        let number = |s: &String| s.bytes().all(|b| b.is_ascii_digit());
        a == b || (a == address::ONE && number(b)) || (b == address::ONE && number(a))
    };
    let (a, b) = (segments(a), segments(b));
    a.len() == b.len() && a.iter().zip(&b).all(|(a, b)| one(a, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_addresses_of_a_text_are_read_apart_from_its_words() {
        let (found, rest) = addresses_in(
            "GET /api/orders/{id}: `status` in `src/api/orders.ts` and/or `/customers/:id`.",
        );
        assert_eq!(found, ["/api/orders/{}", "/customers/{}"]);
        assert!(rest.contains("GET") && rest.contains("`status`"), "{rest}");
        assert!(!rest.contains("customers"), "{rest}");
        assert_eq!(addresses_in("a file `/src/api.ts` / no more").0, [""; 0]);
    }

    #[test]
    fn one_address_in_two_spellings_is_the_same() {
        for (a, b, same) in [
            ("/api/orders/{}", "/orders/{}", true),
            ("/orders/7", "/orders/{}", true),
            ("/Orders", "/orders", true),
            ("/orders/new", "/orders/{}", false),
            ("/orders", "/orders/{}", false),
            ("/customers/{}", "/orders/{}", false),
        ] {
            assert_eq!(same_address(a, b), same, "{a} {b}");
        }
    }
}
