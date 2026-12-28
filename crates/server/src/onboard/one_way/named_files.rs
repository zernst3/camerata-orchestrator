//! The files that a text names, so that evidence goes with them. The evidence of the AI review is
//! its own words: `a.ts:1-2: mocks the mailer`, a path in backticks or two places in one text.

use crate::onboard::is_admissible_text;

/// Names of JavaScript that end like a file.
const NOT_A_FILE: [&str; 4] = ["process.env", "import.meta.env", "Node.js", "Next.js"];

/// Whether every file that `text` names is one that `is_there` knows. A name of a file that cannot
/// be told from another word counts as one: a place that shows nothing is worse than none.
pub(super) fn all_are_there(text: &str, is_there: impl Fn(&str) -> bool) -> bool {
    let is_between = |c: char| {
        c.is_whitespace()
            || "`\"'<>|=,;*\u{2013}\u{2014}".contains(c)
            || "\u{2018}\u{2019}\u{201a}\u{201c}\u{201d}\u{201e}".contains(c)
    };
    text.split(is_between)
        .all(|word| word_is_there(word, &is_there))
}

fn word_is_there(word: &str, is_there: &impl Fn(&str) -> bool) -> bool {
    let mut parts = word.split(':').peekable();
    while let Some(part) = parts.next() {
        let has_line = parts
            .peek()
            .is_some_and(|next| next.starts_with(|c: char| c.is_ascii_digit()));
        // A folder can have brackets in its name (`app/(shop)/[id]/page.tsx`).
        if is_there(plain(part)) {
            continue;
        }
        if names_a_file(plain(part), has_line) {
            return false;
        }
        let mut rest = part;
        while let Some(end) = rest.find(['(', ')', '[', ']', '#']) {
            let (name, after) = (plain(&rest[..end]), &rest[end + 1..]);
            let is_call = rest[end..].starts_with('(')
                && !name.contains('/')
                && !after.starts_with(|c: char| c.is_ascii_digit());
            if !is_call && !is_there(name) && names_a_file(name, false) {
                return false;
            }
            rest = after;
        }
        if rest.len() < part.len() && !is_there(plain(rest)) && names_a_file(plain(rest), has_line)
        {
            return false;
        }
    }
    true
}

/// `word` without what stands around a path in a sentence.
fn plain(word: &str) -> &str {
    let word = word.trim_start_matches(['(', '[', '{']);
    let word = word.trim_end_matches(['.', '!', '?', ')', ']', '}', '\u{2026}']);
    word.trim_start_matches("./")
}

fn names_a_file(word: &str, has_line: bool) -> bool {
    if NOT_A_FILE.contains(&word) || !word.contains(|c: char| c.is_alphanumeric()) {
        return false;
    }
    let is_path = word.contains('/');
    let name = word.rsplit('/').next().unwrap_or(word);
    if !is_path && !name.contains('.') {
        // "The license" is a word, `LICENSE` and `credentials:3` are files.
        return is_admissible_text(name) && (has_line || name.contains(char::is_uppercase));
    }
    let has_ending = name.rsplit_once('.').is_some_and(|(_, ending)| {
        ending.starts_with(|c: char| c.is_ascii_alphabetic())
            && ending.chars().all(|c| c.is_ascii_alphanumeric())
    });
    is_admissible_text(word) || (has_ending && (is_path || has_line)) || (is_path && has_line)
}

#[cfg(test)]
#[path = "named_files_tests.rs"]
mod tests;
