//! The client's own file and folder names that hold a word our check looks for in a text.
//!
//! A client may call a file `hw (problem 3) solution.rs` or a folder `non_github`. Neither is a
//! word of ours, and what stands around such a word cannot tell a name from a sentence, so the
//! names are known by the places of the package itself: a word inside one of them is left as it is
//! where a text is written, and is no hit where a finished file is read.

use std::ops::Range;

use regex::Regex;
use std::sync::LazyLock;

use super::engine_words::engine_word_ranges;

/// The names of one package that hold such a word. Nearly always none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClientPaths {
    /// Without white space, as they are compared: the text of a PDF breaks a path at the end of a
    /// line.
    names: Vec<String>,
    /// Names that are only the word, such as a folder `(problem 3)`. A sentence may hold the same
    /// word as ours, so such a name counts only where a place is printed.
    only_the_word: Vec<String>,
}

/// A problem named by its number, in brackets or not (`client_wording::put_problem_places`).
static NUMBERED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bproblem\s+[0-9a-f]+\b").expect("a fixed pattern"));

/// `text` with every white space character removed.
fn squeeze(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// `path`, every folder it lies in, and the name of the file and of each folder alone.
fn names_in(path: &str) -> impl Iterator<Item = &str> {
    std::iter::once(path)
        .chain(path.match_indices('/').map(|(at, _)| &path[..at]))
        .chain(path.split('/'))
}

impl ClientPaths {
    /// The names among `paths` that matter here.
    pub fn of<'a>(paths: impl IntoIterator<Item = &'a str>) -> Self {
        let mut out = Self::default();
        for path in paths {
            if !(NUMBERED.is_match(path) || holds_an_engine_word(path)) {
                continue;
            }
            for name in names_in(path) {
                let words: Vec<Range<usize>> = engine_word_ranges(name)
                    .map(|(at, _)| at)
                    .chain(NUMBERED.find_iter(name).map(|m| m.range()))
                    .collect();
                let list = if words.is_empty() {
                    continue;
                } else if words.iter().any(|w| name[w.clone()].trim() == name.trim()) {
                    &mut out.only_the_word
                } else {
                    &mut out.names
                };
                list.push(squeeze(name));
            }
        }
        for list in [&mut out.names, &mut out.only_the_word] {
            list.sort();
            list.dedup();
        }
        out
    }

    /// Whether no name matters.
    pub fn is_empty(&self) -> bool {
        self.names.is_empty() && self.only_the_word.is_empty()
    }

    /// The names as one text, for an answer that depends on them.
    pub fn as_text(&self) -> String {
        format!(
            "{}\u{0}{}",
            self.names.join("\u{0}"),
            self.only_the_word.join("\u{0}")
        )
        .trim_matches('\u{0}')
        .to_string()
    }

    /// Whether the word at `at` in `text` lies inside one of the names.
    pub fn hold(&self, text: &str, at: &Range<usize>) -> bool {
        if self.is_empty() {
            return false;
        }
        let squeezed = squeeze(text);
        let start = squeeze(&text[..at.start]).len();
        let end = squeeze(&text[..at.end]).len();
        let lies_in = |name: &String| {
            squeezed
                .match_indices(name.as_str())
                .any(|(from, m)| from <= start && end <= from + m.len())
        };
        self.names.iter().any(lies_in)
            || (is_a_place(text, at) && self.only_the_word.iter().any(lies_in))
    }
}

/// Whether the word at `at` is all of its line but a count: `(problem 3)`, `(problem 3) (4)`. That
/// is how a folder is printed, one on each line of a cell.
fn is_a_place(text: &str, at: &Range<usize>) -> bool {
    let before = text[..at.start].rsplit('\n').next().unwrap_or_default();
    let after = text[at.end..].split('\n').next().unwrap_or_default();
    let after = after.trim();
    before.trim().is_empty()
        && (after.is_empty()
            || after
                .strip_prefix('(')
                .and_then(|n| n.strip_suffix(')'))
                .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())))
}

fn holds_an_engine_word(path: &str) -> bool {
    engine_word_ranges(path).next().is_some()
}

#[cfg(test)]
#[path = "client_paths_tests.rs"]
mod tests;
