//! Which of two names that differ in one letter has the mistake. `MAIL_TOKN` stands beside
//! `MAIL_TOKEN` in the code, and `tokn` stands nowhere else: nobody means that word. `MAIL_MODE`
//! beside `MAIL_MODEL` are two settings, and `mode` is a word of the code.

use std::collections::BTreeSet;

use super::form::{Ends, Kind, Near, SettingName};
use super::names::near;

/// Lines between two names that the code asks for one after the other, the old one and the new one.
const BESIDE: usize = 2;

/// Letters of a word that may have a mistake. `CC` and `BCC`, `S` and `MS` are words.
const MIN_WORD: usize = 4;

pub(super) fn read(files: &[(String, String)], ends: &mut Ends) {
    let set: BTreeSet<&SettingName> = ends.sets.iter().map(|s| &s.name).collect();
    let examples = ends.sets.iter();
    let examples = examples.filter(|s| matches!(s.kind, Kind::Example | Kind::EnvFile));
    let examples: BTreeSet<&SettingName> = examples.map(|s| &s.name).collect();
    // A name that nothing sets, the word in it that the right one doesn't have, and the right one.
    let mut open: Vec<(&SettingName, String, &SettingName)> = Vec::new();
    for read in ends.reads.iter().filter(|r| !set.contains(&r.name)) {
        let name = read.name.as_str();
        let slips = examples.iter().filter(|n| {
            crate::ends_stop::look();
            near(name, n.as_str()) == Some(Near::Slip)
        });
        for right in slips {
            let words: Vec<&str> = right.as_str().split('_').collect();
            let mut odd = name.split('_').filter(|word| !words.contains(word));
            let is_same_length = name.split('_').count() == words.len();
            let odd = (odd.next().filter(|word| word.len() >= MIN_WORD), odd.next());
            if let (true, (Some(odd), None)) = (is_same_length, odd) {
                open.push((&read.name, odd.to_ascii_lowercase(), right));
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
            let whole = name.as_str().to_ascii_lowercase();
            let mut all = small.match_indices(odd.as_str());
            let is_elsewhere = all.any(|(at, _)| is_word(text, &small, at, odd, &whole));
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

/// Whether the code asks for both names in one place, as it does for an old name that still counts.
fn is_beside(ends: &Ends, path: &str, text: &str, name: &SettingName, right: &SettingName) -> bool {
    let here = ends.reads.iter().filter(|r| r.place.file == path);
    let mut here = here.filter(|r| r.name == *name);
    here.any(|read| {
        let line = read.place.line as usize;
        let around = text.lines().skip(line.saturating_sub(BESIDE + 1));
        let mut around = around.take(2 * BESIDE + 1);
        around.any(|line| line.contains(right.as_str()))
    })
}
