//! What stands at one place of a text, and where its parts end.

use std::ops::Range;

use super::*;

impl<'t> Reader<'t> {
    pub(super) fn at(&self, i: usize) -> Option<&'t Spanned> {
        self.all.get(i)
    }

    pub(super) fn word(&self, i: usize) -> Option<&'t str> {
        match &self.at(i)?.token {
            Token::Word(word) => Some(word),
            _ => None,
        }
    }

    pub(super) fn is(&self, i: usize, words: &[&str]) -> bool {
        self.word(i).is_some_and(|word| words.contains(&word))
    }

    pub(super) fn is_sign(&self, i: usize, sign: char) -> bool {
        self.at(i).is_some_and(|s| s.token == Token::Sign(sign))
    }

    /// Whether the two signs stand without a space between them.
    pub(super) fn is_cast(&self, i: usize) -> bool {
        self.is_sign(i, ':') && self.is_sign(i + 1, ':')
    }

    /// A name that may be the one of a table or a column.
    pub(super) fn name(&self, i: usize) -> Option<&'t str> {
        match &self.at(i)?.token {
            Token::Quoted(name) => Some(name),
            Token::Word(name) => {
                let starts = name.starts_with(|c: char| c.is_alphabetic() || c == '_');
                (starts && !WORDS.contains(&name.as_str())).then_some(name)
            }
            _ => None,
        }
    }

    /// Any word or name, as one stands behind `as`.
    pub(super) fn any_name(&self, i: usize) -> Option<&'t str> {
        match &self.at(i)?.token {
            Token::Quoted(name) | Token::Word(name) => Some(name),
            _ => None,
        }
    }

    pub(super) fn is_hole(&self, i: usize) -> bool {
        self.any_name(i).is_some_and(|name| name.contains(HOLE))
    }

    /// Where the bracket that opens at `open` closes, or `end`.
    pub(super) fn close(&self, open: usize, end: usize) -> usize {
        let mut depth = 0usize;
        for i in open..end {
            match self.all[i].token {
                Token::Sign('(' | '[') => depth += 1,
                Token::Sign(')' | ']') => depth = depth.saturating_sub(1),
                _ => {}
            }
            if depth == 0 {
                return i;
            }
        }
        end
    }

    /// The next place in no bracket for which `is_it` holds.
    pub(super) fn next(&self, range: Range<usize>, is_it: impl Fn(usize) -> bool) -> Option<usize> {
        let mut i = range.start;
        while i < range.end {
            if is_it(i) {
                return Some(i);
            }
            i = match self.is_sign(i, '(') || self.is_sign(i, '[') {
                true => self.close(i, range.end) + 1,
                false => i + 1,
            };
        }
        None
    }

    /// The parts between commas that stand in no bracket.
    pub(super) fn listed(&self, range: Range<usize>) -> Vec<Range<usize>> {
        let mut parts = Vec::new();
        let mut from = range.start;
        while from < range.end {
            let end = self.next(from..range.end, |i| self.is_sign(i, ','));
            let end = end.unwrap_or(range.end);
            if end > from {
                parts.push(from..end);
            }
            from = end + 1;
        }
        parts
    }

    /// Whether a query begins at `i`, perhaps in more brackets.
    pub(super) fn is_query(&self, mut i: usize) -> bool {
        while self.is_sign(i, '(') {
            i += 1;
        }
        self.is(i, &["select", "with", "values"])
    }

    pub(super) fn before(&self, i: usize, words: &[&str]) -> bool {
        i.checked_sub(1)
            .is_some_and(|before| self.is(before, words))
    }

    /// Where the type that begins at `i` ends: `numeric(10, 2)`, `timestamp with time zone`.
    pub(super) fn type_end(&self, i: usize, end: usize) -> usize {
        let mut at = i + 1;
        while self.is_sign(at, '.') {
            at += 2;
        }
        while at < end && self.is(at, OF_A_TYPE) {
            at += 1;
        }
        while at < end && (self.is_sign(at, '(') || self.is_sign(at, '[')) {
            at = self.close(at, end) + 1;
        }
        while at < end && self.is(at, OF_A_TYPE) {
            at += 1;
        }
        at.min(end)
    }
}
