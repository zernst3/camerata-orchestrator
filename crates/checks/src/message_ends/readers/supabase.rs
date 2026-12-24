//! Supabase Realtime. Broadcast is compared: `channel.send({ type: "broadcast", event })` with
//! `channel.on("broadcast", { event })`. What the database sends by itself is listed and not
//! compared.
//!
//! The words of the library make a broadcast known by its shape, wherever the channel comes from.
//! Only the name of the channel needs the way back to `client.channel(name)`.

use std::collections::{BTreeMap, HashSet};

use super::{Library, Trace};
use crate::client_server::app::flow::{Act, Start};
use crate::client_server::syntax::At;
use crate::message_ends::code::{both, Code, Item, Maker, Written};
use crate::message_ends::form::{End, Gap, Lists, OtherEnd, Road, Side};
use crate::message_ends::pattern::{Pattern, Piece};

const BROADCAST: Road = Road {
    name: "Supabase broadcast",
    back: None,
};
const CHANGES: Road = Road {
    name: "Supabase database changes",
    back: None,
};
/// Names followed for one channel. Past them its name counts as built at run time.
const MAX_NAMES: usize = 8;

pub(super) const LIBRARY: Library = Library {
    read,
    settle: |_| {},
    traces: &[
        Trace {
            // `sendBroadcastMessage` and `onBroadcast` in other languages.
            words: &["roadcast", "hannel"],
            side: None,
            road: BROADCAST,
            also_in_code: false,
        },
        // Functions of the database that send.
        Trace {
            words: &["realtime.send"],
            side: Some(Side::Sends),
            road: BROADCAST,
            also_in_code: false,
        },
        Trace {
            words: &["realtime.broadcast_changes"],
            side: Some(Side::Sends),
            road: BROADCAST,
            also_in_code: false,
        },
        // The address that sends without the library.
        Trace {
            words: &["realtime/v1/api/broadcast"],
            side: Some(Side::Sends),
            road: BROADCAST,
            also_in_code: true,
        },
    ],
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
            _ => match code.argument(call, 0) {
                Some(name) => on_road(code, Side::Sends, code.names(name), call),
                None => on_road(code, Side::Sends, vec![Written::open()], call),
            },
        };
        let open = [Pattern::open()];
        for channel in known.map_or(&open[..], Vec::as_slice) {
            for end in &found {
                lists.ends.push(End {
                    channel: channel.clone(),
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
fn channels(code: &Code<'_, '_>, lists: &mut Lists) -> BTreeMap<At, Vec<Pattern>> {
    let mut known: BTreeMap<At, Vec<Pattern>> = BTreeMap::new();
    for made in code.calls() {
        let Some((client, "channel")) = code.method(made) else {
            continue;
        };
        if !may_be_channel(code, client) {
            continue;
        }
        let mut names: Vec<Pattern> = match code.argument(made, 0) {
            Some(name) => code.names(name).into_iter().map(|n| n.pattern).collect(),
            None => vec![Pattern::open()],
        };
        names.sort();
        names.dedup();
        if names.len() > MAX_NAMES {
            names = vec![Pattern::open()];
        }
        let mut open = vec![made];
        let mut seen = HashSet::new();
        while let Some(channel) = open.pop() {
            if !seen.insert(channel) {
                continue;
            }
            if let Some(gap) = code.gap_elsewhere(None, BROADCAST, channel) {
                lists.gaps.extend(on_channels(&names, &gap));
            }
            for (path, act) in code.uses(Start::Made(channel)) {
                match (path.as_slice(), act) {
                    ([method], Act::Called(call)) => {
                        let all = known.entry(call).or_default();
                        all.extend(names.iter().cloned());
                        all.sort();
                        all.dedup();
                        // Both give the channel back.
                        if matches!(*method, "on" | "subscribe") {
                            open.push(call);
                        }
                    }
                    ([], Act::Leaves(Some(call))) if is_foreign(code, call) => {
                        let why = "a channel is handed to a package that is not read";
                        let gap = code.gap(None, BROADCAST, call, why);
                        lists.gaps.extend(on_channels(&names, &gap));
                    }
                    _ => {}
                }
            }
        }
    }
    known
}

fn on_channels<'a>(names: &'a [Pattern], gap: &'a Gap) -> impl Iterator<Item = Gap> + 'a {
    names.iter().map(|name| Gap {
        channel: name.clone(),
        ..gap.clone()
    })
}

/// Whether a call runs code of a package that has nothing to do with Supabase or React.
fn is_foreign(code: &Code<'_, '_>, call: At) -> bool {
    match code.maker(call) {
        Maker::Package(package, _) => !is_supabase(&package),
        _ => false,
    }
}

fn received(code: &Code<'_, '_>, call: At, is_channel: bool) -> Vec<End> {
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
                let name = Written {
                    pattern: Pattern::any(),
                    by: None,
                };
                let mut end = code.end(Side::Receives, CHANGES, &Pattern::any(), &name, call);
                end.other_end = OtherEnd::Outside(
                    "the database sends them, and which tables it does this for can be changed \
                     in the console",
                );
                found.push(end);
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
    for end in &mut found {
        end.handler.clone_from(&handler);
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

fn sent(code: &Code<'_, '_>, call: At, is_channel: bool) -> Vec<End> {
    let Some(message) = code.argument(call, 0) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    for item in code.sent(message) {
        let Item::Object(object, by) = item else {
            if is_channel {
                names.push(Written::open());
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
        names.extend(events.into_iter().map(|n| Written {
            by: both(n.by, by),
            ..n
        }));
    }
    on_road(code, Side::Sends, names, call)
}

/// The library takes no notice of capitals, and `*` listens to every event.
fn on_road(code: &Code<'_, '_>, side: Side, names: Vec<Written>, call: At) -> Vec<End> {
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
        code.end(side, BROADCAST, &Pattern::any(), &name, call)
    };
    names.into_iter().map(read).collect()
}
