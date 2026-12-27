//! Words that mean something inside Camerata only, and that no client file may carry.
//!
//! A model numbers the problems of one reply ("(problem 4)"), a check's message names the rule it
//! stands for ("[Grounded to ...]"), a tool's row said that the check is not in a CI pipeline, a
//! repository outside GitHub is filed under an owner of our own, a build that is no release has
//! the version 0.0.0, and a model marks code with backticks that a plain text cell prints as they
//! are. [`without_engine_words`] and [`without_code_marks`] take them out where a text is written
//! for a client. [`engine_words_in`] finds what is left in a finished file, and the release gate
//! refuses the export (`release_gate::text_style`).

use std::borrow::Cow;
use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use super::ClientPaths;
use crate::report_export::fix_text::{join_plain, segments, Seg};

/// One kind of word that means something inside Camerata only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EngineWord {
    /// "(problem 4)": the number a model gave a problem in its own reply, or our id of a row.
    ProblemNumber,
    /// "[Grounded to SEC-...]": the note a check's message carries for us.
    GroundedMark,
    /// "found by semgrep during this inspection; not yet part of the CI pipeline": the state of our
    /// own checks.
    CiNote,
    /// "Camerata.security.taint log secret js": the id of a check printed as a name.
    CheckId,
    /// "non_github/": the owner we give a repository that is not on GitHub.
    LocalOwner,
    /// "Camerata 0.0.0": the version of a build that is no release.
    NoVersion,
}

impl EngineWord {
    /// What the release gate says about it.
    pub fn problem(self) -> &'static str {
        match self {
            Self::ProblemNumber => {
                "the number a problem has inside Camerata; name the place of the problem"
            }
            Self::GroundedMark => "the note \"[Grounded to ...]\" of a check's own message",
            Self::CiNote => "a remark on the CI pipeline of Camerata's own checks",
            Self::CheckId => "the id of a check printed as the name of a rule",
            Self::LocalOwner => {
                "\"non_github/\" before the name of a repository; print the name alone"
            }
            Self::NoVersion => "the version 0.0.0, which no released build has",
        }
    }
}

/// The owner of a repository outside GitHub, as it stands before the name.
const LOCAL_OWNER: &str = "non_github/";

fn fixed(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a fixed pattern")
}

/// A fixed pattern in which each space stands for any white space: a text wraps where it likes, and
/// the text of a PDF breaks a sentence at the end of a line. The check and the cleaner both build
/// their patterns with it, so what one finds the other takes out.
fn spaced(pattern: &str) -> Regex {
    fixed(&pattern.replace(' ', r"\s+"))
}

/// The number of a problem in brackets.
const NUMBER_MARK: &str = r"\((?:see )?problem (?:\d+|[0-9a-f]{16})\)";

/// The mark of the rule a check stands for, up to the rule's id. Without an id it is a text of the
/// client's ("[Grounded to earth, see plate"), but where a cut at the end left the id out.
const GROUNDED_MARK: &str = r"\[Grounded to [A-Z][A-Z0-9]*-[A-Z0-9-]*";
const GROUNDED_CUT: &str = r"\[Grounded to(?: [A-Z][A-Z0-9]*)?\s*$";

/// The remark of a tool's row on the pipeline of our own checks. "This check has not yet been added
/// to the CI pipeline" alone may be about the client's own pipeline.
const NOT_IN_CI: &str = r"This check has not yet been added to the CI pipeline, so it does not block builds on its own yet";

static WORDS: LazyLock<[(EngineWord, Regex); 6]> = LazyLock::new(|| {
    [
        (EngineWord::ProblemNumber, spaced(NUMBER_MARK)),
        (
            EngineWord::GroundedMark,
            spaced(&format!("{GROUNDED_MARK}|{GROUNDED_CUT}")),
        ),
        (
            EngineWord::CiNote,
            // Only in the engine's own sentences: "The tests are not yet part of the CI pipeline"
            // is a finding about the client's code.
            spaced(&format!(
                r"(?:during this (?:inspection|scan)|Preview check by [^;]{{1,200}}); not yet part of the CI pipeline|{NOT_IN_CI}"
            )),
        ),
        (EngineWord::CheckId, fixed(r"\bCamerata\.security\.")),
        (
            EngineWord::LocalOwner,
            fixed(&format!(r"(?:^|[^\w/.-]){LOCAL_OWNER}")),
        ),
        (
            EngineWord::NoVersion,
            fixed(r"(?i)\bcamerata\s+0\.0\.0\.?(?:[^\w.-]|$)"),
        ),
    ]
});

/// Where the words stand in `text`, kind by kind, whoever wrote them.
pub(super) fn engine_word_ranges(
    text: &str,
) -> impl Iterator<Item = (Range<usize>, EngineWord)> + '_ {
    WORDS.iter().flat_map(move |(word, pattern)| {
        pattern.find_iter(text).map(|m| {
            // The pattern of the owner takes the character before it.
            let start = match word {
                EngineWord::LocalOwner => m.end() - LOCAL_OWNER.len(),
                _ => m.start(),
            };
            (start..m.end(), *word)
        })
    })
}

/// Every engine word in `text` with its byte offset, kind by kind. A word inside one of the
/// client's own `names`, or a number in a text that is quoted, is no engine word.
pub fn engine_words_in(text: &str, names: &ClientPaths) -> Vec<(usize, EngineWord)> {
    engine_word_ranges(text)
        .filter(|(at, word)| *word != EngineWord::ProblemNumber || !is_the_clients(text, at))
        .filter(|(at, _)| !names.hold(text, at))
        .map(|(at, word)| (at.start, word))
        .collect()
}

/// `[Grounded to SEC-NO-RAW-SQL-CONCAT-1.]`, also when a cut left its end out. Of a mark that is
/// never closed only the mark goes: what follows is the text.
static GROUNDED: LazyLock<Regex> = LazyLock::new(|| {
    spaced(&format!(
        r"\s*(?:{GROUNDED_MARK}(?:\.{{1,3}}|\u{{2026}})?(?:[^\[\].]{{0,80}}\]|\s*$|)|{GROUNDED_CUT})"
    ))
});

/// What a tool's row ended with: who found it, and that the check is in no pipeline yet. The
/// Source column says who found it.
static FOUND_BY: LazyLock<Regex> = LazyLock::new(|| {
    spaced(
        r"(?P<end>[.!?])?\s*\(found by [^();]+ during this (?:inspection|scan); not yet part of the CI pipeline\)(?P<stop>\.)?",
    )
});

/// The two sentences of a tool's row without a message of its own.
static FOUND_BY_ALONE: LazyLock<Regex> = LazyLock::new(|| {
    spaced(&format!(
        r"(?P<found>Found by \S+ during this (?:inspection|scan)) \([^()\s]+\)\. {NOT_IN_CI}\."
    ))
});

/// The second of the two where the first is gone.
static NOT_IN_CI_ALONE: LazyLock<Regex> = LazyLock::new(|| spaced(&format!(r"\s*{NOT_IN_CI}\.?")));

/// The number of a problem in brackets, with the white space before it.
static NUMBER: LazyLock<Regex> = LazyLock::new(|| spaced(&format!(r"\s*{NUMBER_MARK}")));

/// Whether the number in brackets at `at` is not one of ours: it belongs to the name of a file, or
/// it stands in a quoted text. The id of a row is always ours.
fn is_the_clients(text: &str, at: &Range<usize>) -> bool {
    is_in_a_file_name(text, at.end) || (!is_a_row_id(text, at) && is_quoted(text, at))
}

/// Whether the brackets at `at` hold the id of a row, which is longer than any number a person
/// gives a file or a heading.
fn is_a_row_id(text: &str, at: &Range<usize>) -> bool {
    const LONGEST_NUMBER: usize = 6;
    text[at.clone()]
        .trim_end_matches(')')
        .rsplit(char::is_whitespace)
        .next()
        .is_some_and(|id| id.len() > LONGEST_NUMBER)
}

/// Whether `at` lies inside quotation marks, which quote a text of the client's:
/// `The heading "Homework (problem 3)" is shown twice`. A code span does not count: a cell is
/// printed without its backticks, so the check could not tell it from our own number. The nearest mark before it must open and
/// the nearest one after it must close, both close by, so the space between two quotations and an
/// inch mark are neither.
pub(crate) fn is_quoted(text: &str, at: &Range<usize>) -> bool {
    const LONGEST_QUOTATION: usize = 200;
    const PAIRS: [(char, char); 6] = [
        ('"', '"'),
        ('\u{201c}', '\u{201d}'),
        ('\u{201e}', '\u{201c}'),
        ('\u{ab}', '\u{bb}'),
        ('\'', '\''),
        // The PDF sets the straight marks as these.
        ('\u{2018}', '\u{2019}'),
    ];
    let before: Vec<char> = text[..at.start]
        .chars()
        .rev()
        .take(LONGEST_QUOTATION)
        .collect();
    let after: Vec<char> = text[at.end..].chars().take(LONGEST_QUOTATION).collect();
    // The nearest mark of the pair, less an apostrophe between two letters, with the characters
    // before and after it as they stand in `chars`.
    let nearest = |chars: &[char], marks: [char; 2], beside: char| {
        (0..chars.len())
            .filter(|&i| marks.contains(&chars[i]))
            .map(|i| {
                let inner = i.checked_sub(1).map_or(beside, |n| chars[n]);
                (chars[i], inner, chars.get(i + 1).copied())
            })
            .find(|(_, inner, outer)| {
                !(inner.is_alphanumeric() && outer.is_some_and(char::is_alphanumeric))
            })
    };
    // It belongs to the quotation when it touches the text inside and no word outside.
    let bounds = |found: Option<(char, char, Option<char>)>, mark: char| {
        found.is_some_and(|(is, inner, outer)| {
            is == mark && !inner.is_whitespace() && !outer.is_some_and(char::is_alphanumeric)
        })
    };
    PAIRS.iter().any(|&(open, close)| {
        bounds(nearest(&before, [open, close], '('), open)
            && bounds(nearest(&after, [open, close], ')'), close)
    })
}

/// Whether the brackets that end at byte `end` belong to a name of the client's, such as
/// `exams/week 2 (problem 3).md`: a letter, a digit, a slash or a file ending follows at once.
///
/// The names in [`ClientPaths`] decide; this only spares a file that a text mentions and no row is
/// about, which would be cut in half otherwise. Our own number never has such a neighbour.
fn is_in_a_file_name(text: &str, end: usize) -> bool {
    let goes_on = |c: char| c.is_alphanumeric() || c == '_';
    let mut next = text[end..].chars();
    match next.next() {
        Some('/') => true,
        Some('.') => next.next().is_some_and(goes_on),
        Some(c) => goes_on(c),
        None => false,
    }
}

/// Whether the brackets at `at` may belong to a name of the client's that nobody told us:
/// `src/hw (problem 3)`, `src/hw (problem 3)-old.rs`. A path without a file ending stands before
/// them, or they are followed by more than a space or the end of a sentence. The id of a row is
/// always ours.
fn may_be_in_a_path(text: &str, at: &Range<usize>) -> bool {
    if is_a_row_id(text, at) {
        return false;
    }
    let before = text[..at.start]
        .trim_end()
        .rsplit(char::is_whitespace)
        .next();
    let Some((_, last)) = before.and_then(|word| word.rsplit_once('/')) else {
        return false;
    };
    let ends_there = text[at.end..]
        .chars()
        .next()
        .is_none_or(|c| c.is_whitespace() || ".,;:!?)]`'\"".contains(c));
    !last.contains('.') || !ends_there
}

/// `text` without the engine's own notes: the number of a problem, the mark of the rule a check
/// stands for, and the remark on the CI pipeline. Borrows unchanged when there is none.
/// Idempotent.
///
/// For a text whose inspection is not at hand: a number that may stand in the name of a client's
/// file stays. [`without_engine_words_but`] knows the names and takes it out where the package is
/// built, and the release gate finds one that is left.
pub fn without_engine_words(text: &str) -> Cow<'_, str> {
    without(text, may_be_in_a_path)
}

/// [`without_engine_words`] for a text about the files `names` come from.
pub fn without_engine_words_but<'t>(text: &'t str, names: &ClientPaths) -> Cow<'t, str> {
    without(text, |text, at| names.hold(text, at))
}

/// `text` without the engine's own notes, but for a number in brackets that `is_a_name`.
fn without(text: &str, is_a_name: impl Fn(&str, &Range<usize>) -> bool) -> Cow<'_, str> {
    if !["problem", "[Grounded", "pipeline"]
        .iter()
        .any(|mark| text.contains(mark))
    {
        return Cow::Borrowed(text);
    }
    let out = GROUNDED.replace_all(text, "");
    let out = FOUND_BY.replace_all(&out, |c: &regex::Captures<'_>| {
        c.name("end")
            .or(c.name("stop"))
            .map_or(String::new(), |m| m.as_str().to_string())
    });
    let out = FOUND_BY_ALONE.replace_all(&out, "$found.");
    let out = NOT_IN_CI_ALONE.replace_all(&out, "");
    let out = NUMBER.replace_all(&out, |c: &regex::Captures<'_>| {
        let whole = c.get(0).expect("a match");
        // The match takes the space before the brackets.
        let from = whole.end() - whole.as_str().trim_start().len();
        let at = from..whole.end();
        if is_the_clients(&out, &at) || is_a_name(&out, &at) {
            whole.as_str().to_string()
        } else {
            String::new()
        }
    });
    if out == text {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(out.into_owned())
    }
}

/// `text` as a plain text cell prints it: without the backticks a writer put around code. The
/// backticks of the code itself (a template literal, a fenced block) stay. Borrows unchanged when
/// there is none. Idempotent, so the release gate can ask the same function what is left.
pub fn without_code_marks(text: &str) -> Cow<'_, str> {
    if !text.contains('`') {
        return Cow::Borrowed(text);
    }
    let mut out = text.to_string();
    // A span may itself hold a span in single backticks. Each round drops at least two marks.
    loop {
        let next = join_plain(&segments(&out));
        if next == out {
            break;
        }
        out = next;
    }
    // What the parser leaves is code with backticks of its own, or a pair it could not be sure of
    // (`Finding`s). Only the second is a mark.
    let is_code = out.contains("${")
        || out.contains("```")
        || segments(&out).iter().any(|s| matches!(s, Seg::Code(_)));
    if !is_code && out.matches('`').count() >= 2 {
        out = without_pairs(&out);
    }
    if out == text {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(out)
    }
}

/// `text` without its backticks, the last one of an odd number kept.
fn without_pairs(text: &str) -> String {
    let mut left = text.matches('`').count() / 2 * 2;
    text.chars()
        .filter(|c| {
            let drop = *c == '`' && left > 0;
            left -= usize::from(drop);
            !drop
        })
        .collect()
}

/// The checks of our own that a tool runs, by the start of their name, each in plain words. The
/// first that fits counts, so a longer name comes before a shorter one it starts with.
const OWN_CHECKS: [(&str, &str); 15] = [
    ("hardcoded-secret", "Secret written into the code"),
    (
        "exec-injection",
        "Command built from text that a caller can change",
    ),
    ("subprocess-shell-true", "Command run through a shell"),
    (
        "taint-command-injection",
        "User input reaches a system command",
    ),
    ("sql-string-concat", "Database query built by joining text"),
    ("taint-sql-injection", "User input reaches a database query"),
    ("weak-hash", "Weak hash function"),
    ("path-traversal", "User input used as a file path"),
    ("yaml-unsafe-load", "YAML read in an unsafe way"),
    ("disabled-tls", "Certificate check turned off"),
    ("taint-xss", "User input reaches a page unescaped"),
    ("taint-open-redirect", "User input decides a redirect"),
    ("taint-ruby-eval-send", "User input is run as code"),
    ("taint-log-secret", "Secret written to a log"),
    ("taint-log-pii", "Personal data written to a log"),
];

/// The plain name of a tool's check, from its id: `camerata.security.taint-log-secret-js` reads
/// "Secret written to a log", `react-hooks/exhaustive-deps` reads "Exhaustive deps". `None` for an
/// id that is no check's: the ids of our rules have neither a point nor a slash.
pub(super) fn check_name(id: &str) -> Option<String> {
    if let Some(own) = id.strip_prefix("camerata.security.") {
        if let Some((_, name)) = OWN_CHECKS.iter().find(|(start, _)| own.starts_with(start)) {
            return Some((*name).to_string());
        }
    }
    let last = id.rsplit(['.', '/', ':']).next()?;
    if last.len() == id.len() || last.is_empty() {
        return None;
    }
    let words = last.replace(['-', '_'], " ").trim().to_lowercase();
    let mut chars = words.chars();
    let first = chars.next()?;
    Some(first.to_uppercase().collect::<String>() + chars.as_str())
}

#[cfg(test)]
#[path = "engine_words_tests.rs"]
mod tests;
