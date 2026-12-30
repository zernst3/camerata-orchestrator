//! What the variables of a plpgsql body may hold at a place: the values that were put into them
//! last on some way to it. After an `if` that is what any of its branches left, and without an
//! `else` also what was there before.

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

type Values = BTreeMap<String, Held>;

/// The word that opened a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    If,
    Case,
    Loop,
    Begin,
}

#[derive(Debug)]
struct Open {
    kind: Kind,
    before: Values,
    /// What the branches so far left.
    left: Values,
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
    for (name, held) in more {
        let known = to.entry(name.clone()).or_insert(*held);
        *known = (*known).max(*held);
    }
}

impl LastValues {
    /// `params`: the names that hold what the caller sent from the start.
    pub(super) fn of(params: impl Iterator<Item = String>) -> Self {
        Self {
            now: params.map(|name| (name, Held::Sent)).collect(),
            ..Self::default()
        }
    }

    pub(super) fn get(&self, name: &str) -> Option<Held> {
        self.now.get(&name.trim().to_lowercase()).copied()
    }

    /// `name` is set, to something harmless when `held` is `None`.
    pub(super) fn set(&mut self, name: String, held: Option<Held>) {
        match held {
            Some(held) => self.now.insert(name, held),
            None => self.now.remove(&name),
        };
    }

    /// The next word of the body in small letters, and the rest of its statement.
    pub(super) fn step(&mut self, word: &str, rest: &str) {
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
            "when" if kind == Some(Kind::Case) && !matches!(&*previous, "exit" | "continue") => {
                self.branch(false);
            }
            // Its body may have come to any place.
            "exception" if kind == Some(Kind::Begin) && rest.trim_start().starts_with("when") => {
                if let Some(open) = self.open.last_mut() {
                    add(&mut open.left, &self.now);
                    add(&mut self.now, &open.before);
                }
            }
            // `end if` is closed by its second word.
            "end" if !["if", "case", "loop"].contains(&first_word(rest)) => {
                self.previous.clear();
                self.close(|kind| matches!(kind, Kind::Begin | Kind::Case));
            }
            _ => {}
        }
    }

    fn start(&mut self, kind: Kind) {
        self.open.push(Open {
            kind,
            before: self.now.clone(),
            left: Values::new(),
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
