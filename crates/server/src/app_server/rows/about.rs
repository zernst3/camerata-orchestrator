//! Whether a row of the report and a difference are one problem (#1776).
//!
//! No sentence decides that: words are read wrong in both ways. The reviewer says it in fields of
//! its own (the row, the kind of difference, the names), and code checks that all of them and the
//! place fit. In every other case both rows stay and name each other. A problem that stands there
//! twice is better than one that is lost.

use std::collections::BTreeMap;

use camerata_api_types::app_server::{Difference, Entry, Place, RepoLists, Saved, What};

use crate::app_server::address;
use crate::app_server::entries::spells_name;
use crate::app_server::fit::{says_nothing, Parts};
use crate::app_server::review::answers::CoveredBy;
use crate::app_server::review::sheet::Reported;
use crate::app_server::review::{Confirmed, Lists};

type Repos = BTreeMap<String, Saved<RepoLists>>;

/// Whether the reviewer is asked if `row` is this difference: it stands at the place, or it names
/// the address or the names. This only offers a row.
pub fn may_be(row: &Reported, d: &Difference, repos: &Repos) -> bool {
    if ![&d.repo, &d.server].contains(&&row.repo) {
        return false;
    }
    let names_it = || {
        let of_address = addresses_in(&row.text)
            .iter()
            .any(|a| same_address(a, &d.address));
        of_address || (!d.names.is_empty() && d.names.iter().all(|n| spells_name(&row.text, n)))
    };
    match stands(row, d, repos) {
        Stands::AtIt | Stands::Shared => true,
        Stands::AtAnother => false,
        Stands::Elsewhere => names_it(),
    }
}

/// Whether `row` stands on the lines of the call or of the address the server answers with.
pub fn is_at_its_place(row: &Reported, d: &Difference, repos: &Repos) -> bool {
    matches!(stands(row, d, repos), Stands::AtIt | Stands::Shared)
}

/// Whether what the reviewer says of `row` in fields of its own fits the difference.
pub fn is_the_same(said: &CoveredBy, row: &Reported, one: &Confirmed, lists: &Lists<'_>) -> bool {
    let d = &one.difference;
    said.kind == kind(d.what) && names_fit(&said.names, d) && place_fits(row, one, lists)
}

/// How the reviewer writes the kind of a difference.
pub fn kind(what: What) -> &'static str {
    match what {
        What::MissingAddress => "missing_address",
        What::WrongMethod => "wrong_method",
        What::NotSent => "not_sent",
        What::NotGiven => "not_given",
    }
}

/// For a value that is not sent or not given its names, all of them, else the call as
/// `PUT /invoices/{}`.
fn names_fit(said: &[String], d: &Difference) -> bool {
    match d.what {
        What::MissingAddress | What::WrongMethod => said.iter().any(|name| {
            let Some((method, written)) = name.trim().split_once(char::is_whitespace) else {
                return false;
            };
            let read = address::normal(written.trim());
            d.method.as_deref() == Some(method)
                && read.is_ok_and(|read| same_address(&read, &d.address))
        }),
        What::NotSent | What::NotGiven => {
            !d.names.is_empty() && d.names.iter().all(|name| said.contains(name))
        }
    }
}

/// Whether the row stands where the difference shows: at the call, at the address of the server,
/// where the reviewer saw the name being read, or at another line that holds the names.
fn place_fits(row: &Reported, one: &Confirmed, lists: &Lists<'_>) -> bool {
    let d = &one.difference;
    // A row that names other addresses only is about one of them.
    let named = addresses_in(&row.text);
    let to = d.compared_with.as_ref().map(|to| to.address.as_str());
    let is_it = |a: &String| {
        let at_server = to.filter(|_| d.what != What::MissingAddress);
        same_address(a, &d.address) || at_server.is_some_and(|to| same_address(a, to))
    };
    if !named.is_empty() && !named.iter().any(is_it) {
        return false;
    }
    let is_of_names = matches!(d.what, What::NotSent | What::NotGiven);
    match stands(row, d, lists.repos) {
        Stands::AtIt => true,
        // The fields name the call, and a name could be the one of the other call.
        Stands::Shared => !is_of_names,
        Stands::AtAnother => false,
        Stands::Elsewhere => {
            let read_there = one
                .read_at
                .as_ref()
                .is_some_and(|at| row.repo == d.repo && at.path == row.path && at.line == row.line);
            let code = lists.code_of(&row.repo);
            let file = code.and_then(|c| c.files.iter().find(|(path, _)| *path == row.path));
            let line = file.and_then(|(_, text)| text.lines().nth(row.line.checked_sub(1)?));
            let holds_them =
                line.is_some_and(|line| d.names.iter().all(|name| spells_name(line, name)));
            is_of_names && [&d.repo, &d.server].contains(&&row.repo) && (read_there || holds_them)
        }
    }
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

/// The addresses a text names.
fn addresses_in(text: &str) -> Vec<String> {
    let begins = |before: Option<char>| {
        before.is_none_or(|c| c.is_whitespace() || matches!(c, '`' | '"' | '\'' | '(' | '\u{201c}'))
    };
    let ends =
        |c: char| c.is_whitespace() || matches!(c, '`' | '"' | '\'' | ',' | ';' | ')' | '\u{201d}');
    let mut found = Vec::new();
    let mut left = text;
    let mut before = None;
    while let Some(c) = left.chars().next() {
        if c != '/' || !begins(before) {
            before = Some(c);
            left = &left[c.len_utf8()..];
            continue;
        }
        let end = left.find(ends).unwrap_or(left.len());
        let written = left[..end].trim_end_matches(['.', ':', '!', '?']);
        before = Some(' ');
        left = &left[end..];
        // What cannot be read as an address stays as it is and fits none.
        let read = address::normal(written).unwrap_or_else(|_| written.to_string());
        let parts = Parts::of(&read);
        if parts.shows_a_word() && !parts.names_a_file() {
            found.push(read);
        }
    }
    found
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
    fn the_addresses_of_a_text_are_read() {
        let found = addresses_in(
            "GET /api/orders/{id}: `status` in `src/api/orders.ts` and/or `/customers/:id`.",
        );
        assert_eq!(found, ["/api/orders/{}", "/customers/{}"]);
        assert_eq!(addresses_in("a file `/src/api.ts` / no more"), [""; 0]);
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
