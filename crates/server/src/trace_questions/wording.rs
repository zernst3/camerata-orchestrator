//! The text of a finding once its question is settled. It no longer says that something could not be
//! seen. Any other sentence stays as it is, and what was found out is added behind it. Only the effect of a
//! rating that fell goes, once two readers agree that it can't happen. What stood there is kept in
//! the record.

use std::sync::OnceLock;

use regex::Regex;

use super::answers::Answer;
use crate::ai_audit::agent_finder::reply::{FINDER_BUSINESS_CAPTURE, FINDER_WHY_CAPTURE};
use crate::ai_audit::agent_finder::unsettled::without_the_open_state;
use crate::ai_audit::{title_and_explanation, HEADLINE_SEP};
use crate::onboard::Finding;

/// The sentences of a text, each with its sign at the end. A full stop inside a name, a number or
/// code between backticks ends none.
pub(super) fn sentences(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let (mut from, mut in_code) = (0, false);
    let mut signs = text.char_indices().peekable();
    while let Some((at, c)) = signs.next() {
        if c == '`' {
            in_code = !in_code;
        }
        let ends = c == '\n'
            || matches!(c, '.' | '!' | '?')
                && !in_code
                && signs.peek().is_none_or(|(_, next)| next.is_whitespace())
                && !["e.g.", "i.e.", "etc.", "vs."]
                    .iter()
                    .any(|short| text[..=at].ends_with(short));
        if ends {
            found.push(text[from..at + c.len_utf8()].trim());
            from = at + c.len_utf8();
        }
    }
    found.push(text[from..].trim());
    found.retain(|sentence| !sentence.is_empty());
    found
}

fn says(text: &str, words: &str) -> bool {
    let words = super::normal(words);
    !words.is_empty() && super::normal(text).contains(&words)
}

/// Whether a part of a sentence says only that something could not be seen, in the words the agents
/// of the parts use: "who sends the event is not settled", "the senders are outside this part".
fn is_unseen(part: &str) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let look = r"(?ix)^\W*(?:(?:and|but|so|because|since|as)\s+)?(?:
        [^.]*\b(?:outside|not\s+in|not\s+part\s+of|not\s+visible\s+from|(?:not|n.t)\s+be\s+seen\s+from)
            \s+(?:this|the)\s+part
      | (?:whether|who|what|which|where|how|if)\b[^.]*\b
            (?:not\s+settled|(?:could\s+not|cannot|can.t)\s+be\s+(?:seen|settled|told)))\W*$";
    let find = FIND.get_or_init(|| Regex::new(look).ok()).as_ref();
    find.is_some_and(|find| find.is_match(part))
}

/// The parts of a sentence between its signs and the words that join two statements.
fn parts_of(sentence: &str) -> Vec<&str> {
    static CUT: OnceLock<Option<Regex>> = OnceLock::new();
    let cut = r"[,;:()\u{2013}\u{2014}]|\s(?:-|and|but|so|because|since|while|although|though|which|that)\s";
    let cut = CUT.get_or_init(|| Regex::new(cut).ok()).as_ref();
    let parts = cut.into_iter().flat_map(|cut| cut.split(sentence));
    parts
        .filter(|part| part.contains(char::is_alphanumeric))
        .collect()
}

/// Whether the doubt is all that a sentence says. One with anything else in it stays as a whole: a
/// doubt too many costs nothing, and the harm may stand in any half.
fn is_only_doubt(sentence: &str) -> bool {
    let parts = parts_of(sentence);
    !parts.is_empty() && parts.into_iter().all(is_unseen)
}

/// Whether a sentence says nothing beside `effect` but when it happens. Another harm in it stays, and
/// the sentence with it.
fn says_no_more(sentence: &str, effect: &str) -> bool {
    const WHEN: &[&str] = &[
        "with", "when", "if", "because", "since", "as", "for", "so", "then",
    ];
    let effect = super::normal(effect);
    let mut parts = parts_of(sentence).into_iter().enumerate();
    parts.all(|(n, part)| {
        let own = super::normal(part);
        let first = own.split(' ').next();
        // Only at the beginning such a word says when: `..., then the invoices can be read` is more.
        let is_when = || n == 0 && first.is_some_and(|word| WHEN.contains(&word));
        own.contains(&effect) || effect.contains(&own) || is_when()
    })
}

/// What an answer takes out of the texts of a finding.
struct Goes<'a> {
    open: Vec<&'a str>,
    effect: Option<&'a str>,
}

impl Goes<'_> {
    fn left(&self, text: &str) -> String {
        let is_out = |sentence: &str| {
            let same = |other: &&str| super::normal(other) == super::normal(sentence);
            let is_all = |effect: &str| says(sentence, effect) && says_no_more(sentence, effect);
            self.open.iter().any(same) || self.effect.is_some_and(is_all)
        };
        let left = sentences(text).into_iter();
        let left = left.filter(|sentence| !is_out(sentence) && !is_only_doubt(sentence));
        left.collect::<Vec<_>>().join(" ")
    }
}

/// Bring the texts of a settled finding up to date. `open` is the doubt in its words, `lowered`
/// whether the effect named in `rating` was disproved. The text as it was, when anything changed.
pub(super) fn settle(
    f: &mut Finding,
    open: &str,
    answer: &Answer,
    lowered: bool,
) -> Option<String> {
    let before = f.detail.clone();
    let rating = answer.rating.as_ref().filter(|_| lowered);
    let goes = Goes {
        open: sentences(open),
        effect: rating.map(|rating| rating.effect.as_str()),
    };
    let plain = without_the_open_state(&f.detail);
    f.detail = plain;
    let (title, explanation) = title_and_explanation(f);
    let new_title = rating
        .filter(|rating| says(title, &rating.effect))
        .and_then(|rating| rating.title.as_deref())
        .map(super::apply::headline);
    let title = new_title.unwrap_or_else(|| title.to_string());
    let explanation = goes.left(explanation);
    f.detail = match title.as_str() {
        "" => explanation,
        title => format!("{title}{HEADLINE_SEP}{explanation}"),
    };
    let mut changed = f.detail != before;
    for key in [FINDER_WHY_CAPTURE, FINDER_BUSINESS_CAPTURE] {
        let Some(had) = f.captures.get(key) else {
            continue;
        };
        let left = goes.left(had);
        if left.is_empty() {
            f.captures.remove(key);
            changed = true;
        } else if sentences(had).join(" ") != left {
            f.captures.insert(key.to_string(), left);
            changed = true;
        }
    }
    changed.then_some(before)
}

/// Everything a finding says about its problem, for a check of what is quoted from it.
pub(super) fn all_of(f: &Finding) -> String {
    let more = [FINDER_WHY_CAPTURE, FINDER_BUSINESS_CAPTURE];
    let more = more.iter().filter_map(|key| f.captures.get(*key));
    let detail = without_the_open_state(&f.detail);
    std::iter::once(&detail)
        .chain(more)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::{is_only_doubt, says_no_more, sentences};

    #[test]
    fn a_text_has_its_sentences() {
        let text = "Read `a. b` first. It is v1.2, e.g. here! Is it?\nLast";
        assert_eq!(
            sentences(text),
            [
                "Read `a. b` first.",
                "It is v1.2, e.g. here!",
                "Is it?",
                "Last"
            ]
        );
    }

    #[test]
    fn a_disproved_effect_takes_no_other_harm_with_it() {
        let effect = "anybody can empty the folder of a customer, and nobody notices";
        for (sentence, goes) in [
            ("Anybody can empty the folder of a customer, and nobody notices.", true),
            ("With two dots in it, anybody can empty the folder of a customer, and nobody notices.", true),
            ("Anybody can empty the folder of a customer, and nobody notices, and the names of all customers are listed.", false),
            ("Anybody can empty the folder of a customer, and nobody notices, then the invoices of everybody can be read.", false),
            ("Anybody can empty the folder of a customer, and nobody notices, with the names of all customers.", false),
            ("The names of all customers are listed and anybody can empty the folder of a customer, and nobody notices.", false),
        ] {
            assert_eq!(says_no_more(sentence, effect), goes, "{sentence}");
        }
    }

    #[test]
    fn a_sentence_goes_only_when_the_doubt_is_all_it_says() {
        let says_more = [
            "Who sends the event is not settled, and anybody can remove the contracts of every customer.",
            "Because the senders are outside this part, anybody can remove every contract.",
            "The senders are not in this part, but the bucket also holds the contracts, and a removed \
             one can't be brought back.",
            "The removal is not visible from the log, so nobody notices that contracts are gone.",
            "The removal is not visible from the log.",
            "Orders that are not settled lose their files.",
            "Anybody can remove the contracts because the senders are outside this part.",
            "The job removes every file (who sends the event is not settled).",
            "The job removes every file: the senders are outside this part.",
            "That a file is gone cannot be seen by the customer.",
            "The route checks nothing.",
        ];
        for sentence in says_more {
            assert!(!is_only_doubt(sentence), "{sentence}");
        }
        for sentence in [
            "Who sends the event is not settled.",
            "The senders of this event are outside this part.",
            "The senders are outside this part, so whether anybody can choose the path is not settled.",
            "Where the number is written is not in this part.",
        ] {
            assert!(is_only_doubt(sentence), "{sentence}");
        }
    }
}
