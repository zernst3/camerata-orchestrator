//! The words of a problem one part of the review saw in another part's file and no later step
//! settled (`run::joints`). Its headline says what the problem is, like every other headline; that
//! nobody settled it is said in the text beside it.
//!
//! An inspection saved before this wrote one headline for all of them, "A problem seen outside its
//! part was not settled", so a list of them could not be told apart. [`in_todays_words`] gives such
//! a saved row today's headline when it is read; the saved inspection is never rewritten.

use crate::ai_audit::digest_parse::HEADLINE_SEP;
use crate::onboard::Finding;

/// The snippet of a row whose line could not be read. It was the headline once.
pub(crate) use camerata_api_types::snippet::NO_LINE_SNIPPET;

/// The headline every such row had before.
const SAVED_HEADLINE: &str = NO_LINE_SNIPPET;
/// The end of the text every such row had before.
const SAVED_ENDING: &str = "No later step settled it, so it needs a decision.";

/// What the text beside the headline says about the open state.
const NOT_SETTLED: &str = "It was seen while another part of the code was read and no later step \
                           settled it, so it needs a decision.";

/// The headline of a place a reviewer noted without saying what is wrong there.
const NOTED_ONLY: &str = "A place noted for a closer look, with no reason given";

/// The longest headline, as `finding_headline` shows one.
const MAX_HEADLINE_CHARS: usize = 160;

/// The text of a row whose problem is `what`: the first sentence as the headline, then the rest
/// and that nobody settled it. A headline that had to be cut is followed by the whole of `what`.
pub(crate) fn detail_of(what: &str) -> String {
    let (headline, rest) = split(what);
    match (headline.is_empty(), rest.is_empty()) {
        (true, _) => format!("{NOTED_ONLY}{HEADLINE_SEP}{NOT_SETTLED}"),
        (false, true) => format!("{headline}{HEADLINE_SEP}{NOT_SETTLED}"),
        (false, false) => format!("{headline}{HEADLINE_SEP}{rest} {NOT_SETTLED}"),
    }
}

/// The headline and what is left to say after it, both on one line and with a full stop at the end
/// of what is left, so the next sentence does not run into it.
fn split(what: &str) -> (String, String) {
    let flat = what
        .replace(HEADLINE_SEP, ", ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let headline = first_sentence(&flat);
    let Some(rest) = flat.strip_prefix(headline.as_str()) else {
        // Cut at the limit: the text beside it holds the whole.
        return (headline, ended(&flat));
    };
    let rest = ended(rest.trim());
    let headline = headline.trim_end_matches('.').trim_end().to_string();
    (headline, rest)
}

/// The words written with a full stop that does not end a sentence.
const ABBREVIATIONS: [&str; 7] = ["e.g.", "i.e.", "vs.", "etc.", "cf.", "approx.", "no."];

/// The first sentence of `flat`. A full stop after an abbreviation reads like the end of one
/// ("e.g. `/admin`", "vs. 30 s"), so the headline then goes on to the next.
fn first_sentence(flat: &str) -> String {
    let take = |n| crate::report_export::first_sentences(flat, n, MAX_HEADLINE_CHARS);
    let mut sentences = 1;
    let mut headline = take(sentences);
    while ends_in_an_abbreviation(&headline) {
        sentences += 1;
        let longer = take(sentences);
        if longer == headline {
            break;
        }
        headline = longer;
    }
    headline
}

/// Whether the last word of `text` is one of [`ABBREVIATIONS`], an opening bracket or quote before
/// it aside.
fn ends_in_an_abbreviation(text: &str) -> bool {
    let word = text.rsplit(char::is_whitespace).next().unwrap_or_default();
    let word = word.trim_start_matches(|c: char| !c.is_alphanumeric());
    ABBREVIATIONS.iter().any(|a| word.eq_ignore_ascii_case(a))
}

/// `text` with a full stop, unless it is empty or already ends a sentence.
fn ended(text: &str) -> String {
    if text.is_empty() || text.ends_with(['.', '!', '?', ':', ';']) {
        text.to_string()
    } else {
        format!("{text}.")
    }
}

/// Give a row of an inspection saved before its own headline. Its text is the reviewer's own words
/// with the old ending, or the explanation a later stage wrote; either way its first sentence says
/// what the problem is. The whole of it stays beside the headline: a headline the reviewer wrote
/// takes the headline's place, and the problem must still be said. A row with any other headline is
/// left as it is.
pub(crate) fn in_todays_words(f: &mut Finding) {
    if f.rule_id != "AI-OPEN-QUESTION" {
        return;
    }
    let Some(body) = f
        .detail
        .strip_prefix(SAVED_HEADLINE)
        .and_then(|rest| rest.strip_prefix(HEADLINE_SEP))
    else {
        return;
    };
    let what = body.replace(SAVED_ENDING, "");
    let what = what.trim();
    f.detail = if what.is_empty() || what == SAVED_NOTED_ONLY {
        detail_of("")
    } else {
        let (headline, _) = split(what);
        format!("{headline}{HEADLINE_SEP}{} {NOT_SETTLED}", ended(what))
    };
}

/// `text` still saying that nobody settled the problem, when `before` said it: a stage that writes
/// the explanation anew must not drop it.
pub(crate) fn still_said(before: &str, text: String) -> String {
    if before.contains(NOT_SETTLED) && !text.contains(NOT_SETTLED) {
        format!("{} {NOT_SETTLED}", text.trim_end())
    } else {
        text
    }
}

/// What a row of this kind asks, in the reviewer's words. `None` for every other row and for a
/// place noted without a reason.
pub(crate) fn asked(f: &Finding) -> Option<String> {
    let is_one = f.rule_id == crate::ai_audit::OPEN_QUESTION_RULE && f.detail.contains(NOT_SETTLED);
    if !is_one || f.detail.starts_with(NOTED_ONLY) {
        return None;
    }
    let (headline, rest) = f.detail.split_once(HEADLINE_SEP)?;
    let rest = rest.replace(NOT_SETTLED, "");
    let headline = headline.trim_end_matches(['.', '\u{2026}']);
    // A headline that was cut stands in full in the text.
    let asked = if rest.trim_start().starts_with(headline) {
        rest.trim().to_string()
    } else {
        format!("{} {}", ended(headline), rest.trim())
    };
    Some(asked.trim().to_string())
}

/// The text of a row that was settled after all, without the words that nobody did.
pub(crate) fn without_the_open_state(text: &str) -> String {
    text.replace(NOT_SETTLED, "").trim().to_string()
}

/// What the text said for a place noted without a reason.
const SAVED_NOTED_ONLY: &str = "A reviewer noted this place while reading another part.";

#[cfg(test)]
#[path = "unsettled_tests.rs"]
mod tests;
