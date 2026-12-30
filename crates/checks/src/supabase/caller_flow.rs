//! Whether the id of the caller decides what a function does, or is only named somewhere in it.
//!
//! `insert into log (who) values (auth.uid())` names the caller and checks nothing. The caller
//! decides when each statement that matters holds the id in its own condition, or when an `if` on it
//! stops the function or holds those statements. A variable that a statement about the caller fills
//! carries that on.

use std::collections::BTreeSet;
use std::ops::Range;

use super::do_block::has_word;
use super::function_access::split_at_commas;
use super::last_values::{always_ends, MESSAGES, ROWS};
use super::sql_quotes::closing_paren;

/// What a function does with the id of its caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Caller {
    Unnamed,
    /// It is written, logged or only looked at.
    Named,
    Decides,
}

/// The body of a function, cut into its statements.
pub(super) struct Flow<'a> {
    /// What the function runs, in lower case.
    text: &'a str,
    /// The same length, with the quoted texts blanked that it does not run.
    code: &'a str,
    params: &'a [String],
    pieces: Vec<Range<usize>>,
    ifs: Vec<If>,
    branched: Vec<Branched>,
    handled: Vec<Handled>,
}

struct If {
    whole: Range<usize>,
    conditions: Vec<Range<usize>>,
}

/// An `if` or a `case` of which one branch runs at the most.
struct Branched {
    whole: Range<usize>,
    /// Where each branch after the first condition starts.
    cuts: Vec<usize>,
}

impl Branched {
    fn hold_together(&self, one: usize, other: usize) -> bool {
        let branch = |at: usize| self.cuts.iter().filter(|cut| **cut <= at).count();
        self.whole.contains(&other) && branch(one) == branch(other)
    }
}

/// A block with a handler.
struct Handled {
    body: Range<usize>,
    handler: Range<usize>,
    /// In their order. The first one that fits an error gets it.
    cases: Vec<Caught>,
}

/// `when ... then ...` of a handler.
struct Caught {
    /// What it catches, in small letters.
    errors: String,
    /// Whether it raises an error on every way.
    raises: bool,
    /// Whether nobody gets behind the block from it.
    ends: bool,
}

impl Caught {
    /// Whether it gets the error that `raise` makes.
    fn fits(&self, raise: &str) -> bool {
        let one_of = |names: &[&str]| names.iter().any(|name| self.errors.contains(name));
        let its_state = || {
            let states = self.errors.split('\'').skip(1).step_by(2);
            states.into_iter().any(|state| raise.contains(state))
        };
        has_word(&self.errors, "others")
            || if NO_RIGHT.iter().any(|name| raise.contains(name)) {
                one_of(NO_RIGHT)
            } else if raise.contains("errcode") || raise.contains("sqlstate") {
                its_state()
            } else {
                one_of(CATCHES)
            }
    }
}

/// The words that open a condition, and those that open a value.
const ASKS: &[&str] = &[
    "where", "if", "when", "elsif", "elseif", "and", "or", "on", "assert", "having",
];
/// What a handler names that catches a plain `raise`, and one for a missing right.
const CATCHES: &[&str] = &["raise_exception", "plpgsql_error", "'p0001'", "'p0000'"];
const NO_RIGHT: &[&str] = &["insufficient_privilege", "'42501'"];
const GIVES: &[&str] = &["set", "values", "insert"];
const ACTS: &[&str] = &[
    "insert", "update", "delete", "truncate", "merge", "execute", "from",
];
const WRITES: &[&str] = &["update", "delete", "truncate", "merge"];

impl<'a> Flow<'a> {
    pub(super) fn of(text: &'a str, code: &'a str, params: &'a [String]) -> Self {
        let mut pieces = Vec::new();
        let mut start = 0;
        for (at, _) in code.match_indices(';') {
            pieces.push(start..at);
            start = at + 1;
        }
        pieces.push(start..code.len());
        Self {
            text,
            code,
            params,
            pieces,
            ifs: ifs(code),
            branched: branched(code),
            handled: handled(text, code),
        }
    }

    /// What the function does with the values that `marks` stand for: `auth.uid(`, `is_mine(`.
    pub(super) fn caller(&self, marks: &[String]) -> Caller {
        let derived = self.derived(marks);
        let all = self.places(0..self.code.len(), marks, &derived);
        if all.is_empty() {
            return Caller::Unnamed;
        }
        let acts = self.acts();
        let asserted = self.pieces.iter().any(|p| {
            self.code[p.clone()].trim_start().starts_with("assert ")
                && !self.places(p.clone(), marks, &derived).is_empty()
        });
        let decides = |act: &Range<usize>| {
            self.is_covered(act, marks, &derived)
                || self.ifs.iter().any(|one| {
                    let Some(asked) = self.asks(one, marks, &derived) else {
                        return false;
                    };
                    let act = self.first_word(act);
                    if one.whole.contains(&act) {
                        return self.is_behind(one, asked, act, marks, &derived);
                    }
                    self.stops_before(one, asked.start, act)
                        && !self.is_avoided(one, asked, marks, &derived)
                })
        };
        if asserted || acts.iter().all(decides) {
            Caller::Decides
        } else {
            Caller::Named
        }
    }

    /// Whether `one` raises an error, or ends the function ahead of `act`, on every way to it. Only
    /// what stands behind `from` counts, where the question is.
    fn stops_before(&self, one: &If, from: usize, act: usize) -> bool {
        let rest = from..one.whole.end;
        let ends = one.whole.start < act && self.returns(&rest);
        let raises = self.raises(&rest);
        let swallowed = self.handled.iter().any(|block| {
            let inside = block.body.contains(&from) && !block.body.contains(&act);
            let goes_on = |raise: &str| {
                let caught = block.cases.iter().find(|one| one.fits(raise));
                caught.is_some_and(|one| {
                    !one.raises
                        && (!one.ends || act < block.body.start || block.handler.contains(&act))
                })
            };
            // An error of another kind ahead of the question goes past it too.
            inside && self.errors_in(block.body.start..rest.end).any(goes_on)
        });
        // An error takes back what was written before it, unless the function was over already.
        let over = act < one.whole.start && {
            let between = &self.code[act..from];
            find_marks(between, "return").any(|at| {
                let next = between[at + "return".len()..].split_whitespace().next();
                !next.is_some_and(|next| ROWS.contains(&next))
            })
        };
        // Nobody gets to a handler when all goes well.
        let too_late = self
            .handled
            .iter()
            .any(|block| block.handler.contains(&from) && !block.handler.contains(&act));
        let start = one.whole.start;
        // With one branch that returns the error of the other is swallowed all the same.
        (raises || ends)
            && !(raises && swallowed)
            && !too_late
            && !over
            && self
                .around(one)
                .all(|other| other.hold_together(start, act))
    }

    /// Every `raise` in `part` that is an error.
    fn errors_in(&self, part: Range<usize>) -> impl Iterator<Item = &str> {
        let code = &self.code[part.clone()];
        find_marks(code, "raise").filter_map(move |at| {
            let level = code[at + "raise".len()..].split_whitespace().next();
            let length = code[at..].find(';').unwrap_or(code.len() - at);
            let raise = part.start + at..part.start + at + length;
            (!level.is_some_and(|level| MESSAGES.contains(&level))).then(|| &self.text[raise])
        })
    }

    /// Every `if` and `case` that holds `one`.
    fn around<'f>(&'f self, one: &'f If) -> impl Iterator<Item = &'f Branched> {
        self.branched.iter().filter(|other| {
            other.whole.start < one.whole.start && other.whole.contains(&one.whole.start)
        })
    }

    /// Whether `act`, inside `one`, runs only after the answer to `asked`, whatever the caller
    /// sends. What stands in a branch before the question is done without it.
    fn is_behind(
        &self,
        one: &If,
        asked: &Range<usize>,
        act: usize,
        marks: &[String],
        derived: &BTreeSet<String>,
    ) -> bool {
        let later = self.branched.iter().any(|other| {
            other.whole.start == one.whole.start && !other.hold_together(asked.end, act)
        });
        // `if p_all or buyer = auth.uid() then`, and `if p_strict and auth.uid() is null then ...
        // else`.
        let around = if later { "and" } else { "or" };
        act > asked.start && !self.is_optional(asked, around, marks, derived)
    }

    /// Where the statement of `act` starts that does it, behind the `else` or `if ... then` that
    /// stands before it.
    fn first_word(&self, act: &Range<usize>) -> usize {
        let acts = |code: &str| ACTS.iter().any(|w| has_word(code, w));
        let mut start = act.start;
        loop {
            let code = &self.code[start..act.end];
            let word = code.trim_start();
            start += code.len() - word.len();
            let end = word.find(|c: char| !c.is_ascii_alphabetic());
            let past = match &word[..end.unwrap_or(word.len())] {
                "else" => Some("else".len()),
                "begin" => Some("begin".len()),
                "loop" => Some("loop".len()),
                "if" | "elsif" | "elseif" | "case" | "when" | "exception" => {
                    find_marks(word, "then").next().map(|at| at + "then".len())
                }
                "for" | "foreach" | "while" => {
                    find_marks(word, "loop").next().map(|at| at + "loop".len())
                }
                _ => None,
            };
            // `if exists (select ...) then null` does it in the condition.
            let Some(past) = past.filter(|past| acts(&word[*past..])) else {
                return start;
            };
            start += past;
        }
    }

    /// Whether an `if` on one of `marks` stops whoever called the function: only an error does.
    pub(super) fn stops_the_caller(&self, marks: &[String]) -> bool {
        let derived = self.derived(marks);
        !self.handles_errors()
            && self.ifs.iter().any(|one| {
                self.around(one).next().is_none()
                    && self.asks(one, marks, &derived).is_some_and(|asked| {
                        self.raises(&(asked.start..one.whole.end))
                            && !self.is_avoided(one, asked, marks, &derived)
                    })
            })
    }

    /// The first condition of `one` that holds the caller's id, or what a query about it found.
    fn asks<'f>(
        &self,
        one: &'f If,
        marks: &[String],
        derived: &BTreeSet<String>,
    ) -> Option<&'f Range<usize>> {
        one.conditions.iter().find(|c| {
            let c = *c;
            !self.places(c.clone(), marks, derived).is_empty()
                || self.asks_for_what_was_found(c, marks, derived)
        })
    }

    /// `if p_strict and auth.uid() is null then raise`: whoever sends `false` is never stopped. Nor
    /// is anybody who takes a branch of `one` before `asked`, its first condition on the caller.
    fn is_avoided(
        &self,
        one: &If,
        asked: &Range<usize>,
        marks: &[String],
        derived: &BTreeSet<String>,
    ) -> bool {
        let sent = self.sent_by_the_caller();
        let goes_on = one.conditions.windows(2).any(|pair| {
            let branch = pair[0].end..pair[1].start;
            let code = &self.code[pair[0].clone()];
            pair[0].start < asked.start
                && sent.iter().any(|name| has_word(code, name))
                && !(self.raises(&branch) || self.returns(&branch))
        });
        goes_on || self.is_optional(asked, "and", marks, derived)
    }

    fn is_optional(
        &self,
        asked: &Range<usize>,
        around: &str,
        marks: &[String],
        derived: &BTreeSet<String>,
    ) -> bool {
        let mut places = self.places(asked.clone(), marks, derived).into_iter();
        // A condition on `found` holds no such place.
        places.len() > 0
            && places.all(|at| self.has_a_way_around(at, asked, around, marks, derived))
    }

    /// The parameters, and the variables that are set to one of them, not to what a query found by
    /// it.
    fn sent_by_the_caller(&self) -> BTreeSet<String> {
        let mut found: BTreeSet<String> = self.params.iter().cloned().collect();
        loop {
            let known = found.len();
            for piece in &self.pieces {
                for (names, value) in self.assignments(piece) {
                    let code = &self.code[value];
                    let is_query = ["select", "into", "for"].iter().any(|w| has_word(code, w));
                    if !is_query && found.iter().any(|name| has_word(code, name)) {
                        found.extend(names);
                    }
                }
            }
            if found.len() == known {
                return found;
            }
        }
    }

    /// Whether the caller can send a value that makes the condition at `at`, inside `range`, count
    /// for nothing: `buyer = auth.uid() or id = p_id`. `around` is the word that does so outside all
    /// brackets. Behind `not` and in a query it is `or`.
    fn has_a_way_around(
        &self,
        at: usize,
        range: &Range<usize>,
        around: &str,
        marks: &[String],
        derived: &BTreeSet<String>,
    ) -> bool {
        let mut level = range.clone();
        let mut around = around;
        loop {
            let cuts = self.cuts(&level, around);
            let open = cuts.windows(2).any(|cut| {
                let part = cut[0]..cut[1];
                let filter = find_marks(&self.code[part.clone()], "where").last();
                let filter = part.start + filter.unwrap_or(0)..part.end;
                let code = self.code[filter.clone()].trim_start_matches(around).trim();
                !part.contains(&at)
                    && self.places(filter.clone(), marks, derived).is_empty()
                    && (code == "true" || self.names_a_parameter(&filter))
            });
            if open {
                return true;
            }
            // The brackets one level further in that hold the place.
            let bytes = self.code.as_bytes();
            let mut from = level.start;
            let inner = loop {
                let Some(open) = self.code[from..at].find('(').map(|i| from + i) else {
                    break None;
                };
                match closing_paren(bytes, open) {
                    Some(end) if end > at => break Some(open..end),
                    Some(end) => from = end + 1,
                    None => break None,
                }
            };
            let Some(inner) = inner else {
                return false;
            };
            let before = self.code[level.start..inner.start].trim_end();
            let content = self.code[inner.start + 1..inner.end].trim_start();
            if before.ends_with("not") || content.starts_with("select") {
                around = "or";
            }
            level = inner.start + 1..inner.end;
        }
    }

    fn names_a_parameter(&self, range: &Range<usize>) -> bool {
        let code = &self.code[range.clone()];
        self.params.iter().any(|name| has_word(code, name))
    }

    /// Whether an `if` that `asks` accepts stops the function before each act. It gets the text from
    /// the `if` to its `then`, one part between two `and` after the other. Each part that a parameter
    /// decides has to pass: `p_strict and p_token <> v_token` stops nobody who sends `false`.
    pub(super) fn stops_when(&self, asks: impl Fn(&str) -> bool) -> bool {
        let acts = self.acts();
        self.ifs.iter().any(|one| {
            let asked = one.whole.start..one.conditions[0].end;
            let either = self.cuts(&asked, "or").len() > 2;
            let cuts = self.cuts(&asked, if either { "or" } else { "and" });
            let mut parts = cuts.windows(2).map(|cut| cut[0]..cut[1]);
            let passes = |part: &Range<usize>| {
                // The first part starts with its `if`, any other gets one.
                asks(&format!("if {}", &self.text[part.clone()]))
            };
            let asked = if either {
                parts.any(|part| passes(&part))
            } else {
                parts.clone().any(|part| passes(&part))
                    && parts.all(|part| passes(&part) || !self.names_a_parameter(&part))
            };
            let from = one.whole.start;
            asked
                && acts
                    .iter()
                    .all(|act| self.stops_before(one, from, self.first_word(act)))
        })
    }

    /// `level` cut at each `word` that stands outside all brackets: every start, and the end.
    fn cuts(&self, level: &Range<usize>, word: &str) -> Vec<usize> {
        let mut depth = 0;
        let mut cuts = vec![level.start];
        for i in level.clone() {
            match self.code.as_bytes()[i] {
                b'(' => depth += 1,
                b')' => depth -= 1,
                _ if depth == 0 && starts_word(self.code, i, word) => cuts.push(i),
                _ => {}
            }
        }
        cuts.push(level.end);
        cuts
    }

    /// Whether one of `marks` stands in a condition or a comparison.
    pub(super) fn compares(&self, marks: &[String]) -> bool {
        let derived = self.derived(marks);
        let places = self.places(0..self.code.len(), marks, &derived);
        places.into_iter().any(|at| self.is_asked(at))
    }

    /// Whether the function holds one of `marks` at all, beside a fallback for a parameter.
    pub(super) fn names(&self, marks: &[String]) -> bool {
        !self
            .places(0..self.code.len(), marks, &BTreeSet::new())
            .is_empty()
    }

    /// Whether `call` stands where it always runs, and nothing swallows its error.
    pub(super) fn always_runs(&self, call: &str) -> bool {
        let inside = |at: usize| self.branched.iter().any(|one| one.whole.contains(&at));
        !self.handles_errors()
            && !has_word(self.code, "loop")
            && find_marks(self.code, call).any(|at| !inside(at))
    }

    fn handles_errors(&self) -> bool {
        self.pieces.iter().any(|p| {
            let code = self.code[p.clone()].trim_start();
            code.starts_with("exception ")
        })
    }

    /// Whether `part` of an `if`, and no `if` inside it, raises an error.
    fn raises(&self, part: &Range<usize>) -> bool {
        self.does(part, "raise", MESSAGES)
    }

    /// The same for the end of the function.
    fn returns(&self, part: &Range<usize>) -> bool {
        self.does(part, "return", ROWS)
    }

    fn does(&self, part: &Range<usize>, word: &str, but: &[&str]) -> bool {
        let code = &self.code[part.clone()];
        find_marks(code, word).any(|at| {
            let next = code[at + word.len()..].split_whitespace().next();
            let place = part.start + at;
            let inner = self
                .branched
                .iter()
                .any(|other| other.whole.start > part.start && other.whole.contains(&place));
            // A handler runs only after an error.
            let handled = self.handled.iter().any(|block| {
                block.handler.contains(&place) && !block.handler.contains(&part.start)
            });
            !inner && !handled && !next.is_some_and(|next| but.contains(&next))
        })
    }

    /// The statements that matter: every write but a plain new row, or, in a function without a
    /// write, every query.
    fn acts(&self) -> Vec<Range<usize>> {
        let with = |words: &[&str]| -> Vec<Range<usize>> {
            let holds = |p: &&Range<usize>| {
                let code = &self.code[(*p).clone()];
                // What a built text does stands somewhere else.
                has_word(code, "execute") || words.iter().any(|w| has_word(code, w))
            };
            self.pieces.iter().filter(holds).cloned().collect()
        };
        let writes = with(&["insert", "update", "delete", "truncate", "merge"]);
        if writes.is_empty() {
            with(&["from"])
        } else {
            writes
        }
    }

    fn is_covered(&self, act: &Range<usize>, marks: &[String], derived: &BTreeSet<String>) -> bool {
        let places = self.places(act.clone(), marks, derived);
        let code = &self.code[act.clone()];
        let changes = WRITES.iter().any(|w| has_word(code, w));
        if has_word(code, "insert") && !changes {
            // A new row of the caller.
            return !places.is_empty();
        }
        // `where buyer = auth.uid() or id = p_id` reaches the row of anybody.
        places
            .into_iter()
            .any(|at| self.is_asked(at) && !self.has_a_way_around(at, act, "or", marks, derived))
    }

    /// Whether the value at `at` stands in a condition, not in what is written or shown.
    fn is_asked(&self, at: usize) -> bool {
        let start = self.code[..at].rfind(';').map_or(0, |i| i + 1);
        let before = &self.code[start..at];
        let mut words = before
            .rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .filter(|w| !w.is_empty());
        let word = words.find(|w| ASKS.contains(w) || GIVES.contains(w));
        match word {
            Some(word) => ASKS.contains(&word),
            None => {
                let sign = before.trim_end().trim_end_matches("(select").trim_end();
                let ends = |c: &str| sign.ends_with(c) && !sign.ends_with(":=");
                let after = self.code[at..]
                    .find(')')
                    .map_or("", |i| &self.code[at + i + 1..]);
                let after = after.trim_start().trim_start_matches(')').trim_start();
                ["=", "<>", "is distinct from", "in ("]
                    .iter()
                    .any(|c| ends(c))
                    || ["=", "<>", "!=", "is ", "in ("]
                        .iter()
                        .any(|c| after.starts_with(c))
            }
        }
    }

    /// `if not found` after a query about the caller.
    fn asks_for_what_was_found(
        &self,
        condition: &Range<usize>,
        marks: &[String],
        derived: &BTreeSet<String>,
    ) -> bool {
        if !has_word(&self.code[condition.clone()], "found") {
            return false;
        }
        let sql = ["select", "perform", "update", "delete", "insert"];
        let mut before = self
            .pieces
            .iter()
            .rev()
            .filter(|p| p.end <= condition.start);
        let last = before.find(|p| sql.iter().any(|w| has_word(&self.code[(*p).clone()], w)));
        last.is_some_and(|p| {
            let places = self.places(p.clone(), marks, derived);
            places.into_iter().any(|at| self.is_asked(at))
        })
    }

    /// The names that hold something the caller's id decided, and never anything a parameter gave.
    fn derived(&self, marks: &[String]) -> BTreeSet<String> {
        let mut found: BTreeSet<String> = BTreeSet::new();
        let mut spoiled: BTreeSet<String> = BTreeSet::new();
        for _ in 0..3 {
            for piece in &self.pieces {
                for (names, value) in self.assignments(piece) {
                    let from_caller = !self.places(value.clone(), marks, &found).is_empty();
                    let code = &self.code[value];
                    let from_parameter = self.params.iter().any(|p| has_word(code, p));
                    if from_caller {
                        found.extend(names);
                    } else if from_parameter {
                        spoiled.extend(names);
                    }
                }
            }
            found.retain(|name| !spoiled.contains(name) && !self.params.contains(name));
        }
        found
    }

    /// Every place in a piece that fills a variable: the names, and where the value stands.
    fn assignments(&self, piece: &Range<usize>) -> Vec<(Vec<String>, Range<usize>)> {
        let code = &self.code[piece.clone()];
        let mut found = Vec::new();
        let own = |at: usize| piece.start + at;
        // What stands before the statement itself.
        let mut start = 0;
        for word in ["declare", "begin", "then", "else", "loop"] {
            if let Some(at) = find_marks(code, word).last() {
                start = start.max(at + word.len());
            }
        }
        let is_name = |w: &&str| w.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        let first = code[start..].split_whitespace().next().filter(is_name);
        let sign = code[start..].find(":=").map(|at| (at, 2));
        let sign = sign.or_else(|| {
            find_marks(&code[start..], "default")
                .next()
                .map(|at| (at, 7))
        });
        let sign = sign.or_else(|| {
            let mut words = code[start..].split_whitespace();
            (words.nth(1) == Some("=")).then(|| (code[start..].find('=').unwrap_or(0), 1))
        });
        if let (Some(name), Some((at, length))) = (first, sign) {
            if !["insert", "update", "select", "with"].contains(&name) {
                found.push((vec![name.to_string()], own(start + at + length)..piece.end));
            }
        }
        for at in find_marks(code, "into") {
            let before = code[..at].split_whitespace().next_back();
            if matches!(before, Some("insert" | "merge")) {
                continue;
            }
            let rest = code[at + "into".len()..].trim_start();
            let rest = rest.strip_prefix("strict ").unwrap_or(rest);
            let mut names = Vec::new();
            for part in rest.split(',') {
                let mut words = part.split_whitespace();
                names.extend(words.next().filter(is_name).map(str::to_string));
                if words.next().is_some() {
                    break;
                }
            }
            found.push((names, piece.clone()));
        }
        // `for r in select ... loop`
        for at in find_marks(code, "for") {
            let mut words = code[at + 3..].split_whitespace();
            if let (Some(name), Some("in")) = (words.next(), words.next()) {
                let end = find_marks(code, "loop").find(|end| *end > at);
                let end = end.unwrap_or(code.len());
                found.push((vec![name.to_string()], own(at)..own(end)));
            }
        }
        found
    }

    /// Where a mark or one of `names` stands in `range`, beside a fallback for a parameter:
    /// `coalesce(p_id, auth.uid())` is whatever the caller sends.
    fn places(
        &self,
        range: Range<usize>,
        marks: &[String],
        names: &BTreeSet<String>,
    ) -> Vec<usize> {
        let text = &self.text[range.clone()];
        let code = &self.code[range.clone()];
        let mut found: Vec<usize> = Vec::new();
        for mark in marks {
            found.extend(find_marks(text, mark));
        }
        for name in names {
            found.extend(find_marks(code, name));
        }
        found.sort_unstable();
        let mut choices: Vec<Range<usize>> = Vec::new();
        for call in ["coalesce(", "greatest(", "least("] {
            for at in find_marks(code, call) {
                let open = at + call.len() - 1;
                let Some(close) = closing_paren(code.as_bytes(), open) else {
                    continue;
                };
                let parts = split_at_commas(&code[open + 1..close]);
                if parts
                    .iter()
                    .any(|p| self.params.iter().any(|name| has_word(p, name)))
                {
                    choices.push(open..close);
                }
            }
        }
        for at in find_marks(code, "case") {
            let end = find_marks(code, "end").find(|end| *end > at);
            let whole = at..end.unwrap_or(code.len());
            if code[whole.clone()].contains(';') {
                // A statement, and no value.
                continue;
            }
            let chosen = code[whole.clone()]
                .rsplit("else")
                .next()
                .unwrap_or_default();
            if self.params.iter().any(|name| has_word(chosen, name)) {
                choices.push(whole);
            }
        }
        found
            .into_iter()
            .filter(|at| !choices.iter().any(|c| c.contains(at)))
            .map(|at| at + range.start)
            .collect()
    }
}

/// Every place where `mark` stands, not as a part of a longer name.
fn find_marks<'t>(text: &'t str, mark: &'t str) -> impl Iterator<Item = usize> + 't {
    let in_name = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    text.match_indices(mark)
        .map(|(at, _)| at)
        .filter(move |&at| {
            let ends_open = mark.ends_with('(');
            !in_name(text[..at].chars().next_back())
                && (ends_open || !in_name(text[at + mark.len()..].chars().next()))
        })
}

/// Whether `word` stands at `at` as a whole word.
fn starts_word(code: &str, at: usize, word: &str) -> bool {
    code.is_char_boundary(at)
        && code[at..].starts_with(word)
        && find_marks(&code[at..(at + word.len() + 1).min(code.len())], word).next() == Some(0)
        && !code[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_')
}

/// The words of `code`, and where each starts.
fn words(code: &str) -> Vec<(usize, &str)> {
    let in_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
    code.split(|c| !in_name(c))
        .filter(|word| !word.is_empty())
        .map(|word| (word.as_ptr() as usize - code.as_ptr() as usize, word))
        .collect()
}

/// The word behind the one at `i` in the same statement: `end if`, and not `end; if`.
fn next_word<'c>(code: &str, words: &[(usize, &'c str)], i: usize) -> &'c str {
    let next = words.get(i + 1);
    next.filter(|(at, _)| !code[words[i].0..*at].contains(';'))
        .map_or("", |(_, word)| *word)
}

/// Every `begin ... exception when ...`. `text` holds the quoted texts too.
fn handled(text: &str, code: &str) -> Vec<Handled> {
    let words = words(code);
    // Where each open `begin` stands, and where its handler starts. A `case` has no place.
    let mut open: Vec<(Option<usize>, Option<usize>)> = Vec::new();
    let mut found = Vec::new();
    for (i, &(at, word)) in words.iter().enumerate() {
        let closes = i > 0 && words[i - 1].1 == "end";
        match word {
            "begin" => open.push((Some(at), None)),
            "case" if !closes => open.push((None, None)),
            "exception" if next_word(code, &words, i) == "when" => {
                if let Some(block) = open.last_mut() {
                    block.1 = Some(at);
                }
            }
            "end" if !matches!(next_word(code, &words, i), "if" | "loop") => {
                let Some((Some(start), Some(handler))) = open.pop() else {
                    continue;
                };
                let cases = cases_of(text, code, &words, handler..at, &found);
                found.push(Handled {
                    body: start..handler,
                    handler: handler..at,
                    cases,
                });
            }
            _ => {}
        }
    }
    found
}

/// The cases of the handler at `part`. `inner` holds the blocks that ended before.
fn cases_of(
    text: &str,
    code: &str,
    words: &[(usize, &str)],
    part: Range<usize>,
    inner: &[Handled],
) -> Vec<Caught> {
    let within: Vec<(usize, &str)> = words
        .iter()
        .filter(|(at, _)| part.contains(at))
        .copied()
        .collect();
    let choices = branched(&code[..part.end]);
    let own = |at: usize| {
        let of_case = |one: &Branched| one.whole.start > part.start && one.whole.contains(&at);
        !choices.iter().any(of_case) && !inner.iter().any(|block| block.handler.contains(&at))
    };
    let starts: Vec<usize> = (1..within.len())
        .filter(|&i| within[i].1 == "when" && own(within[i].0))
        .filter(|&i| !["exit", "continue"].contains(&within[i - 1].1))
        .collect();
    let mut found = Vec::new();
    for (index, &start) in starts.iter().enumerate() {
        let end = starts.get(index + 1).copied().unwrap_or(within.len());
        let Some(then) = (start..end).find(|&i| within[i].1 == "then") else {
            continue;
        };
        let does = &within[then + 1..end];
        found.push(Caught {
            errors: text[within[start].0..within[then].0].to_string(),
            raises: always_ends(does, code, &["raise"]),
            ends: always_ends(does, code, &["raise", "return"]),
        });
    }
    found
}

/// Every `if` and every `case`, statement or value, with its branches.
fn branched(code: &str) -> Vec<Branched> {
    let words = words(code);
    // The word that opened each, and what it is. A `begin` has no branches.
    let mut open: Vec<(&str, Branched)> = Vec::new();
    let mut found = Vec::new();
    for (i, &(at, word)) in words.iter().enumerate() {
        let previous = if i > 0 { words[i - 1].1 } else { "" };
        let closes = previous == "end" && next_word(code, &words, i - 1) == word;
        let kind = open.last().map_or("", |(kind, _)| *kind);
        let statement = code[at..].split(';').next().unwrap_or_default();
        match word {
            // `drop table if exists x` is none.
            "if" if !closes && !has_word(statement, "then") => {}
            "if" | "case" | "begin" if !closes => {
                let whole = at..code.len();
                let cuts = Vec::new();
                open.push((word, Branched { whole, cuts }));
            }
            "elsif" | "elseif" | "else" | "when" => {
                let cuts = match word {
                    "when" => kind == "case" && !matches!(previous, "exit" | "continue"),
                    "else" => kind == "if" || kind == "case",
                    _ => kind == "if",
                };
                if let Some((_, one)) = open.last_mut().filter(|_| cuts) {
                    one.cuts.push(at);
                }
            }
            "end" => {
                let next = next_word(code, &words, i);
                let same = match next {
                    "loop" => false,
                    "if" | "case" => kind == next,
                    _ => kind == "begin" || kind == "case",
                };
                if let Some((kind, mut one)) = same.then(|| open.pop()).flatten() {
                    one.whole.end = at;
                    found.extend((kind != "begin").then_some(one));
                }
            }
            _ => {}
        }
    }
    let open = open.into_iter().filter(|(kind, _)| *kind != "begin");
    found.extend(open.map(|(_, one)| one));
    found
}

/// Every `if ... end if`, the inner ones too.
fn ifs(code: &str) -> Vec<If> {
    let mut open: Vec<If> = Vec::new();
    let mut found = Vec::new();
    let mut previous = "";
    let mut skip_to = 0;
    let mut start = None;
    for (at, c) in code.char_indices().chain([(code.len(), ' ')]) {
        if c == ';' && start.is_none() {
            // `end; if` closes a block and opens an `if`.
            previous = "";
        }
        if c.is_ascii_alphanumeric() || c == '_' {
            start.get_or_insert(at);
            continue;
        }
        let Some(from) = start.take() else {
            continue;
        };
        let word = &code[from..at];
        if from < skip_to {
            previous = if c == ';' { "" } else { word };
            continue;
        }
        let condition = || {
            let end = at + find_marks(&code[at..], "then").next()?;
            (!code[at..end].contains(';')).then_some(at..end)
        };
        match word {
            "if" if previous == "end" => {
                if let Some(mut one) = open.pop() {
                    one.whole.end = at;
                    found.push(one);
                }
            }
            "if" => {
                // `drop table if exists x` is none.
                if let Some(condition) = condition() {
                    skip_to = condition.end;
                    open.push(If {
                        whole: from..code.len(),
                        conditions: vec![condition],
                    });
                }
            }
            "elsif" | "elseif" => {
                if let (Some(one), Some(condition)) = (open.last_mut(), condition()) {
                    skip_to = condition.end;
                    one.conditions.push(condition);
                }
            }
            _ => {}
        }
        previous = if c == ';' { "" } else { word };
    }
    found.extend(open);
    found
}
