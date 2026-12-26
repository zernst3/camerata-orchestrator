//! BullMQ in NestJS (`@nestjs/bullmq`). A module registers a queue by its name, a constructor or a
//! field is handed it with `@InjectQueue`, and a class with `@Processor` works for it.

use std::collections::{BTreeMap, HashSet};

use super::bullmq::{received, ADDS, JOBS};
use crate::client_server::syntax::module::is_class;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::At;
use crate::message_ends::code::{Channels, Code, Item, Written};
use crate::message_ends::form::{Lists, Side};
use crate::message_ends::pattern::Pattern;

pub(super) const PACKAGE: &str = "@nestjs/bullmq";
/// The name of a queue that is given none.
const DEFAULT: &str = "default";

pub(super) type Adding<'s> = BTreeMap<At, (&'s str, Channels)>;

/// What of the package a call calls.
fn called<'s>(code: &Code<'_, 's>, call: At) -> Option<&'s str> {
    let (package, path) = code.called_from(call)?;
    (package == PACKAGE).then(|| path.last().copied())?
}

pub(super) fn read<'s>(code: &Code<'_, 's>, adding: &mut Adding<'s>, lists: &mut Lists) {
    if !code.uses_package(|package| package == PACKAGE) {
        return;
    }
    let registered = registered(code, lists);
    let is_registered = |names: &[Written]| names.iter().all(|n| registered.contains(&n.pattern));
    for call in code.calls() {
        match called(code, call) {
            Some("InjectQueue") => {
                let names = queue_names(code, call);
                let is_shown = is_registered(&names) && handed_in(code, call, &names, adding);
                if !is_shown {
                    let why = "what is done with this queue is not followed";
                    let gap = code.gap(Some(Side::Sends), JOBS, call, why);
                    lists.gaps.extend(gap.on(&names));
                }
            }
            Some("Processor") => {
                let names = queue_names(code, call);
                let process = decorated(code, call).and_then(|class| process(code, class));
                let Some(process) = process else {
                    let why = "how this class works for the queue is not followed";
                    let gap = code.gap(Some(Side::Receives), JOBS, call, why);
                    lists.gaps.extend(gap.on(&names));
                    continue;
                };
                let first = lists.ends.len();
                received(code, call, &names, None, Some(process), lists);
                for end in &mut lists.ends[first..] {
                    end.proven &= is_registered(&names);
                }
            }
            _ => {}
        }
    }
}

/// The queues that a module of these files registers.
fn registered(code: &Code<'_, '_>, lists: &mut Lists) -> HashSet<Pattern> {
    let mut found = HashSet::new();
    for call in code.calls() {
        if !matches!(
            called(code, call),
            Some("registerQueue" | "registerQueueAsync")
        ) {
            continue;
        }
        let items = code.arguments(call).into_iter();
        for item in items.flat_map(|queue| code.sent(queue)) {
            let Item::Object(object, _) = item else {
                continue;
            };
            let names = names_in(code, object);
            if code.names_of_member(object, "processors").is_some() {
                let why = "a file of its own works for this queue";
                let gap = code.gap(Some(Side::Receives), JOBS, call, why);
                lists.gaps.extend(gap.on(&names));
            }
            let plain = names.into_iter().map(|name| name.pattern);
            found.extend(plain.filter(|name| name.plain().is_some()));
        }
    }
    found
}

fn unnamed() -> Vec<Written> {
    vec![Written::of(Pattern::text(DEFAULT))]
}

fn names_in(code: &Code<'_, '_>, object: At) -> Vec<Written> {
    let names = code.names_of_member(object, "name").unwrap_or_else(unnamed);
    code.mark_read(&names);
    names
}

/// `("mail")`, `({ name: "mail" })`, `()`.
fn queue_names(code: &Code<'_, '_>, call: At) -> Vec<Written> {
    let Some(name) = code.argument(call, 0) else {
        return unnamed();
    };
    if let [Item::Object(object, None)] = code.sent(name).as_slice() {
        return names_in(code, *object);
    }
    let names = code.names(name);
    code.mark_read(&names);
    names
}

/// What a decorator stands at. One of a class may stand before its `export`.
fn decorated(code: &Code<'_, '_>, call: At) -> Option<At> {
    let tree = &code.program.module(call.file)?.tree;
    let decorator = tree.parent(call.node);
    let at = tree.parent(decorator);
    let node = match tree.kind(at) {
        "export_statement" => tree.child(at, "declaration")?,
        _ => at,
    };
    tree.is(decorator, "decorator")
        .then_some(At { node, ..call })
}

/// The method that gets the jobs of a class. It must say itself that it is a worker.
fn process(code: &Code<'_, '_>, class: At) -> Option<At> {
    let tree = &code.program.module(class.file)?.tree;
    let heritage = tree.child_of_kind(class.node, "class_heritage")?;
    let is_worker = tree.subtree(heritage).any(|n| tree.text(n) == "WorkerHost");
    let body = tree.child(class.node, "body").filter(|_| is_worker)?;
    let node = tree.children(body).find(|part| {
        let name = tree.child(*part, "name").map(|n| tree.text(n));
        tree.is(*part, "method_definition") && name == Some("process")
    })?;
    Some(At { node, ..class })
}

/// Every use of a queue that a constructor or a field is handed. False when one isn't followed.
fn handed_in<'s>(
    code: &Code<'_, 's>,
    call: At,
    names: &[Written],
    adding: &mut Adding<'s>,
) -> bool {
    let Some(tree) = code.program.module(call.file).map(|m| &m.tree) else {
        return false;
    };
    let Some(holder) = decorated(code, call) else {
        return false;
    };
    let name = tree
        .child(holder.node, "pattern")
        .or_else(|| tree.child(holder.node, "name"));
    let Some(name) = name else {
        return false;
    };
    let field = tree.text(name);
    let mut class = holder.node;
    while !is_class(tree.kind(class)) {
        if tree.parent(class) == class {
            return false;
        }
        class = tree.parent(class);
    }
    let constructor = tree.parent(tree.parent(holder.node));
    let is_parameter = tree.is(constructor, "method_definition");
    let is_this = |node: NodeId| {
        tree.is(node, "member_expression")
            && tree.child(node, "property").map(|p| tree.text(p)) == Some(field)
            && tree.child(node, "object").map(|o| tree.text(o)) == Some("this")
    };
    let (from, to) = tree.span(if is_parameter { constructor } else { name });
    let is_it = |node: NodeId| {
        let (start, _) = tree.span(node);
        is_this(node)
            || node != name
                && tree.is(node, "identifier")
                && tree.text(node) == field
                && (from..to).contains(&start)
    };
    for node in tree.subtree(class).filter(|node| is_it(*node)) {
        let up = tree.parent(node);
        if tree.child(up, "object") != Some(node) {
            return false;
        }
        let method = tree.child(up, "property").map_or("", |key| tree.text(key));
        if !ADDS.contains(&method) {
            continue;
        }
        let at = tree.parent(up);
        if !tree.is(at, "call_expression") || tree.child(at, "function") != Some(up) {
            return false;
        }
        let known = adding.entry(At { node: at, ..call });
        let (_, queues) = known.or_insert((method, Channels::default()));
        queues.add(call, names);
    }
    let is_private = tree
        .subtree(holder.node)
        .any(|n| tree.is(n, "accessibility_modifier") && tree.text(n) == "private")
        || field.starts_with('#');
    is_private
        || !is_used_outside(
            code,
            field,
            At {
                node: class,
                ..call
            },
        )
}

/// Whether another place uses the field of a class by its name.
fn is_used_outside(code: &Code<'_, '_>, field: &str, class: At) -> bool {
    code.program.files().any(|(file, module)| {
        let tree = &module.tree;
        let (from, to) = tree.span(class.node);
        tree.subtree(tree.root()).any(|node| {
            let is_inside = file == class.file && (from..to).contains(&tree.span(node).0);
            !is_inside
                && tree.is(node, "member_expression")
                && tree.child(node, "property").map(|p| tree.text(p)) == Some(field)
        })
    })
}

/// Whether a method listens to jobs that failed: `@OnWorkerEvent("failed")`.
pub(super) fn runs_on_failure(code: &Code<'_, '_>, method: At) -> bool {
    let Some(tree) = code.program.module(method.file).map(|m| &m.tree) else {
        return false;
    };
    let parts: Vec<NodeId> = tree.children(tree.parent(method.node)).collect();
    let Some(at) = parts.iter().position(|part| *part == method.node) else {
        return false;
    };
    let before = parts[..at].iter().rev();
    let mut decorators = before.take_while(|part| tree.is(**part, "decorator"));
    decorators.any(|decorator| {
        let call = tree.child_of_kind(*decorator, "call_expression");
        let call = call.map(|node| At { node, ..method });
        call.is_some_and(|call| {
            let event = code.argument(call, 0).map(|event| code.names(event));
            let is_failure = |n: &Written| matches!(n.pattern.plain(), Some("failed" | "error"));
            called(code, call) == Some("OnWorkerEvent")
                && event.is_some_and(|names| !names.is_empty() && names.iter().all(is_failure))
        })
    })
}
