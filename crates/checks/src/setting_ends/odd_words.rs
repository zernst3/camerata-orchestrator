//! Which of two names that differ in one letter has the mistake. `MAIL_TOKN` stands beside
//! `MAIL_TOKEN` in the code, and `tokn` stands nowhere else: nobody means that word. `MAIL_MODE`
//! beside `MAIL_MODEL` are two settings, and `mode` is a word of the code. `HOST_MAIL` and `MAILHOST`
//! have no wrong word. They are odd when the name stands only where the code asks for it.

use std::collections::BTreeSet;

use super::form::{Ends, Kind, Near, SettingName};
use super::mentions::is_set_there;
use super::names::{is_other_order, near};
use super::short_words::{has_another_name, is_known_and_missed};
use crate::client_server::Place;

/// Lines between two names that the code asks for one after the other, the old one and the new one.
const BESIDE: usize = 2;

/// Letters of a word that may have a mistake. `CC` and `BCC`, `S` and `MS` are words. A shorter one
/// counts when the right word is one that settings use everywhere.
const MIN_WORD: usize = 4;

pub(super) fn read(files: &[(String, String)], ends: &mut Ends) {
    // What the code sets itself may have the mistake there too.
    let set = ends.sets.iter().filter(|s| s.kind != Kind::Code);
    let set: BTreeSet<&SettingName> = set.map(|s| &s.name).collect();
    let examples = ends.sets.iter();
    let examples = examples.filter(|s| matches!(s.kind, Kind::Example | Kind::EnvFile));
    let examples: BTreeSet<&SettingName> = examples.map(|s| &s.name).collect();
    // A name that nothing sets, the word in it that the right one doesn't have, and the right one.
    let mut open: Vec<(&SettingName, Option<String>, &SettingName)> = Vec::new();
    let read: BTreeSet<&SettingName> = ends.reads.iter().map(|r| &r.name).collect();
    // What other code sets, and nobody reads, beside a name that the code reads.
    let only_set = super::set_by_code::names(ends);
    let unset = ends.reads.iter().map(|r| &r.name);
    let unset = unset.filter(|name| !set.contains(name));
    let unset = unset.map(|name| (name, &examples));
    for (wrong, rights) in unset.chain(only_set.into_iter().map(|name| (name, &read))) {
        let name = wrong.as_str();
        let slips = rights.iter().filter(|n| {
            crate::ends_stop::look();
            let n = n.as_str();
            near(name, n) == Some(Near::Slip) || is_other_order(name, n)
        });
        for right in slips {
            let glued = |name: &str| name.replace('_', "");
            let right_name = right.as_str();
            if glued(name) == glued(right_name) || is_other_order(name, right_name) {
                open.push((wrong, None, right));
                continue;
            }
            let words: Vec<&str> = right_name.split('_').collect();
            let mut odd = name.split('_').filter(|word| !words.contains(word));
            let is_same_length = name.split('_').count() == words.len();
            let mut missed = words
                .iter()
                .filter(|w| !name.split('_').any(|own| own == **w));
            let missed = missed.next().copied().unwrap_or_default();
            let is_long = |word: &&str| word.len() >= MIN_WORD || is_known_and_missed(word, missed);
            let odd = (odd.next().filter(is_long), odd.next());
            if let (true, (Some(odd), None)) = (is_same_length, odd) {
                open.push((wrong, Some(odd.to_ascii_lowercase()), right));
            }
        }
    }
    if open.is_empty() {
        return;
    }
    for (path, text) in files {
        crate::ends_stop::look_now();
        let small = text.to_ascii_lowercase();
        open.retain(|(name, odd, right)| {
            let is_elsewhere = match odd {
                // `for ev in all` says nothing about `SHOP_EV`.
                Some(odd) if odd.len() < MIN_WORD => {
                    has_another_name(text, &odd.to_ascii_uppercase(), [*name, *right])
                }
                Some(odd) => {
                    let whole = name.as_str().to_ascii_lowercase();
                    let mut all = small.match_indices(odd.as_str());
                    all.any(|(at, _)| is_word(text, &small, at, odd, &whole))
                }
                // The other name may be the new one, as long as the code may take it from somewhere.
                None => {
                    is_written_elsewhere(ends, path, text, name)
                        || text.lines().any(|line| may_ask(line, right.as_str()))
                }
            };
            !is_elsewhere && !is_beside(ends, path, text, name, right)
        });
    }
    ends.odd = open.into_iter().map(|(name, _, _)| name.clone()).collect();
}

/// Whether the word at `at` stands for itself: a word of a sentence or a part of a name, and not of
/// `whole`.
fn is_word(text: &str, small: &str, at: usize, odd: &str, whole: &str) -> bool {
    let end = at + odd.len();
    let bytes = text.as_bytes();
    let is_letter = |i: usize| bytes.get(i).is_some_and(u8::is_ascii_alphabetic);
    let is_small = |i: usize| bytes.get(i).is_some_and(u8::is_ascii_lowercase);
    let is_large = |i: usize| bytes.get(i).is_some_and(u8::is_ascii_uppercase);
    // `mode` stands in `darkMode` and in `ModeOf`, and not in `modern`.
    let starts = at == 0 || !is_letter(at - 1) || (is_small(at - 1) && is_large(at));
    let stops = !is_letter(end) || (is_small(end - 1) && is_large(end));
    let from = |i: usize| at.checked_sub(i).and_then(|i| small.get(i..));
    let is_in_whole = || {
        let mut places = whole.match_indices(odd);
        places.any(|(i, _)| from(i).is_some_and(|text| text.starts_with(whole)))
    };
    starts && stops && !is_in_whole()
}

/// The places of a whole name in `text`.
fn places<'t>(text: &'t str, name: &'t str) -> impl Iterator<Item = (&'t str, &'t str)> {
    let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let all = text.match_indices(name);
    let all = all.map(|(at, _)| (&text[..at], &text[at + name.len()..]));
    all.filter(move |(before, after)| !before.ends_with(is_part) && !after.starts_with(is_part))
}

/// Whether the name stands on a line that doesn't ask for it.
fn is_written_elsewhere(ends: &Ends, path: &str, text: &str, name: &SettingName) -> bool {
    if !text.contains(name.as_str()) {
        return false;
    }
    let here = ends.reads.iter().filter(|r| r.place.file == path);
    let here: BTreeSet<usize> = here
        .filter(|r| r.name == *name)
        .map(|r| r.place.line as usize)
        .collect();
    let mut lines = (1..).zip(text.lines());
    lines.any(|(i, line)| !here.contains(&i) && places(line, name.as_str()).next().is_some())
}

/// Whether the name is one of several in a call or a list: `first_of("A", "B")`. A message or a
/// variable with the name of the setting asks for nothing.
pub(super) fn is_in_list(line: &str, name: &str) -> bool {
    let is_quote = ['"', '\'', '`'];
    let told = ["raise ", "throw ", "print(", "log.", "logger.", "console."];
    let is_told = told.iter().any(|word| line.contains(word));
    let mut all = places(line, name);
    !is_told
        && all.any(|(before, after)| {
            let behind = after.strip_prefix(is_quote).map(str::trim_start);
            before.ends_with(is_quote)
                && behind.is_some_and(|b| b.starts_with([',', ')', ']', '}']))
                && !is_set_there(before, after)
        })
}

/// Whether a line may take the value of the setting: from a list of names, or with a sign for it.
fn may_ask(line: &str, name: &str) -> bool {
    line.contains(name)
        && (is_in_list(line, name)
            || places(line, name).any(|(before, _)| {
                let signs = ["$", "${", "env.", "%", "$env:"];
                signs.iter().any(|sign| before.ends_with(sign))
            }))
}

/// Whether the code asks for both names in one place, as it does for an old name that still counts.
fn is_beside(ends: &Ends, path: &str, text: &str, name: &SettingName, right: &SettingName) -> bool {
    // Code that sets both, or sets one to the value of the other, means two.
    let set = ends.sets.iter().filter(|s| s.kind == Kind::Code);
    let set: Vec<(&SettingName, &Place)> = set.map(|s| (&s.name, &s.place)).collect();
    let set_here = |name: &SettingName| -> Vec<usize> {
        let here = set.iter().filter(|(n, at)| *n == name && at.file == path);
        here.map(|(_, at)| at.line as usize).collect()
    };
    let right_is_set = set_here(right);
    let is_near = |line: &usize| right_is_set.iter().any(|at| line.abs_diff(*at) <= BESIDE);
    let set_here = set_here(name);
    if set_here.iter().any(is_near) {
        return true;
    }
    let here = ends.reads.iter().filter(|r| r.place.file == path);
    let here = here.filter(|r| r.name == *name);
    let mut here = here.map(|r| r.place.line as usize).chain(set_here);
    here.any(|line| {
        let mut others = ends.reads.iter().filter(|r| r.place.file == path);
        let is_asked =
            others.any(|r| r.name == *right && line.abs_diff(r.place.line as usize) <= BESIDE);
        let around = text.lines().skip(line.saturating_sub(BESIDE + 1));
        let mut around = around.take(2 * BESIDE + 1);
        is_asked || around.any(|line| is_in_list(line, right.as_str()))
    })
}
