//! Where a quote stands in its file.
//!
//! A quote is compared as the evidence check compares it: every run of whitespace is one space,
//! and the file is read as it is and as it is masked. Three forms are tried in this order:
//!
//! 1. the quote on one line, letter for letter;
//! 2. the whole quote, over as many lines as it takes;
//! 3. a quote with parts left out: a line that holds only `...` or `…` stands for code the
//!    reviewer skipped. Dots on a line with anything else are code, and a file that really has a
//!    line of dots (the body of a Python stub) is matched by the second form.
//!
//! Of several places the one nearest to the cited line wins.

use std::ops::Range;

use super::{normalise, IndexedFile, EVIDENCE_WINDOW_LINES};
use crate::ai_audit::MIN_CONTAINED_SNIPPET;

/// How many lines a quote with left-out parts may cover, from its first line to its last. It
/// holds a function of the usual length together with the lines that belong to it (the grant below
/// a SQL function). Parts further apart are not evidence of one piece of code.
pub(crate) const MAX_LINES_WITH_GAPS: usize = 60;

/// How many letters and digits a quote or a part of one has to hold before it is looked for in
/// the whole file, beside [`MIN_CONTAINED_SNIPPET`] characters. Brackets and semicolons alone
/// stand everywhere.
const MIN_LETTERS: usize = 8;

/// The shortest quote the search on one line takes, in bytes.
const MIN_ONE_LINE: usize = 4;

/// The lines a quote stands on, 1-based and both included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct QuotePlace {
    pub(crate) start: usize,
    pub(crate) end: usize,
    /// It was found letter for letter on one line.
    pub(crate) on_one_line: bool,
}

/// A text with every run of whitespace as one space, and the byte where each line starts in it.
pub(super) struct FlatText {
    pub(super) text: String,
    starts: Vec<usize>,
}

impl FlatText {
    pub(super) fn of(text: &str) -> Self {
        #[cfg(test)]
        READ.with(|n| n.set(n.get() + 1));
        let mut flat = String::with_capacity(text.len());
        let mut starts = Vec::new();
        for line in text.split('\n') {
            // A line without a word starts where the next word will.
            starts.push(if flat.is_empty() { 0 } else { flat.len() + 1 });
            for word in line.split_whitespace() {
                if !flat.is_empty() {
                    flat.push(' ');
                }
                flat.push_str(word);
            }
        }
        Self { text: flat, starts }
    }

    /// The 1-based line of the word at byte `at`.
    fn line_at(&self, at: usize) -> usize {
        self.starts.partition_point(|start| *start <= at)
    }

    /// The byte where the 1-based `line` starts, or the end of the text for a line after it.
    fn start_of(&self, line: usize) -> usize {
        let start = self.starts.get(line.saturating_sub(1)).copied();
        start.unwrap_or(usize::MAX).min(self.text.len())
    }

    /// The bytes where `part` starts, in order, for each place of it `within` these bytes.
    fn occurrences(&self, part: &str, within: Range<usize>, whole_words: bool) -> Vec<usize> {
        let step = part.chars().next().map_or(1, char::len_utf8);
        let mut out = Vec::new();
        let mut from = within.start;
        while let Some(found) = self.text.get(from..within.end).and_then(|t| t.find(part)) {
            let at = from + found;
            if !whole_words || self.is_between_words(at, at + part.len()) {
                out.push(at);
            }
            from = at + step;
        }
        out
    }

    /// Whether the text from `start` to `end` cuts no word at either side.
    fn is_between_words(&self, start: usize, end: usize) -> bool {
        let of_a_word = |c: char| c.is_alphanumeric() || c == '_';
        let cuts = |at: usize| {
            self.text[..at].ends_with(of_a_word) && self.text[at..].starts_with(of_a_word)
        };
        !cuts(start) && !cuts(end)
    }

    /// Every place where the whole of `quote` stands. A quote may cover a few more lines of the
    /// file than it has itself, as many as the check near a line reads.
    fn places_of_whole(&self, quote: &str, quote_lines: usize) -> Vec<QuotePlace> {
        self.occurrences(quote, 0..self.text.len(), false)
            .into_iter()
            .map(|at| self.place(at, at + quote.len()))
            .filter(|p| p.end - p.start < quote_lines + EVIDENCE_WINDOW_LINES)
            .collect()
    }

    /// Every place `within` these bytes where all `parts` stand in their order within
    /// [`MAX_LINES_WITH_GAPS`] lines, one for each place of the first part. One pass over the
    /// places of each part. The first part is looked for last and only where the second one is
    /// near: the head of a quote is often a line that the file repeats.
    fn places_of_parts(&self, parts: &[String], within: Range<usize>) -> Vec<QuotePlace> {
        let [first, rest @ ..] = parts else {
            return Vec::new();
        };
        let mut head = within.clone();
        let mut places_of_rest: Vec<(usize, Vec<usize>)> = Vec::with_capacity(rest.len());
        for part in rest {
            let places = self.occurrences(part, within.clone(), true);
            let (Some(earliest), Some(latest)) = (places.first(), places.last()) else {
                return Vec::new();
            };
            if places_of_rest.is_empty() {
                let line = self.line_at(*earliest).saturating_sub(MAX_LINES_WITH_GAPS);
                head = within.start.max(self.start_of(line))..*latest;
            }
            places_of_rest.push((part.len(), places));
        }
        let mut next = vec![0; rest.len()];
        let mut found: Vec<(usize, usize)> = Vec::new();
        'starts: for start in self.occurrences(first, head, true) {
            let mut end = start + first.len();
            for ((len, places), next) in places_of_rest.iter().zip(&mut next) {
                while places.get(*next).is_some_and(|at| *at < end) {
                    *next += 1;
                }
                let Some(at) = places.get(*next) else {
                    break 'starts;
                };
                end = at + len;
            }
            found.push((start, end));
        }
        found
            .into_iter()
            .map(|(start, end)| self.place(start, end))
            .filter(|p| p.end - p.start < MAX_LINES_WITH_GAPS)
            .collect()
    }

    fn place(&self, start: usize, end: usize) -> QuotePlace {
        QuotePlace {
            start: self.line_at(start),
            end: self.line_at(end - 1),
            on_one_line: false,
        }
    }
}

/// Whether `text`, normalised, says enough to be looked for in a whole file.
fn is_telling(text: &str) -> bool {
    text.chars().count() >= MIN_CONTAINED_SNIPPET
        && text.chars().filter(|c| c.is_alphanumeric()).count() >= MIN_LETTERS
}

/// The parts of a quote that leaves something out, normalised. `None` when no line of it is a gap
/// or a part says too little, so it would match in any file.
fn parts_of(quote: &str) -> Option<Vec<String>> {
    let is_gap = |line: &&str| matches!(line.trim(), "..." | "\u{2026}");
    if !quote.lines().any(|line| is_gap(&line)) {
        return None;
    }
    let lines: Vec<&str> = quote.lines().collect();
    let parts: Vec<String> = lines
        .split(|line| is_gap(line))
        .map(|part| normalise(&part.join("\n")))
        .filter(|part| !part.is_empty())
        .collect();
    (!parts.is_empty() && parts.iter().all(|part| is_telling(part))).then_some(parts)
}

/// Where `snippet` stands in `file`, nearest to the 1-based `line`; `None` when it is nowhere or
/// says too little to be looked for.
pub(crate) fn locate(file: &IndexedFile<'_>, snippet: &str, line: usize) -> Option<QuotePlace> {
    let quote = snippet.trim();
    if quote.len() < MIN_ONE_LINE {
        return None;
    }
    if let Some(at) = on_one_line(file, quote, line) {
        return Some(QuotePlace {
            start: at,
            end: at,
            on_one_line: true,
        });
    }
    let whole = normalise(quote);
    let quote_lines = quote.lines().count();
    if is_telling(&whole) {
        let mut texts = file.flat_texts();
        let found = texts.find_map(|text| nearest(text.places_of_whole(&whole, quote_lines), line));
        if found.is_some() {
            return found;
        }
    }
    let parts = parts_of(quote)?;
    let mut texts = file.flat_texts();
    texts.find_map(|text| nearest(text.places_of_parts(&parts, 0..text.text.len()), line))
}

/// Whether `snippet` leaves parts out and starts within [`EVIDENCE_WINDOW_LINES`] lines of `line`.
pub(super) fn parts_near_line(file: &IndexedFile<'_>, snippet: &str, line: usize) -> bool {
    let Some(parts) = parts_of(snippet) else {
        return false;
    };
    let first = line.saturating_sub(EVIDENCE_WINDOW_LINES).max(1);
    let last = line.saturating_add(EVIDENCE_WINDOW_LINES);
    file.flat_texts().any(|text| {
        let within = text.start_of(first)..text.start_of(last.saturating_add(MAX_LINES_WITH_GAPS));
        let places = text.places_of_parts(&parts, within);
        places.iter().any(|p| (first..=last).contains(&p.start))
    })
}

/// The line nearest to `line` that holds `quote` letter for letter; the earlier one of two.
fn on_one_line(file: &IndexedFile<'_>, quote: &str, line: usize) -> Option<usize> {
    if quote.contains('\n') || !file.text.contains(quote) {
        return None;
    }
    let lines = file.line_count();
    let holds = |at: usize| (1..=lines).contains(&at) && file.lines(at - 1, at).contains(quote);
    let nearest_first = line.saturating_sub(lines)..=line.max(lines);
    nearest_first
        .flat_map(|away| [line.saturating_sub(away), line.saturating_add(away)])
        .find(|at| holds(*at))
}

/// The place nearest to `line`, counted from the lines it covers: a line inside a quoted block is
/// not nearer to a copy that starts below. Then the one that starts nearest, then the earlier one.
fn nearest(places: Vec<QuotePlace>, line: usize) -> Option<QuotePlace> {
    places.into_iter().min_by_key(|p| {
        let away = p.start.saturating_sub(line) + line.saturating_sub(p.end);
        (away, p.start.abs_diff(line))
    })
}

#[cfg(test)]
thread_local! {
    static READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Start counting on this thread how often a text was read for the search.
#[cfg(test)]
pub(super) fn reset_read_count() {
    READ.with(|n| n.set(0));
}

#[cfg(test)]
pub(super) fn read_count() -> usize {
    READ.with(std::cell::Cell::get)
}
