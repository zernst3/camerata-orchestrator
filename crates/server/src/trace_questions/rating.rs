//! When a finding may be rated lower than before. Doubt about the value was only a doubt: with it
//! gone the fault is still the one its rating was given for. So a rating falls only when code shows
//! that the very effect it rests on can't happen, and then to what the rule's own text gives for
//! what is left. In doubt it stays: too high costs a second look, too low hides a fault.

use std::sync::OnceLock;

use regex::Regex;

use super::answers::{Answer, From, Rating};
use super::judge::{rank, Judge, Row};
use super::proof::is_data;
use super::suppliers::runs;
use crate::onboard::Finding;

/// Fewer letters than this name no effect and quote no rule.
const SHORTEST_EFFECT: usize = 12;
const SHORTEST_SENTENCE: usize = 20;

/// What the finding's rule says, as the agent is shown it: one sentence on each line.
pub fn text_of_rule(f: &Finding, corpus: Option<&camerata_rules::RuleSet>) -> Option<String> {
    let id = crate::rule_fit::grouping_rule_id(f);
    let rule = crate::report_export::corpus_rule_for(id, corpus)?;
    let directive = crate::onboard::library_default_directive(rule);
    let text = crate::choice_rules::text_for_model(Some(rule), &directive);
    let text = super::wording::sentences(&text).join("\n");
    (!text.trim().is_empty()).then_some(text)
}

/// A text without what doesn't change its sense.
fn plain(text: &str) -> String {
    super::normal(text)
}

fn letters(text: &str) -> usize {
    text.chars().filter(|c| c.is_alphanumeric()).count()
}

/// Words behind which a severity rates something: "is high", "low or medium", "at least medium".
const RATES: &[&str] = &[
    "is",
    "are",
    "be",
    "it's",
    "stays",
    "rated",
    "severity",
    "and",
    "or",
    "but",
    "so",
    "to",
    "of",
    "both",
    "always",
    "only",
    "least",
    "most",
    "otherwise",
];
/// Words before which it does: "critical when", "high otherwise".
const GOES_ON: &[&str] = &[
    "when",
    "if",
    "for",
    "at",
    "as",
    "in",
    "with",
    "without",
    "otherwise",
    "and",
    "or",
    "because",
    "only",
    "under",
    "severity",
    "on",
    "also",
    "unless",
    "where",
    "but",
    "while",
    "until",
    "behind",
];

/// The severities a sentence gives. "Keep the number of open places low" gives none.
fn severities(text: &str) -> Vec<u8> {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let find = FIND.get_or_init(|| Regex::new(r"(?i)\b(?:critical|high|medium|low)\b").ok());
    let word = |text: &str| {
        let text = text.trim_matches(|c: char| !c.is_alphanumeric());
        text.to_ascii_lowercase()
    };
    let hits = find.iter().flat_map(|find| find.find_iter(text));
    let hits = hits.filter(|hit| {
        let before = text[..hit.start()].trim_end();
        let starts = before.is_empty()
            || before.ends_with(['.', ':', ',', ';', '('])
            || before
                .split_whitespace()
                .next_back()
                .is_some_and(|w| RATES.contains(&&*word(w)));
        let after = &text[hit.end()..];
        let ends = after.trim().is_empty()
            || after.starts_with(['.', ',', ';', ':', ')'])
            || after.starts_with(char::is_whitespace)
                && after
                    .split_whitespace()
                    .next()
                    .is_some_and(|w| GOES_ON.contains(&&*word(w)));
        starts && ends
    });
    hits.filter_map(|hit| rank(hit.as_str())).collect()
}

/// Whether a sentence of a rule says that something is right as it is.
fn says_correct(sentence: &str) -> bool {
    let plain = plain(sentence);
    [
        "correct",
        "no fault",
        "not a fault",
        "not a problem",
        "no problem",
    ]
    .iter()
    .any(|word| crate::trace_questions::suppliers::has_word(&plain, word))
}

/// Whether `rule_says` stands in the rule and gives `severity` for what is left.
pub(super) fn rule_gives(rule: &str, rule_says: &str, severity: &str) -> Result<(), String> {
    let said = plain(rule_says);
    if letters(&said) < SHORTEST_SENTENCE || !plain(rule).contains(&said) {
        return Err(
            "`rating.rule_says` is no sentence of the finding's rule; copy it exactly \
                    from the sheet"
                .to_string(),
        );
    }
    let given = rank(severity);
    let named = severities(rule_says);
    if severities(rule).is_empty() {
        return Err(
            "the finding's rule names no severity, so nothing gives it a lower one".to_string(),
        );
    }
    let fits = if !named.is_empty() {
        given.is_some_and(|given| named.contains(&given))
    } else {
        says_correct(rule_says) && given == rank("low")
    };
    if fits {
        Ok(())
    } else {
        Err(format!(
            "the sentence in `rating.rule_says` does not rate what is left as {severity}"
        ))
    }
}

impl Judge<'_> {
    /// Why `row` may not be rated `given`, which is lower than now. Empty when it may.
    pub(super) fn keeps_its_rating(&self, answer: &Answer, row: &Row, given: &str) -> Vec<String> {
        let shown = |why: &str| {
            format!(
                "it is rated {} and `severity` is {given}: {why}; else give it the rating it has",
                row.severity
            )
        };
        let Some(rating) = &answer.rating else {
            return vec![shown(
                "a rating falls only when code shows that the very effect it rests on can't happen, \
                 so name that effect in `rating`",
            )];
        };
        let Some(rule) = &row.rule else {
            return vec![shown(
                "the text of its rule is not known, so the rating stays",
            )];
        };
        self.proof_of(rating, row, rule, given)
            .into_iter()
            .map(|why| shown(&why))
            .collect()
    }

    fn proof_of(&self, rating: &Rating, row: &Row, rule: &str, given: &str) -> Vec<String> {
        let mut why = Vec::new();
        let effect = plain(&rating.effect);
        let open = plain(&row.open);
        if letters(&effect) < SHORTEST_EFFECT || !plain(&row.said).contains(&effect) {
            why.push(
                "`rating.effect` has to be copied from the finding's own text, the words that say \
                 what goes wrong"
                    .to_string(),
            );
        } else if open.contains(&effect) || effect.contains(&open) && !open.is_empty() {
            why.push(
                "`rating.effect` is what was open, and a doubt that is gone lowers nothing; name \
                 what goes wrong"
                    .to_string(),
            );
        }
        let at = &rating.disproved_by;
        if let Err(not) = self.holds(at) {
            why.push(not);
        } else if !runs(&at.path) || is_data(&at.path) {
            why.push(format!(
                "{} is a test, a document or a file with data, and disproves nothing",
                super::judge::shown(at)
            ));
        }
        if letters(&rating.left) < SHORTEST_EFFECT {
            why.push(
                "`rating.left` has to say what is still wrong without that effect".to_string(),
            );
        }
        if let Err(not) = rule_gives(rule, &rating.rule_says, given) {
            why.push(not);
        }
        if row.headline_says(&rating.effect)
            && answer_title(rating).is_none_or(|title| plain(title).contains(&effect))
        {
            why.push(
                "the headline of the finding says the effect that is disproved, so write a new one \
                 in `rating.title`"
                    .to_string(),
            );
        }
        why
    }

    /// What a lower rating needs from the suppliers beside having all of them.
    pub(super) fn may_be_lower(&self, answer: &Answer, rows: &[&Row]) -> Vec<String> {
        let mut lacks = Vec::new();
        if answer.others_can_send != super::answers::YesNo::No {
            lacks.push(
                "`others_can_send` is not `no`, and a rating is not lowered because of a doubt; \
                 give it the rating it has"
                    .to_string(),
            );
        }
        for supplier in answer.suppliers.iter().filter(|s| s.from == From::App) {
            if self.checked(answer, supplier, rows).is_err() {
                lacks.extend(self.not_built(answer, supplier, rows));
            }
        }
        lacks.extend(rows.iter().filter_map(|row| self.not_followed(answer, row)));
        lacks
    }

    /// Whether every supplier builds the value itself or stands behind something that counts.
    pub(super) fn all_are_safe(&self, answer: &Answer, rows: &[&Row]) -> bool {
        !answer.suppliers.is_empty()
            && answer.suppliers.iter().all(|supplier| {
                self.checked(answer, supplier, rows).is_ok()
                    || supplier.from == From::App
                        && self.not_built(answer, supplier, rows).is_none()
            })
    }
}

fn answer_title(rating: &Rating) -> Option<&str> {
    rating.title.as_deref().filter(|t| !t.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::rule_gives;

    const RULE: &str = "An unchecked path is critical without a login and high otherwise.\n\
                        A value that only ends up in a log is medium or low.\n\
                        These are correct: a name that the server made.\n\
                        Look at every place that takes a path from a caller.";

    #[test]
    fn the_rules_own_sentence_gives_the_lower_rating() {
        let gives = |says: &str, severity| rule_gives(RULE, says, severity).is_ok();
        assert!(gives(
            "A value that only ends up in a log is medium or low.",
            "low"
        ));
        assert!(gives(
            "These are correct: a name that the server made.",
            "low"
        ));
        // Another rating than the sentence has, a sentence that rates nothing, a part too short,
        // and one the rule doesn't have.
        assert!(!gives(
            "An unchecked path is critical without a login and high otherwise.",
            "low"
        ));
        assert!(!gives(
            "These are correct: a name that the server made.",
            "medium"
        ));
        assert!(!gives(
            "Look at every place that takes a path from a caller.",
            "low"
        ));
        assert!(!gives("medium or low", "low"));
        assert!(!gives("A value that nobody sees is always low.", "low"));
        // A rule without any rating lowers nothing.
        for rule in [
            "Take no path from a caller without looking at it.",
            "Look at every place that takes a path from a caller. Keep the number of open places low.",
            "It sets the limit so high that nothing is refused, on a low-level path.",
        ] {
            assert!(rule_gives(rule, rule, "low").is_err(), "{rule}");
            assert!(rule_gives(rule, rule, "high").is_err(), "{rule}");
        }
    }

    #[test]
    fn a_severity_is_read_only_where_it_rates() {
        for (text, all) in [
            (
                "It is high when anybody can call it, and medium otherwise.",
                vec![3, 2],
            ),
            (
                "Severity is critical without a login (medium behind one).",
                vec![4, 2],
            ),
            ("At most a recommendation and low at most.", vec![1]),
            (
                "Critical when anybody can read it: high for the others.",
                vec![4, 3],
            ),
            ("Keep the number of open places low.", vec![]),
            ("High level tests keep the debt low but slow.", vec![]),
        ] {
            assert_eq!(super::severities(text), all, "{text}");
        }
    }
}
