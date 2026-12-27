//! Holds the two sides against each other. Sees the form and no library.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;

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
    /// Another name with the same handler is sent: a rename that is under way.
    SameHandler,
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
}

/// Why two ends look like each other's other end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Like {
    /// Both stand on the same side of a connection.
    SameSide,
    /// The names differ in a letter or two. It may be one name with a mistake in it, or two
    /// names (`cell.lock`, `cell.unlock`).
    Spelling,
    /// It has the same name, and nothing starts it.
    NotStarted,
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
}

impl Difference {
    /// Whether a person decides: only the spelling says that this and another name are one, a
    /// comment or a document speaks of the name, or a text with the channel was passed over.
    pub fn is_held(&self) -> bool {
        self.told.is_some()
            || self.beside.is_some()
            || self.alike.as_ref().is_some_and(|a| a.why == Like::Spelling)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Comparison {
    /// One for each end, in the order of the lists.
    pub outcomes: Vec<Outcome>,
    pub differences: Vec<Difference>,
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
    for (at, end) in lists.ends.iter().enumerate() {
        let outcome = index.alone(end, &lists.gaps);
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
    left.extend(alike_beside_a_text(lists, &left, &found.outcomes));
    left.sort_unstable();
    found.differences = differences(lists, &left, &found.outcomes);
    for (at, difference) in found.differences.iter().enumerate() {
        for end in &difference.ends {
            found.outcomes[*end] = Outcome::Differs(at);
        }
    }
    found
}

/// The ends by road, side and name.
struct Index<'l> {
    ends: &'l [End],
    plain: HashMap<(&'static str, Side, &'l str), Vec<usize>>,
    others: HashMap<(&'static str, Side), Vec<usize>>,
    /// The ends whose own name is no plain text look at all of the other side.
    all: HashMap<(&'static str, Side), Vec<usize>>,
    /// The sides that the code has at all.
    sides: HashSet<(&'static str, Side)>,
}

impl<'l> Index<'l> {
    fn new(ends: &'l [End]) -> Self {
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
            if matches!(end.other_end, OtherEnd::NotStarted(_)) {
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
    fn other_ends(&self, end: &End) -> Vec<(usize, Fit)> {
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
                let fit = end
                    .name
                    .fits(&other.name)
                    .min(end.channel.fits(&other.channel));
                (at, fit)
            })
            .filter(|(_, fit)| *fit != Fit::No)
            .collect()
    }

    /// What becomes of an end by itself, or `None` when it has no other end and should have one.
    fn alone(&self, end: &End, gaps: &[Gap]) -> Option<Outcome> {
        if end.other_end == OtherEnd::TheLibrary {
            return Some(Outcome::Silent(Silence::TheLibrary));
        }
        if let OtherEnd::NotStarted(why) = end.other_end {
            return Some(Outcome::NotCompared(Reason::Outside(why)));
        }
        let others = self.other_ends(end);
        if others.iter().any(|(_, fit)| *fit == Fit::Yes) {
            return Some(Outcome::Met);
        }
        let reason = if let OtherEnd::Outside(why) = end.other_end {
            Reason::Outside(why)
        } else if end.name.is_open() || (end.channel.is_open() && !others.is_empty()) {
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
        } else if let Some(gap) = gaps.iter().find(|gap| gap.may_hide_other_end_of(end)) {
            Reason::NotRead {
                repo: gap.repo.clone(),
                place: gap.place.clone(),
                why: gap.why.clone(),
            }
        } else if !self.sides.contains(&(end.road.name, end.side.other())) {
            Reason::NoOtherSide
        } else {
            return None;
        };
        Some(Outcome::NotCompared(reason))
    }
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
        let alike = alike.filter(|alike| alike.why == Like::Spelling);
        let other = alike.and_then(|alike| of(&alike.ends));
        of(&difference.ends)
            .zip(other)
            .is_some_and(|(one, other)| one.fits(other) == Fit::Yes)
    };
    let ends = found.iter().filter(is_on_its_channel).flat_map(|d| &d.ends);
    ends.copied().filter(|end| open.contains(end)).collect()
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
            Some(_) if is_not_started(groups[receiver].end) => Like::NotStarted,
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
            if one.road.name == other.road.name {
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

fn distance(one: &Pattern, other: &Pattern) -> Option<usize> {
    if one.fits(other) == Fit::Yes {
        return Some(0);
    }
    near::distance(&one.to_string(), &other.to_string())
}
