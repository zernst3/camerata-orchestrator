//! What a function of the repositories does as a check. Its name is not enough: `isOwnPath` counts
//! when what it gives back, or when it throws, depends on a look that a wrong value fails.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::OnceLock;

use regex::Regex;

use super::checkers::{
    is_a_check, is_a_signature, is_of_a_package, is_waited_for, throws_for_a_signature,
};
use super::conditions::{conditions, holds_until, is_caught, leaves, runs_always, stands_in};
use super::entire::{behind, handed};
use super::judge::Judge;
use super::made::{all_behind, all_values, calls_in, As, Call};
use super::refusal::{is_a_schema, kept_by, looks_at, Handed, Kind, Looks};
use super::secrets::Scope;
use super::signatures::Signed;
use super::source::{words, Function, Source};
use super::suppliers::last_name;

/// Checks that ask other checks are followed so far.
const DEEPEST: usize = 3;

/// The checks as the code of the repositories has them.
pub(super) struct Checks<'j, 'a> {
    pub judge: &'j Judge<'a>,
    pub is_signature: bool,
    /// The fields that have to be right: `path` for `event.data.path`.
    pub fields: BTreeSet<String>,
    /// The code that uses the value in the file of the check: its bytes, and what it does with it.
    pub uses: Vec<(Range<usize>, As)>,
    /// What each signature that was compared is made over, by the names at the place that asks.
    pub over: RefCell<Vec<BTreeSet<String>>>,
    /// The check stands in a function whose callers are looked at later.
    pub trusts: bool,
}

impl Checks<'_, '_> {
    /// What a call looks at. Its code has to be found and to refuse a wrong value, or it is one of
    /// a package that is known.
    pub fn looks_of(&self, source: &Source, call: &Call, depth: usize) -> Option<Looks> {
        let chain = call.chain.as_str();
        let is_one = if self.is_signature {
            is_a_signature(chain)
        } else {
            is_a_check(chain)
        };
        if !is_one || depth > DEEPEST {
            return None;
        }
        if !self.is_signature && super::schemas::is_asked(chain) {
            let is_limited = {
                // A schema that another function asks stands in another file than the use.
                let uses: &[_] = if depth == 0 { &self.uses } else { &[] };
                self.judge.is_limited(source, call, &self.fields, uses)
            };
            return is_limited.then(Looks::default);
        }
        if self.is_signature {
            let scope = Scope::at(source, call.start, self.trusts);
            return self.compares(&scope, call, depth);
        }
        self.each_definition(chain, |source, function| {
            let kind = Kind {
                counts: &|source, call| self.looks_of(source, call, depth + 1),
                throws: &|_| None,
                is_list: &|source, range| self.is_a_list(source, range),
                same: None,
            };
            decides(source, function, &kind).or_else(|| throws_for(source, function, &kind))
        })
        .unwrap_or_else(|| is_of_a_package(chain, self.is_signature).then(Looks::default))
    }

    /// The same for a signature or a key: both sides of the comparison have to be what they should.
    pub fn compares(&self, scope: &Scope, call: &Call, depth: usize) -> Option<Looks> {
        let chain = call.chain.as_str();
        if !is_a_signature(chain) || depth > DEEPEST {
            return None;
        }
        let by_its_code = self.each_definition(chain, |source, function| {
            let own = Scope::of(source, function, Some((scope, call)));
            let signed = Signed {
                checks: self,
                scope: &own,
                function,
                depth,
            };
            let is_right = signed.says_yes_only_then() || signed.throws();
            mentions(source, function).filter(|_| is_right)
        });
        by_its_code.unwrap_or_else(|| {
            let is_right = is_of_a_package(chain, true) && self.is_a_good_call(scope, call);
            is_right.then(|| of_its_name(chain))
        })
    }

    /// Whether the function called like this throws for a wrong value: every definition of the name
    /// in the repositories does, or it is one of a package that is known for it.
    pub fn throws(&self, chain: &str) -> Option<Looks> {
        if self.is_signature && throws_for_a_signature(chain) {
            return Some(of_its_name(chain));
        }
        let found = self.each_definition(chain, |source, function| {
            if self.is_signature {
                let scope = Scope::of(source, function, None);
                let signed = Signed {
                    checks: self,
                    scope: &scope,
                    function,
                    depth: 1,
                };
                return mentions(source, function).filter(|_| signed.throws());
            }
            let kind = Kind {
                counts: &|source, call| self.looks_of(source, call, 1),
                throws: &|_| None,
                is_list: &|source, range| self.is_a_list(source, range),
                same: None,
            };
            throws_for(source, function, &kind)
        });
        found.flatten()
    }

    /// What `look` says of every function of this name: `None` without one, and nothing when it
    /// says so of one of them.
    fn each_definition(
        &self,
        chain: &str,
        look: impl Fn(&Source, &Function) -> Option<Handed>,
    ) -> Option<Option<Looks>> {
        let name = last_name(chain);
        let all = self.judge.suppliers.definitions(name);
        if all.is_empty() {
            return None;
        }
        let each = all.iter().map(|one| {
            let source = self.judge.source(&one.path)?;
            let own = source.functions.iter().filter(|f| {
                f.name.as_deref() == Some(name)
                    && (one.from..=one.to).contains(&source.line(f.range.start))
            });
            let function = own.min_by_key(|f| f.range.start)?;
            let of = look(&source, function)?;
            Some((is_async(&source, function), of))
        });
        let each: Option<Vec<(bool, Handed)>> = each.collect();
        Some(each.and_then(|each| {
            let of = each.iter().map(|(_, of)| of.clone());
            let of = of.reduce(|a, b| &a & &b).filter(|of| !of.is_empty())?;
            Some(Looks {
                is_async: each.iter().any(|(is_async, _)| *is_async),
                of: Some(of),
            })
        }))
    }
}

/// What a call of a package looks at: all that it is handed.
fn of_its_name(chain: &str) -> Looks {
    Looks {
        is_async: is_waited_for(chain),
        of: None,
    }
}

fn is_async(source: &Source, function: &Function) -> bool {
    let line = source.line_range(source.line(function.head.start)).start;
    let before = &source.bare[line..function.head.start.max(line)];
    words(before).any(|word| word == "async")
}

fn body_of(function: &Function) -> Range<usize> {
    function.head.end..function.range.end.max(function.head.end)
}

/// Which of the things a function is handed the values in `about` are, whole.
fn handed_in(source: &Source, function: &Function, about: BTreeSet<String>) -> Handed {
    handed(source, function, &behind(source, about, &function.range))
}

/// Which of the things a function is handed it throws for when they are wrong. `None` when it
/// throws for none, or catches the error itself.
pub(super) fn throws_for(source: &Source, function: &Function, kind: &Kind<'_>) -> Option<Handed> {
    let body = body_of(function);
    let mut about = BTreeSet::new();
    for one in conditions(source) {
        if stands_in(source, function, one.range.start)
            && leaves(source, &one.then) == Some(true)
            && !is_caught(source, one.range.start, body.start)
            && runs_always(source, function, one.range.start)
        {
            about.extend(
                kept_by(source, &one.range, kind, one.is_turned)
                    .into_iter()
                    .flatten(),
            );
        }
    }
    for call in calls_in(source, &body) {
        if is_a_schema(&call.chain)
            && !is_caught(source, call.start, body.start)
            && runs_always(source, function, call.start)
            && (kind.counts)(source, &call).is_some()
        {
            about.extend(looks_at(source, &call, &None, true));
        }
    }
    Some(handed_in(source, function, about)).filter(|of| !of.is_empty())
}

/// Which of the things a function is handed have to be right for it to say yes. `None` when it
/// says yes to a wrong value: `(path) => true`, `(path) => !!path`.
pub(super) fn decides(source: &Source, function: &Function, kind: &Kind<'_>) -> Option<Handed> {
    static BACK: OnceLock<Option<Regex>> = OnceLock::new();
    let body = body_of(function);
    let text = source.bare.get(body.clone())?;
    // `(path) => path.startsWith(ROOT)`, `fun isOwn(path: String) = ...`
    let sign = text.find("=>").map(|at| at + 2);
    let sign = sign.or_else(|| text.find('=').map(|at| at + 1));
    let is_short =
        |at: &usize| !text[..*at].contains('{') && !text[*at..].trim_start().starts_with('{');
    if let Some(at) = sign.filter(is_short) {
        let about = kept_by(source, &(body.start + at..body.end), kind, true)?;
        return Some(handed_in(source, function, about)).filter(|of| !of.is_empty());
    }
    let own: Vec<_> = conditions(source)
        .into_iter()
        .filter(|one| {
            stands_in(source, function, one.range.start) && leaves(source, &one.then).is_some()
        })
        .collect();
    let says_yes = |then: &Range<usize>| words(&source.bare[then.clone()]).any(is_yes);
    // What is right behind `if (!path.startsWith(ROOT)) return false;`
    let refused: Vec<(Range<usize>, BTreeSet<String>)> = own
        .iter()
        .filter(|one| !says_yes(&one.then) && is_on_the_way(source, function, one.range.start))
        .filter_map(|one| {
            let about = kept_by(source, &one.range, kind, one.is_turned)?;
            let until = holds_until(source, function, one.range.start);
            Some((one.then.end..until.max(one.then.end), about))
        })
        .collect();
    let mut found: Option<Handed> = None;
    let back = BACK
        .get_or_init(|| Regex::new(r"\breturn\b").ok())
        .as_ref()?;
    for hit in back.find_iter(text) {
        let at = body.start + hit.start();
        let is_own = source
            .around(at)
            .first()
            .is_some_and(|f| f.range == function.range);
        let given = body.start + hit.end();
        let given = given..source.end_of(given).min(body.end).max(given);
        let own_text = source.bare[given.clone()]
            .trim()
            .trim_end_matches(';')
            .trim();
        const NO: &[&str] = &["", "false", "False", "null", "undefined", "None", "nil"];
        if !is_own || NO.contains(&own_text) {
            continue;
        }
        let mut about: BTreeSet<String> = refused
            .iter()
            .filter(|(holds, _)| holds.contains(&at))
            .flat_map(|(_, about)| about.clone())
            .collect();
        if is_yes(own_text) {
            let inside = own.iter().filter(|one| one.then.contains(&at));
            let inside = inside.filter_map(|one| kept_by(source, &one.range, kind, !one.is_turned));
            about.extend(inside.flatten());
        } else {
            about.extend(kept_by(source, &given, kind, true).into_iter().flatten());
        }
        let of = handed_in(source, function, about);
        found = Some(match found {
            None => of,
            Some(known) => &known & &of,
        });
    }
    found.filter(|of| !of.is_empty())
}

/// Whether a condition is asked on every way that goes on behind it. A return before it has left.
fn is_on_the_way(source: &Source, function: &Function, at: usize) -> bool {
    let blocks = conditions(source);
    let mut around = blocks
        .iter()
        .filter(|one| function.range.contains(&one.range.start));
    !around.any(|one| one.then.contains(&at)) && !is_in_an_else(source, function, at)
}

fn is_in_an_else(source: &Source, function: &Function, at: usize) -> bool {
    let blocks = source.pairs.iter().filter(|p| p.is_block);
    let mut around = blocks.filter(|p| function.head.end <= p.open && p.open < at && at < p.close);
    around.any(|p| {
        let before = source.bare[..p.open].trim_end();
        before.ends_with("else") || before.ends_with("catch") || before.ends_with("finally")
    })
}

fn is_yes(word: &str) -> bool {
    matches!(word, "true" | "True")
}

/// Which of the things a function is handed stand in what it gives back or in a condition that
/// leaves it. A signature is compared in more ways than the code can follow.
fn mentions(source: &Source, function: &Function) -> Option<Handed> {
    let body = body_of(function);
    let text = source.bare.get(body.clone())?;
    let mut looked: BTreeSet<String> = BTreeSet::new();
    let mut look = |range: Range<usize>| {
        looked.extend(all_values(source, &range, As::Value));
        for call in calls_in(source, &range) {
            looked.extend(looks_at(source, &call, &None, false));
        }
    };
    for (at, word) in text.match_indices("return").chain(text.match_indices("=>")) {
        let from = body.start + at + word.len();
        look(from..source.end_of(from).min(body.end).max(from));
    }
    for one in conditions(source) {
        if stands_in(source, function, one.range.start) && leaves(source, &one.then).is_some() {
            look(one.range);
        }
    }
    let of = handed(
        source,
        function,
        &all_behind(source, looked, &function.range),
    );
    (!of.is_empty()).then_some(of)
}

#[cfg(test)]
#[path = "helpers_tests.rs"]
mod tests;
