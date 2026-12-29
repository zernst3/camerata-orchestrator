//! "Depends on a check": a finding whose severity, or whether it is a problem at all, depends on
//! something the code around it does not show.
//!
//! What to check, how to check it, what each answer means and the severity that counts until then.
//! The sentences a client reads about a check stand here once, so the reviewer's form and every
//! exported file say the same words. The owner approved each of them on 28 December 2026
//! (`docs/design/2026-12-29_depends-on-a-check.md`, "Words the client reads"): a change to one needs
//! a new yes.

use serde::{Deserialize, Serialize};

/// The most and the fewest answers one check has.
pub const MAX_ANSWERS: usize = 3;
/// See [`MAX_ANSWERS`].
pub const MIN_ANSWERS: usize = 2;

/// What an answer makes of the finding: a severity, or no problem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckResult {
    Critical,
    High,
    Medium,
    Low,
    NoProblem,
}

impl CheckResult {
    /// Every result, the worst first.
    pub const ALL: [CheckResult; 5] = [
        Self::Critical,
        Self::High,
        Self::Medium,
        Self::Low,
        Self::NoProblem,
    ];

    /// The result that is this severity; `None` for one a reviewer cannot set.
    pub fn of_severity(severity: &str) -> Option<Self> {
        match severity.trim().to_ascii_lowercase().as_str() {
            "critical" => Some(Self::Critical),
            "high" => Some(Self::High),
            "medium" => Some(Self::Medium),
            "low" => Some(Self::Low),
            _ => None,
        }
    }

    /// The severity it is, as a row holds it; `None` for "no problem".
    pub fn severity(self) -> Option<&'static str> {
        (self != Self::NoProblem).then_some(self.word())
    }

    /// Its word in a sentence.
    pub fn word(self) -> &'static str {
        match self {
            Self::Critical => "critical",
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
            Self::NoProblem => "no problem",
        }
    }

    /// The severity below this one. `None` below low: "no problem" is never offered by itself.
    pub fn one_below(self) -> Option<Self> {
        match self {
            Self::Critical => Some(Self::High),
            Self::High => Some(Self::Medium),
            Self::Medium => Some(Self::Low),
            Self::Low | Self::NoProblem => None,
        }
    }

    /// The place in [`Self::ALL`]: a smaller number is worse.
    pub fn rank(self) -> usize {
        self as usize
    }
}

/// One possible answer and what it means.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckAnswer {
    /// A few words. What follows its first sentence is what is still to be done
    /// ("Yes. The unchecked input is still a fault.").
    pub text: String,
    pub result: CheckResult,
}

/// The question of one check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckQuestion {
    /// What to check.
    pub what: String,
    /// How to check it.
    pub how: String,
    pub answers: Vec<CheckAnswer>,
}

/// `text` on one line, with a full stop when it ends without one.
fn sentence(text: &str) -> String {
    let mut line = one_line(text);
    if !line.is_empty() && !line.ends_with(['.', '?', '!', ':']) {
        line.push('.');
    }
    line
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `text` with a small first letter, unless its first word is a name in capitals (`API`).
fn small_first(text: &str) -> String {
    let mut chars = text.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    if chars.clone().next().is_some_and(char::is_uppercase) {
        return text.to_string();
    }
    first.to_lowercase().chain(chars).collect()
}

/// An answer's own words and what is said after them: "Yes" and "The unchecked input is still a
/// fault." of "Yes. The unchecked input is still a fault.".
fn answer_parts(text: &str) -> (String, String) {
    let line = one_line(text);
    let cut = line.match_indices(". ").map(|(at, _)| at).find(|at| {
        line[at + 2..]
            .chars()
            .next()
            .is_some_and(char::is_uppercase)
    });
    let (words, rest) = match cut {
        Some(at) => (&line[..at], sentence(&line[at + 2..])),
        None => (line.as_str(), String::new()),
    };
    (words.trim_end_matches(['.', ':']).to_string(), rest)
}

impl CheckAnswer {
    /// The answer's own words, without what is said after them.
    pub fn words(&self) -> String {
        answer_parts(&self.text).0
    }

    /// What the answer means (sentence k): "If no: high. They need a login."
    pub fn line(&self) -> String {
        let (words, rest) = answer_parts(&self.text);
        let line = format!("If {}: {}.", small_first(&words), self.result.word());
        if rest.is_empty() {
            line
        } else {
            format!("{line} {rest}")
        }
    }
}

/// What stands before the question on a ticket and in the PDF (sentence f).
pub const CHECK_FIRST: &str = "Check this first:";
/// The reason of a severity that was changed for a check that is still open (sentence i).
pub const SEVERITY_DEPENDS: &str = "The severity depends on a check.";

/// The name of the question's column (sentence a).
pub const COLUMN_CHECK_FIRST: &str = "Check first";
/// The name of the column with a line for each answer (sentence b).
pub const COLUMN_WHAT_IT_CHANGES: &str = "What the answer changes";
/// What a confirmed problem with an open check says of its decision (sentence c).
pub const CONFIRMED_DEPENDS: &str = "Confirmed, depends on a check";
/// The line with their number on the workbook's first sheet (sentence d).
pub const PROBLEMS_THAT_DEPEND: &str = "Problems that depend on a check";
/// What the words mean, for the glossary (sentence e).
pub const GLOSSARY: &str = "A problem whose severity depends on something we could not see in the \
     code around it. We say what to check and what each answer means. Until then it counts at the \
     severity shown.";
/// The heading over the list in the PDF's Next steps (sentence h).
pub const CHECKS_HEADING: &str = "Checks that can change a severity";
/// The line under that list (sentence l).
pub const CHECKS_POINTER: &str = "The sheet All problems says how to check each one.";

/// The reason of a severity an answer settled, and of a finding it ruled out (sentence j).
pub fn checked(answer: &str) -> String {
    format!("Checked: {}", one_line(answer))
}

/// How many places of a Fix or a Task depend on a check (sentence m).
pub fn places_depend(open: usize, places: usize) -> String {
    format!("{open} of {places} places depend on a check")
}

/// What stands after the question (sentence g).
pub fn until_checked(severity: &str) -> String {
    format!("Until this is checked, we rate it {severity}.")
}

impl CheckQuestion {
    /// What to check and how, as one text.
    pub fn what_and_how(&self) -> String {
        format!("{} {}", sentence(&self.what), sentence(&self.how))
            .trim()
            .to_string()
    }

    /// The whole check in one paragraph, with the severity that counts until then.
    pub fn paragraph(&self, severity: &str) -> String {
        let answers: Vec<String> = self.answers.iter().map(CheckAnswer::line).collect();
        format!(
            "{CHECK_FIRST} {} {} {}",
            self.what_and_how(),
            answers.join(" "),
            until_checked(severity)
        )
    }

    /// The worst severity an answer leads to: what counts until somebody has checked, unless the
    /// reviewer picks another.
    pub fn highest(&self) -> Option<CheckResult> {
        self.answers
            .iter()
            .map(|a| a.result)
            .filter(|r| r.severity().is_some())
            .min_by_key(|r| r.rank())
    }

    /// What is wrong with it, in words; `None` for a check that can be saved.
    pub fn problem(&self) -> Option<String> {
        if self.what.trim().is_empty() {
            return Some("Say what to check.".to_string());
        }
        if self.how.trim().is_empty() {
            return Some("Say how to check it.".to_string());
        }
        if !(MIN_ANSWERS..=MAX_ANSWERS).contains(&self.answers.len()) {
            return Some("A check needs two or three answers.".to_string());
        }
        if self.answers.iter().any(|a| a.words().trim().is_empty()) {
            return Some("Every answer needs a few words.".to_string());
        }
        let words: Vec<String> = self
            .answers
            .iter()
            .map(|a| a.words().to_lowercase())
            .collect();
        if words
            .iter()
            .enumerate()
            .any(|(i, w)| words[..i].contains(w))
        {
            return Some("Two answers say the same. Each needs its own words.".to_string());
        }
        let first = self.answers[0].result;
        if self.answers.iter().all(|a| a.result == first) {
            return Some(
                "All answers lead to the same result, so nothing depends on this check."
                    .to_string(),
            );
        }
        let texts = [&self.what, &self.how]
            .into_iter()
            .chain(self.answers.iter().map(|a| &a.text));
        for text in texts {
            if let Some(word) = crate::certificate_words::first_certificate_word(text) {
                return Some(format!(
                    "The client's files never say \u{201c}{word}\u{201d}. Write it another way."
                ));
            }
        }
        None
    }
}

pub mod record;
pub mod wire;

#[cfg(test)]
#[path = "checks/tests.rs"]
mod tests;
