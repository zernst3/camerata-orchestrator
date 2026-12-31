//! Fields that the code of the repository sets in a tool call before a library runs the tool:
//! `call["args"]["state"] = state` and then `tool.invoke(call["args"])`. The tool gets them although
//! the model gives none.

use std::collections::BTreeSet;

use super::dicts::{dict, members};
use super::flow::Flow;
use super::roles::Role;
use crate::client_server::syntax::At;
use crate::extract::python_program::PythonProgram;
use crate::tool_ends::added::{Added, By, ANY};
use crate::tool_ends::set_on_call::{ARGUMENTS, RESULTS, RUNS};

/// What is set at one place: its keys, for the tools whose calls get there.
pub(super) struct SetOnCall(Vec<(At, Added<String>)>);

/// Whether the result of the call stands beside this part of it.
fn has_run(program: &PythonProgram<'_>, pair: At) -> bool {
    let Some(tree) = program.tree(pair.file) else {
        return false;
    };
    tree.children(tree.parent(pair.node)).any(|node| {
        let key = tree.child(node, "key").filter(|_| tree.is(node, "pair"));
        let key = key.and_then(|node| program.text(At { node, ..pair }));
        key.is_some_and(|key| RESULTS.contains(&key.as_str()))
    })
}

impl SetOnCall {
    pub(super) fn of(flow: &Flow<'_, '_, '_>) -> Self {
        let program = flow.program;
        let mut found = Vec::new();
        let mut add = |at: At| {
            if let Some(Role::Args(added)) = flow.roles.of(at) {
                if !added.is_empty() {
                    found.push((at, added));
                }
            }
        };
        // `tool.invoke({**call["args"], "state": state})`.
        for call in program.all("call") {
            let callee = program.child(call, "function");
            let method = callee.and_then(|callee| program.child(callee, "attribute"));
            if method.is_some_and(|method| RUNS.contains(&program.source(method))) {
                for argument in program.arguments(call) {
                    let node = argument.value;
                    add(At { node, ..call });
                }
            }
        }
        // `tool.invoke({**call, "args": {**call["args"], "state": state}})`.
        for pair in program.all("pair") {
            let key = program.child(pair, "key").and_then(|key| program.text(key));
            if key.is_some_and(|key| ARGUMENTS.contains(&key.as_str())) && !has_run(program, pair) {
                program.child(pair, "value").into_iter().for_each(&mut add);
            }
        }
        // `call["args"].update({"state": state})`, with `state=state` as well.
        for call in program.all("call") {
            let callee = program.child(call, "function");
            let part = |field| callee.and_then(|callee| program.child(callee, field));
            let is_it = part("attribute").is_some_and(|name| program.source(name) == "update");
            let on = part("object").filter(|_| is_it);
            if !on.is_some_and(|on| matches!(flow.roles.of(on), Some(Role::Args(_)))) {
                continue;
            }
            let mut added = Added::default();
            for argument in program.arguments(call) {
                let value = At {
                    node: argument.value,
                    ..call
                };
                match (argument.name, dict(program, value)) {
                    (Some(name), _) => added.set(name.to_string(), true),
                    (None, Some(dict)) => {
                        added.set_all(members(program, dict).list.into_iter().map(|(key, _)| key))
                    }
                    (None, None) => added.set(ANY.to_string(), false),
                }
            }
            found.push((call, added));
        }
        // `call["args"]["state"] = state`.
        for set in program.all("assignment") {
            let left = program.child(set, "left");
            let left = left.filter(|left| program.kind(*left) == "subscript");
            let parts = left.and_then(|left| {
                let key = program.text(program.child(left, "subscript")?)?;
                Some((program.child(left, "value")?, key))
            });
            let Some((on, key)) = parts else { continue };
            if matches!(flow.roles.of(on), Some(Role::Args(_))) {
                let mut added = Added::default();
                added.set(key, true);
                found.push((set, added));
            }
        }
        SetOnCall(found)
    }

    /// Those of the `fields` of the tool `name` that some code sets.
    pub(super) fn among<'k>(
        &self,
        flow: &Flow<'_, '_, '_>,
        name: &str,
        fields: impl Iterator<Item = &'k String>,
    ) -> BTreeSet<String> {
        let own = self.0.iter().filter(|(at, _)| flow.names(*at).has(name));
        let own: Vec<_> = own.map(|(_, added)| added).collect();
        let is_set = |key: &&String| {
            let mut givers = own.iter().map(|added| added.by(key));
            givers.any(|by| matches!(by, None | Some(By::Either)))
        };
        fields.filter(is_set).cloned().collect()
    }
}
