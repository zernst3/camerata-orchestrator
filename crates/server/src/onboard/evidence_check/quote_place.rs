//! Where a quote stands in its file.
//!
//! A quote is compared as the evidence check compares it: every run of whitespace is one space,
//! and the file is read as it is and as it is masked. Four forms are tried in this order:
//!
//! 1. the quote on one line, letter for letter;
//! 2. the whole quote, over as many lines as it takes;
//! 3. a quote with parts left out: a line that holds only `...` or `…` stands for code the
//!    reviewer skipped. A file that really has a line of dots (the body of a Python stub) is
//!    matched by the second form;
//! 4. a quote shortened inside a line, or with the dots in a comment of their own. Dots right in
//!    front of a word or a bracket are code (`...args`), and dots that are in the file are matched
//!    by the first two forms. Such a quote has to stand close to the cited line.
//!
//! The parts of the last two forms have to belong to one statement ([`super::one_statement`]). Of
//! several places the one nearest to the cited line wins.

use std::ops::Range;

use super::one_statement::{is_one_statement, Line, Role};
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

/// A text with every run of whitespace as one space, the byte where each line starts in it, and
/// how far the line was indented.
pub(super) struct FlatText {
    text: String,
    starts: Vec<usize>,
    indents: Vec<usize>,
}

impl FlatText {
    pub(super) fn of(text: &str) -> Self {
        #[cfg(test)]
        READ.with(|n| n.set(n.get() + 1));
        let mut flat = String::with_capacity(text.len());
        let mut starts = Vec::new();
        let mut indents = Vec::new();
        for line in text.split('\n') {
            indents.push(line.len() - line.trim_start().len());
            // A line without a word starts where the next word will.
            starts.push(if flat.is_empty() { 0 } else { flat.len() + 1 });
            for word in line.split_whitespace() {
                if !flat.is_empty() {
                    flat.push(' ');
                }
                flat.push_str(word);
            }
        }
        Self {
            text: flat,
            starts,
            indents,
        }
    }

    /// The 1-based line of the word at byte `at`.
    fn line_at(&self, at: usize) -> usize {
        self.starts.partition_point(|start| *start <= at)
    }

    /// The bytes of all of it.
    fn all(&self) -> Range<usize> {
        0..self.text.len()
    }

    /// The byte where the 1-based `line` starts, or the end of the text for a line after it.
    fn start_of(&self, line: usize) -> usize {
        let start = self.starts.get(line.saturating_sub(1)).copied();
        start.unwrap_or(usize::MAX).min(self.text.len())
    }

    /// The words of the 1-based `line`; empty for a blank one.
    fn words_of(&self, line: usize) -> &str {
        let after = self.starts.get(line).map_or(self.text.len(), |next| {
            next.saturating_sub(1).min(self.text.len())
        });
        let start = self.start_of(line);
        self.text.get(start..after).unwrap_or_default()
    }

    /// Whether the parts of a quote, given by their bytes, belong to one statement.
    fn are_of_one_statement(&self, parts: &[Range<usize>]) -> bool {
        // On one line there is no indentation to go by, only the sign that something ended.
        let ends_on_a_line = parts.windows(2).any(|two| {
            self.line_at(two[0].end - 1) == self.line_at(two[1].start)
                && ends_in_gap(
                    &self.text[two[0].clone()],
                    &self.text[two[0].end..two[1].start],
                )
        });
        let [first, .., last] = parts else {
            return true;
        };
        let role = |line: usize| {
            let start = parts.windows(2).find(|two| {
                self.line_at(two[1].start) == line && self.line_at(two[0].end - 1) < line
            });
            if let Some(two) = start {
                let whole_line = two[1].start == self.start_of(line);
                return Role::PartStarts { whole_line };
            }
            let quoted = parts
                .iter()
                .any(|p| (self.line_at(p.start)..=self.line_at(p.end - 1)).contains(&line));
            if quoted {
                Role::Quoted
            } else {
                Role::LeftOut
            }
        };
        let lines = (self.line_at(first.start)..=self.line_at(last.start))
            .filter(|line| !self.words_of(*line).is_empty())
            .map(|line| Line {
                text: self.words_of(line),
                indent: self.indents[line - 1],
                role: role(line),
            });
        !ends_on_a_line && is_one_statement(lines)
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

    /// Every place `within` these bytes where the whole of `quote` stands. A quote may cover a few
    /// more lines of the file than it has itself, as many as the check near a line reads.
    fn places_of_whole(
        &self,
        quote: &str,
        quote_lines: usize,
        within: Range<usize>,
    ) -> Vec<QuotePlace> {
        self.occurrences(quote, within, false)
            .into_iter()
            .map(|at| self.place(at, at + quote.len()))
            .filter(|p| p.end - p.start < quote_lines + EVIDENCE_WINDOW_LINES)
            .collect()
    }

    /// Every place `within` these bytes where all `parts` stand in their order, in one statement
    /// and within [`MAX_LINES_WITH_GAPS`] lines, one for each place of the first part. One pass over
    /// the places of each part. The first part is looked for last and only where the second one is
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
        let mut found: Vec<QuotePlace> = Vec::new();
        'starts: for start in self.occurrences(first, head, true) {
            let mut end = start + first.len();
            let mut bytes: Vec<_> = std::iter::once(start..end).collect();
            for ((len, places), next) in places_of_rest.iter().zip(&mut next) {
                while places.get(*next).is_some_and(|at| *at < end) {
                    *next += 1;
                }
                let Some(at) = places.get(*next) else {
                    break 'starts;
                };
                end = at + len;
                bytes.push(*at..end);
            }
            let place = self.place(start, end);
            if place.end - place.start < MAX_LINES_WITH_GAPS && self.are_of_one_statement(&bytes) {
                found.push(place);
            }
        }
        found
    }

    fn place(&self, start: usize, end: usize) -> QuotePlace {
        QuotePlace {
            start: self.line_at(start),
            end: self.line_at(end - 1),
            on_one_line: false,
        }
    }
}

/// Whether what the quoted `part` is in ends inside the `gap` after it on the same line: at a
/// semicolon, or at a brace that closes something the part opened, or a block after a part that
/// left nothing open. The brace of a field inside an open call ends nothing.
fn ends_in_gap(part: &str, gap: &str) -> bool {
    let step = |c: char| match c {
        '(' | '[' | '{' => 1_i32,
        ')' | ']' | '}' => -1,
        _ => 0,
    };
    let quoted = part.chars().fold(0, |open, c| (open + step(c)).max(0));
    let mut open = quoted;
    gap.chars().any(|c| {
        open += step(c);
        c == ';' || (c == '}' && (quoted == 0 || open < quoted))
    })
}

/// Whether `text`, normalised, says enough to be looked for in a whole file.
fn is_telling(text: &str) -> bool {
    text.chars().count() >= MIN_CONTAINED_SNIPPET
        && text.chars().filter(|c| c.is_alphanumeric()).count() >= MIN_LETTERS
}

/// The parts of a quote that leaves whole lines out, normalised. `None` when no line of it is a gap
/// or a part says too little, so it would match in any file.
fn parts_of(quote: &str) -> Option<Vec<String>> {
    let is_gap = |line: &&str| matches!(line.trim(), "..." | "\u{2026}");
    if !quote.lines().any(|line| is_gap(&line)) {
        return None;
    }
    let lines: Vec<&str> = quote.lines().collect();
    telling_parts(lines.split(|line| is_gap(line)).map(|part| part.join("\n")))
}

/// The parts of a quote that was shortened inside a line, normalised. `None` when it has no such
/// gap or a part says too little.
fn parts_of_shortened(quote: &str) -> Option<Vec<String>> {
    let mut parts = vec![String::new()];
    for line in quote.lines() {
        if is_comment_of_dots(line) {
            parts.push(String::new());
            continue;
        }
        let mut rest = line;
        while let Some((before, after)) = split_at_gap(rest) {
            parts.last_mut()?.push_str(before);
            parts.push(String::new());
            rest = after;
        }
        let part = parts.last_mut()?;
        part.push_str(rest);
        part.push('\n');
    }
    if parts.len() < 2 {
        return None;
    }
    telling_parts(parts.into_iter())
}

/// `parts` normalised, without the empty ones. `None` when nothing is left or one says too little.
fn telling_parts(parts: impl Iterator<Item = String>) -> Option<Vec<String>> {
    let parts: Vec<String> = parts
        .map(|part| normalise(&part))
        .filter(|part| !part.is_empty())
        .collect();
    (!parts.is_empty() && parts.iter().all(|part| is_telling(part))).then_some(parts)
}

/// The text before and after the first ellipsis of `line` that leaves something out. Three dots
/// right in front of a word or an opening bracket belong to the code (`...args`, `...[a, b]`).
fn split_at_gap(line: &str) -> Option<(&str, &str)> {
    let mut from = 0;
    loop {
        let (at, sign) = [("...", 3), ("\u{2026}", '\u{2026}'.len_utf8())]
            .into_iter()
            .filter_map(|(sign, len)| line[from..].find(sign).map(|at| (from + at, len)))
            .min()?;
        let after = line[at + sign..].trim_start_matches(['.', '\u{2026}']);
        let is_code = line[at..].starts_with('.')
            && after.starts_with(|c: char| c.is_alphanumeric() || "_$([{\"'`".contains(c));
        if !is_code {
            return Some((&line[..at], after));
        }
        from = line.len() - after.len();
    }
}

/// Whether `line` is a comment that holds nothing but an ellipsis, such as `// ...`.
fn is_comment_of_dots(line: &str) -> bool {
    let signs = |c: char| c.is_whitespace() || "/*#-<>!{}".contains(c);
    matches!(line.trim_matches(signs), "..." | "\u{2026}")
}

/// Whether the place is close to the 1-based `line`: it covers the line, or it starts within
/// [`EVIDENCE_WINDOW_LINES`] lines of it.
fn is_close(place: &QuotePlace, line: usize) -> bool {
    place.start <= line.saturating_add(EVIDENCE_WINDOW_LINES)
        && line <= place.end.max(place.start + EVIDENCE_WINDOW_LINES)
}

/// Where `snippet` stands in `file`, nearest to the 1-based lines `named`, first and last; `None`
/// when it is nowhere or says too little to be looked for.
pub(crate) fn locate(
    file: &IndexedFile<'_>,
    snippet: &str,
    named: (usize, usize),
) -> Option<QuotePlace> {
    let quote = snippet.trim();
    if quote.len() < MIN_ONE_LINE {
        return None;
    }
    if let Some(at) = on_one_line(file, quote, named) {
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
        let found = texts.find_map(|text| {
            let places = text.places_of_whole(&whole, quote_lines, text.all());
            nearest(places, named)
        });
        if found.is_some() {
            return found;
        }
    }
    if let Some(parts) = parts_of(quote) {
        let mut texts = file.flat_texts();
        let found = texts.find_map(|text| nearest(text.places_of_parts(&parts, text.all()), named));
        if found.is_some() {
            return found;
        }
    }
    let parts = parts_of_shortened(quote)?;
    let mut texts = file.flat_texts();
    texts.find_map(|text| {
        let mut places = text.places_of_parts(&parts, text.all());
        places.retain(|p| is_close(p, named.0) || is_close(p, named.1));
        nearest(places, named)
    })
}

/// Whether `line` is one of the lines that `snippet` covers where it stands in `file`, or is within
/// [`EVIDENCE_WINDOW_LINES`] lines of the first of them.
pub(super) fn covers_line(file: &IndexedFile<'_>, snippet: &str, line: usize) -> bool {
    let quote = snippet.trim();
    let near = |places: Vec<QuotePlace>| places.iter().any(|p| is_close(p, line));
    // Every place of a quote of so many lines that can be near is in this much of the file.
    let around = |text: &FlatText, lines: usize| {
        let reach = lines + EVIDENCE_WINDOW_LINES;
        let first = line.saturating_sub(reach);
        let after = line.saturating_add(reach + EVIDENCE_WINDOW_LINES);
        text.start_of(first)..text.start_of(after)
    };
    let whole = normalise(quote);
    let lines = quote.lines().count();
    if is_telling(&whole)
        && file
            .flat_texts()
            .any(|text| near(text.places_of_whole(&whole, lines, around(text, lines))))
    {
        return true;
    }
    [parts_of(quote), parts_of_shortened(quote)]
        .into_iter()
        .flatten()
        .any(|parts| {
            file.flat_texts()
                .any(|text| near(text.places_of_parts(&parts, around(text, MAX_LINES_WITH_GAPS))))
        })
}

/// The line that holds `quote` letter for letter: one within [`EVIDENCE_WINDOW_LINES`] lines of the
/// first `named` one, the next of the named ones, or else the nearest; the earlier one of two.
fn on_one_line(file: &IndexedFile<'_>, quote: &str, (line, last): (usize, usize)) -> Option<usize> {
    if quote.contains('\n') || !file.text.contains(quote) {
        return None;
    }
    let lines = file.line_count();
    let holds = |at: usize| (1..=lines).contains(&at) && file.lines(at - 1, at).contains(quote);
    let at = |away: usize| [line.saturating_sub(away), line.saturating_add(away)];
    let nearest_first = line.saturating_sub(lines)..=line.max(lines);
    (0..=EVIDENCE_WINDOW_LINES)
        .flat_map(at)
        .chain(line..=last.min(lines))
        .chain(nearest_first.flat_map(at))
        .find(|at| holds(*at))
}

/// The place nearest to the named lines, counted from the lines it covers; up to
/// [`EVIDENCE_WINDOW_LINES`] lines above them are as good as inside. Of several inside them the one nearest to the first named line, counted the same way: a line inside a quoted block is
/// not nearer to a copy that starts below. Then the one that starts nearest, then the earlier one.
fn nearest(places: Vec<QuotePlace>, (line, last): (usize, usize)) -> Option<QuotePlace> {
    places.into_iter().min_by_key(|p| {
        let below = |line: usize| p.start.saturating_sub(line);
        let above = line.saturating_sub(p.end);
        (
            below(last) + above.saturating_sub(EVIDENCE_WINDOW_LINES),
            below(line) + above,
            p.start.abs_diff(line),
        )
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
