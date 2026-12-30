//! The fields of messages that go through functions of the app's own.
//!
//! What happens to a message on the way isn't shown. But when nearly every field that is read is
//! also given, messages arrive as they were sent. Then a field that nobody gives is missing. Not
//! when several names lack the same one, or when some code puts a field of this name into an
//! object: it may be put in on the way.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use super::own_functions::{Asked, Names};
use crate::client_server::syntax::module::{Binding, Module};
use crate::client_server::syntax::plain_key;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::Place;
use crate::message_ends::fields::kinds::{HOLDERS, KEYS};
use crate::message_ends::fields::{Body, Fields, Given, Need, Read, Shape, Taken};
use crate::message_ends::form::End;

/// With fewer fields than this that fit it may be a coincidence.
const FEWEST: usize = 4;

/// What one place takes of the messages with one name.
#[derive(Debug, Clone)]
pub(super) struct Of {
    /// The field with the name. `None` when it stands beside the message.
    pub(super) key: Option<String>,
    pub(super) taken: Taken,
}

/// What is known of the messages: the bodies of the senders by their number, and the receivers.
#[derive(Default)]
pub(super) struct Known<'a> {
    pub(super) given: HashMap<usize, Body>,
    pub(super) taken: HashMap<&'a str, Vec<(&'a str, &'a Place, Taken)>>,
}

/// `{ ...message, room }` and `message.room = room`: `room` may be put into any message.
pub(super) fn put_in(module: &Module<'_>, node: NodeId, found: &mut HashSet<String>) {
    let tree = &module.tree;
    match tree.kind(node) {
        "object" => {
            let is_more = |part: &NodeId| tree.is(*part, "spread_element");
            if !tree.children(node).any(|part| is_more(&part)) {
                return;
            }
            for part in tree.children(node) {
                let key = match tree.kind(part) {
                    "pair" => tree.child(part, "key"),
                    "shorthand_property_identifier" => Some(part),
                    _ => None,
                };
                found.extend(key.map(|key| plain_key(tree.text(key)).to_string()));
            }
        }
        "assignment_expression" => {
            let left = tree.child(node, "left");
            let of = left.and_then(|left| tree.child(left, "object"));
            if let Some(left) = left.filter(|_| of.is_some_and(|of| is_got(module, of))) {
                let key = tree
                    .child(left, "property")
                    .or_else(|| tree.child(left, "index"));
                found.extend(key.map(|key| plain_key(tree.text(key)).to_string()));
            }
        }
        _ => {}
    }
}

/// Whether a name holds something that its function didn't make itself.
fn is_got(module: &Module<'_>, node: NodeId) -> bool {
    let tree = &module.tree;
    if !tree.is(node, "identifier") {
        return false;
    }
    match module.binding(tree.text(node), node) {
        Some(Binding::Value(value)) => {
            let value = module.bare(*value);
            let mut parts = tree.children(value);
            match tree.kind(value) {
                "object" => parts.any(|part| tree.is(part, "spread_element")),
                // `JSON.parse(text)`, `Object.assign({}, message)`
                "call_expression" => {
                    let called = tree.child(value, "function").map_or("", |f| tree.text(f));
                    called.to_lowercase().contains("parse") || called == "Object.assign"
                }
                "identifier" | "as_expression" => true,
                _ => false,
            }
        }
        Some(Binding::Param(_) | Binding::Taken { .. } | Binding::Other) => true,
        // A name of the page: `window.message = ...`
        _ => false,
    }
}

/// The senders of `names`, by their number in `ends`, beside the places that ask for them.
pub(super) fn known<'a>(
    ends: &[End],
    senders: &BTreeMap<&'a str, Vec<usize>>,
    asked: &[&'a Asked],
    names: &Names,
) -> Known<'a> {
    let mut by_road: BTreeMap<&str, Vec<Message<'a>>> = BTreeMap::new();
    let sides = sides(ends, senders);
    for (name, all) in senders {
        let roads: BTreeSet<&str> = all
            .iter()
            .map(|at| sides.get(&sent_at(&ends[*at])).copied().flatten())
            .collect::<Option<_>>()
            .unwrap_or_default();
        let Some(road) = roads.first().filter(|_| roads.len() == 1) else {
            continue;
        };
        let taken = asked
            .iter()
            .filter(|one| one.roads.contains(road))
            .flat_map(|one| {
                let own = one.names.iter().filter(|(own, ..)| own == name);
                own.filter_map(|(_, place, of)| Some((one.repo.as_str(), place, of.as_ref()?)))
            });
        let mut found: Option<(Option<&str>, Message<'a>)> = None;
        for (repo, place, of) in taken {
            let key = of.key.as_deref();
            if let Some((_, message)) = found.as_mut().filter(|(known, _)| *known == key) {
                message.taken.push((repo, place, &of.taken));
                continue;
            }
            // A place that gets it in another form gets one that is made on the way.
            let given = all.iter().map(|at| {
                let same = all.iter().map(|at| &ends[*at]);
                let same = same.filter(|other| sent_at(other) == sent_at(&ends[*at]));
                Some((*at, arrives(shown(&ends[*at], same), key)?))
            });
            let given = given.collect::<Option<Vec<_>>>();
            if let Some(given) = given.filter(|_| found.is_none()) {
                let taken = vec![(repo, place, &of.taken)];
                found = Some((key, Message { name, given, taken }));
            }
        }
        by_road
            .entry(road)
            .or_default()
            .extend(found.map(|(_, message)| message));
    }
    let mut found = Known::default();
    for (road, all) in by_road {
        let added = names.added.get(road);
        let may_be_put_in = |field: &String| {
            names.put_in.contains(field)
                || added.is_some_and(|added| added.any || added.fields.contains(field))
        };
        let mut met: HashSet<(&str, String)> = HashSet::new();
        let mut lost: BTreeMap<String, HashSet<&str>> = BTreeMap::new();
        for message in &all {
            for path in message.paths() {
                match message.lacks(path) {
                    Has::It => {
                        met.insert((message.name, path.join(".")));
                    }
                    Has::Not(field) => {
                        lost.entry(field).or_default().insert(message.name);
                    }
                    Has::NotKnown => {}
                }
            }
        }
        let missing: usize = lost.values().map(HashSet::len).sum();
        if met.len() < FEWEST || missing > (met.len() / 4).max(1) {
            continue;
        }
        let given = all.iter().flat_map(|message| &message.given);
        let given = given.filter_map(|(_, given)| match given.values.first() {
            Some(Shape::Fields(fields)) => Some(fields.all.keys().cloned()),
            _ => None,
        });
        let some_give: HashSet<String> = given.flatten().collect();
        for message in all {
            let may: BTreeSet<String> = message
                .paths()
                .filter_map(|path| match message.lacks(path) {
                    Has::Not(field) => Some(field),
                    _ => None,
                })
                .filter(|field| lost[field].len() > 1 || may_be_put_in(field))
                .collect();
            for (at, mut given) in message.given {
                given.values.iter_mut().for_each(|shape| allow(shape, &may));
                found.given.insert(at, Body::Given(given));
            }
            let taken = message.taken.into_iter();
            let taken = taken.map(|(repo, place, taken)| {
                let mut taken = taken.clone();
                // `if (message.to && message.to !== me) return;` in front of the `switch`
                taken.reads.retain(|read| {
                    let field = read.path.fields.first();
                    !(read.is_ahead && field.is_some_and(|field| some_give.contains(field)))
                });
                (repo, place, taken)
            });
            found.taken.insert(message.name, taken.collect());
        }
    }
    found
}

/// One call may run two functions, and only one of them shows what it does with the message. What
/// the call gives is the same.
fn shown<'e>(end: &'e End, same: impl Iterator<Item = &'e End>) -> &'e Body {
    let is_shown = |body: &Body| match body {
        Body::Given(given) => given
            .values
            .iter()
            .any(|shape| !matches!(shape, Shape::Unknown | Shape::Got(_))),
        _ => false,
    };
    let mut same = same.filter(|other| is_shown(&other.body));
    let better = same.next().filter(|_| !is_shown(&end.body));
    better.map_or(&end.body, |better| &better.body)
}

fn sent_at(end: &End) -> (&str, &str, u32) {
    (&end.repo, &end.place.file, end.place.line)
}

/// The road of each place that sends. One whose side isn't shown was read once for each side: it
/// has that of the other places of its file.
fn sides<'e>(
    ends: &'e [End],
    senders: &BTreeMap<&str, Vec<usize>>,
) -> HashMap<(&'e str, &'e str, u32), Option<&'static str>> {
    let mut all: BTreeMap<(&str, &str, u32), BTreeSet<&'static str>> = BTreeMap::new();
    for end in senders.values().flatten().map(|at| &ends[*at]) {
        all.entry(sent_at(end)).or_default().insert(end.road.name);
    }
    let mut of_file: HashMap<(&str, &str), BTreeSet<&'static str>> = HashMap::new();
    for ((repo, file, _), roads) in all.iter().filter(|(_, roads)| roads.len() == 1) {
        of_file.entry((*repo, *file)).or_default().extend(roads);
    }
    let one = |roads: &BTreeSet<&'static str>| match roads.len() {
        1 => roads.first().copied(),
        _ => None,
    };
    let road = |(at, roads): (&(&'e str, &'e str, u32), &BTreeSet<&'static str>)| {
        let road = one(roads).or_else(|| {
            let of = of_file.get(&(at.0, at.1)).and_then(one);
            of.filter(|road| roads.contains(road))
        });
        (*at, road)
    };
    all.iter().map(road).collect()
}

struct Message<'a> {
    name: &'a str,
    given: Vec<(usize, Given)>,
    taken: Vec<(&'a str, &'a Place, &'a Taken)>,
}

enum Has {
    It,
    /// No sender gives this one.
    Not(String),
    NotKnown,
}

impl Message<'_> {
    /// The fields that are read and not only asked for.
    fn paths(&self) -> impl Iterator<Item = &[String]> {
        let reads = self.taken.iter().flat_map(|(_, _, taken)| &taken.reads);
        // What is read before the code looks which message it is needn't be in this one.
        let is_own = |read: &&Read| read.need > Need::Asked && !read.is_ahead;
        let reads = reads.filter(move |read| is_own(read) && read.path.value == 0);
        let paths = reads.map(|read| read.path.fields.as_slice());
        paths.filter(|fields| !fields.is_empty())
    }

    fn lacks(&self, path: &[String]) -> Has {
        let mut found = Has::It;
        for (_, given) in &self.given {
            let mut shape = given.values.first();
            for field in path {
                let Some(Shape::Fields(fields)) = shape else {
                    return Has::NotKnown;
                };
                match fields.all.get(field) {
                    None if fields.open => return Has::NotKnown,
                    None => {
                        found = Has::Not(field.clone());
                        break;
                    }
                    more => shape = more,
                }
            }
        }
        found
    }
}

/// The message as the place gets it that asks. `None` when that isn't known.
fn arrives(body: &Body, key: Option<&str>) -> Option<Given> {
    let Body::Given(given) = body else {
        return None;
    };
    let fields = match given.values.as_slice() {
        [Shape::Fields(fields)] => Some(fields),
        _ => None,
    };
    let own = fields.and_then(|fields| {
        let mut known = KEYS.iter().filter(|key| fields.all.contains_key(**key));
        known.next().copied()
    });
    let is_named = |fields: &Fields| key.is_some_and(|key| fields.all.contains_key(key));
    let given = &Given {
        either: Vec::new(),
        ..given.clone()
    };
    match (key, fields, own) {
        // `switch (message.type)` for `send({ type: "paid", id })`
        (Some(_), Some(fields), _) => is_named(fields).then(|| given.clone()),
        (Some(_), None, _) => None,
        // `(name, data) => ...` for `emit("paid", data)`
        (None, _, None) => Some(given.clone()),
        // The same for `send({ type: "paid", data })`
        (None, Some(fields), Some(own)) => {
            let mut rest = fields.all.iter().filter(|(field, _)| *field != own);
            let (Some((field, shape)), None) = (rest.next(), rest.next()) else {
                return None;
            };
            let is_it = !fields.open && HOLDERS.contains(&field.as_str());
            is_it.then(|| Given {
                values: vec![shape.clone()],
                ..Given::default()
            })
        }
        (None, None, Some(_)) => None,
    }
}

/// Something on the way may put these fields in.
fn allow(shape: &mut Shape, may: &BTreeSet<String>) {
    if let Shape::Fields(fields) = shape {
        fields.may.extend(may.iter().cloned());
        fields.all.values_mut().for_each(|inner| allow(inner, may));
    }
}
