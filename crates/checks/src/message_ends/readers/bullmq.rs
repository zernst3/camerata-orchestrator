//! BullMQ. A queue is a channel and a job has a name. A worker gets every job of its queue, so
//! the names it receives are those its function tells apart.

use std::collections::HashSet;

use super::{nest, Library, Use};
use crate::client_server::app::flow::Act;
use crate::client_server::syntax::{At, Value};
use crate::message_ends::branches::{takes, Taken, Takes};
use crate::message_ends::code::behind::Callers;
use crate::message_ends::code::{both, By, Channels, Code, Item, Maker, Run, Written};
use crate::message_ends::fields::given::given;
use crate::message_ends::fields::kinds::taken_as;
use crate::message_ends::fields::taken::taken;
use crate::message_ends::fields::{Body, Fields, Given, Shape};
use crate::message_ends::form::{End, Lists, OtherEnd, Road, Side};
use crate::message_ends::pattern::{Fit, Pattern};

pub(super) const JOBS: Road = Road {
    name: "BullMQ jobs",
    back: None,
    any_case: false,
    takes_whole_channels: true,
    names_say_enough: false,
    signs: &[],
};
/// Children of children in a flow.
const MAX_CHILDREN: usize = 5;
const TAKES: &str = "which jobs this worker takes is not followed";
/// Functions between a place where something fails and the queue.
const MAX_HELPERS: usize = 4;
/// What a queue adds jobs with.
pub(super) const ADDS: &[&str] = &["add", "addBulk", "upsertJobScheduler"];
const ASIDE: &str = "jobs that failed are put aside there, for a person to look at";

pub(super) const LIBRARY: Library = Library {
    read,
    settle,
    roads: &[JOBS],
    family: "bullmq",
    follows: |package, name| match (package, name) {
        ("bullmq", "Queue" | "Worker" | "FlowProducer") => Use::Followed,
        ("bullmq", "Job" | "QueueEvents" | "QueueEventsListener" | "MetricsTime") => Use::Harmless,
        (nest::PACKAGE, "InjectQueue" | "Processor") => Use::Followed,
        (
            nest::PACKAGE,
            "BullModule"
            | "WorkerHost"
            | "OnWorkerEvent"
            | "OnQueueEvent"
            | "QueueEventsHost"
            | "QueueEventsListener",
        ) => Use::Harmless,
        ("bullmq", name) if name.ends_with("Error") => Use::Harmless,
        _ => Use::NotFollowed,
    },
};

fn is_bullmq(package: &str) -> bool {
    package == "bullmq"
}

fn read(code: &Code<'_, '_>, lists: &mut Lists) {
    let is_used = code.uses_package(|p| is_bullmq(p) || p == nest::PACKAGE);
    if !is_used && !code.has_hidden_imports() {
        return;
    }
    let mut seen = HashSet::new();
    let mut adding = nest::Adding::new();
    nest::read(code, &mut adding, lists);
    for made in code.calls() {
        let Some((package, path)) = code.called_from(made) else {
            continue;
        };
        if !is_bullmq(&package) || code.program.kind(made) != "new_expression" {
            continue;
        }
        match path.last() {
            Some(&"Queue") => queue(code, made, &mut adding, lists),
            Some(&"Worker") => worker(code, made, lists),
            Some(&"FlowProducer") => flows(code, made, &mut seen, lists),
            // It only tells what becomes of the jobs.
            Some(&"QueueEvents") => {
                queue_names(code, made);
            }
            _ => {}
        }
    }
    for (call, (method, queues)) in &adding {
        seen.insert(*call);
        for (name, body) in added(code, *call, method).unwrap_or_default() {
            for queue in queues.of(code, *call, name.by) {
                let mut end = code.end(Side::Sends, JOBS, &queue, &name, *call);
                end.body = body.clone();
                let is_by_failure = name.by.is_some_and(|by| is_for_failed_jobs(code, by.call));
                if is_by_failure || is_for_failed_jobs(code, *call) {
                    end.other_end = OtherEnd::Outside(ASIDE);
                }
                lists.ends.push(end);
            }
        }
    }
    for call in code.calls().filter(|c| !seen.contains(c)) {
        not_proven(code, call, is_used, lists);
    }
}

fn not_shown() -> Vec<Written> {
    vec![Written::open()]
}

/// The name of a queue, also when another queue gives it: `new Worker(mail.name, ...)`.
fn queue_names(code: &Code<'_, '_>, made: At) -> Vec<Written> {
    let names = queue_names_in(code, made);
    code.mark_read(&names);
    names
}

fn queue_names_in(code: &Code<'_, '_>, made: At) -> Vec<Written> {
    let Some(name) = code.argument(made, 0) else {
        return not_shown();
    };
    if let Some((object, "name")) = code.member(name) {
        if let Value::Code(other) = code.program.value(object) {
            let is_queue = matches!(code.called_from(other), Some((package, path))
                if is_bullmq(&package) && path.last() == Some(&"Queue"));
            if is_queue && other != made {
                let name = code.argument(other, 0);
                return name.map_or_else(not_shown, |name| code.names(name));
            }
        }
    }
    code.names(name)
}

fn queue<'s>(code: &Code<'_, 's>, made: At, adding: &mut nest::Adding<'s>, lists: &mut Lists) {
    let queues = queue_names(code, made);
    if let Some(gap) = code.gap_elsewhere(Some(Side::Sends), JOBS, made) {
        lists.gaps.extend(gap.on(&queues));
    }
    for used in code.uses_by_name(made, &queues) {
        match (used.path.as_slice(), used.act) {
            ([method], Act::Called(call)) if ADDS.contains(method) => {
                let (_, queues) = adding.entry(call).or_insert((method, Channels::default()));
                queues.add(made, &used.names);
            }
            ([], Act::Leaves(Some(call))) => {
                if let Maker::Package(package, _) = code.maker(call) {
                    if !is_bullmq(&package) {
                        let why = "a queue is handed to a package that is not read";
                        let gap = code.gap(Some(Side::Sends), JOBS, call, why);
                        lists.gaps.extend(gap.on(&used.names));
                    }
                }
            }
            _ => {}
        }
    }
}

/// The names of the jobs that a call on a queue adds, each with its data, or `None` when it adds
/// none.
fn added(code: &Code<'_, '_>, call: At, method: &str) -> Option<Vec<(Written, Body)>> {
    let first = || code.argument(call, 0).map(|name| code.names(name));
    let not_shown = || vec![(Written::open(), Body::NotShown)];
    let plain = |names: Option<Vec<Written>>| {
        let names = names.unwrap_or_else(self::not_shown).into_iter();
        let data = |name: &Written| data_of(code, code.argument(call, 1), call, name.by);
        names.map(|name| (name.clone(), data(&name))).collect()
    };
    Some(match method {
        "add" => plain(first()),
        "addBulk" => match code.argument(call, 0) {
            Some(jobs) => of_items(code, jobs, call, |object| {
                code.names_of_member(object, "name")
            }),
            None => not_shown(),
        },
        // Without a name of its own the job has that of the schedule.
        "upsertJobScheduler" => match code.argument(call, 2) {
            Some(template) => of_items(code, template, call, |object| {
                code.names_of_member(object, "name").or_else(first)
            }),
            None if code.arguments(call).len() > 2 => not_shown(),
            None => {
                let names = first().unwrap_or_else(self::not_shown).into_iter();
                names
                    .map(|name| (name, data_of(code, None, call, None)))
                    .collect()
            }
        },
        _ => return None,
    })
}

fn of_items(
    code: &Code<'_, '_>,
    at: At,
    call: At,
    names: impl Fn(At) -> Option<Vec<Written>>,
) -> Vec<(Written, Body)> {
    let mut found = Vec::new();
    for item in code.sent(at) {
        let Item::Object(object, by) = item else {
            found.push((Written::open(), Body::NotShown));
            continue;
        };
        for name in given_by(names(object).unwrap_or_else(not_shown), by) {
            let body = data_in(code, object, call, name.by);
            found.push((name, body));
        }
    }
    found
}

/// The `data` of `{ name: "hello", data: { to } }`.
fn data_in(code: &Code<'_, '_>, object: At, call: At, by: Option<By>) -> Body {
    match code.program.member_of(Value::Code(object), "data") {
        Value::Absent => data_of(code, None, call, by),
        _ => match code.member_in(object, "data") {
            Some(data) => data_of(code, Some(data), call, by),
            None => Body::NotShown,
        },
    }
}

/// A job without data gets an empty object.
fn data_of(code: &Code<'_, '_>, data: Option<At>, call: At, by: Option<By>) -> Body {
    let empty = || Given {
        values: vec![Shape::Fields(Fields::default())],
        ..Given::default()
    };
    let data = data.map(|data| given(code, &[data], call, by.map(|by| by.call)));
    Body::Given(data.unwrap_or_else(empty))
}

fn given_by(mut names: Vec<Written>, by: Option<By>) -> Vec<Written> {
    for name in &mut names {
        name.by = both(name.by, by);
    }
    names
}

/// Whether a call only runs when something fails: in a `catch`, in a function that `failed` or
/// `error` starts, or in one that only such places call.
fn is_for_failed_jobs(code: &Code<'_, '_>, call: At) -> bool {
    runs_on_failure(code, call, MAX_HELPERS)
}

fn runs_on_failure(code: &Code<'_, '_>, at: At, left: usize) -> bool {
    if code.is_in_catch(at) {
        return true;
    }
    let (Some(function), Some(left)) = (code.around(at).first().copied(), left.checked_sub(1))
    else {
        return false;
    };
    if nest::runs_on_failure(code, function) {
        return true;
    }
    if let Some(call) = code.handed_to(function) {
        return starts_on_failure(code, call, function);
    }
    let runs = code.runs_of(function);
    !runs.is_empty()
        && runs.iter().all(|run| match run {
            Run::Called(call) => runs_on_failure(code, *call, left),
            Run::Handed(call) => starts_on_failure(code, *call, function),
            Run::NotShown => false,
        })
}

/// `worker.on("failed", putAside)`, `send().catch(putAside)`.
fn starts_on_failure(code: &Code<'_, '_>, call: At, function: At) -> bool {
    let is_at = |index: usize| {
        let argument = code.argument(call, index);
        argument.and_then(|at| code.function(at)) == Some(function)
    };
    match code.method(call) {
        Some((_, "on" | "once")) => {
            let event = code.argument(call, 0).map(|name| code.names(name));
            let is_failure = |n: &Written| matches!(n.pattern.plain(), Some("failed" | "error"));
            event.is_some_and(|names| !names.is_empty() && names.iter().all(is_failure))
        }
        Some((_, "catch")) => is_at(0),
        Some((_, "then")) => is_at(1),
        _ => false,
    }
}

/// Only a queue that gets nothing but jobs that failed, and that nobody reads, is one to look at
/// by hand.
fn settle(lists: &mut Lists) {
    let is_aside = |end: &End| end.other_end == OtherEnd::Outside(ASIDE);
    let jobs = lists.ends.iter().filter(|end| end.road == JOBS);
    let used: Vec<Pattern> = jobs
        .filter(|end| !is_aside(end))
        .map(|end| end.channel.clone())
        .collect();
    for end in &mut lists.ends {
        if is_aside(end) && used.iter().any(|c| c.fits(&end.channel) == Fit::Yes) {
            end.other_end = OtherEnd::InTheCode;
        }
    }
}

fn flows(code: &Code<'_, '_>, made: At, seen: &mut HashSet<At>, lists: &mut Lists) {
    lists
        .gaps
        .extend(code.gap_elsewhere(Some(Side::Sends), JOBS, made));
    for (path, act) in code.uses(crate::client_server::app::flow::Start::Made(made)) {
        if let (["add" | "addBulk"], Act::Called(call)) = (path.as_slice(), act) {
            seen.insert(call);
            match code.argument(call, 0) {
                Some(flow) => flow_jobs(code, flow, call, MAX_CHILDREN, lists),
                None => flow_not_shown(code, call, lists),
            }
        }
    }
}

fn flow_not_shown(code: &Code<'_, '_>, call: At, lists: &mut Lists) {
    let end = code.end(Side::Sends, JOBS, &Pattern::open(), &Written::open(), call);
    lists.ends.push(end);
}

/// `{ name, queueName, children: [...] }`.
fn flow_jobs(code: &Code<'_, '_>, at: At, call: At, left: usize, lists: &mut Lists) {
    let Some(left) = left.checked_sub(1) else {
        return flow_not_shown(code, call, lists);
    };
    for item in code.sent(at) {
        let Item::Object(object, by) = item else {
            flow_not_shown(code, call, lists);
            continue;
        };
        let names = code.names_of_member(object, "name");
        let queues = code.names_of_member(object, "queueName");
        code.mark_read(queues.as_deref().unwrap_or_default());
        let queues = given_by(queues.unwrap_or_else(not_shown), by);
        for name in given_by(names.unwrap_or_else(not_shown), by) {
            for queue in code.paired(object, &queues, object, name.by) {
                let mut end = code.end(Side::Sends, JOBS, &queue, &name, object);
                end.body = data_in(code, object, call, name.by);
                lists.ends.push(end);
            }
        }
        match code.program.member_of(Value::Code(object), "children") {
            Value::Absent => {}
            Value::Code(children) => flow_jobs(code, children, call, left, lists),
            _ => flow_not_shown(code, call, lists),
        }
    }
}

fn worker(code: &Code<'_, '_>, made: At, lists: &mut Lists) {
    let queues = queue_names(code, made);
    let runs = match code.argument(made, 1) {
        Some(runs) => code.functions(runs),
        None => vec![(None, None)],
    };
    for (by, function) in runs {
        received(code, made, &queues, by, function, lists);
    }
}

/// What `function` takes that works for these queues, and that the call `by` gives.
pub(super) fn received(
    code: &Code<'_, '_>,
    made: At,
    queues: &[Written],
    by: Option<By>,
    function: Option<At>,
    lists: &mut Lists,
) {
    let every = |pattern: Pattern| {
        let name = Written {
            by,
            ..Written::of(pattern)
        };
        vec![(name, made, None)]
    };
    let names = match function.map(|f| takes(code, f, "name")) {
        Some(Takes::Every) => every(Pattern::any()),
        // Also a file of its own that BullMQ starts.
        Some(Takes::CannotTell) | None => every(Pattern::open()),
        Some(Takes::These(names)) => {
            let one = |t: Taken| (t.name, t.at, Some(t.handler));
            names.into_iter().map(one).collect()
        }
    };
    for queue in code.paired(made, queues, made, by) {
        for (name, at, handler) in &names {
            let mut end = code.end(Side::Receives, JOBS, &queue, name, *at);
            end.handler.clone_from(handler);
            end.not_shown = (name.pattern == Pattern::open()).then_some(TAKES);
            let whole =
                || function.and_then(|function| taken(code, function, 0, Callers::NotKnown));
            let data = match name.pattern.plain() {
                Some(name) => function.and_then(|f| taken_as(code, f, ("name", name))),
                None => whole(),
            };
            let data = data.map(|data| data.inside("data"));
            end.body = data.map_or(Body::NotShown, Body::Taken);
            lists.ends.push(end);
        }
    }
}

/// `queues[kind].add("welcome", data)`: it may be a queue for all the code shows.
fn not_proven(code: &Code<'_, '_>, call: At, is_used: bool, lists: &mut Lists) {
    let Some((object, method)) = code.method(call) else {
        return;
    };
    if !ADDS.contains(&method) {
        return;
    }
    let may_be = match code.maker(object) {
        Maker::Hidden => true,
        Maker::NotShown => is_used,
        Maker::Package(..) | Maker::Other => false,
    };
    // Lists and sets have an `add` too. A job comes with its data.
    if !may_be || (method == "add" && code.arguments(call).len() < 2) {
        return;
    }
    for (name, body) in added(code, call, method).unwrap_or_default() {
        let mut end = code.end(Side::Sends, JOBS, &Pattern::open(), &name, call);
        end.proven = false;
        end.body = body;
        lists.ends.push(end);
    }
}
