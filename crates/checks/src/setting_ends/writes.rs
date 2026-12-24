//! Code that sets settings, for itself or for a program it starts: `process.env.A = ...`,
//! `Object.assign(process.env, ...)`, `fork("a.js", { env })`, `define` in the settings of a build.
//! Where a name is not shown, the code may set any.

use super::code::env_of;
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::server::next::is_named;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Program, Value};

/// Something that is set.
pub(super) enum Write<'s> {
    Name(&'s str, At),
    /// Its name is not shown.
    Any(At),
}

/// Whether the expression at `at` is what an assignment writes to.
pub(super) fn is_target(program: &Program<'_>, at: At) -> bool {
    program.module(at.file).is_some_and(|module| {
        let tree = &module.tree;
        let up = tree.parent(at.node);
        matches!(
            tree.kind(up),
            "assignment_expression" | "augmented_assignment_expression"
        ) && tree.child(up, "left") == Some(at.node)
    })
}

/// What stands on the right of the assignment to `at`.
pub(super) fn assigned<'s>(program: &Program<'s>, at: At) -> Vec<Write<'s>> {
    let right = program.module(at.file).and_then(|module| {
        let up = module.tree.parent(at.node);
        module.tree.child(up, "right")
    });
    match right {
        Some(node) => keys(program, At { node, ..at }, MAX_FOLLOW),
        None => vec![Write::Any(at)],
    }
}

/// What `Object.assign(target, ...)` writes to its target at `at`, or `None` when it is another
/// call or `at` is not its target.
pub(super) fn merged<'s>(program: &Program<'s>, call: At, at: NodeId) -> Option<Vec<Write<'s>>> {
    let module = program.module(call.file)?;
    let function = module.tree.child(call.node, "function")?;
    let arguments = module.arguments(call.node);
    if module.tree.text(function) != "Object.assign" || arguments.first() != Some(&at) {
        return None;
    }
    let sources = arguments.into_iter().skip(1);
    Some(
        sources
            .flat_map(|node| keys(program, At { node, ..call }, MAX_FOLLOW))
            .collect(),
    )
}

/// What one member of an object sets by its key: `env: {...}` where a known place takes it,
/// `define: {...}` and `"process.env.A": ...`. An object is not one of settings by its name alone.
pub(super) fn of_member<'s>(program: &Program<'s>, member: At) -> Vec<Write<'s>> {
    let Some(module) = program.module(member.file) else {
        return Vec::new();
    };
    let tree = &module.tree;
    let (key, value) = if tree.is(member.node, "pair") {
        match (
            tree.child(member.node, "key"),
            tree.child(member.node, "value"),
        ) {
            (Some(key), Some(value)) => (plain_key(tree.text(key)), value),
            _ => return Vec::new(),
        }
    } else {
        (tree.text(member.node), member.node)
    };
    let value = At {
        node: value,
        ..member
    };
    let is_object =
        || matches!(program.value(value), Value::Code(v) if program.kind(v) == "object");
    match key {
        "env"
            if starts_a_program(program, member)
                || (hands_on_env(program.path(member.file)) && is_object()) =>
        {
            keys(program, value, MAX_FOLLOW)
        }
        // Its own members are looked at where they stand.
        "define" if !is_object() => vec![Write::Any(member)],
        "process.env" | "import.meta.env" => keys(program, value, MAX_FOLLOW),
        _ => ["process.env.", "import.meta.env."]
            .iter()
            .find_map(|start| key.strip_prefix(start))
            .map(|name| Write::Name(name, member))
            .into_iter()
            .collect(),
    }
}

/// Whether the file at `path` belongs to a tool that gives the app what stands under `env`: Next.js
/// and pm2.
fn hands_on_env(path: &str) -> bool {
    is_named(path, "next.config") || is_named(path, "ecosystem.config")
}

/// Whether `member` stands in the options of a call of Node.js that starts a program.
fn starts_a_program(program: &Program<'_>, member: At) -> bool {
    let started = || {
        let tree = &program.module(member.file)?.tree;
        let options = tree.parent(member.node);
        let call = tree.parent(tree.parent(options));
        let function = tree
            .child(call, "function")
            .or_else(|| tree.child(call, "constructor"))?;
        match program.value(At {
            node: function,
            ..member
        }) {
            Value::Outside(o) => Some(matches!(
                o.specifier.trim_start_matches("node:"),
                "child_process" | "cluster" | "worker_threads"
            )),
            _ => None,
        }
    };
    started().unwrap_or_default()
}

/// The keys of the object at `at`. What `process.env` itself brings along is set already.
fn keys<'s>(program: &Program<'s>, at: At, left: usize) -> Vec<Write<'s>> {
    if env_of(&program.value(at)) {
        return Vec::new();
    }
    let (Some(left), Value::Code(object)) = (left.checked_sub(1), program.value(at)) else {
        return vec![Write::Any(at)];
    };
    let Some(module) = program.module(object.file) else {
        return vec![Write::Any(at)];
    };
    let tree = &module.tree;
    if !tree.is(object.node, "object") {
        return vec![Write::Any(at)];
    }
    let mut found = Vec::new();
    for node in tree.children(object.node) {
        let here = At { node, ..object };
        match tree.kind(node) {
            "pair" => match tree.child(node, "key") {
                Some(key) if !tree.is(key, "computed_property_name") => {
                    found.push(Write::Name(plain_key(tree.text(key)), here));
                }
                _ => found.push(Write::Any(here)),
            },
            "shorthand_property_identifier" => found.push(Write::Name(tree.text(node), here)),
            "spread_element" => match tree.children(node).next() {
                Some(inner) => found.extend(keys(
                    program,
                    At {
                        node: inner,
                        ..object
                    },
                    left,
                )),
                None => found.push(Write::Any(here)),
            },
            "comment" => {}
            _ => found.push(Write::Any(here)),
        }
    }
    found
}
