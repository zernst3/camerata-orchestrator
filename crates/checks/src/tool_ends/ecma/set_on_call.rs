//! Fields that the code of the repository sets in a tool call before a library runs the tool:
//! `tool.invoke({ ...call.args, state })`. See `python/set_on_call.rs`.

use std::collections::BTreeSet;

use super::flow::Flow;
use super::roles::Role;
use crate::client_server::syntax::At;
use crate::tool_ends::added::{Added, By};
use crate::tool_ends::set_on_call::{ARGUMENTS, RESULTS, RUNS};

/// What is set at one place: its keys, for the tools whose calls get there.
pub(super) struct SetOnCall<'s>(Vec<(At, Added<&'s str>)>);

impl<'s> SetOnCall<'s> {
    pub(super) fn of(flow: &Flow<'_, '_, 's>) -> Self {
        let mut found = Vec::new();
        for (file, module) in flow.program.files() {
            let tree = &module.tree;
            let here = |node| At { file, node };
            let has_run = |pair| {
                let mut beside = tree.children(tree.parent(pair));
                beside.any(|one| {
                    let name = match tree.kind(one) {
                        "pair" => tree.child(one, "key").map(|key| tree.text(key)),
                        "shorthand_property_identifier" => Some(tree.text(one)),
                        _ => None,
                    };
                    name.is_some_and(|name| RESULTS.contains(&name))
                })
            };
            let set_in = |node| match flow.roles.of(here(node)) {
                Some(Role::Args(added)) if !added.is_empty() => Some((here(node), added)),
                _ => None,
            };
            // `tool.invoke({ ...call.args, state })`.
            for method in RUNS {
                for member in module.members_called(method) {
                    let call = tree.parent(*member);
                    if tree.is(call, "call_expression") && tree.field(*member) == "function" {
                        found.extend(module.arguments(call).into_iter().filter_map(set_in));
                    }
                }
            }
            // `call.args.state = state`, and `{ ...call, args: { ...call.args, state } }`.
            for node in tree.subtree(tree.root()) {
                match tree.kind(node) {
                    "pair" => {
                        let key = tree.child(node, "key").map(|key| tree.text(key));
                        if key.is_some_and(|key| ARGUMENTS.contains(&key)) && !has_run(node) {
                            found.extend(tree.child(node, "value").and_then(set_in));
                        }
                    }
                    "assignment_expression" => {
                        let left = tree.child(node, "left");
                        let left = left.filter(|left| tree.is(*left, "member_expression"));
                        let parts = left.and_then(|left| {
                            Some((tree.child(left, "object")?, tree.child(left, "property")?))
                        });
                        let on = parts.map(|(on, key)| (flow.roles.of(here(on)), key));
                        if let Some((Some(Role::Args(_)), key)) = on {
                            let mut added = Added::default();
                            added.set(tree.text(key), true);
                            found.push((here(node), added));
                        }
                    }
                    _ => {}
                }
            }
        }
        SetOnCall(found)
    }

    /// Those of the `fields` of the tool `name` that some code sets.
    pub(super) fn among<'k>(
        &self,
        flow: &Flow<'_, '_, 's>,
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
