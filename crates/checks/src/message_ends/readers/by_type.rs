//! A message of Socket.IO that says in a field of its own what it is:
//! `io.emit("update", { type: "paid", ... })`. Where a receiver of the event tells these names
//! apart, each is a message of its own, on the channel `update.type`.

use std::collections::{BTreeMap, BTreeSet};

use super::socket_io::{TO_APP, TO_SERVER};
use crate::client_server::Place;
use crate::message_ends::fields::kinds::is_on_the_way;
use crate::message_ends::fields::{Body, Path, Read, When};
use crate::message_ends::form::{ByType, End, Gap, Lists, OtherEnd, Road, Side};
use crate::message_ends::pattern::{Fit, Pattern, Piece};

const TYPE_TO_APP: Road = Road {
    name: "Socket.IO messages by type, server to app",
    back: Some("Socket.IO messages by type, app to server"),
    any_case: false,
    takes_whole_channels: false,
    names_say_enough: false,
    signs: &["emit"],
};
const TYPE_TO_SERVER: Road = Road {
    name: "Socket.IO messages by type, app to server",
    back: Some("Socket.IO messages by type, server to app"),
    any_case: false,
    takes_whole_channels: false,
    names_say_enough: false,
    signs: &["emit"],
};
/// The roads that this adds.
pub(super) const ROADS: [Road; 2] = [TYPE_TO_APP, TYPE_TO_SERVER];
const SEES_EVERY: &str = "a function that sees every message may handle it";
const ONE_TYPE: &str =
    "the receiver asks for one type only, and the others may be nothing to it on purpose";

fn road_by_type(road: Road) -> Road {
    match road == TO_APP {
        true => TYPE_TO_APP,
        false => TYPE_TO_SERVER,
    }
}

/// The fields that say nothing else than what a message is.
const SURE_KEYS: &[&str] = &[
    "type",
    "event",
    "action",
    "op",
    "kind",
    "cmd",
    "command",
    "messageType",
    "eventType",
];

/// Adds the ends of the events whose messages have types.
pub(super) fn add(lists: &mut Lists) {
    let all = std::mem::take(&mut lists.by_type);
    let mut events: BTreeSet<(&'static str, String)> = BTreeSet::new();
    for one in all.iter().filter(|one| one.end.name.plain().is_some()) {
        if let Some(event) = one.event.plain() {
            events.insert((one.end.road.name, event.to_string()));
        }
    }
    for (road, event) in events {
        let road = match road == TO_APP.name {
            true => TO_APP,
            false => TO_SERVER,
        };
        Event::of(&all, road, &event).add(lists, &all);
    }
}

/// One event, and what its ends say of the types.
struct Event<'a> {
    name: Pattern,
    road: Road,
    takers: Vec<&'a End>,
    givers: Vec<&'a End>,
    /// The types that receivers tell apart, by the field.
    names: BTreeMap<&'a Pattern, BTreeSet<&'a Pattern>>,
}

/// A read of a field, wherever it is found.
type At = (Path, Place);

impl<'a> Event<'a> {
    fn of(all: &'a [ByType], road: Road, event: &str) -> Self {
        let name = Pattern::text(event);
        let of = |side: Side| {
            let of_it = all.iter().filter(|one| {
                one.end.side == side && one.end.road == road && one.event.fits(&name) != Fit::No
            });
            of_it.map(|one| &one.end).collect::<Vec<&End>>()
        };
        let (takers, givers) = (of(Side::Receives), of(Side::Sends));
        let mut names: BTreeMap<&Pattern, BTreeSet<&Pattern>> = BTreeMap::new();
        for end in takers.iter().filter(|end| end.name.plain().is_some()) {
            names.entry(&end.channel).or_default().insert(&end.name);
        }
        // When no sender shows the field, the comparison of the fields says so already.
        names.retain(|key, _| givers.iter().any(|end| end.channel == **key));
        Event {
            name,
            road,
            takers,
            givers,
            names,
        }
    }

    fn channel(&self, key: &Pattern) -> Pattern {
        let first = Piece::Text(format!("{}.", self.name.plain().unwrap_or_default()));
        Pattern::new(std::iter::once(first).chain(key.pieces().iter().cloned()))
    }

    /// Fields with several types that no receiver tells apart where the code shows it.
    fn not_told_apart(&self) -> BTreeSet<&'a Pattern> {
        let mut found: BTreeMap<&Pattern, BTreeSet<&Pattern>> = BTreeMap::new();
        for end in self.givers.iter().filter(|end| end.name.plain().is_some()) {
            let key = end.channel.plain().and_then(|key| key.rsplit('.').next());
            if key.is_some_and(|key| SURE_KEYS.contains(&key)) {
                found.entry(&end.channel).or_default().insert(&end.name);
            }
        }
        found.retain(|key, types| types.len() > 1 && !self.names.contains_key(key));
        found.into_keys().collect()
    }

    fn add(self, lists: &mut Lists, all: &[ByType]) {
        let not_told_apart = self.not_told_apart();
        if self.names.is_empty() && not_told_apart.is_empty() {
            return;
        }
        let added = road_by_type(self.road);
        let (always, of_key) = self.reads_of_the_event(lists, all);
        // A function that every message goes to may do something for a type that no branch has.
        let is_every = |end: &&&End| end.name.plain().is_none();
        let every: Vec<Gap> = self
            .takers
            .iter()
            .filter(is_every)
            .map(|end| Gap {
                repo: end.repo.clone(),
                place: end.place.clone(),
                why: SEES_EVERY.to_string(),
                side: Some(Side::Receives),
                road: Some(added.name),
                channel: self.channel(&end.channel),
                name: Pattern::any(),
                is_channel_in_text: false,
                is_built: false,
            })
            .collect();
        for end in self.takers.iter().chain(&self.givers) {
            let is_named = end.name.plain().is_some();
            let is_added = match (self.names.get(&end.channel), end.side) {
                (Some(_), Side::Sends) => true,
                (Some(_), Side::Receives) => is_named,
                // The field isn't shown either.
                (None, Side::Sends) if end.channel.plain().is_none() => !self.names.is_empty(),
                (None, Side::Sends) => {
                    is_named && not_told_apart.contains(&end.channel) && !every.is_empty()
                }
                (None, Side::Receives) => false,
            };
            if !is_added {
                continue;
            }
            let mut end = End {
                road: added,
                channel: self.channel(&end.channel),
                other_end: match (end.side, self.names.get(&end.channel)) {
                    (Side::Sends, Some(types)) if types.len() < 2 => OtherEnd::Outside(ONE_TYPE),
                    _ => end.other_end.clone(),
                },
                ..(*end).clone()
            };
            if let Body::Taken(taken) = &mut end.body {
                let is_new =
                    |read: &Read| !always.contains(&(read.path.clone(), read.place.clone()));
                taken.reads.retain(is_new);
                taken.reads.extend(of_key.iter().cloned());
            }
            if !lists.ends.contains(&end) {
                lists.ends.push(end);
            }
        }
        // What may hide an end of the event may hide one of its types.
        let hides = |gap: &&Gap| gap.road == Some(self.road.name) && gap.name.overlaps(&self.name);
        let gaps = lists.gaps.iter().filter(hides).map(|gap| Gap {
            road: Some(added.name),
            channel: self.channel(&Pattern::open()),
            name: Pattern::any(),
            ..gap.clone()
        });
        let gaps: Vec<Gap> = gaps.chain(every).collect();
        lists.gaps.extend(gaps);
    }

    /// What the receivers read whatever the type is, and where they read the type itself.
    fn reads_of_the_event(&self, lists: &Lists, all: &[ByType]) -> (BTreeSet<At>, Vec<Read>) {
        let mut always = BTreeSet::new();
        let mut of_key = Vec::new();
        let is_of_key = |path: &Path| {
            let mut keys = self.names.keys().filter_map(|key| key.plain());
            keys.any(|key| is_on_the_way(path, key))
        };
        let of_types: BTreeSet<_> = all.iter().map(|one| (&one.of.0, &one.of.1)).collect();
        for end in &lists.ends {
            let is_it =
                end.side == Side::Receives && end.road == self.road && end.name == self.name;
            let Body::Taken(taken) = &end.body else {
                continue;
            };
            for read in taken.reads.iter().filter(|_| is_it) {
                if is_of_key(&read.path) && of_types.contains(&(&end.repo, &end.place)) {
                    of_key.push(read.clone());
                }
                if read.when != When::ByMessage {
                    always.insert((read.path.clone(), read.place.clone()));
                }
            }
        }
        (always, of_key)
    }
}
