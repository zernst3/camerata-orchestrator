//! Web sockets without a library, where a message says itself what it is. A server that sends on
//! what it got sends each kind that the other side sends: `wss.clients.forEach((client) =>
//! client.send(data))`.

use std::collections::BTreeSet;

use super::{filled, part_of, ways_of, Known};
use crate::client_server::Place;
use crate::message_ends::fields::got::{Form, Gets, Got};
use crate::message_ends::fields::{Body, Given, Shape, Taken};
use crate::message_ends::form::{End, Lists, OtherEnd, Side};
use crate::message_ends::nameless::NAMELESS;
use crate::message_ends::pattern::Pattern;
use crate::message_ends::readers::web_socket::{TO_APP, TO_SERVER};

/// Kinds of messages of one road.
const MAX_KINDS: usize = 200;

/// Puts a sender for each kind in the place of one whose name the code doesn't show, where all
/// kinds are known.
pub(in crate::message_ends) fn add_kinds(lists: &mut Lists) {
    let is_it = |end: &End| {
        matches!(end.road, TO_APP | TO_SERVER)
            && end.side == Side::Sends
            && end.name.is_open()
            && matches!(&end.body, Body::Given(given) if ways_of(given).iter().any(|w| whole(w).is_some()))
    };
    if lists.gets.iter().all(|gets| gets.text.is_none()) || !lists.ends.iter().any(is_it) {
        return;
    }
    let known = Known::new(lists);
    let mut added: Vec<End> = Vec::new();
    let mut receivers: Vec<End> = Vec::new();
    let mut sent_on: Vec<(String, Place)> = Vec::new();
    let mut gone: BTreeSet<usize> = BTreeSet::new();
    for (at, end) in lists.ends.iter().enumerate().filter(|(_, end)| is_it(end)) {
        let Body::Given(given) = &end.body else {
            continue;
        };
        let ways = ways_of(given);
        let kinds = ways.iter().map(|way| known.kinds(end, way, whole(way)?));
        // One that isn't known keeps the place open.
        if let Some(kinds) = kinds.collect::<Option<Vec<_>>>() {
            gone.insert(at);
            for (way, got) in ways.iter().filter_map(|way| Some((way, whole(way)?))) {
                receivers.extend(known.takes_each(end, got));
                if is_followed(way) {
                    let gets = known.gets.get(got.function.as_str()).into_iter().flatten();
                    sent_on.extend(gets.map(|gets| (gets.of.0.clone(), gets.of.2.clone())));
                }
            }
            for kind in kinds.into_iter().flatten() {
                if !added.contains(&kind) {
                    added.push(kind);
                }
            }
        }
    }
    let mut at = 0;
    lists.ends.retain(|_| {
        at += 1;
        !gone.contains(&(at - 1))
    });
    lists.sent_on.extend(sent_on);
    for receiver in receivers {
        if !lists.ends.contains(&receiver) {
            lists.ends.push(receiver);
        }
    }
    let nameless = Pattern::text(NAMELESS);
    let (nameless, named) = added
        .into_iter()
        .partition(|end: &End| end.name == nameless);
    lists.ends.extend::<Vec<End>>(named);
    lists.nameless.extend::<Vec<End>>(nameless);
}

/// Whether nothing else gets the message on the way.
fn is_followed(given: &Given) -> bool {
    match given.values.first() {
        Some(Shape::Got(got)) => !got.is_open,
        Some(Shape::Fields(fields)) => !fields.open && fields.from.iter().all(|got| !got.is_open),
        _ => false,
    }
}

/// The message that is sent on whole, also with more fields.
fn whole(given: &Given) -> Option<&Got> {
    let got = match given.values.first()? {
        Shape::Got(got) => got,
        Shape::Fields(fields) => match fields.from.as_slice() {
            [only] => only,
            _ => return None,
        },
        _ => return None,
    };
    Some(got)
}

impl Known<'_> {
    /// A sender for each kind of message that a function gets, when these are all.
    fn kinds(&self, end: &End, given: &Given, got: &Got) -> Option<Vec<End>> {
        let gets = self.gets.get(got.function.as_str())?.iter();
        let mut gets = gets.filter(|gets| gets.of.0 == end.repo && gets.text.is_some());
        let first = gets.next()?;
        let road = first.of.1;
        // What came on several connections may be of either of them.
        let is_one = gets.all(|other| other.of.1 == road && other.own == first.own);
        let is_whole = got.form == Form::Parsed && got.fields == first.text.as_ref()?.fields;
        (is_one && is_whole).then_some(())?;
        let mut found = Vec::new();
        let senders = self.lists.ends.iter().chain(&self.lists.nameless);
        let senders = senders.filter(|sender| {
            sender.road.name == road && sender.side == Side::Sends && sender.repo == end.repo
        });
        for sender in senders {
            let is_shown = sender.proven
                && matches!(sender.other_end, OtherEnd::InTheCode | OtherEnd::NotNeeded)
                && sender.name.plain().is_some()
                && sender.channel.plain().is_some();
            let Body::Given(message) = &sender.body else {
                return None;
            };
            is_shown.then_some(())?;
            let ways = ways_of(message).into_iter();
            let mut ways = ways.map(|way| filled(given, &|_| part_of(&way, first, got)));
            let mut body = ways.next()?;
            let more: Vec<Given> = ways.collect();
            if !more.is_empty() {
                let all = std::iter::once(body.clone()).chain(more);
                body.either = all.map(Body::Given).collect();
            }
            found.push(End {
                name: sender.name.clone(),
                channel: sender.channel.clone(),
                // The one that sent it first is held against the receivers.
                other_end: OtherEnd::NotNeeded,
                body: Body::Given(body),
                ..end.clone()
            });
        }
        let is_all = !found.is_empty() && found.len() <= MAX_KINDS;
        (is_all && !self.may_have_more(end, road)).then_some(found)
    }

    /// The receivers of a function that takes every message and only sends it on. A reader finds
    /// nothing there that one of them is for.
    fn takes_each(&self, end: &End, got: &Got) -> Vec<End> {
        let gets = self.gets.get(got.function.as_str()).into_iter().flatten();
        let is_known = |gets: &&&Gets| {
            let mut all = self.lists.ends.iter();
            all.any(|end| {
                end.side == Side::Receives && end.repo == gets.of.0 && end.place == gets.of.2
            })
        };
        let missing = gets.filter(|gets| gets.text.is_some() && !is_known(gets));
        let ends = missing.map(|gets| End {
            place: gets.of.2.clone(),
            body: Body::Taken(Taken::default()),
            ..receiver_on(end, gets.of.1)
        });
        ends.collect()
    }

    /// Whether something that isn't read may send more on a road.
    fn may_have_more(&self, end: &End, road: &str) -> bool {
        self.is_hidden(&receiver_on(end, road))
    }
}

/// Something that takes every message of a road.
fn receiver_on(end: &End, road: &str) -> End {
    End {
        side: Side::Receives,
        road: match road == TO_APP.name {
            true => TO_APP,
            false => TO_SERVER,
        },
        channel: Pattern::any(),
        name: Pattern::any(),
        other_end: OtherEnd::NotNeeded,
        ..end.clone()
    }
}
