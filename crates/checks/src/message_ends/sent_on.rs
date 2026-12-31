//! Messages that a receiver sends on, whole or in part: `socket.on("say", (note) =>
//! io.emit("said", note))`. What is in them is what the senders of the first message give.

mod by_kind;

use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::compare::{built_that_says_new, hides, Index};
use super::fields::got::{Form, Gets, Got};
use super::fields::{Body, Fields, Given, Shape};
use super::form::{End, Lists, OtherEnd, Side};
use super::pattern::Fit;
pub(super) use by_kind::add_kinds;

/// A message that is sent on, and that one too, and so on.
const MAX_HOPS: usize = 3;
/// Different ways in which the first message is given.
const MAX_WAYS: usize = 24;

/// Puts what the senders of the first message give in the place of each [`Got`].
pub(super) fn add(lists: &mut Lists) {
    let is_any = |end: &End| matches!(&end.body, Body::Given(given) if !gots(given).is_empty());
    if !lists.ends.iter().any(is_any) {
        return;
    }
    let known = Known::new(lists);
    let bodies: Vec<Option<Body>> = lists.ends.iter().map(|end| known.body(end)).collect();
    for (end, body) in lists.ends.iter_mut().zip(bodies) {
        if let Some(body) = body {
            end.body = body;
        }
    }
}

struct Known<'l> {
    lists: &'l Lists,
    index: Index<'l>,
    gets: BTreeMap<&'l str, Vec<&'l Gets>>,
    /// The sides of roads whose other ends may stand in what a build wrote.
    says_new: HashSet<(&'static str, Side)>,
}

impl<'l> Known<'l> {
    fn new(lists: &'l Lists) -> Self {
        let mut gets: BTreeMap<&str, Vec<&Gets>> = BTreeMap::new();
        for one in &lists.gets {
            gets.entry(&one.function).or_default().push(one);
        }
        let index = Index::new(&lists.ends);
        Known {
            says_new: built_that_says_new(&index, lists),
            lists,
            index,
            gets,
        }
    }

    fn body(&self, end: &End) -> Option<Body> {
        let Body::Given(given) = &end.body else {
            return None;
        };
        if gots(given).is_empty() {
            return None;
        }
        let mut ways = Vec::new();
        for one in ways_of(given) {
            ways.extend(self.ways(&end.repo, &one, MAX_HOPS));
        }
        let mut ways = ways.into_iter();
        let mut whole = ways.next()?;
        let more: Vec<Given> = ways.collect();
        if !more.is_empty() {
            let all = std::iter::once(whole.clone()).chain(more);
            whole.either = all.map(Body::Given).collect();
        }
        Some(Body::Given(whole))
    }

    /// Each way in which a message is given, with what its first senders give in it.
    fn ways(&self, repo: &str, given: &Given, left: usize) -> Vec<Given> {
        let all = gots(given);
        let functions: BTreeSet<&str> = all.iter().map(|got| got.function.as_str()).collect();
        let open = || vec![filled(given, &|_| Shape::Unknown)];
        // `socket.id` belongs to the function that gets each connection.
        let mut functions = functions.into_iter().filter(|f| self.gets.contains_key(f));
        let (Some(function), None) = (functions.next(), functions.next()) else {
            return match all.is_empty() {
                true => vec![given.clone()],
                false => open(),
            };
        };
        let runs = all.iter().filter(|got| got.function == function);
        let runs = runs.map(|got| got.runs).max().unwrap_or(0);
        let Some(first) = self.first_messages(repo, function, runs, left) else {
            return open();
        };
        let mut found: Vec<Given> = Vec::new();
        for (gets, message) in &first {
            let one = filled(given, &|got| match got.function == function {
                true => part_of(message, gets, got),
                false => Shape::Unknown,
            });
            if !found.contains(&one) {
                found.push(one);
            }
        }
        match found.is_empty() || found.len() > MAX_WAYS {
            true => open(),
            false => found,
        }
    }

    /// All messages that a function gets, each with where it gets it.
    /// `None` when the code doesn't show all of them.
    fn first_messages(
        &self,
        repo: &str,
        function: &str,
        runs: usize,
        left: usize,
    ) -> Option<Vec<(&'l Gets, Given)>> {
        let left = left.checked_sub(1)?;
        let gets = self.gets.get(function)?.iter();
        let gets: Vec<&'l Gets> = gets.copied().filter(|gets| gets.of.0 == repo).collect();
        let places: BTreeSet<_> = gets.iter().map(|gets| &gets.of.2).collect();
        // Something else runs it too.
        (!places.is_empty() && places.len() >= runs).then_some(())?;
        let mut found = Vec::new();
        for gets in gets {
            let (repo, road, place) = &gets.of;
            let ends = self.lists.ends.iter().filter(|end| {
                end.side == Side::Receives
                    && end.road.name == *road
                    && end.place == *place
                    && end.repo == *repo
            });
            for end in ends {
                for given in self.sent_to(end)? {
                    let ways = self.ways(&given.1, &given.0, left);
                    found.extend(ways.into_iter().map(|way| (gets, way)));
                }
                (found.len() <= MAX_WAYS).then_some(())?;
            }
        }
        Some(found)
    }

    /// Whether a sender for a receiver may stand in something that isn't read.
    fn is_hidden(&self, end: &End) -> bool {
        hides(&self.lists.gaps, end, false).is_some()
            || self.says_new.contains(&(end.road.name, end.side))
                && hides(&self.lists.gaps, end, true).is_some()
    }

    /// What every sender of a message gives, with its repository. `None` when the code doesn't
    /// show it.
    fn sent_to(&self, end: &End) -> Option<Vec<(Given, String)>> {
        let is_shown = end.proven
            && end.name.plain().is_some()
            && end.other_end == OtherEnd::InTheCode
            && !self.is_hidden(end);
        is_shown.then_some(())?;
        let mut found = Vec::new();
        for (at, fit) in self.index.other_ends(end) {
            let sender = &self.lists.ends[at];
            let Body::Given(given) = &sender.body else {
                return None;
            };
            let is_sure = fit == Fit::Yes && sender.proven;
            (is_sure && !matches!(sender.other_end, OtherEnd::Outside(_))).then_some(())?;
            let ways = ways_of(given).into_iter();
            found.extend(ways.map(|way| (way, sender.repo.clone())));
        }
        (!found.is_empty()).then_some(found)
    }
}

/// Each way in which one sender gives a message. The whole stands for itself when it has one.
fn ways_of(given: &Given) -> Vec<Given> {
    let whole = || vec![given.clone()];
    if given.either.is_empty() {
        return whole();
    }
    let ways = given.either.iter().map(|way| match way {
        Body::Given(way) => way.clone(),
        Body::NotShown | Body::Taken(_) => Given {
            open: true,
            ..Given::default()
        },
    });
    ways.collect()
}

/// What a function gets of a message.
fn part_of(message: &Given, gets: &Gets, got: &Got) -> Shape {
    let Some(value) = got.parameter.checked_sub(gets.own) else {
        return Shape::Unknown;
    };
    let (value, fields) = match (&gets.text, got.form) {
        (None, Form::AsItCame) => (value, got.fields.as_slice()),
        // The message is the text at that place.
        (Some(text), Form::Parsed) if value == 0 => match got.fields.strip_prefix(&*text.fields) {
            Some(rest) => (0, rest),
            None => return Shape::Unknown,
        },
        _ => return Shape::Unknown,
    };
    let Some(mut shape) = message.values.get(value) else {
        return Shape::Unknown;
    };
    for field in fields {
        match shape.inside(field) {
            Some(inner) => shape = inner,
            None => return Shape::Unknown,
        }
    }
    let mut shape = shape.clone();
    if got.is_open {
        // What was given is still there, and code that isn't followed may have put in more.
        shape.may_be_changed();
    }
    shape
}

/// Every part of a message that comes from another one.
fn gots(given: &Given) -> Vec<&Got> {
    fn add<'g>(shape: &'g Shape, found: &mut Vec<&'g Got>) {
        match shape {
            Shape::Got(got) => found.push(got),
            Shape::Rows(row) => add(row, found),
            Shape::Fields(fields) => {
                found.extend(&fields.from);
                fields.all.values().for_each(|shape| add(shape, found));
            }
            Shape::One(_) | Shape::Is(_) | Shape::Nothing | Shape::Unknown => {}
        }
    }
    let mut found = Vec::new();
    let all = given.values.iter().chain(given.named.values());
    all.for_each(|shape| add(shape, &mut found));
    for one in &given.either {
        if let Body::Given(one) = one {
            found.extend(gots(one));
        }
    }
    found
}

/// The message with `of` in the place of each part that comes from another one.
fn filled(given: &Given, of: &dyn Fn(&Got) -> Shape) -> Given {
    Given {
        values: given.values.iter().map(|shape| fill(shape, of)).collect(),
        named: given
            .named
            .iter()
            .map(|(name, shape)| (name.clone(), fill(shape, of)))
            .collect(),
        said: given.said.clone(),
        open: given.open,
        either: Vec::new(),
    }
}

fn fill(shape: &Shape, of: &dyn Fn(&Got) -> Shape) -> Shape {
    match shape {
        Shape::Got(got) => of(got),
        Shape::Rows(row) => Shape::rows(fill(row, of)),
        Shape::Fields(fields) => {
            let all = fields.all.iter();
            let mut all = Fields {
                all: all.map(|(name, s)| (name.clone(), fill(s, of))).collect(),
                open: fields.open,
                may: fields.may.clone(),
                from: Vec::new(),
            };
            for got in &fields.from {
                match of(got) {
                    Shape::Fields(more) => {
                        all.open |= more.open;
                        all.may.extend(more.may);
                        // `delete note.token`
                        let left = more.all.into_iter();
                        for (name, shape) in left.filter(|(name, _)| !fields.may.contains(name)) {
                            all.all.entry(name).or_insert(shape);
                        }
                    }
                    Shape::Nothing => {}
                    _ => all.open = true,
                }
            }
            Shape::Fields(all)
        }
        other => other.clone(),
    }
}
