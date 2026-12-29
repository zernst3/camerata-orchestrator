//! Inngest: `inngest.send({ name })` and `step.sendEvent(id, { name })` with the events that start,
//! resume or cancel a function. Version 3 names what starts a function in the second argument of
//! `createFunction`, version 4 in the first one under `triggers`.

use std::collections::{BTreeSet, HashSet};

use super::{Library, Use};
use crate::client_server::app::flow::{Act, Start};
use crate::client_server::syntax::{At, Value};
use crate::message_ends::code::{both, By, Code, Item, Maker, Written};
use crate::message_ends::form::{Lists, OtherEnd, Road, Side, NOBODY_KNOWS};
use crate::message_ends::pattern::{Pattern, Piece};

const EVENTS: Road = Road {
    name: "Inngest events",
    back: None,
    any_case: false,
    takes_whole_channels: false,
    names_say_enough: false,
    signs: &[],
};
/// What Inngest sends itself begins like this.
const OWN: &str = "inngest/";
const BY_HAND: &str = "the function runs on a schedule, and somebody may send the event by hand";
const DIRECTLY: &str = "another function starts it directly";
const NOT_SERVED: &str = "no `serve` in the code is given this function, so Inngest never runs it";
const WEBHOOK: &str = "nothing in the code sends an event that begins like this one: a webhook \
                       that is set up at Inngest may send it";

pub(super) const LIBRARY: Library = Library {
    read,
    settle,
    roads: &[EVENTS],
    family: "inngest",
    follows: |package, name| match (package, name) {
        ("inngest", "Inngest" | "eventType" | "cron" | "invoke" | "EventSchemas") => Use::Followed,
        // `serve` is given functions that are read where they are made. The others are types,
        // errors and what stands between the library and a function.
        ("inngest", name) if name.ends_with("Error") || name.contains("Middleware") => {
            Use::Harmless
        }
        ("inngest", "staticSchema" | "referenceFunction" | "slugify" | "headerKeys") => {
            Use::Harmless
        }
        ("inngest", "GetEvents" | "GetStepTools" | "EventPayload") => Use::Harmless,
        _ if package.starts_with("inngest/") => Use::Harmless,
        ("@inngest/realtime" | "@inngest/test", _) => Use::Harmless,
        _ if package.starts_with("@inngest/middleware") => Use::Harmless,
        _ => Use::NotFollowed,
    },
};

fn is_inngest(package: &str) -> bool {
    package == "inngest" || package.starts_with("inngest/") || package.starts_with("@inngest/")
}

fn read(code: &Code<'_, '_>, lists: &mut Lists) {
    let has_library = code.uses_package(is_inngest);
    if !has_library && !code.has_hidden_imports() {
        return;
    }
    let mut found = Found::default();
    for made in code.calls() {
        let is_client = matches!(code.maker(made), Maker::Package(package, path)
            if is_inngest(&package) && path == ["Inngest"])
            && code.program.kind(made) == "new_expression";
        if is_client {
            lists.gaps.extend(code.gap_elsewhere(None, EVENTS, made));
            client(code, made, &mut found, lists);
        }
    }
    let functions = found.functions.clone();
    let not_served = not_served(code, &functions);
    // `new EventSchemas().fromZod({ ... })` says what the events look like.
    for call in code.calls() {
        let schemas = matches!(code.maker(call), Maker::Package(package, path)
            if is_inngest(&package) && path == ["EventSchemas"]);
        if schemas {
            for argument in code.arguments(call) {
                code.mark_all_read(argument);
            }
        }
    }
    for call in &functions {
        steps(code, *call, &mut found);
    }
    // The same words on something the code doesn't show to be the client or a step.
    for call in code.calls().filter(|c| !found.proven.contains(c)) {
        let Some((object, method)) = code.method(call) else {
            continue;
        };
        if matches!(
            method,
            "send" | "createFunction" | "sendEvent" | "waitForEvent"
        ) && code.maker(object).is_open()
            && has_the_shape(code, call, method)
        {
            found.not_proven.push((call, method.to_string()));
        }
    }

    let started = started_directly(code);
    let proven = found.calls.iter().map(|c| (c, true));
    for ((call, method), proven) in proven.chain(found.not_proven.iter().map(|c| (c, false))) {
        let from = lists.ends.len();
        match method.as_str() {
            "send" => sent(code, *call, 0, lists),
            // Version 2 had no name for the step.
            "sendEvent" => sent(code, *call, code.arguments(*call).len().min(2) - 1, lists),
            "waitForEvent" => waited_for(code, *call, lists),
            _ => {
                starts(code, *call, started.contains(call), lists);
                if not_served.contains(call) {
                    for end in &mut lists.ends[from..] {
                        end.other_end = OtherEnd::NotStarted(NOT_SERVED);
                    }
                }
            }
        }
        for end in &mut lists.ends[from..] {
            end.proven &= proven;
            // `archive.send(...)` in an app that doesn't have the library.
            if !has_library && !end.proven && end.name == Pattern::open() {
                end.not_shown = Some(NOBODY_KNOWS);
            }
        }
    }
}

/// The functions that no `serve` is given. Empty when a list is not shown whole, or when there is
/// no `serve`: then nothing says which ones run.
fn not_served(code: &Code<'_, '_>, functions: &[At]) -> HashSet<At> {
    let serves = code.calls().filter(|call| {
        let of = code.called_from(*call);
        of.is_some_and(|(package, path)| {
            is_inngest(&package) && matches!(path.last(), Some(&("serve" | "connect")))
        })
    });
    let serves: HashSet<At> = serves.collect();
    let mut served = HashSet::new();
    for serve in &serves {
        let options = code.argument(*serve, 0).map(|at| code.program.value(at));
        let list = options.map(
            |options| match code.program.member_of(options, "functions") {
                Value::Code(list) => code.sent(list),
                _ => vec![Item::NotShown],
            },
        );
        for item in list.unwrap_or_else(|| vec![Item::NotShown]) {
            match item {
                Item::Code(function, _) if functions.contains(&function) => {
                    served.insert(function);
                }
                _ => return HashSet::new(),
            }
        }
    }
    if serves.is_empty() {
        return HashSet::new();
    }
    // One that goes anywhere else may be served there.
    let is_alone = |function: &At| {
        let mut uses = code.uses(Start::Made(*function)).into_iter();
        uses.all(|(_, act)| !matches!(act, Act::Leaves(_))) && !code.is_named_elsewhere(*function)
    };
    let left = functions.iter().filter(|f| !served.contains(*f));
    left.filter(|f| is_alone(f)).copied().collect()
}

#[derive(Default)]
struct Found {
    /// Calls on the client or on a step.
    calls: Vec<(At, String)>,
    not_proven: Vec<(At, String)>,
    proven: HashSet<At>,
    functions: Vec<At>,
}

impl Found {
    fn add(&mut self, call: At, method: &str) {
        if self.proven.insert(call) {
            self.calls.push((call, method.to_string()));
        }
    }
}

fn client(code: &Code<'_, '_>, made: At, found: &mut Found, lists: &mut Lists) {
    for (path, act) in code.uses(Start::Made(made)) {
        match (path.as_slice(), act) {
            (["send"], Act::Called(call)) if !code.arguments(call).is_empty() => {
                found.add(call, "send");
            }
            (["createFunction"], Act::Called(call)) => {
                found.add(call, "createFunction");
                found.functions.push(call);
            }
            ([], Act::Leaves(Some(call))) => {
                if let Maker::Package(package, _) = code.maker(call) {
                    if !is_inngest(&package) {
                        let why = "the client is handed to a package that is not read";
                        lists.gaps.push(code.gap(None, EVENTS, call, why));
                    }
                }
            }
            _ => {}
        }
    }
}

/// What a function sends and waits for in its steps.
fn steps(code: &Code<'_, '_>, function: At, found: &mut Found) {
    let handler = code.arguments(function).last().copied();
    let Some(handler) = handler.and_then(|h| code.function(h)) else {
        return;
    };
    for (path, act) in code.uses(Start::Param(handler, 0)) {
        if let (["step", method @ ("sendEvent" | "waitForEvent")], Act::Called(call)) =
            (path.as_slice(), act)
        {
            if !code.arguments(call).is_empty() {
                found.add(call, method);
            }
        }
    }
}

fn has_the_shape(code: &Code<'_, '_>, call: At, method: &str) -> bool {
    let has = |argument: usize, key: &'static str| {
        let Some(at) = code.argument(call, argument) else {
            return false;
        };
        let holds = |item: &Item| match item {
            Item::Object(object, _) => {
                let member = code.program.member_of(Value::Code(*object), key);
                !matches!(member, Value::Absent)
            }
            _ => false,
        };
        code.sent(at).iter().any(holds)
    };
    match method {
        "send" => has(0, "name") && has(0, "data"),
        "createFunction" => has(0, "id"),
        "sendEvent" => has(1, "name"),
        _ => has(1, "event"),
    }
}

/// The functions that `step.invoke(id, { function: ship })` starts.
fn started_directly(code: &Code<'_, '_>) -> HashSet<At> {
    let calls = code.calls();
    calls
        .filter(|call| matches!(code.method(*call), Some((_, "invoke"))))
        .filter_map(|call| match code.program.value(code.argument(call, 1)?) {
            Value::Code(options) => {
                let function = code.program.member_of(Value::Code(options), "function");
                match function {
                    Value::Code(at) => Some(at),
                    _ => None,
                }
            }
            _ => None,
        })
        .collect()
}

fn sent(code: &Code<'_, '_>, call: At, argument: usize, lists: &mut Lists) {
    let items = match code.argument(call, argument) {
        Some(at) => code.sent(at),
        None => vec![Item::NotShown],
    };
    for item in items {
        let (names, at) = match item {
            Item::Object(object, by) => {
                let names = code.names_of_member(object, "name");
                (given_by(names.unwrap_or_else(not_shown), by), object)
            }
            Item::Code(made, by) => (given_by(created(code, made), by), call),
            Item::NotShown => (not_shown(), call),
        };
        for name in names {
            let end = code.end(Side::Sends, EVENTS, &Pattern::any(), &name, at);
            lists.ends.push(end);
        }
    }
}

/// The names in something that a helper function gives.
fn given_by(mut names: Vec<Written>, by: Option<By>) -> Vec<Written> {
    for name in &mut names {
        name.by = both(name.by, by);
    }
    names
}

fn not_shown() -> Vec<Written> {
    vec![Written::open()]
}

/// `orderPaid.create({ ... })` of version 4.
fn created(code: &Code<'_, '_>, made: At) -> Vec<Written> {
    match code.method(made) {
        Some((of, "create")) => event_type(code, &code.program.value(of)).unwrap_or_else(not_shown),
        _ => not_shown(),
    }
}

/// The name in `eventType("shop/order.paid", { schema })`.
fn event_type<'s>(code: &Code<'_, 's>, value: &Value<'s>) -> Option<Vec<Written>> {
    let Value::Code(made) = value else {
        return None;
    };
    match code.maker(*made) {
        Maker::Package(package, path) if is_inngest(&package) && path == ["eventType"] => {
            code.argument(*made, 0).map(|name| code.names(name))
        }
        _ => None,
    }
}

/// The names under `event` in an object, given as text or as an event type.
fn event(code: &Code<'_, '_>, object: At) -> Vec<Written> {
    let value = code.program.member_of(Value::Code(object), "event");
    let names = || {
        code.names_of_member(object, "event")
            .unwrap_or_else(not_shown)
    };
    event_type(code, &value).unwrap_or_else(names)
}

fn received(code: &Code<'_, '_>, names: Vec<Written>, at: At, lists: &mut Lists) -> usize {
    let from = lists.ends.len();
    for mut name in names {
        // `shop/*` takes every event that begins like it.
        if let Some(start) = name.pattern.plain().and_then(|n| n.strip_suffix('*')) {
            name.pattern = Pattern::new([Piece::Text(start.to_string()), Piece::Any]);
        }
        let mut end = code.end(Side::Receives, EVENTS, &Pattern::any(), &name, at);
        if name.pattern.start().starts_with(OWN) {
            end.other_end = OtherEnd::TheLibrary;
        }
        lists.ends.push(end);
    }
    from
}

fn waited_for(code: &Code<'_, '_>, call: At, lists: &mut Lists) {
    let options = code.argument(call, 1).map(|at| code.program.value(at));
    let names = match options {
        Some(Value::Code(object)) => event(code, object),
        _ => not_shown(),
    };
    received(code, names, call, lists);
}

/// What starts and what cancels a function.
fn starts(code: &Code<'_, '_>, call: At, is_started_directly: bool, lists: &mut Lists) {
    let arguments = code.arguments(call);
    let options = arguments.first().map(|at| code.program.value(*at));
    let options = options.unwrap_or(Value::Unknown);
    let member = |key: &'static str| code.program.member_of(options.clone(), key);

    if arguments.len() > 1 {
        events_of(code, &member("cancelOn"), call, lists);
    }
    let from = lists.ends.len();
    let has_schedule = match arguments.as_slice() {
        [_, triggers, _, ..] => events_of(code, &code.program.value(*triggers), call, lists),
        _ => events_of(code, &member("triggers"), call, lists),
    };
    let handler = crate::ends_shared::spot(&code.place(call));
    for end in &mut lists.ends[from..] {
        end.handler = Some(handler.clone());
        if end.other_end == OtherEnd::InTheCode {
            if has_schedule {
                end.other_end = OtherEnd::Outside(BY_HAND);
            } else if is_started_directly {
                end.other_end = OtherEnd::Outside(DIRECTLY);
            }
        }
    }
}

/// The events of one trigger or a list of them. Says whether there is a schedule among them.
fn events_of<'s>(code: &Code<'_, 's>, value: &Value<'s>, call: At, lists: &mut Lists) -> bool {
    let at = match value {
        Value::Absent => return false,
        Value::Code(at) => *at,
        _ => {
            received(code, not_shown(), call, lists);
            return false;
        }
    };
    let mut has_schedule = false;
    for item in code.sent(at) {
        match item {
            Item::Object(object, by) => {
                let member = |key: &'static str| code.program.member_of(Value::Code(object), key);
                match member("event") {
                    Value::Absent => {
                        has_schedule |= !matches!(member("cron"), Value::Absent);
                    }
                    _ => {
                        let names = given_by(event(code, object), by);
                        received(code, names, object, lists);
                    }
                }
            }
            Item::Code(made, by) => match code.maker(made) {
                Maker::Package(package, path) if is_inngest(&package) => match path.as_slice() {
                    ["cron"] => has_schedule = true,
                    // It has no event: only another function starts it.
                    ["invoke"] => {}
                    _ => {
                        let names = given_by(
                            event_type(code, &Value::Code(made))
                                .unwrap_or_else(|| code.names(made)),
                            by,
                        );
                        received(code, names, made, lists);
                    }
                },
                _ => {
                    received(code, not_shown(), call, lists);
                }
            },
            Item::NotShown => {
                received(code, not_shown(), call, lists);
            }
        }
    }
    has_schedule
}

/// `shop/` of `shop/order.paid`.
fn first_word(name: &Pattern) -> Option<&str> {
    let start = name.start();
    start.find('/').map(|end| &start[..=end])
}

/// A webhook that is set up at Inngest sends events of its own kind (`stripe/charge.succeeded`),
/// and the code shows nothing of it. An app gives its own events its own first word.
fn settle(lists: &mut Lists) {
    let of_road = |side: Side| {
        move |end: &&crate::message_ends::form::End| end.road == EVENTS && end.side == side
    };
    let sent: BTreeSet<Option<String>> = lists
        .ends
        .iter()
        .filter(of_road(Side::Sends))
        .map(|end| first_word(&end.name).map(str::to_string))
        .collect();
    if sent.is_empty() {
        return;
    }
    // Something else in the code may send it, so the sentence would not be true.
    let senders = lists.ends.iter().filter(of_road(Side::Sends));
    let built: Vec<Pattern> = senders
        .filter(|end| end.name.plain().is_none())
        .map(|end| end.name.clone())
        .collect();
    let gaps = &lists.gaps;
    for end in &mut lists.ends {
        let is_receiver = end.road == EVENTS && end.side == Side::Receives;
        if is_receiver && end.other_end == OtherEnd::InTheCode {
            if let Some(word) = first_word(&end.name) {
                let may_be_sent = built.iter().any(|name| name.overlaps(&end.name))
                    || gaps.iter().any(|gap| gap.may_hide_other_end_of(end));
                if !may_be_sent && !sent.contains(&Some(word.to_string())) {
                    end.other_end = OtherEnd::Outside(WEBHOOK);
                }
            }
        }
    }
}
