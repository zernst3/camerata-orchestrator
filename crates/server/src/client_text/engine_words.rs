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
use std::sync::LazyLock;

use regex::Regex;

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

fn fixed(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a fixed pattern")
}

static WORDS: LazyLock<[(EngineWord, Regex); 6]> = LazyLock::new(|| {
    // White space is `\s+`: the text of a PDF breaks a sentence at the end of a line.
    [
        (
            EngineWord::ProblemNumber,
            fixed(r"\((?:see\s+)?problem\s+(?:\d+|[0-9a-f]{16})\)"),
        ),
        (EngineWord::GroundedMark, fixed(r"\[Grounded\s+to\b")),
        (
            EngineWord::CiNote,
            // Only in the engine's own sentences: "The tests are not yet part of the CI pipeline"
            // is a finding about the client's code.
            fixed(
                r"(?:during\s+this\s+(?:inspection|scan)|Preview\s+check\s+by\s+[^;]{1,200});\s+not\s+yet\s+part\s+of\s+the\s+CI\s+pipeline|This\s+check\s+has\s+not\s+yet\s+been\s+added\s+to\s+the\s+CI\s+pipeline",
            ),
        ),
        (EngineWord::CheckId, fixed(r"\bCamerata\.security\.")),
        (EngineWord::LocalOwner, fixed(r"(?:^|[^\w/.-])non_github/")),
        (
            EngineWord::NoVersion,
            fixed(r"(?i)\bcamerata\s+0\.0\.0\.?(?:[^\w.-]|$)"),
        ),
    ]
});

/// Every engine word in `text` with its byte offset, kind by kind.
pub fn engine_words_in(text: &str) -> Vec<(usize, EngineWord)> {
    WORDS
        .iter()
        .flat_map(|(word, pattern)| {
            pattern
                .find_iter(text)
                .filter(|m| *word != EngineWord::ProblemNumber || !is_in_a_file_name(text, m.end()))
                .map(|m| (m.start(), *word))
        })
        .collect()
}

/// `[Grounded to SEC-NO-RAW-SQL-CONCAT-1.]`, also when a cut left its end out.
static GROUNDED: LazyLock<Regex> = LazyLock::new(|| fixed(r"\s*\[Grounded to\b[^\]]*(?:\]|$)"));

/// What a tool's row ended with: who found it, and that the check is in no pipeline yet. The
/// Source column says who found it.
static FOUND_BY: LazyLock<Regex> = LazyLock::new(|| {
    fixed(
        r"(?P<end>[.!?])?\s*\(found by [^();]+ during this (?:inspection|scan); not yet part of the CI pipeline\)(?P<stop>\.)?",
    )
});

/// The two sentences of a tool's row without a message of its own.
static FOUND_BY_ALONE: LazyLock<Regex> = LazyLock::new(|| {
    fixed(
        r"(?P<found>Found by \S+ during this (?:inspection|scan)) \([^()\s]+\)\. This check has not yet been added to the CI pipeline, so it does not block builds on its own yet\.",
    )
});

/// The number of a problem in brackets, with the space before it.
static NUMBER: LazyLock<Regex> =
    LazyLock::new(|| fixed(r" ?\((?:see )?problem (?:\d+|[0-9a-f]{16})\)"));

/// Whether the brackets that end at byte `end` belong to a name of the client's, such as
/// `exams/week 2 (problem 3).md`: a letter, a digit, a slash or a file ending follows at once.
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

/// `text` without the engine's own notes: the number of a problem, the mark of the rule a check
/// stands for, and the remark on the CI pipeline. Borrows unchanged when there is none.
/// Idempotent.
pub fn without_engine_words(text: &str) -> Cow<'_, str> {
    if !["(problem ", "(see problem ", "[Grounded to", "CI pipeline"]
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
    let out = NUMBER.replace_all(&out, |c: &regex::Captures<'_>| {
        let whole = c.get(0).expect("a match");
        if is_in_a_file_name(&out, whole.end()) {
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
