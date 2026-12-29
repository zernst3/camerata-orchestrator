//! The check a row has already, read back from the paragraph it has in the Detail.
//!
//! The paragraph is [`CheckQuestion::paragraph`]. It joins the texts to one line, so where the
//! question ends and the way to check begins is told by the ready texts or by the last sentence.
//! What was read has to give the same paragraph again; otherwise nothing is read, and the form
//! opens with its proposal.

use camerata_api_types::checks::{
    until_checked, CheckAnswer, CheckQuestion, CheckResult, CHECK_FIRST,
};

use super::ReadyQuestion;

/// The check in `detail` and the severity that counts until it is made.
pub(super) fn standing_check(detail: &str) -> Option<(CheckQuestion, CheckResult)> {
    detail
        .split("\n\n")
        .map(str::trim)
        .filter(|part| part.starts_with(CHECK_FIRST))
        .find_map(read)
}

fn read(paragraph: &str) -> Option<(CheckQuestion, CheckResult)> {
    let (until, body) = CheckResult::ALL
        .into_iter()
        .filter(|r| r.severity().is_some())
        .find_map(|r| Some((r, paragraph.strip_suffix(&until_checked(r.word()))?)))?;
    let body = body.strip_prefix(CHECK_FIRST)?.trim();
    let (question, answers) = split_answers(body)?;
    let (what, how) = split_question(question)?;
    let check = CheckQuestion { what, how, answers };
    (check.paragraph(until.word()) == paragraph).then_some((check, until))
}

/// One answer read at the start of `text`: its words, its result and what stands after it.
fn answer_at(text: &str) -> Option<(&str, CheckResult, &str)> {
    let text = text.strip_prefix("If ")?;
    let (at, result) = CheckResult::ALL
        .into_iter()
        .filter_map(|r| Some((text.find(&format!(": {}.", r.word()))?, r)))
        .min_by_key(|(at, _)| *at)?;
    let after = &text[at + 2 + result.word().len() + 1..];
    (after.is_empty() || after.starts_with(' ')).then_some((&text[..at], result, after))
}

/// Where a sentence of `text` can begin.
fn sentence_starts(text: &str) -> impl Iterator<Item = usize> + '_ {
    let after_a_stop = |(at, _): (usize, &str)| {
        let before = text[..at].chars().next_back()?;
        matches!(before, '.' | '?' | '!' | ':').then_some(at + 1)
    };
    std::iter::once(0).chain(text.match_indices(' ').filter_map(after_a_stop))
}

/// The question with the way to check it, and the answers that follow.
fn split_answers(body: &str) -> Option<(&str, Vec<CheckAnswer>)> {
    let first = sentence_starts(body).find(|at| answer_at(&body[*at..]).is_some())?;
    let mut answers = Vec::new();
    let mut rest = &body[first..];
    while let Some((words, result, after)) = answer_at(rest) {
        let after = after.trim_start();
        // What is said after an answer goes up to the next one.
        let next = sentence_starts(after)
            .find(|at| answer_at(&after[*at..]).is_some())
            .unwrap_or(after.len());
        let more = after[..next].trim();
        let words = large_first(words);
        answers.push(CheckAnswer {
            text: match more.is_empty() {
                true => words,
                false => format!("{words}. {more}"),
            },
            result,
        });
        rest = &after[next..];
    }
    Some((body[..first].trim(), answers))
}

fn large_first(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

fn split_question(text: &str) -> Option<(String, String)> {
    let ready = ReadyQuestion::ALL
        .into_iter()
        .find_map(|q| Some(text.strip_suffix(q.how())?.trim().len()));
    let at = ready
        .filter(|at| *at > 0)
        .or_else(|| sentence_starts(text).filter(|at| *at > 0).last())?;
    Some((text[..at].trim().to_string(), text[at..].trim().to_string()))
}
