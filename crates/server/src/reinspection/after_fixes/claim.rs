//! The only sentences the report may claim (#444), from the facts.
//!
//! The owner's binding rule: the report may say "every critical and high problem in the original
//! report is fixed, and the changed code shows no new ones". It never says that the code has no
//! serious problems, and never "signed" or "certified". So the sentence is built here and nowhere
//! else, each half only when the facts carry it, and [`BANNED`] is searched on the finished pages.
//! No text a person types reaches these sentences.

use super::facts::{Facts, StatusCounts};
use super::statuses::FixStatus;
use crate::report_export::counts_prose::join_and;

/// The first half of the ruled sentence.
pub const ALL_FIXED: &str = "every critical and high problem in the original report is fixed";
/// The second half.
pub const NO_NEW: &str = "the changed code shows no new ones";

/// What may stand nowhere on the pages, in lower case. Each is searched inside words too, so
/// "secure" also refuses "insecure" and "secured".
pub const BANNED: [&str; 14] = [
    "no critical problem",
    "no high problem",
    "no serious problem",
    "no critical or high problem",
    "free of",
    "secure",
    "certif",
    "guarantee",
    "complian",
    "passed",
    "safe",
    "signed",
    "signature",
    "vulnerabilit",
];

/// The banned phrases in `text`, whatever its case and line breaks.
#[must_use]
pub fn banned_in(text: &str) -> Vec<&'static str> {
    let text = text
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    BANNED
        .into_iter()
        .filter(|phrase| text.contains(phrase))
        .collect()
}

fn are(n: usize) -> &'static str {
    if n == 1 {
        "is"
    } else {
        "are"
    }
}

/// The claim: one sentence when the facts carry the ruled one, otherwise the plain counts. `at`
/// names the commit, for example `commit 222222222222`.
#[must_use]
pub fn claim(facts: &Facts, at: &str) -> Vec<String> {
    let mut out = Vec::new();
    let original = facts.original.major();
    match (
        original > 0 && facts.all_major_fixed(),
        facts.no_new_major(),
    ) {
        (true, true) => {
            return vec![format!("At {at}, {ALL_FIXED}, and {NO_NEW}.")];
        }
        (true, false) => out.push(format!("At {at}, {ALL_FIXED}.")),
        (false, _) => out.extend(counted(facts, original, at)),
    }
    out.extend(new_ones(facts));
    out
}

/// The first half as counts, the dependency advisories apart as the package has them.
fn counted(facts: &Facts, original: usize, at: &str) -> Vec<String> {
    let mut out = if original == 0 {
        vec!["The original report listed 0 critical and high problems.".to_string()]
    } else {
        of_kind(
            &facts.major,
            original,
            &format!("At {at}, "),
            ["critical or high problem", "critical and high problems"],
        )
    };
    let advisories = &facts.major_advisories;
    if advisories.total() > 0 {
        out.extend(of_kind(
            advisories,
            advisories.total(),
            "",
            [
                "critical or high dependency advisory",
                "critical and high dependency advisories",
            ],
        ));
    }
    out
}

/// How many of the `original` ones of a kind are fixed, and what the others are.
fn of_kind(now: &StatusCounts, original: usize, at: &str, [one, many]: [&str; 2]) -> Vec<String> {
    let fixed = now.fixed;
    let head = if original == 1 {
        let not = if fixed == 1 { "" } else { "not " };
        format!("{at}the one {one} in the original report is {not}fixed.")
    } else {
        format!(
            "{at}{fixed} of the {original} {many} in the original report {} fixed.",
            are(fixed)
        )
    };
    let words = [
        (FixStatus::StillOpen, "still open"),
        (FixStatus::Moved, "still open in another file than before"),
        (FixStatus::Regressed, "in the code again after a fix"),
        (FixStatus::NotConfirmed, "not confirmed"),
    ];
    let rest: Vec<(usize, &str)> = words
        .into_iter()
        .map(|(status, words)| (now.of(status), words))
        .filter(|(n, _)| *n > 0)
        .collect();
    let mut out = vec![capital(&head)];
    if original == 1 {
        // The one that is left: "It is still open."
        out.extend(rest.first().map(|(_, words)| format!("It is {words}.")));
    } else if !rest.is_empty() {
        let rest: Vec<String> = rest
            .iter()
            .map(|(n, words)| format!("{n} {} {words}", are(*n)))
            .collect();
        let of = if fixed > 0 { "Of the others, " } else { "" };
        out.push(format!("{of}{}.", join_and(&rest)));
    }
    out
}

/// `text` with its first letter in upper case.
fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// `1 rule`, `2 rules`.
fn rules(n: usize) -> String {
    format!("{n} {}", if n == 1 { "rule" } else { "rules" })
}

/// The second half, when the ruled one can't be said.
fn new_ones(facts: &Facts) -> Vec<String> {
    let mut out = Vec::new();
    let new = facts.new.major();
    if new > 0 {
        let (problems, are) = if new == 1 {
            ("problem", "It is")
        } else {
            ("problems", "They are")
        };
        out.push(format!(
            "The inspection found {new} new critical or high {problems}. {are} listed below."
        ));
    }
    if facts.changed_not_read > 0 {
        out.push(format!(
            "{} of the {} changed files {} not read in full, so this report does not say whether \
             the changed code has new problems.",
            facts.changed_not_read,
            facts.changed_files,
            if facts.changed_not_read == 1 {
                "was"
            } else {
                "were"
            }
        ));
    }
    if facts.rules_not_completed > 0 {
        out.push(format!(
            "{} could not be completed, so this report does not say whether the changed code has \
             new problems of {}.",
            rules(facts.rules_not_completed),
            if facts.rules_not_completed == 1 {
                "that rule"
            } else {
                "those rules"
            }
        ));
    }
    if !facts.same_rules && facts.rules_changed == 0 {
        out.push(
            "This inspection did not use the rules of the original inspection, so its result for \
             the changed code is not about the same rules."
                .to_string(),
        );
    } else if !facts.same_rules {
        out.push(format!(
            "{} of the original inspection {} not used as before, so the result for the changed \
             code is not about the same rules.",
            rules(facts.rules_changed),
            if facts.rules_changed == 1 {
                "was"
            } else {
                "were"
            }
        ));
    }
    if out.is_empty() {
        // Everything new was read and nothing critical or high reported, but not every original
        // one is fixed.
        out.push(
            "Every changed file was read in full and 0 new critical and high problems were found."
                .to_string(),
        );
    }
    out
}

#[cfg(test)]
#[path = "claim_tests.rs"]
mod tests;
