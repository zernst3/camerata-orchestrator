//! The text of a finding once its question is settled. It no longer says that something could not be
//! seen, and a sentence that was disproved goes. What stood there is kept in the record.

use super::answers::{Answer, Verdict};
use crate::ai_audit::agent_finder::reply::{FINDER_BUSINESS_CAPTURE, FINDER_WHY_CAPTURE};
use crate::ai_audit::agent_finder::unsettled::without_the_open_state;
use crate::ai_audit::{title_and_explanation, HEADLINE_SEP};
use crate::onboard::Finding;

/// What a sentence about the doubt has in it, in the words the agents of the parts use.
const UNSEEN: &[&str] = &[
    "not settled",
    "could not be seen",
    "cannot be seen",
    "can't be seen",
    "could not see",
    "not visible from",
    "outside this part",
    "outside the part",
    "not in this part",
    "not part of this part",
];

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

fn is_unseen(text: &str) -> bool {
    let lower = text.to_lowercase();
    UNSEEN.iter().any(|words| lower.contains(words))
}

/// What a sentence says beside the doubt: "The job deletes the file, and who sends the event is not
/// settled" keeps its first half. `None` when the doubt is all it says.
fn without_the_doubt(sentence: &str) -> Option<String> {
    if !is_unseen(sentence) {
        return Some(sentence.to_string());
    }
    let joints = [", and ", ", but ", ", so ", "; "];
    let mut cuts = joints.iter().filter_map(|joint| sentence.find(joint));
    let first = cuts.by_ref().min()?;
    let before = &sentence[..first];
    let is_whole = before.split_whitespace().count() >= 4
        && !["if ", "when ", "whether ", "since ", "because ", "as "]
            .iter()
            .any(|word| before.to_lowercase().starts_with(word));
    (is_whole && !is_unseen(before)).then(|| format!("{before}."))
}

/// What an answer takes out of the texts of a finding.
struct Goes<'a> {
    open: Vec<&'a str>,
    outdated: Vec<&'a str>,
    effect: Option<&'a str>,
}

impl Goes<'_> {
    fn left(&self, text: &str) -> String {
        let is_out = |sentence: &str| {
            let same = |other: &&str| super::normal(other) == super::normal(sentence);
            self.open.iter().any(same)
                || self.outdated.iter().any(same)
                || self.effect.is_some_and(|effect| says(sentence, effect))
        };
        let left = sentences(text).into_iter().filter(|s| !is_out(s));
        left.filter_map(without_the_doubt)
            .collect::<Vec<_>>()
            .join(" ")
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
    let is_fault = answer.answer == Verdict::Fault;
    let rating = answer.rating.as_ref().filter(|_| lowered);
    let goes = Goes {
        open: sentences(open),
        // What was no fault after all is kept with what was said about it.
        outdated: if is_fault {
            answer.outdated.iter().map(String::as_str).collect()
        } else {
            Vec::new()
        },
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
    use super::{sentences, without_the_doubt};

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
    fn a_sentence_keeps_what_it_says_beside_the_doubt() {
        let left = |text| without_the_doubt(text).unwrap_or_default();
        assert_eq!(
            left("The job deletes the file it is handed, and who sends the event is not settled."),
            "The job deletes the file it is handed."
        );
        assert_eq!(
            left("The senders are outside this part, so it is open."),
            ""
        );
        assert_eq!(
            left("The route checks nothing."),
            "The route checks nothing."
        );
    }
}
