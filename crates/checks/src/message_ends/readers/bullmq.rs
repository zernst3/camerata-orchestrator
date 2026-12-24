//! BullMQ. A queue is a channel and a job has a name. A worker gets every job of its queue, so
//! the names it receives are those its function tells apart.

use std::collections::{BTreeMap, HashSet};

use super::{Library, Trace};
use crate::client_server::app::flow::Act;
use crate::client_server::syntax::{At, Value};
use crate::message_ends::branches::{takes, Takes};
use crate::message_ends::code::{both, By, Channels, Code, Item, Maker, Written};
use crate::message_ends::form::{Lists, OtherEnd, Road, Side};
use crate::message_ends::pattern::Pattern;

const JOBS: Road = Road {
    name: "BullMQ jobs",
    back: None,
};
/// Children of children in a flow.
const MAX_CHILDREN: usize = 5;
/// What a queue adds jobs with.
const ADDS: &[&str] = &["add", "addBulk", "upsertJobScheduler"];
const ASIDE: &str = "jobs that failed are put aside there, for a person to look at";

pub(super) const LIBRARY: Library = Library {
    read,
    settle: |_| {},
    traces: &[
        // The package has the same name in Python, and other files may load it too.
        trace(&["bullmq"], false),
        // Workers that are classes: with a decorator, or made from the class of the library.
        trace(&["@nestjs/bullmq"], true),
        trace(&["extends Worker", "bullmq"], true),
        trace(&["extends Queue", "bullmq"], true),
    ],
};

const fn trace(words: &'static [&'static str], also_in_code: bool) -> Trace {
    Trace {
        words,
        side: None,
        road: JOBS,
        also_in_code,
    }
}

fn is_bullmq(package: &str) -> bool {
    package == "bullmq"
}

fn read(code: &Code<'_, '_>, lists: &mut Lists) {
    let is_used = code.uses_package(is_bullmq);
    if !is_used && !code.has_hidden_imports() {
        return;
    }
    let mut seen = HashSet::new();
    let mut adding: BTreeMap<At, (&str, Channels)> = BTreeMap::new();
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
            _ => {}
        }
    }
    for (call, (method, queues)) in &adding {
        seen.insert(*call);
        for name in added(code, *call, method).unwrap_or_default() {
            for queue in queues.of(code, *call, name.by) {
                let mut end = code.end(Side::Sends, JOBS, &queue, &name, *call);
                if is_for_failed_jobs(code, *call) {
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

fn queue<'s>(
    code: &Code<'_, 's>,
    made: At,
    adding: &mut BTreeMap<At, (&'s str, Channels)>,
    lists: &mut Lists,
) {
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

/// The names of the jobs that a call on a queue adds, or `None` when it adds none.
fn added(code: &Code<'_, '_>, call: At, method: &str) -> Option<Vec<Written>> {
    let first = || code.argument(call, 0).map(|name| code.names(name));
    Some(match method {
        "add" => first().unwrap_or_else(not_shown),
        "addBulk" => match code.argument(call, 0) {
            Some(jobs) => of_items(code, jobs, |object| code.names_of_member(object, "name")),
            None => not_shown(),
        },
        // Without a name of its own the job has that of the schedule.
        "upsertJobScheduler" => match code.argument(call, 2) {
            Some(template) => of_items(code, template, |object| {
                code.names_of_member(object, "name").or_else(first)
            }),
            None if code.arguments(call).len() > 2 => not_shown(),
            None => first().unwrap_or_else(not_shown),
        },
        _ => return None,
    })
}

fn of_items(
    code: &Code<'_, '_>,
    at: At,
    names: impl Fn(At) -> Option<Vec<Written>>,
) -> Vec<Written> {
    let items = code.sent(at).into_iter();
    items
        .flat_map(|item| match item {
            Item::Object(object, by) => {
                let names = names(object).unwrap_or_else(not_shown);
                given_by(names, by)
            }
            Item::Code(..) | Item::NotShown => not_shown(),
        })
        .collect()
}

fn given_by(mut names: Vec<Written>, by: Option<By>) -> Vec<Written> {
    for name in &mut names {
        name.by = both(name.by, by);
    }
    names
}

/// Whether a call stands in what a worker does with a job that failed.
fn is_for_failed_jobs(code: &Code<'_, '_>, call: At) -> bool {
    code.around(call).iter().any(|function| {
        let handed_to = code.handed_to(*function);
        handed_to.is_some_and(|to| {
            let event = code.argument(to, 0).map(|name| code.names(name));
            let is_failed = event
                .is_some_and(|names| names.iter().any(|n| n.pattern.plain() == Some("failed")));
            is_failed && matches!(code.method(to), Some((_, "on" | "once")))
        })
    })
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
        let queues = given_by(queues.unwrap_or_else(not_shown), by);
        for name in given_by(names.unwrap_or_else(not_shown), by) {
            for queue in code.paired(object, &queues, object, name.by) {
                let end = code.end(Side::Sends, JOBS, &queue, &name, object);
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
        let every = |pattern: Pattern| vec![(Written { pattern, by }, made, None)];
        let names = match function.map(|f| takes(code, f, "name")) {
            Some(Takes::Every) => every(Pattern::any()),
            // Also a file of its own that BullMQ starts.
            Some(Takes::CannotTell) | None => every(Pattern::open()),
            Some(Takes::These(names)) => {
                let one = |t: crate::message_ends::branches::Taken| (t.name, t.at, Some(t.handler));
                names.into_iter().map(one).collect()
            }
        };
        for queue in code.paired(made, &queues, made, by) {
            for (name, at, handler) in &names {
                let mut end = code.end(Side::Receives, JOBS, &queue, name, *at);
                end.handler.clone_from(handler);
                lists.ends.push(end);
            }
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
    for name in added(code, call, method).unwrap_or_default() {
        let mut end = code.end(Side::Sends, JOBS, &Pattern::open(), &name, call);
        end.proven = false;
        lists.ends.push(end);
    }
}
