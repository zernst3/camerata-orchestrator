//! The client package text check (#1223): what a reader would see in the finished text of the PDF,
//! the workbook and the text files, and nothing about how it was made.
//!
//! Three faults, each one a kind an outside reader found in the public sample:
//!
//! * [`Fault::Repeated`]: a word or a phrase of up to four words twice in a row, or "total" twice
//!   in one clause ("About 12 to 24 hours total in total");
//! * [`Fault::WrongPlural`]: a count and a noun or a verb that do not agree ("1 more fixes",
//!   "3 problem", "1 rule were");
//! * [`Fault::LostCodeMark`]: a backtick of the source dropped with nothing in its place, so the
//!   code runs into the next word ("await sqlselect id, title").
//!
//! The check fails closed: after "1", a word that ends in "s" and is not on the short list of
//! words that are singular anyway is a fault, so a noun nobody listed here is still caught.

#![allow(dead_code)]

use std::collections::BTreeSet;

/// What is wrong with a piece of text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fault {
    Repeated,
    WrongPlural,
    LostCodeMark,
}

/// One fault, with the words that show it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Hit {
    pub fault: Fault,
    pub words: String,
}

/// The longest phrase looked for twice in a row.
const LONGEST_PHRASE: usize = 4;

/// How many words after "1" may stand between it and its noun ("1 more medium problem").
const WORDS_BEFORE_NOUN: usize = 4;

/// The nouns the package counts, as `(one, many)`.
const NOUNS: [(&str, &str); 42] = [
    ("advisory", "advisories"),
    ("area", "areas"),
    ("batch", "batches"),
    ("character", "characters"),
    ("commit", "commits"),
    ("convention", "conventions"),
    ("day", "days"),
    ("decision", "decisions"),
    ("dependency", "dependencies"),
    ("entry", "entries"),
    ("file", "files"),
    ("finding", "findings"),
    ("fix", "fixes"),
    ("group", "groups"),
    ("hour", "hours"),
    ("item", "items"),
    ("line", "lines"),
    ("link", "links"),
    ("lockfile", "lockfiles"),
    ("manifest", "manifests"),
    ("model", "models"),
    ("option", "options"),
    ("package", "packages"),
    ("page", "pages"),
    ("pass", "passes"),
    ("pattern", "patterns"),
    ("place", "places"),
    ("problem", "problems"),
    ("release", "releases"),
    ("repo", "repos"),
    ("repository", "repositories"),
    ("row", "rows"),
    ("rule", "rules"),
    ("service", "services"),
    ("sheet", "sheets"),
    ("site", "sites"),
    ("standard", "standards"),
    ("task", "tasks"),
    ("ticket", "tickets"),
    ("upgrade", "upgrades"),
    ("vulnerability", "vulnerabilities"),
    ("waiver", "waivers"),
];

/// Words that end in "s" and are singular, or are no noun.
const SINGULAR_S: [&str; 21] = [
    "access", "across", "address", "alias", "always", "analysis", "as", "basis", "bus", "class",
    "covers", "has", "is", "its", "less", "needs", "process", "status", "this", "was", "js",
];

/// Words that end the noun phrase a count opens: the count is of something already named.
const ENDS_COUNT: [&str; 33] = [
    "a", "accepted", "an", "and", "at", "by", "could", "decided", "flagged", "for", "from",
    "given", "has", "have", "if", "in", "is", "its", "not", "of", "on", "or", "out", "ruled",
    "that", "the", "their", "to", "under", "was", "were", "when", "with",
];

/// Verbs only a plural takes.
const PLURAL_VERBS: [&str; 6] = ["are", "were", "have", "need", "do", "depart"];

/// One word of a clause: as written, and lower case without the marks around it.
struct Word<'a> {
    raw: &'a str,
    plain: String,
    /// A mark after the word ends the clause (`,` `;` `:` `.` `!` `?` or a bracket).
    ends_clause: bool,
}

fn words_of(line: &str) -> Vec<Word<'_>> {
    line.split_whitespace()
        .map(|raw| {
            let bare = raw.trim_matches(|c: char| "()[]{}\"'\u{201c}\u{201d}".contains(c));
            let plain = bare
                .trim_end_matches([',', ';', ':', '.', '!', '?', ')', ']', '"', '\''])
                .to_lowercase();
            let ends_clause =
                raw.ends_with([',', ';', ':', '.', '!', '?', ')', ']', '}']) || plain.is_empty();
            Word {
                raw,
                plain,
                ends_clause,
            }
        })
        .collect()
}

/// The clauses of `line`: runs of words with no mark that ends a clause between them. An opening
/// bracket starts a new one.
fn clauses(line: &str) -> Vec<Vec<Word<'_>>> {
    let mut out = Vec::new();
    let mut now: Vec<Word<'_>> = Vec::new();
    for word in words_of(line) {
        if word.raw.starts_with(['(', '[', '{']) && !now.is_empty() {
            out.push(std::mem::take(&mut now));
        }
        let ends = word.ends_clause;
        if !word.plain.is_empty() {
            now.push(word);
        }
        if ends && !now.is_empty() {
            out.push(std::mem::take(&mut now));
        }
    }
    if !now.is_empty() {
        out.push(now);
    }
    out
}

fn said(words: &[Word<'_>]) -> String {
    words.iter().map(|w| w.raw).collect::<Vec<_>>().join(" ")
}

/// A word a reader reads: it holds a letter. "0 0 0 1" in a table row is no repeated phrase.
fn has_letter(word: &Word<'_>) -> bool {
    word.plain.chars().any(char::is_alphabetic)
}

fn opens_with_capital(word: &Word<'_>) -> bool {
    word.raw.starts_with(char::is_uppercase)
}

fn repeated_in(clause: &[Word<'_>], out: &mut BTreeSet<Hit>) {
    for size in 1..=LONGEST_PHRASE {
        for at in 0..clause.len().saturating_sub(2 * size - 1) {
            let (first, second) = (&clause[at..at + size], &clause[at + size..at + 2 * size]);
            let same = first.iter().zip(second).all(|(a, b)| a.plain == b.plain);
            // "0 clean Clean" is a cell and the next one: the second copy opens with a capital the
            // first does not have, so it starts something new.
            let starts_new = opens_with_capital(&second[0]) && !opens_with_capital(&first[0]);
            if same && !starts_new && first.iter().any(has_letter) {
                out.insert(Hit {
                    fault: Fault::Repeated,
                    words: said(&clause[at..at + 2 * size]),
                });
            }
        }
    }
    if clause.iter().filter(|w| w.plain == "total").count() > 1 {
        out.insert(Hit {
            fault: Fault::Repeated,
            words: said(clause),
        });
    }
}

fn is_singular_noun(word: &str) -> bool {
    NOUNS.iter().any(|(one, _)| *one == word)
}

pub fn is_plural_noun(word: &str) -> bool {
    NOUNS.iter().any(|(_, many)| *many == word)
}

/// The number a word is, `1,234` included. A number of another kind (`1.2`, `v3`) is none.
fn number(word: &str) -> Option<usize> {
    let digits: String = word.chars().filter(|c| *c != ',').collect();
    (!digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()))
        .then(|| digits.parse().ok())
        .flatten()
}

fn wrong_plural_in(clause: &[Word<'_>], out: &mut BTreeSet<Hit>) {
    for (at, word) in clause.iter().enumerate() {
        let Some(count) = number(&word.plain) else {
            continue;
        };
        // "line 12", "version 1": the number names a thing and counts nothing.
        let names = at > 0 && ["line", "version", "step", "page"].contains(&&*clause[at - 1].plain);
        if names {
            continue;
        }
        let rest = &clause[at + 1..];
        let mut hit = |upto: usize| {
            out.insert(Hit {
                fault: Fault::WrongPlural,
                words: said(&clause[at..=at + 1 + upto]),
            });
        };
        for (i, next) in rest.iter().take(WORDS_BEFORE_NOUN).enumerate() {
            let w = next.plain.as_str();
            let following = rest.get(i + 1).map(|w| w.plain.as_str());
            if number(w).is_some() || ENDS_COUNT.contains(&w) || SINGULAR_S.contains(&w) {
                break;
            }
            if count == 1 {
                if is_plural_noun(w) || w.ends_with('s') {
                    hit(i);
                    break;
                }
                if is_singular_noun(w) {
                    // "1 rule row" goes on to its real noun; a verb ends the search.
                    if following.is_some_and(|v| PLURAL_VERBS.contains(&v)) {
                        hit(i + 1);
                        break;
                    }
                    if !following.is_some_and(is_plural_noun) {
                        break;
                    }
                }
            } else {
                if is_plural_noun(w) {
                    break;
                }
                // The noun ends the phrase: "3 problem" and "3 problem in", not "3 problem rows".
                let ends = following.is_none_or(|n| ENDS_COUNT.contains(&n));
                if is_singular_noun(w) && ends {
                    hit(i);
                    break;
                }
            }
        }
    }
}

/// The faults of finished text a reader can see without its source: a repeated phrase and a count
/// that does not agree. Read line by line, so two lines of a list are never one phrase.
pub fn faults_in(text: &str) -> BTreeSet<Hit> {
    let mut out = BTreeSet::new();
    for line in text.lines() {
        for clause in clauses(line) {
            repeated_in(&clause, &mut out);
            wrong_plural_in(&clause, &mut out);
        }
    }
    out
}

/// The word that ends at the end of `text`, spaces after it left out.
fn last_word(text: &str) -> &str {
    let text = text.trim_end();
    let start = text
        .char_indices()
        .rev()
        .take_while(|(_, c)| !c.is_whitespace() && *c != '`')
        .last()
        .map_or(text.len(), |(i, _)| i);
    &text[start..]
}

/// The word that starts at the start of `text`, spaces before it left out.
fn first_word(text: &str) -> &str {
    let text = text.trim_start();
    let end = text
        .find(|c: char| c.is_whitespace() || c == '`')
        .unwrap_or(text.len());
    &text[..end]
}

/// The words `source` keeps apart with a backtick and that would read as one word if the mark was
/// dropped: `sqlselect` for a tagged template, `NODE_ENVis` for a span and the word after it.
pub fn joined_when_marks_are_lost(source: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let source = source.replace(['\n', '\t'], " ");
    let mut from = 0;
    while let Some(found) = source[from..].find('`') {
        let start = from + found;
        let end = start
            + source[start..]
                .find(|c| c != '`')
                .unwrap_or(source.len() - start);
        let (left, right) = (last_word(&source[..start]), first_word(&source[end..]));
        let letters =
            left.ends_with(char::is_alphanumeric) && right.starts_with(char::is_alphanumeric);
        // "`Vec`s" is written joined on purpose.
        if letters && right != "s" {
            let joined = format!("{left}{right}");
            if !source.contains(&joined) {
                out.insert(joined);
            }
        }
        from = end;
    }
    out
}

/// The code marks of `sources` that `printed` lost.
pub fn lost_code_marks(sources: &[String], printed: &str) -> BTreeSet<Hit> {
    let mut out = BTreeSet::new();
    let joined: BTreeSet<String> = sources
        .iter()
        .flat_map(|s| joined_when_marks_are_lost(s))
        .collect();
    for word in joined {
        let starts_a_word = printed.match_indices(&word).any(|(at, _)| {
            !printed[..at]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() || c == '`')
        });
        if starts_a_word && !sources.iter().any(|s| s.contains(&word)) {
            out.insert(Hit {
                fault: Fault::LostCodeMark,
                words: word,
            });
        }
    }
    out
}
