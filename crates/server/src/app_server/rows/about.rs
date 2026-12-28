//! Which rows of the report may be about the same as a difference (#1776). It only links them: both
//! rows stay and name each other, and a person decides. A problem that stands there twice is better
//! than one that is lost.

use std::collections::BTreeMap;

use camerata_api_types::app_server::{Difference, Entry, Place, RepoLists, Saved, What};

use crate::app_server::address;
use crate::app_server::entries::spells_name;
use crate::app_server::fit::{says_nothing, Parts};
use crate::two_ends::sheet::Reported;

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
        Stands::AtIt => true,
        Stands::AtAnother => false,
        Stands::Elsewhere => names_it(),
    }
}

/// Whether `row` stands on the lines of the call or of the address the server answers with.
pub fn is_at_its_place(row: &Reported, d: &Difference, repos: &Repos) -> bool {
    matches!(stands(row, d, repos), Stands::AtIt)
}

/// Where a row stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stands {
    /// On the lines of the call or of the address of the server.
    AtIt,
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
    if at_call || at_server {
        return Stands::AtIt;
    }
    let lists = repos.get(&row.repo).and_then(Saved::read);
    let mut entries = lists.iter().flat_map(|lists| &lists.entries);
    let is_one = |e: &Entry| matches!(e, Entry::Call(_) | Entry::Route(_)) && on(e.place());
    if entries.any(is_one) {
        Stands::AtAnother
    } else {
        Stands::Elsewhere
    }
}

/// The addresses a text names, in its order.
pub(crate) fn addresses_in(text: &str) -> Vec<String> {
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
