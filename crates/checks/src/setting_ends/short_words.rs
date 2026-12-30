//! Two names that differ in a letter of a short word, when both words are meant: `SHOP_ENV` and
//! `SHOP_VENV`. Nobody can tell whether that is a slip. A word is meant when settings use it
//! everywhere, or when another name of the repository has it. The letters alone stand in any text.
//! A longer word that stands twice may have the same mistake twice, and so shows nothing.

use std::collections::BTreeSet;

use super::form::{Ends, Kind, Near, SettingName};
use super::names::near;

/// Letters of the shorter one of two words that may both be meant. One letter alone is no word.
const SHORT: usize = 4;

/// Short words that many settings have, and that a letter turns into another one here or into a word
/// of any app.
const KNOWN: [&str; 32] = [
    "API", "APP", "BASE", "CASE", "CODE", "DATA", "DATE", "DIR", "ENV", "FILE", "HOST", "ID",
    "KEY", "LIST", "LOG", "MODE", "NAME", "NODE", "PASS", "PATH", "PORT", "POST", "RATE", "ROLE",
    "RULE", "SITE", "SIZE", "TIME", "TYPE", "URL", "USER", "VENV",
];

/// More short words that are meant when they stand in a name only once.
const MEANT: [&str; 26] = [
    "AI", "AP", "BCC", "CC", "CI", "DB", "DBS", "DNS", "DS", "EU", "GID", "IDP", "IDS", "IP",
    "IPS", "IV", "OS", "PID", "PW", "PWD", "TS", "UI", "UID", "URI", "URN", "US",
];

/// Whether `odd` is no word, and `right` is one that settings use everywhere: `HST` and `HOST`.
pub(super) fn is_known_and_missed(odd: &str, right: &str) -> bool {
    odd.len() >= 2
        && KNOWN.contains(&right)
        && !KNOWN.contains(&odd)
        && !MEANT.contains(&odd)
        && !odd.bytes().any(|b| b.is_ascii_digit())
}

/// The two words that differ, when nothing else does and one is short.
fn words(one: &str, other: &str) -> Option<[String; 2]> {
    if one.matches('_').count() != other.matches('_').count() {
        return None;
    }
    let mut differ = one.split('_').zip(other.split('_')).filter(|(a, b)| a != b);
    let (Some((a, b)), None) = (differ.next(), differ.next()) else {
        return None;
    };
    (2..=SHORT)
        .contains(&a.len().min(b.len()))
        .then(|| [a, b].map(str::to_string))
}

/// A name that the code reads and one that a file sets, with the words that no file had yet.
struct Pair<'e> {
    names: [&'e SettingName; 2],
    missing: Vec<String>,
}

pub(super) fn read(files: &[(String, String)], ends: &mut Ends) {
    let read: BTreeSet<&SettingName> = ends.reads.iter().map(|r| &r.name).collect();
    let set = ends.sets.iter().filter(|s| s.kind != Kind::Code);
    let set: BTreeSet<&SettingName> = set.map(|s| &s.name).collect();
    let mut open: Vec<Pair<'_>> = Vec::new();
    for one in &read {
        for other in set.iter().filter(|other| *other != one) {
            crate::ends_stop::look();
            let (a, b) = (one.as_str(), other.as_str());
            if a.len().abs_diff(b.len()) > 1 {
                continue;
            }
            if let Some(words) = words(a, b).filter(|_| near(a, b) == Some(Near::Slip)) {
                open.push(Pair {
                    names: [*one, *other],
                    missing: words
                        .into_iter()
                        .filter(|word| !KNOWN.contains(&word.as_str()))
                        .collect(),
                });
            }
        }
    }
    if open.is_empty() {
        return;
    }
    for (_, text) in files {
        crate::ends_stop::look_now();
        for Pair { names, missing } in &mut open {
            missing.retain(|word| !has_another_name(text, word, *names));
        }
    }
    let both = open.iter().filter(|pair| pair.missing.is_empty());
    let both = both.map(|pair| (pair.names[0].clone(), pair.names[1].clone()));
    ends.two_words = both.collect();
}

/// Whether a name in capitals has the word, `MAIN_VENV_FOLDER`, and is none of the two.
pub(super) fn has_another_name(text: &str, word: &str, names: [&SettingName; 2]) -> bool {
    let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut all = text.match_indices(word);
    all.any(|(at, _)| {
        let start = text[..at].rfind(|c| !is_part(c));
        let start = start.map_or(0, |i| {
            i + text[i..].chars().next().map_or(1, char::len_utf8)
        });
        let end = text[at..]
            .find(|c| !is_part(c))
            .map_or(text.len(), |i| at + i);
        let name = text[start..end].trim_matches('_');
        name.split('_').filter(|part| !part.is_empty()).count() >= 2
            && name.split('_').any(|part| part == word)
            && !name.bytes().any(|b| b.is_ascii_lowercase())
            && names.iter().all(|own| own.as_str() != name)
    })
}
