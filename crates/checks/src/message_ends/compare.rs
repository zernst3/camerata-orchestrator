//! Holds the two sides against each other. Sees the form and no library.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;

use super::fields::compare::{hold, is_open_at, may_be_for, value_at, Part, Unclear, Wrong};
use super::fields::{Body, Need, Path, Taken};
use super::form::{End, Gap, Lists, OtherEnd, Side};
use super::near;
use super::pattern::{Fit, Pattern};
use crate::client_server::Place;

/// What became of one end. Each end has exactly one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// It has its other end.
    Met,
    /// It has none, and that is right.
    Silent(Silence),
    /// It is part of the difference at this position.
    Differs(usize),
    NotCompared(Reason),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Silence {
    /// The library sends or receives it itself.
    TheLibrary,
    /// It needs no other end in the code: a schedule or a person may start a task.
    NotNeeded,
    /// Another name with the same handler is sent: a rename that is under way.
    SameHandler,
    /// `x.on(name)` of something that nothing ties to the library: not its name, not the names on
    /// the other side. The result says how many there are.
    SomethingElse,
    /// A library or another page may be the other end. The result says how many there are.
    OneEnd,
}

/// Why an end was not compared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    /// Its own name or channel is put together at run time.
    BuiltAtRunTime,
    /// The code doesn't show its name, for this reason.
    NotShown(&'static str),
    /// Another end that is put together at run time could fit, or one whose name isn't shown for
    /// the reason `why`.
    MayBe {
        repo: String,
        place: Place,
        why: Option<&'static str>,
    },
    /// Its other end may stand in something that was not read.
    NotRead {
        repo: String,
        place: Place,
        why: String,
    },
    /// The inspected code has no end at all on the other side.
    NoOtherSide,
    /// The other end is outside the code.
    Outside(&'static str),
    /// The code does not show that the end belongs to this library.
    NotProven,
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Reason::BuiltAtRunTime => f.write_str("the name is put together at run time"),
            Reason::NotShown(why) => f.write_str(why),
            Reason::MayBe { place, why, .. } => write!(
                f,
                "{} ({}:{})",
                why.unwrap_or("a name that is put together at run time could fit"),
                place.file,
                place.line
            ),
            Reason::NotRead { place, why, .. } => {
                write!(f, "{why} ({}:{})", place.file, place.line)
            }
            Reason::NoOtherSide => f.write_str("the inspected code has no other side at all"),
            Reason::Outside(why) => f.write_str(why),
            Reason::NotProven => {
                f.write_str("the code does not show that this belongs to the library")
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// Sent, and nothing receives it.
    NobodyReceives,
    /// Received, and nothing sends it.
    NobodySends,
    /// Both ends are there, and they don't agree on what the message holds.
    OtherParts,
}

/// Why two ends look like each other's other end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Like {
    /// Both stand on the same side of a connection.
    SameSide,
    /// The names differ in a letter or two. It may be one name with a mistake in it, or two
    /// names (`cell.lock`, `cell.unlock`).
    Spelling,
    /// The names differ in nothing but capitals and signs: `saveProgress`, `save-progress`.
    Writing,
    /// It has the same name, and nothing starts it.
    NotStarted,
    /// Events that may have one end: this one has none either, and both look meant for each other.
    LooseToo,
    /// The same, but a name that is put together at run time could fit one of them.
    LooseBesideOpen,
}

/// What a difference looks like the other half of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alike {
    pub why: Like,
    pub ends: Vec<usize>,
    /// The difference of those ends. `None` when they were not compared.
    pub difference: Option<usize>,
}

/// One name without its other end, however many places show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    pub kind: Kind,
    /// The ends, by their position in the lists. All have one name.
    pub ends: Vec<usize>,
    pub alike: Option<Alike>,
    /// The repository and the line of a comment or a document that has the name, when no code
    /// has it.
    pub told: Option<(String, Place)>,
    /// The same of a text with the channel that may be its other end after all, though it does not
    /// look like it: a row for a table, a call of a store.
    pub beside: Option<(String, Place)>,
    /// What both ends don't agree on, for [`Kind::OtherParts`]. The first of `ends` receives, and
    /// the others are the senders it is about.
    pub part: Option<Part>,
}

/// Something about the parts of a message that nobody can tell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Doubt {
    pub why: Unclear,
    pub path: Path,
    /// The receiver.
    pub end: usize,
    pub place: Place,
    /// The only sender that hands on something of which the code doesn't show what is in it.
    pub by: Option<usize>,
}

impl Difference {
    /// Whether a person decides: only the spelling says that this and another name are one, a
    /// comment or a document speaks of the name, or a text with the channel was passed over.
    pub fn is_held(&self) -> bool {
        self.told.is_some()
            || self.beside.is_some()
            || self
                .alike
                .as_ref()
                .is_some_and(|a| matches!(a.why, Like::Spelling | Like::LooseBesideOpen))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Comparison {
    /// One for each end, in the order of the lists.
    pub outcomes: Vec<Outcome>,
    pub differences: Vec<Difference>,
    pub doubts: Vec<Doubt>,
    /// Receivers that have their other end, and whose fields were not held against it.
    pub(super) by_name_only: Vec<(usize, NameOnly)>,
}

/// Why only the names of two ends were compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NameOnly {
    /// No fields are read of messages of this kind.
    Kind,
    /// The receiver doesn't show what it takes, or hands the message on whole.
    HandedOn,
}

impl Comparison {
    /// The rows a person reads. Two differences that look like each other's other half are one.
    pub fn rows(&self) -> usize {
        let is_second = |(at, difference): &(usize, &Difference)| {
            let other = difference.alike.as_ref().and_then(|a| a.difference);
            other.is_some_and(|other| other < *at)
        };
        let all = self.differences.iter().enumerate();
        all.filter(|one| !is_second(one)).count()
    }
}

/// More pairs of names than this are not searched for a likeness.
const MAX_PAIRS: usize = 250_000;

pub fn compare(lists: &Lists) -> Comparison {
    let index = Index::new(&lists.ends);
    let mut found = Comparison::default();
    let mut left: Vec<usize> = Vec::new();
    let says_new = built_that_says_new(&index, lists);
    for (at, end) in lists.ends.iter().enumerate() {
        let outcome = index.alone(end, &lists.gaps, |end| {
            says_new.contains(&(end.road.name, end.side))
        });
        if outcome.is_none() {
            left.push(at);
        }
        // What is left gets its outcome below.
        found
            .outcomes
            .push(outcome.unwrap_or(Outcome::NotCompared(Reason::NotProven)));
    }
    left.retain(|at| {
        let is_kept = same_handler_is_met(lists, &found.outcomes, *at);
        if is_kept {
            found.outcomes[*at] = Outcome::Silent(Silence::SameHandler);
        }
        !is_kept
    });
    let one_end = with_one_end(lists, &found.outcomes);
    left.retain(|at| !one_end.contains(at));
    for at in one_end {
        found.outcomes[at] = Outcome::Silent(Silence::OneEnd);
    }
    // Two loose ends that look meant for each other say more than an open name somewhere.
    let is_open = |at: &usize| {
        let end = &lists.ends[*at];
        let outcome = &found.outcomes[*at];
        end.road.may_have_one_end()
            && !end.name.is_open()
            && matches!(outcome, Outcome::NotCompared(Reason::MayBe { .. }))
    };
    let beside_open: BTreeSet<usize> = (0..lists.ends.len()).filter(is_open).collect();
    left.extend(&beside_open);
    let beside: HashSet<usize> = alike_beside_a_text(lists, &left, &found.outcomes)
        .into_iter()
        .collect();
    left.extend(&beside);
    left.sort_unstable();
    found.differences = differences(lists, &left, &found.outcomes);
    for difference in &mut found.differences {
        let Some(alike) = &mut difference.alike else {
            continue;
        };
        let mut ends = difference.ends.iter().chain(&alike.ends);
        if alike.why == Like::LooseToo && ends.any(|end| beside_open.contains(end)) {
            alike.why = Like::LooseBesideOpen;
        }
    }
    // The text may still be the other end of either of them.
    for difference in &mut found.differences {
        let alike = difference.alike.as_mut();
        if let Some(alike) = alike.filter(|alike| alike.why == Like::Writing) {
            let mut ends = difference.ends.iter().chain(&alike.ends);
            if ends.any(|end| beside.contains(end)) {
                alike.why = Like::Spelling;
            }
        }
    }
    for (at, difference) in found.differences.iter().enumerate() {
        for end in &difference.ends {
            found.outcomes[*end] = Outcome::Differs(at);
        }
    }
    parts(lists, &index, &says_new, &mut found);
    let alike = found.differences.iter().filter_map(|d| d.alike.as_ref());
    let alike: HashSet<usize> = alike.flat_map(|a| &a.ends).copied().collect();
    for (at, outcome) in found.outcomes.iter_mut().enumerate() {
        let end = &lists.ends[at];
        let is_by_name = end.road.names_say_enough || end.is_anything();
        if is_by_name && *outcome == Outcome::NotCompared(Reason::NotProven) && !alike.contains(&at)
        {
            *outcome = Outcome::Silent(Silence::SomethingElse);
        }
    }
    found
}

/// Holds what each message carries against what its receiver takes out of it.
fn parts(
    lists: &Lists,
    index: &Index<'_>,
    says_new: &HashSet<(&'static str, Side)>,
    found: &mut Comparison,
) {
    // The whole event comes before its types, and what was said of it isn't said again.
    let mut said: HashSet<(&str, Path, Place)> = HashSet::new();
    let mut of_types: HashSet<(&str, Path, Place)> = HashSet::new();
    let unsent = of_types_nobody_sends(lists, found);
    for (at, end) in lists.ends.iter().enumerate() {
        let is_met = found.outcomes[at] == Outcome::Met && end.side == Side::Receives;
        // A worker may take every job of a queue.
        let takes_all = end.road.takes_whole_channels && end.name == Pattern::any();
        let is_named = end.name.plain().is_some() || takes_all;
        if !is_met || !is_named {
            continue;
        }
        if let Some(doubts) = may_not_fit(lists, index, (at, end)) {
            found.doubts.extend(doubts);
        }
        if !end.proven {
            continue;
        }
        let others = index.other_ends(end);
        let senders = others.iter().filter(|(_, fit)| *fit == Fit::Yes);
        let senders: Vec<usize> = senders.map(|(at, _)| *at).collect();
        let bodies = senders.iter().map(|at| &lists.ends[*at].body);
        let is_shown = matches!(end.body, Body::Taken(_));
        let why = match end.road.shows_fields() || is_shown {
            true => is_left_out(&end.body, end.road.has_one_receiver(), bodies)
                .then_some(NameOnly::HandedOn),
            false => Some(NameOnly::Kind),
        };
        found.by_name_only.extend(why.map(|why| (at, why)));
        let Body::Taken(taken) = &end.body else {
            continue;
        };
        let is_new = says_new.contains(&(end.road.name, end.side));
        let hidden = hides(&lists.gaps, end, false)
            .or_else(|| hides(&lists.gaps, end, true).filter(|_| is_new));
        let is_whole = others.len() == senders.len() && hidden.is_none();
        // One sender may give a message in more than one way.
        let ways = senders.iter().flat_map(|at| {
            let end = &lists.ends[*at];
            let bodies: Vec<&Body> = match &end.body {
                _ if !end.proven => vec![&Body::NotShown],
                Body::Given(given) if !given.either.is_empty() => given.either.iter().collect(),
                body => vec![body],
            };
            bodies.into_iter().map(|body| (*at, body))
        });
        let (senders, bodies): (Vec<usize>, Vec<&Body>) = ways.unzip();
        // A second receiver handles what this one leaves without having done anything.
        let is_alone = taken.gives_up.is_empty()
            || !senders.iter().any(|sender| {
                let others = index.other_ends(&lists.ends[*sender]);
                let mut others = others.iter().map(|(at, _)| &lists.ends[*at]);
                others.any(|other| (&other.repo, &other.place) != (&end.repo, &end.place))
            });
        let held = match is_alone {
            true => hold(taken, &bodies, is_whole),
            false => {
                let gives_up = Default::default();
                let taken = taken.clone();
                hold(&Taken { gives_up, ..taken }, &bodies, is_whole)
            }
        };
        let is_type = end.road.is_type_of_an_event();
        for part in held.parts {
            let is_new = said.insert((&end.repo, part.path.clone(), part.read.clone()));
            let of = (end.repo.as_str(), &part.path, &part.read);
            if is_type && !is_new || !is_type && unsent.contains(&of) {
                continue;
            }
            // Who waits for an answer may get it from another receiver.
            if part.wrong == Wrong::NotAnswered {
                let all = part.senders.iter().map(|at| &lists.ends[senders[*at]]);
                let mut all = all.map(|sender| index.other_ends(sender).len());
                if all.any(|receivers| receivers != 1) {
                    continue;
                }
            }
            // The code looks which answer it is before it reads this.
            let is_told_apart = |part: &Part| {
                let mut reads = taken.reads.iter().filter(|read| read.path == part.path);
                reads.any(|read| !read.under.is_empty())
            };
            // An answer that says that it failed holds something else.
            if end.road.is_of_answers()
                && part.wrong == Wrong::LeftOut
                && part.instead.is_none()
                && part.senders.len() < senders.len()
                && !is_told_apart(&part)
            {
                found.doubts.push(Doubt {
                    why: Unclear::OtherAnswer,
                    path: part.path,
                    end: at,
                    place: part.read,
                    by: None,
                });
                continue;
            }
            if is_for_another_kind(lists, end, taken, &part.path) {
                found.doubts.push(Doubt {
                    why: Unclear::SomeLeaveOut,
                    path: part.path,
                    end: at,
                    place: part.read,
                    by: None,
                });
                continue;
            }
            if fits_another(lists, index, (at, end), &part, &senders) {
                found.doubts.push(Doubt {
                    why: Unclear::OneOfSeveral,
                    path: part.path,
                    end: at,
                    place: part.read,
                    by: None,
                });
                continue;
            }
            let mut of: Vec<usize> = part.senders.iter().map(|at| senders[*at]).collect();
            of.dedup();
            found.outcomes[at] = Outcome::Differs(found.differences.len());
            found.differences.push(Difference {
                kind: Kind::OtherParts,
                ends: std::iter::once(at).chain(of).collect(),
                alike: None,
                told: None,
                beside: None,
                part: Some(part),
            });
        }
        if is_type {
            let is_open = |path: &Path| held.unclear.iter().any(|(_, open, _)| open == path);
            let reads = taken.reads.iter().filter(|read| !is_open(&read.path));
            of_types.extend(reads.map(|r| (end.repo.as_str(), r.path.clone(), r.place.clone())));
        }
        let doubts = held.unclear.into_iter();
        let hands_on = |path: &Path| {
            let all = senders.iter().zip(&bodies);
            let open = all.filter(|(_, body)| is_open_at(body, taken, path));
            let mut open: Vec<usize> = open.map(|(sender, _)| *sender).collect();
            open.dedup();
            (open.len() == 1 && is_whole).then(|| open[0])
        };
        found.doubts.extend(doubts.map(|(why, path, place)| Doubt {
            by: hands_on(&path).filter(|_| why == Unclear::MayBeGiven),
            why,
            path,
            end: at,
            place,
        }));
    }
    // The types of an event tell what the whole event leaves open.
    found.doubts.retain(|doubt| {
        let end = &lists.ends[doubt.end];
        let of = (end.repo.as_str(), doubt.path.clone(), doubt.place.clone());
        end.road.is_type_of_an_event() || !of_types.contains(&of)
    });
}

/// What doesn't fit where the code doesn't show that one side is of the library:
/// `this.line.emit("resize", cols, rows)` for `(id, cols, rows) => ...`. Something else may have
/// events of this name too, so nothing is said while one end that is proven or one that fits is
/// there.
fn may_not_fit(lists: &Lists, index: &Index<'_>, (at, end): (usize, &End)) -> Option<Vec<Doubt>> {
    let Body::Taken(taken) = &end.body else {
        return None;
    };
    let met = |end: &End| -> Vec<&End> {
        let all = index.other_ends(end).into_iter();
        let all = all.filter(|(_, fit)| *fit == Fit::Yes);
        all.map(|(at, _)| &lists.ends[at]).collect()
    };
    let senders = met(end);
    let is_open = match end.proven {
        true => !senders.iter().any(|sender| sender.proven),
        false => {
            let mut others = senders.iter().flat_map(|sender| met(sender));
            senders.iter().any(|sender| sender.proven) && !others.any(|other| other.proven)
        }
    };
    if !is_open || !end.road.is_of_sockets() {
        return None;
    }
    let bodies = senders.iter().filter(|sender| end.proven || sender.proven);
    let bodies: Vec<&Body> = bodies
        .flat_map(|sender| match &sender.body {
            Body::Given(given) if !given.either.is_empty() => given.either.iter().collect(),
            body => vec![body],
        })
        .collect();
    let parts = hold(taken, &bodies, true).parts.into_iter();
    let parts = parts.filter(|part| part.senders.len() == bodies.len());
    let doubt = parts.map(|part| Doubt {
        why: Unclear::NotProven,
        path: part.path,
        end: at,
        place: part.read,
        by: None,
    });
    Some(doubt.collect())
}

/// Whether a field that is only looked up before the code knows which message it is belongs to
/// another kind of message: `const view = panels[msg.view]; switch (msg.type) { ... }`.
fn is_for_another_kind(lists: &Lists, end: &End, taken: &Taken, path: &Path) -> bool {
    let mut reads = taken.reads.iter().filter(|read| read.path == *path);
    if path.fields.is_empty() || !reads.all(|read| read.is_ahead && read.need == Need::Used) {
        return false;
    }
    lists.ends.iter().any(|other| {
        let is_beside = other.side == Side::Sends
            && other.road == end.road
            && other.channel.fits(&end.channel) != Fit::No;
        match &other.body {
            Body::Given(given) if is_beside => value_at(given, path).is_some(),
            _ => false,
        }
    })
}

/// Whether another task of the same name takes what is wrong for this one: one stands in `try` and
/// the other in `except`.
fn fits_another(
    lists: &Lists,
    index: &Index<'_>,
    (at, end): (usize, &End),
    part: &Part,
    senders: &[usize],
) -> bool {
    if !end.road.has_one_receiver() {
        return false;
    }
    let all = part.senders.iter().map(|sender| senders[*sender]);
    let all: Vec<usize> = all.collect();
    let bodies: Vec<&Body> = all.iter().map(|sender| &lists.ends[*sender].body).collect();
    let others = all.first().map(|sender| &lists.ends[*sender]);
    let others = others
        .map(|sender| index.other_ends(sender))
        .unwrap_or_default();
    others.iter().any(|(other, _)| {
        let fits = match &lists.ends[*other].body {
            Body::Taken(taken) => hold(taken, &bodies, true).parts.is_empty(),
            _ => true,
        };
        *other != at && fits
    })
}

/// Whether a sender gives fields that nothing is said about: the receiver doesn't show what it
/// takes, or it hands on whole what they are in. In a call each value is such a field.
fn is_left_out<'b>(
    body: &Body,
    is_call: bool,
    mut senders: impl Iterator<Item = &'b Body>,
) -> bool {
    let taken = match body {
        Body::Taken(taken) => Some(taken),
        Body::NotShown => None,
        Body::Given(_) => return false,
    };
    senders.any(|sender| {
        let Body::Given(given) = sender else {
            return false;
        };
        let Some(taken) = taken else {
            return given.fields().next().is_some() || is_call && given.has_any();
        };
        given.fields().any(|path| {
            let is_in =
                |outer: &Path| outer.value == path.value && path.fields.starts_with(&outer.fields);
            // Of a field that is read whole, those in it are only read when they are named.
            let is_read = taken.reads.iter().any(|read| {
                read.path.value == path.value && read.path.fields.starts_with(&path.fields)
            });
            !is_read && taken.goes_on.iter().any(is_in)
        })
    })
}

/// What is read only for types that nobody sends. That the type is missing says it all.
fn of_types_nobody_sends<'l>(
    lists: &'l Lists,
    found: &Comparison,
) -> HashSet<(&'l str, &'l Path, &'l Place)> {
    let mut unsent = HashSet::new();
    let mut others = HashSet::new();
    for (end, outcome) in lists.ends.iter().zip(&found.outcomes) {
        let Body::Taken(taken) = &end.body else {
            continue;
        };
        if !end.road.is_type_of_an_event() {
            continue;
        }
        let nobody = matches!(outcome, Outcome::Differs(at)
            if found.differences[*at].kind == Kind::NobodySends);
        let all = if nobody { &mut unsent } else { &mut others };
        let reads = taken.reads.iter();
        all.extend(reads.map(|read| (end.repo.as_str(), &read.path, &read.place)));
    }
    unsent.retain(|read| !others.contains(read));
    unsent
}

/// Whether two ends of which only one shows its name can be of one message: what the receiver
/// can't do without is given.
fn may_be_two_ends(one: &End, other: &End) -> bool {
    let is_known = |end: &End| end.name.plain().is_some();
    let says_nothing = |end: &End| end.name == Pattern::any() || end.name == Pattern::open();
    let is_one = is_known(one) && says_nothing(other) || is_known(other) && says_nothing(one);
    if !is_one || !one.road.is_of_sockets() {
        return true;
    }
    match (&one.body, &other.body) {
        (Body::Taken(taken), Body::Given(given)) | (Body::Given(given), Body::Taken(taken)) => {
            may_be_for(taken, given)
        }
        _ => true,
    }
}

/// The ends by road, side and name.
pub(super) struct Index<'l> {
    ends: &'l [End],
    plain: HashMap<(&'static str, Side, &'l str), Vec<usize>>,
    others: HashMap<(&'static str, Side), Vec<usize>>,
    /// The ends whose own name is no plain text look at all of the other side.
    all: HashMap<(&'static str, Side), Vec<usize>>,
    /// The sides that the code has at all.
    sides: HashSet<(&'static str, Side)>,
}

impl<'l> Index<'l> {
    pub(super) fn new(ends: &'l [End]) -> Self {
        let mut index = Index {
            ends,
            plain: HashMap::new(),
            others: HashMap::new(),
            all: HashMap::new(),
            sides: HashSet::new(),
        };
        for (at, end) in ends.iter().enumerate() {
            let road = (end.road.name, end.side);
            // An app may use a name of the library too (`ping`), so it can still be met. It shows
            // nothing of the other side.
            if end.other_end != OtherEnd::TheLibrary {
                index.sides.insert(road);
            }
            if matches!(end.other_end, OtherEnd::NotStarted(_)) || end.is_anything() {
                continue;
            }
            if end.other_end != OtherEnd::TheLibrary {
                index.all.entry(road).or_default().push(at);
            }
            match end.name.plain() {
                Some(name) => index
                    .plain
                    .entry((road.0, road.1, name))
                    .or_default()
                    .push(at),
                None => index.others.entry(road).or_default().push(at),
            }
        }
        index
    }

    /// The ends on the other side of the road that may be the other end, with how sure it is.
    pub(super) fn other_ends(&self, end: &End) -> Vec<(usize, Fit)> {
        let road = (end.road.name, end.side.other());
        let near: Vec<usize> = match end.name.plain() {
            Some(name) => {
                let plain = self.plain.get(&(road.0, road.1, name));
                let others = self.others.get(&road);
                plain.into_iter().chain(others).flatten().copied().collect()
            }
            None => self.all.get(&road).cloned().unwrap_or_default(),
        };
        near.into_iter()
            .map(|at| {
                let other = &self.ends[at];
                let channel = end.channel.fits(&other.channel);
                let is_not_shown = end.channel.is_open() || other.channel.is_open();
                let channel = match end.road.names_say_enough && is_not_shown {
                    true => Fit::Yes,
                    false => channel,
                };
                (at, end.name.fits(&other.name).min(channel))
            })
            .filter(|(at, fit)| *fit != Fit::No && may_be_two_ends(end, &self.ends[*at]))
            .collect()
    }

    /// Whether the channel is one that only this side knows, while the other side has none that
    /// only it knows: then its other side runs somewhere else.
    fn is_channel_of_others(&self, end: &End) -> bool {
        if !end.road.names_say_enough || end.channel.plain().is_none() {
            return false;
        }
        // Who sends on this road receives on the one back.
        let of = |side: Side| {
            let there = self.all.get(&(end.road.name, side));
            let back = end.road.back.and_then(|b| self.all.get(&(b, side.other())));
            let all = there.into_iter().chain(back).flatten();
            let all = all.map(|at| &self.ends[*at]);
            all.filter(|end| end.proven).map(|end| &end.channel)
        };
        let meets = |channel: &Pattern, side: Side| of(side).any(|c| c.overlaps(channel));
        let other = end.side.other();
        !meets(&end.channel, other) && of(other).all(|channel| meets(channel, end.side))
    }

    /// What becomes of an end by itself, or `None` when it has no other end and should have one.
    /// `says_new` tells whether what a build wrote may hide the other end.
    fn alone(&self, end: &End, gaps: &[Gap], says_new: impl Fn(&End) -> bool) -> Option<Outcome> {
        if end.other_end == OtherEnd::TheLibrary {
            return Some(Outcome::Silent(Silence::TheLibrary));
        }
        if let OtherEnd::NotStarted(why) = end.other_end {
            return Some(Outcome::NotCompared(Reason::Outside(why)));
        }
        if end.is_anything() {
            return Some(Outcome::NotCompared(Reason::NotProven));
        }
        let others = self.other_ends(end);
        if others.iter().any(|(_, fit)| *fit == Fit::Yes) {
            return Some(Outcome::Met);
        }
        if end.other_end == OtherEnd::NotNeeded {
            return Some(Outcome::Silent(Silence::NotNeeded));
        }
        // It may be the other end of something and says nothing of itself.
        if !end.proven && end.road.names_say_enough {
            return Some(Outcome::NotCompared(Reason::NotProven));
        }
        let reason = if let OtherEnd::Outside(why) = end.other_end {
            Reason::Outside(why)
        } else if end.name.is_open()
            || (end.channel.is_open() && !others.is_empty() && !end.road.names_say_enough)
        {
            end.not_shown
                .map_or(Reason::BuiltAtRunTime, Reason::NotShown)
        } else if let Some((other, _)) = others.first() {
            let other = &self.ends[*other];
            Reason::MayBe {
                repo: other.repo.clone(),
                place: other.place.clone(),
                why: other.not_shown,
            }
        } else if !end.proven {
            Reason::NotProven
        } else if let Some(gap) =
            hides(gaps, end, false).or_else(|| hides(gaps, end, true).filter(|_| says_new(end)))
        {
            Reason::NotRead {
                repo: gap.repo.clone(),
                place: gap.place.clone(),
                why: gap.why.clone(),
            }
        } else if !self.sides.contains(&(end.road.name, end.side.other()))
            || self.is_channel_of_others(end)
        {
            Reason::NoOtherSide
        } else {
            return None;
        };
        Some(Outcome::NotCompared(reason))
    }
}

/// The first gap that may hide the other end, of those a build wrote or of the others.
pub(super) fn hides<'g>(gaps: &'g [Gap], end: &End, is_built: bool) -> Option<&'g Gap> {
    let mut gaps = gaps.iter().filter(|gap| gap.is_built == is_built);
    gaps.find(|gap| gap.may_hide_other_end_of(end))
}

/// The sides of roads whose other ends may stand in what a build wrote: most of their names have
/// no other end in the written code. When only a few have none, the build was made of that code,
/// and these few are what is wrong.
pub(super) fn built_that_says_new(
    index: &Index<'_>,
    lists: &Lists,
) -> HashSet<(&'static str, Side)> {
    if !lists.gaps.iter().any(|gap| gap.is_built) {
        return HashSet::new();
    }
    let mut names: HashMap<(&'static str, Side), [HashSet<&Pattern>; 2]> = HashMap::new();
    for end in &lists.ends {
        let outcome = index.alone(end, &lists.gaps, |_| false);
        let is_left = match outcome {
            None => true,
            Some(Outcome::Met) => false,
            Some(_) => continue,
        };
        let of = names.entry((end.road.name, end.side)).or_default();
        of[usize::from(is_left)].insert(&end.name);
    }
    let few = |[met, left]: &[HashSet<&Pattern>; 2]| left.len() <= met.len();
    let new = names.into_iter().filter(|(_, of)| !few(of));
    new.map(|(side, _)| side).collect()
}

/// Whether the message is a second name for work that another name reaches.
fn same_handler_is_met(lists: &Lists, outcomes: &[Outcome], at: usize) -> bool {
    let end = &lists.ends[at];
    end.side == Side::Receives
        && end.handler.is_some()
        && lists.ends.iter().zip(outcomes).any(|(other, outcome)| {
            *outcome == Outcome::Met
                && other.side == Side::Receives
                && other.road == end.road
                && other.repo == end.repo
                && other.handler == end.handler
        })
}

/// The ends that only a text with their channel keeps open, when an end with nearly the same name
/// stands on the other side of that very channel. Two loose ends in code say more than a text that
/// may be anything, so a person decides.
fn alike_beside_a_text(lists: &Lists, left: &[usize], outcomes: &[Outcome]) -> Vec<usize> {
    let is_open = |(at, outcome): &(usize, &Outcome)| {
        let end = &lists.ends[*at];
        let mut hides = lists.gaps.iter().filter(|g| g.may_hide_other_end_of(end));
        matches!(outcome, Outcome::NotCompared(Reason::NotRead { .. }))
            && hides.all(|gap| gap.is_channel_in_text)
    };
    let open = outcomes.iter().enumerate().filter(is_open);
    let open: BTreeSet<usize> = open.map(|(at, _)| at).collect();
    if open.is_empty() {
        return Vec::new();
    }
    let all: Vec<usize> = open.iter().copied().chain(left.iter().copied()).collect();
    let found = differences(lists, &all, outcomes);
    let is_on_its_channel = |difference: &&Difference| {
        let of = |ends: &[usize]| ends.first().map(|end| &lists.ends[*end].channel);
        let alike = difference.alike.as_ref();
        let alike = alike.filter(|a| matches!(a.why, Like::Spelling | Like::Writing));
        let other = alike.and_then(|alike| of(&alike.ends));
        of(&difference.ends)
            .zip(other)
            .is_some_and(|(one, other)| one.fits(other) == Fit::Yes)
    };
    let ends = found.iter().filter(is_on_its_channel).flat_map(|d| &d.ends);
    ends.copied().filter(|end| open.contains(end)).collect()
}

/// The ends that are nothing to wonder about without their other end, and that no loose end on the
/// other side looks meant for.
fn with_one_end(lists: &Lists, outcomes: &[Outcome]) -> BTreeSet<usize> {
    let ends = lists.ends.iter().zip(outcomes).enumerate();
    let loose = ends.filter(|(_, (end, outcome))| {
        end.road.may_have_one_end() && !matches!(outcome, Outcome::Met | Outcome::Silent(_))
    });
    let loose: Vec<(usize, &End)> = loose.map(|(at, (end, _))| (at, end)).collect();
    let is_alone = |(_, end): &&(usize, &End)| {
        let mut others = loose.iter().filter(|(_, other)| {
            other.side != end.side && other.road == end.road && !other.name.is_open()
        });
        !others.any(|(_, other)| near::meant_for(end, other).is_some())
    };
    loose.iter().filter(is_alone).map(|(at, _)| *at).collect()
}

/// All ends of one name that have no other end.
struct Group<'l> {
    end: &'l End,
    /// Whether it is a difference, and not only something that looks like the other half of one.
    is_left: bool,
    ends: Vec<usize>,
    alike: Option<(Like, usize)>,
}

/// `left` are the ends without another end. One that was not compared may be what one of them was
/// meant for.
fn differences(lists: &Lists, left: &[usize], outcomes: &[Outcome]) -> Vec<Difference> {
    if left.is_empty() {
        return Vec::new();
    }
    let left: BTreeSet<usize> = left.iter().copied().collect();
    let is_not_started = |end: &End| matches!(end.other_end, OtherEnd::NotStarted(_));
    let is_open = |at: usize| match &outcomes[at] {
        Outcome::NotCompared(Reason::NotProven) => !lists.ends[at].proven,
        Outcome::NotCompared(Reason::NotRead { .. }) => true,
        _ => is_not_started(&lists.ends[at]),
    };
    let mut groups: Vec<Group<'_>> = Vec::new();
    let mut known: HashMap<(Side, &str, &Pattern, &Pattern, bool, bool), usize> = HashMap::new();
    for (at, end) in lists.ends.iter().enumerate() {
        let is_left = left.contains(&at);
        if !is_left && !is_open(at) {
            continue;
        }
        let key = (
            end.side,
            end.road.name,
            &end.channel,
            &end.name,
            is_left,
            is_not_started(end),
        );
        let group = *known.entry(key).or_insert_with(|| {
            groups.push(Group {
                end,
                is_left,
                ends: Vec::new(),
                alike: None,
            });
            groups.len() - 1
        });
        groups[group].ends.push(at);
    }

    let mut pairs = pairs(&groups);
    // The same side first, then the closest spelling, then the order of the code.
    pairs.sort();
    for (distance, sender, receiver) in pairs {
        if groups[sender].alike.is_some() || groups[receiver].alike.is_some() {
            continue;
        }
        let why = match distance {
            None => Like::SameSide,
            Some(_) if groups[sender].end.road.may_have_one_end() => Like::LooseToo,
            Some(_) if is_not_started(groups[receiver].end) => Like::NotStarted,
            Some(_) if is_one_word(groups[sender].end, groups[receiver].end) => Like::Writing,
            Some(_) => Like::Spelling,
        };
        groups[sender].alike = Some((why, receiver));
        groups[receiver].alike = Some((why, sender));
    }
    // The groups stand in the order of the ends.
    let mut count = 0;
    let difference_of: Vec<Option<usize>> = groups
        .iter()
        .map(|group| {
            count += usize::from(group.is_left);
            group.is_left.then(|| count - 1)
        })
        .collect();
    let left = groups.iter().filter(|g| g.is_left);
    let first_in = |texts: &[Gap], end: &End| {
        let of = texts.iter().find(|t| t.may_hide_other_end_of(end))?;
        Some((of.repo.clone(), of.place.clone()))
    };
    left.map(|group| Difference {
        kind: match group.end.side {
            Side::Sends => Kind::NobodyReceives,
            Side::Receives => Kind::NobodySends,
        },
        ends: group.ends.clone(),
        alike: group.alike.map(|(why, other)| Alike {
            why,
            ends: groups[other].ends.clone(),
            difference: difference_of[other],
        }),
        told: first_in(&lists.told, group.end),
        beside: first_in(&lists.beside, group.end),
        part: None,
    })
    .collect()
}

/// A sender and a receiver that were meant for each other: with no distance when they stand on
/// the same side of a connection, else with the number of letters that differ.
fn pairs(groups: &[Group<'_>]) -> Vec<(Option<usize>, usize, usize)> {
    let of = |side: Side| -> Vec<usize> {
        (0..groups.len())
            .filter(|g| groups[*g].end.side == side)
            .collect()
    };
    let (senders, receivers) = (of(Side::Sends), of(Side::Receives));
    if senders.len().saturating_mul(receivers.len()) > MAX_PAIRS {
        return Vec::new();
    }
    let mut found = Vec::new();
    for sender in &senders {
        for receiver in &receivers {
            let (one, other) = (groups[*sender].end, groups[*receiver].end);
            if !groups[*sender].is_left && !groups[*receiver].is_left {
                continue;
            }
            // One name that nothing starts is no name with a mistake in it.
            if matches!(other.other_end, OtherEnd::NotStarted(_))
                && one.name.fits(&other.name) != Fit::Yes
            {
                continue;
            }
            if one.road.name == other.road.name && one.road.may_have_one_end() {
                if let Some(distance) = near::meant_for(one, other) {
                    found.push((Some(distance), *sender, *receiver));
                }
            } else if one.road.name == other.road.name {
                let channel = distance(&one.channel, &other.channel);
                let name = distance(&one.name, &other.name);
                if let (Some(channel), Some(name)) = (channel, name) {
                    found.push((Some(channel + name), *sender, *receiver));
                }
            } else if one.road.back == Some(other.road.name)
                && one.name.fits(&other.name) == Fit::Yes
                && one.channel.overlaps(&other.channel)
            {
                found.push((None, *sender, *receiver));
            }
        }
    }
    found
}

fn is_one_word(one: &End, other: &End) -> bool {
    let letters = |end: &End| -> String {
        let name = end.name.to_string();
        let letters = name.chars().filter(|c| c.is_alphanumeric());
        letters.flat_map(char::to_lowercase).collect()
    };
    one.channel.overlaps(&other.channel) && letters(one) == letters(other)
}

fn distance(one: &Pattern, other: &Pattern) -> Option<usize> {
    if one.fits(other) == Fit::Yes {
        return Some(0);
    }
    near::distance(&one.to_string(), &other.to_string())
}
