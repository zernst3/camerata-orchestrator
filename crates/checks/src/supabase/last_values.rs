//! What the variables of a plpgsql body may hold at a place: the values that were put into them
//! last on some way to it. After an `if` that is what any of its branches left, and without an
//! `else` also what was there before. A branch that ends the function leaves nothing.

use std::collections::BTreeMap;

use super::do_block::has_word;

/// Something in a variable that no `EXECUTE` should run. The later one is the graver.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Held {
    /// Text that an unquoted value got into, through this channel.
    Built(&'static str),
    /// Nothing but what the caller sent.
    Sent,
}

/// `None` where nobody gets to.
type Values = Option<BTreeMap<String, Held>>;

/// The levels of a `raise` that is only a message.
pub(super) const MESSAGES: &[&str] = &["notice", "warning", "info", "log", "debug"];
/// What follows a `return` that only hands over rows and goes on.
pub(super) const ROWS: &[&str] = &["query", "next"];
/// Statements that may fail and so lead to a handler, as they stand at their start.
const MAY_FAIL: &[&str] = &[
    "perform", "select", "insert", "update", "delete", "merge", "with", "call", "execute", "raise",
];

/// The word that opened a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    If,
    Case,
    Loop,
    Begin,
    /// A `begin` whose handler has started.
    Handler,
}

#[derive(Debug)]
struct Open {
    kind: Kind,
    before: Values,
    /// What the branches so far left.
    left: Values,
    /// What was there at a statement of a `begin` that may fail.
    failed: Values,
    /// Whether one of its branches surely runs.
    complete: bool,
    /// Whether the first `when` of a `case` is past.
    started: bool,
}

/// The state of one pass over a body, from its start to its end.
#[derive(Debug, Default)]
pub(super) struct LastValues {
    now: Values,
    open: Vec<Open>,
    previous: String,
}

fn add(to: &mut Values, more: &Values) {
    let Some(more) = more else { return };
    let to = to.get_or_insert_default();
    for (name, held) in more {
        let known = to.entry(name.clone()).or_insert(*held);
        *known = (*known).max(*held);
    }
}

/// Whether a part of a body ends with one of the statements `by` (`raise` for an error, `return`)
/// on every way through it.
pub(super) fn always_ends(words: &[(usize, &str)], code: &str, by: &[&str]) -> bool {
    let mut values = LastValues::of(std::iter::empty());
    for (at, word) in words {
        let rest = code[at + word.len()..]
            .split(';')
            .next()
            .unwrap_or_default();
        let starts = starts_statement(code[..*at].chars().rev());
        values.step(
            word,
            rest,
            starts && (by.contains(word) || *word != "return"),
        );
    }
    values.now.is_none()
}

/// Whether a statement starts behind `before`, a body's text backwards.
pub(super) fn starts_statement(before: impl Iterator<Item = char>) -> bool {
    let mut before = before.skip_while(|c| c.is_whitespace()).peekable();
    let word: Vec<char> =
        std::iter::from_fn(|| before.next_if(|c| c.is_alphanumeric() || *c == '_')).collect();
    if word.is_empty() {
        // The `>` ends a label.
        return before.peek().is_none_or(|c| matches!(c, ';' | '>'));
    }
    let word: String = word.into_iter().rev().collect();
    ["begin", "declare", "then", "else", "loop"].contains(&word.to_lowercase().as_str())
}

impl LastValues {
    /// `params`: the names that hold what the caller sent from the start.
    pub(super) fn of(params: impl Iterator<Item = String>) -> Self {
        Self {
            now: Some(params.map(|name| (name, Held::Sent)).collect()),
            ..Self::default()
        }
    }

    pub(super) fn get(&self, name: &str) -> Option<Held> {
        self.now.as_ref()?.get(&name.trim().to_lowercase()).copied()
    }

    /// `name` is set, to something harmless when `held` is `None`.
    pub(super) fn set(&mut self, name: String, held: Option<Held>) {
        let Some(now) = &mut self.now else { return };
        match held {
            Some(held) => now.insert(name, held),
            None => now.remove(&name),
        };
    }

    /// The next word of the body in small letters, the rest of its statement, and whether the word
    /// starts it.
    pub(super) fn step(&mut self, word: &str, rest: &str, starts: bool) {
        if starts {
            self.leave(word, rest);
        }
        let previous = std::mem::replace(&mut self.previous, word.to_string());
        if previous == "end" {
            let end = match word {
                "if" => Some(Kind::If),
                "case" => Some(Kind::Case),
                "loop" => Some(Kind::Loop),
                _ => None,
            };
            self.close(|kind| Some(kind) == end);
            return;
        }
        let kind = self.open.last().map(|open| open.kind);
        match word {
            // `drop table if exists x` is none.
            "if" if has_word(rest, "then") => self.start(Kind::If),
            "case" => self.start(Kind::Case),
            "loop" => self.start(Kind::Loop),
            "begin" => self.start(Kind::Begin),
            "elsif" | "elseif" if kind == Some(Kind::If) => self.branch(false),
            "else" if matches!(kind, Some(Kind::If | Kind::Case)) => self.branch(true),
            "when"
                if matches!(kind, Some(Kind::Case | Kind::Handler))
                    && !matches!(&*previous, "exit" | "continue") =>
            {
                self.branch(false);
            }
            // Its body may have come to any place.
            "exception" if kind == Some(Kind::Begin) && rest.trim_start().starts_with("when") => {
                if let Some(open) = self.open.last_mut() {
                    add(&mut open.left, &self.now);
                    add(&mut open.before, &self.now);
                    add(&mut open.before, &open.failed);
                    self.now.clone_from(&open.before);
                    open.kind = Kind::Handler;
                    open.started = false;
                }
            }
            // `end if` is closed by its second word.
            "end" if !["if", "case", "loop"].contains(&first_word(rest)) => {
                self.previous.clear();
                self.close(|kind| matches!(kind, Kind::Begin | Kind::Handler | Kind::Case));
            }
            _ => {}
        }
    }

    /// A statement that may go on somewhere else: in a handler, behind a loop or nowhere.
    fn leave(&mut self, word: &str, rest: &str) {
        let next = first_word(rest);
        if MAY_FAIL.contains(&word) {
            for open in self.open.iter_mut().filter(|open| open.kind == Kind::Begin) {
                add(&mut open.failed, &self.now);
            }
        }
        match word {
            "raise" if !MESSAGES.contains(&next) => self.now = None,
            "return" if !ROWS.contains(&next) => self.now = None,
            "exit" | "continue" => {
                let named = !next.is_empty() && next != "when";
                let around = self.open.iter_mut().rev();
                let around = around.filter(|open| named || open.kind == Kind::Loop);
                for open in around.take(if named { usize::MAX } else { 1 }) {
                    add(&mut open.left, &self.now);
                }
                if !has_word(rest, "when") {
                    self.now = None;
                }
            }
            _ => {}
        }
    }

    fn start(&mut self, kind: Kind) {
        self.open.push(Open {
            kind,
            before: self.now.clone(),
            left: None,
            failed: None,
            // A `case` statement without a branch that fits is an error.
            complete: matches!(kind, Kind::Begin | Kind::Case),
            started: kind != Kind::Case,
        });
    }

    fn branch(&mut self, last: bool) {
        if let Some(open) = self.open.last_mut() {
            open.complete |= last;
            if std::mem::replace(&mut open.started, true) {
                add(&mut open.left, &self.now);
                self.now.clone_from(&open.before);
            }
        }
    }

    fn close(&mut self, fits: impl Fn(Kind) -> bool) {
        if let Some(open) = self.open.pop_if(|open| fits(open.kind)) {
            add(&mut self.now, &open.left);
            if !open.complete {
                add(&mut self.now, &open.before);
            }
        }
    }
}

fn first_word(rest: &str) -> &str {
    let rest = rest.trim_start();
    let end = rest.find(|c: char| !(c.is_alphanumeric() || c == '_'));
    &rest[..end.unwrap_or(rest.len())]
}
