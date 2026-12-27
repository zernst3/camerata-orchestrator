//! A channel or a name as text with wildcards and holes.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Piece {
    Text(String),
    /// A wildcard for one word: everything up to the next `.` or `/`.
    Word,
    /// A wildcard for anything, also nothing.
    Any,
    /// A part that is put together while the app runs.
    Open,
}

/// How sure it is that two patterns name the same thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fit {
    No,
    /// They do when a part that is put together at run time holds the right text.
    Perhaps,
    Yes,
}

/// Never empty text beside text, and never two pieces for one.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pattern(Vec<Piece>);

/// Names longer than this are not compared letter by letter.
const MAX_LETTERS: usize = 300;

/// One step of a pattern: a letter, or a set of letters that may be taken again.
#[derive(Clone, Copy)]
enum Step {
    Letter(char),
    /// One letter of a word, then more of them.
    WordStart,
    MoreOfWord,
    Anything,
}

fn in_word(letter: char) -> bool {
    !matches!(letter, '.' | '/')
}

impl Step {
    fn may_be_nothing(self) -> bool {
        matches!(self, Step::MoreOfWord | Step::Anything)
    }

    fn shares_a_letter(self, other: Step) -> bool {
        match (self, other) {
            (Step::Letter(a), Step::Letter(b)) => a == b,
            (Step::Letter(a), Step::WordStart | Step::MoreOfWord)
            | (Step::WordStart | Step::MoreOfWord, Step::Letter(a)) => in_word(a),
            _ => true,
        }
    }
}

impl Pattern {
    pub fn new(pieces: impl IntoIterator<Item = Piece>) -> Self {
        let mut all: Vec<Piece> = Vec::new();
        for piece in pieces {
            match (all.last_mut(), piece) {
                (_, Piece::Text(text)) if text.is_empty() => {}
                (Some(Piece::Text(before)), Piece::Text(text)) => before.push_str(&text),
                (Some(Piece::Open), Piece::Open) | (Some(Piece::Any), Piece::Any) => {}
                (_, piece) => all.push(piece),
            }
        }
        Pattern(all)
    }

    pub fn text(text: &str) -> Self {
        Pattern::new([Piece::Text(text.to_string())])
    }

    /// Every name.
    pub fn any() -> Self {
        Pattern::new([Piece::Any])
    }

    /// A name the code does not show at all.
    pub fn open() -> Self {
        Pattern::new([Piece::Open])
    }

    pub fn pieces(&self) -> &[Piece] {
        &self.0
    }

    /// The text, when there is nothing else.
    pub fn plain(&self) -> Option<&str> {
        match self.0.as_slice() {
            [] => Some(""),
            [Piece::Text(text)] => Some(text),
            _ => None,
        }
    }

    /// Whether a part is put together at run time.
    pub fn is_open(&self) -> bool {
        self.0.contains(&Piece::Open)
    }

    fn has_text(&self) -> bool {
        self.0.iter().any(|p| matches!(p, Piece::Text(_)))
    }

    /// The text it begins with.
    pub fn start(&self) -> &str {
        match self.0.first() {
            Some(Piece::Text(text)) => text,
            _ => "",
        }
    }

    /// `order.*`, which takes everything that begins like it.
    fn takes_all_of(&self, other: &Pattern) -> bool {
        match self.0.as_slice() {
            [Piece::Any] => true,
            [Piece::Text(start), Piece::Any] => other.start().starts_with(start.as_str()),
            _ => false,
        }
    }

    fn steps(&self) -> Vec<Step> {
        let mut steps = Vec::new();
        for piece in &self.0 {
            match piece {
                Piece::Text(text) => steps.extend(text.chars().map(Step::Letter)),
                Piece::Word => steps.extend([Step::WordStart, Step::MoreOfWord]),
                Piece::Any | Piece::Open => steps.push(Step::Anything),
            }
        }
        if steps.len() > MAX_LETTERS {
            steps.truncate(MAX_LETTERS);
            steps.push(Step::Anything);
        }
        steps
    }

    /// Whether one text could fit both.
    pub fn overlaps(&self, other: &Pattern) -> bool {
        crate::ends_stop::look();
        if let (Some(a), Some(b)) = (self.plain(), other.plain()) {
            return a == b;
        }
        let (a, b) = (self.steps(), other.steps());
        let width = b.len() + 1;
        let mut seen = vec![false; (a.len() + 1) * width];
        let mut open = vec![(0, 0)];
        while let Some((i, j)) = open.pop() {
            if std::mem::replace(&mut seen[i * width + j], true) {
                continue;
            }
            let (one, two) = (a.get(i).copied(), b.get(j).copied());
            if one.is_none() && two.is_none() {
                return true;
            }
            if one.is_some_and(Step::may_be_nothing) {
                open.push((i + 1, j));
            }
            if two.is_some_and(Step::may_be_nothing) {
                open.push((i, j + 1));
            }
            let (Some(one), Some(two)) = (one, two) else {
                continue;
            };
            if one.shares_a_letter(two) {
                // A step that may be taken again also stays where it is. When both do, nothing
                // is gained by the letter.
                let next_i = if one.may_be_nothing() { i } else { i + 1 };
                let next_j = if two.may_be_nothing() { j } else { j + 1 };
                open.push((next_i, next_j));
            }
        }
        false
    }

    /// How sure it is that a message under one reaches the other.
    pub fn fits(&self, other: &Pattern) -> Fit {
        if !self.overlaps(other) {
            return Fit::No;
        }
        // `room:${id}` and `room:${roomId}` are meant to be the same.
        let same = self == other && self.has_text();
        if same || self.takes_all_of(other) || other.takes_all_of(self) {
            return Fit::Yes;
        }
        if self.is_open() || other.is_open() {
            Fit::Perhaps
        } else {
            Fit::Yes
        }
    }
}

impl fmt::Display for Pattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for piece in &self.0 {
            match piece {
                Piece::Text(text) => f.write_str(text)?,
                Piece::Word => f.write_str("<word>")?,
                Piece::Any => f.write_str("*")?,
                Piece::Open => f.write_str("{}")?,
            }
        }
        Ok(())
    }
}
