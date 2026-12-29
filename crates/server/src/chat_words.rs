//! The words of the triage table for the chat assistant: what each word on the row it is asked
//! about means, and the flags on the texts of the row's group.
//!
//! The sentences are the ones the screen shows on hover ([`camerata_api_types::triage_words`]), so
//! the assistant and the screen never explain a word in two ways. Only the words on this one row
//! go along, each once, and at most [`MAX_FLAGS`] flags of the row and as many of its groups: the text rides with every question about
//! the row.

use camerata_api_types::flag_words::flag_words;
use camerata_api_types::review_view::SiteRow;
use camerata_api_types::triage_words::{
    flag_sentence, words_on_row, Word, WordPlace, UNKNOWN_FLAG,
};

/// The most flags listed, of the row itself and of its groups each. Of a group's, the ones that
/// name the row come first.
const MAX_FLAGS: usize = 6;

/// The flags of one group node the row is in, by their stored names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GroupFlags {
    /// The node's name on the screen.
    pub label: String,
    pub flags: Vec<String>,
}

/// The two parts for the focused context of `row`.
pub(crate) fn words_section(row: &SiteRow, groups: &[GroupFlags]) -> String {
    let mut out = String::from(
        "\nWhat the words on this row mean on the review screen (explain them with these \
         sentences):\n",
    );
    let (own_flags, words): (Vec<Word>, Vec<Word>) = words_on_row(row)
        .into_iter()
        .partition(|w| w.place == WordPlace::Flag);
    for w in &words {
        out.push_str(&word_line(w.place, &format!("\"{}\"", w.word), w.sentence));
    }
    out.push_str(&own_flags_lines(&own_flags));
    out.push_str(&flags_section(row, groups));
    out
}

fn word_line(place: WordPlace, words: &str, sentence: &str) -> String {
    format!("  - {} {words}: {sentence}\n", place.title())
}

/// The flags on the row's own texts: at most [`MAX_FLAGS`], and the ones with the same sentence
/// share it. One explanation can leave out a whole list of names.
fn own_flags_lines(flags: &[Word]) -> String {
    let mut by_sentence: Vec<(&str, Vec<String>)> = Vec::new();
    for w in flags.iter().take(MAX_FLAGS) {
        let quoted = format!("\"{}\"", w.word);
        match by_sentence.iter_mut().find(|(s, _)| *s == w.sentence) {
            Some((_, words)) => words.push(quoted),
            None => by_sentence.push((w.sentence, vec![quoted])),
        }
    }
    let mut out: String = by_sentence
        .iter()
        .map(|(sentence, words)| word_line(WordPlace::Flag, &words.join(", "), sentence))
        .collect();
    if flags.len() > MAX_FLAGS {
        out.push_str(&format!(
            "  - and {} more flags on this row\n",
            flags.len() - MAX_FLAGS
        ));
    }
    out
}

fn flags_section(row: &SiteRow, groups: &[GroupFlags]) -> String {
    let mut flags: Vec<(&str, &str)> = groups
        .iter()
        .flat_map(|g| g.flags.iter().map(move |f| (g.label.as_str(), f.as_str())))
        .collect();
    if flags.is_empty() {
        return "Flags on the texts of the row's group: none.\n".to_string();
    }
    let names_the_row = |flag: &str| {
        flag.strip_prefix("summary_omits_member:")
            .is_some_and(|key| key == row.site_key)
    };
    flags.sort_by_key(|(_, flag)| !names_the_row(flag));
    let mut out = String::from("Flags on the texts of the row's group:\n");
    for (label, flag) in flags.iter().take(MAX_FLAGS) {
        let about = if names_the_row(flag) {
            " (this row)"
        } else {
            ""
        };
        out.push_str(&format!(
            "  - {label}: {}{about}. Meaning: {}\n",
            flag_words(flag),
            flag_sentence(flag).unwrap_or(UNKNOWN_FLAG)
        ));
    }
    if flags.len() > MAX_FLAGS {
        out.push_str(&format!("  - and {} more\n", flags.len() - MAX_FLAGS));
    }
    out
}

#[cfg(test)]
mod tests;
