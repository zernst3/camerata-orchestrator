//! Supabase Realtime. Broadcast is compared: `channel.send({ type: "broadcast", event })` with
//! `channel.on("broadcast", { event })`. What the database sends by itself is listed and not
//! compared.
//!
//! The words of the library make a broadcast known by its shape, wherever the channel comes from.
//! Only the name of the channel needs the way back to `client.channel(name)`.

use std::collections::{BTreeMap, HashSet};

use super::{Library, Use};
use crate::client_server::app::flow::Act;
use crate::client_server::syntax::At;
use crate::message_ends::code::behind::Callers;
use crate::message_ends::code::{both, By, Channels, Code, Item, Maker, Written};
use crate::message_ends::fields::given::given;
use crate::message_ends::fields::taken::taken;
use crate::message_ends::fields::Body;
use crate::message_ends::form::{End, Lists, OtherEnd, Road, Side};
use crate::message_ends::pattern::{Pattern, Piece};

pub(in crate::message_ends) const BROADCAST: Road = Road {
    name: "Supabase broadcast",
    back: None,
    any_case: true,
    // `event: "*"`
    takes_whole_channels: true,
    names_say_enough: false,
    // `realtime.broadcast_changes`, `/api/broadcast` and the body that it takes.
    signs: &["broadcast", "realtime.send", "topic event payload"],
};
const CHANGES: Road = Road {
    name: "Supabase database changes",
    back: None,
    any_case: false,
    takes_whole_channels: false,
    names_say_enough: false,
    signs: &[],
};
/// An end, and the call that gives its name to a helper.
type Given = (Option<By>, End);

/// Names followed for one channel. Past them its name counts as built at run time.
const MAX_NAMES: usize = 8;

pub(super) const LIBRARY: Library = Library {
    read,
    settle: |_| {},
    roads: &[BROADCAST],
    // A broadcast is known by its shape, whatever gives the client.
    family: "",
    follows: |_, _| Use::Harmless,
};

fn read(code: &Code<'_, '_>, lists: &mut Lists) {
    if !code.uses_package(is_supabase) && !code.has_hidden_imports() {
        return;
    }
    let channels = channels(code, lists);
    for call in code.calls() {
        let Some((object, method)) = code.method(call) else {
            continue;
        };
        if !matches!(method, "on" | "send" | "httpSend") {
            continue;
        }
        let known = channels.get(&call);
        if known.is_none() && !may_be_channel(code, object) {
            continue;
        }
        let found = match method {
            "on" => received(code, call, known.is_some()),
            "send" => sent(code, call, known.is_some()),
            // Other libraries may have this one, and it has no word of Supabase in it.
            _ if known.is_none() => Vec::new(),
            _ => {
                let names = code.argument(call, 0).map(|name| code.names(name));
                let names = names.unwrap_or_else(|| vec![Written::open()]);
                let mut found = on_road(code, Side::Sends, names, call);
                if let Some(payload) = code.argument(call, 1) {
                    for (by, end) in &mut found {
                        end.body = Body::Given(given(code, &[payload], call, by.map(|by| by.call)));
                    }
                }
                found
            }
        };
        for (by, end) in &found {
            let channels = match known {
                Some(known) => known.of(code, call, *by),
                None => vec![Pattern::open()],
            };
            for channel in channels {
                lists.ends.push(End {
                    channel,
                    ..end.clone()
                });
            }
        }
    }
}

fn is_supabase(package: &str) -> bool {
    // `deno.land` has it without the owner.
    package.starts_with("@supabase/") || package == "supabase"
}

fn may_be_channel(code: &Code<'_, '_>, object: At) -> bool {
    match code.maker(object) {
        Maker::Package(package, _) => is_supabase(&package),
        Maker::Other => false,
        Maker::Hidden | Maker::NotShown => true,
    }
}

/// Every call on a channel whose name the code shows, with that name.
fn channels(code: &Code<'_, '_>, lists: &mut Lists) -> BTreeMap<At, Channels> {
    let mut known: BTreeMap<At, Channels> = BTreeMap::new();
    for made in code.calls() {
        let Some((client, "channel")) = code.method(made) else {
            continue;
        };
        if !may_be_channel(code, client) {
            continue;
        }
        let mut names = match code.argument(made, 0) {
            Some(name) => code.names(name),
            None => vec![Written::open()],
        };
        code.mark_read(&names);
        if names.len() > MAX_NAMES {
            names = vec![Written::open()];
        }
        let mut open = vec![(made, names)];
        let mut seen = HashSet::new();
        while let Some((channel, names)) = open.pop() {
            if !seen.insert(channel) {
                continue;
            }
            if let Some(gap) = code.gap_elsewhere(None, BROADCAST, channel) {
                lists.gaps.extend(gap.on(&names));
            }
            for used in code.uses_by_name(channel, &names) {
                match (used.path.as_slice(), used.act) {
                    ([method], Act::Called(call)) => {
                        let all = known.entry(call).or_default();
                        all.add(made, &used.names);
                        // Both give the channel back.
                        if matches!(*method, "on" | "subscribe") {
                            open.push((call, used.names));
                        }
                    }
                    ([], Act::Leaves(Some(call))) if is_foreign(code, call) => {
                        let why = "a channel is handed to a package that is not read";
                        let gap = code.gap(None, BROADCAST, call, why);
                        lists.gaps.extend(gap.on(&used.names));
                    }
                    _ => {}
                }
            }
        }
    }
    known
}

/// Whether a call runs code of a package that has nothing to do with Supabase or React.
fn is_foreign(code: &Code<'_, '_>, call: At) -> bool {
    match code.maker(call) {
        Maker::Package(package, _) => !is_supabase(&package),
        _ => false,
    }
}

fn received(code: &Code<'_, '_>, call: At, is_channel: bool) -> Vec<Given> {
    let Some(kind) = code.argument(call, 0) else {
        return Vec::new();
    };
    let kinds = code.names(kind);
    let mut found = Vec::new();
    for kind in &kinds {
        match kind.pattern.plain().map(str::to_lowercase).as_deref() {
            Some("broadcast") => {
                let events = code.argument(call, 1).map(|filter| events(code, filter));
                let events = events.unwrap_or_else(|| vec![Written::open()]);
                found.extend(on_road(code, Side::Receives, events, call));
            }
            Some("postgres_changes") => {
                let name = Written::of(Pattern::any());
                let mut end = code.end(Side::Receives, CHANGES, &Pattern::any(), &name, call);
                end.other_end = OtherEnd::Outside(
                    "the database sends them, and which tables it does this for can be changed \
                     in the console",
                );
                found.push((None, end));
            }
            Some(_) => {}
            None if is_channel => {
                let open = vec![Written::open()];
                found.extend(on_road(code, Side::Receives, open, call));
            }
            None => {}
        }
    }
    let handler = code.argument(call, 2).and_then(|h| code.handler(h));
    // `({ payload }) => ...`
    let handles = code.argument(call, 2);
    let body = handles.and_then(|h| taken(code, h, 0, Callers::NotKnown));
    let body = body.map_or(Body::NotShown, |body| Body::Taken(body.inside("payload")));
    for (_, end) in &mut found {
        end.handler.clone_from(&handler);
        if end.road.name == BROADCAST.name {
            end.body.clone_from(&body);
        }
    }
    found
}

/// The names in `{ event: ... }`.
fn events(code: &Code<'_, '_>, filter: At) -> Vec<Written> {
    let mut found = Vec::new();
    for item in code.sent(filter) {
        match item {
            Item::Object(object, by) => match code.names_of_member(object, "event") {
                Some(names) => found.extend(names.into_iter().map(|n| Written {
                    by: both(n.by, by),
                    ..n
                })),
                None => found.push(Written::open()),
            },
            _ => found.push(Written::open()),
        }
    }
    found
}

fn sent(code: &Code<'_, '_>, call: At, is_channel: bool) -> Vec<Given> {
    let Some(message) = code.argument(call, 0) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for item in code.sent(message) {
        let Item::Object(object, by) = item else {
            if is_channel {
                found.extend(on_road(code, Side::Sends, vec![Written::open()], call));
            }
            continue;
        };
        let kinds = code.names_of_member(object, "type").unwrap_or_default();
        let is_broadcast = kinds.iter().any(|k| k.pattern.plain() == Some("broadcast"));
        let may_be = is_channel && kinds.iter().any(|k| k.pattern.is_open());
        if !is_broadcast && !may_be {
            continue;
        }
        let events = code.names_of_member(object, "event");
        let events = events.unwrap_or_else(|| vec![Written::open()]);
        let names = events.into_iter().map(|n| Written {
            by: both(n.by, by),
            ..n
        });
        let payload = code.member_in(object, "payload");
        for (by, mut end) in on_road(code, Side::Sends, names.collect(), call) {
            end.body = payload.map_or(Body::NotShown, |payload| {
                Body::Given(given(code, &[payload], call, by.map(|by| by.call)))
            });
            found.push((by, end));
        }
    }
    found
}

/// The library takes no notice of capitals, and `*` listens to every event.
fn on_road(code: &Code<'_, '_>, side: Side, names: Vec<Written>, call: At) -> Vec<Given> {
    let read = |mut name: Written| {
        let is_all = side == Side::Receives && name.pattern.plain() == Some("*");
        name.pattern = if is_all {
            Pattern::any()
        } else {
            Pattern::new(name.pattern.pieces().iter().map(|piece| match piece {
                Piece::Text(text) => Piece::Text(text.to_lowercase()),
                other => other.clone(),
            }))
        };
        let end = code.end(side, BROADCAST, &Pattern::any(), &name, call);
        (name.by, end)
    };
    names.into_iter().map(read).collect()
}
