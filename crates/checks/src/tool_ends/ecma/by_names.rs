//! A function that picks among the described tools by what it is given, where nothing on the way
//! shows that this is the name of a tool call: `run(tool.function.name, args)`.

use std::collections::{BTreeMap, BTreeSet};

use super::objects::constant;
use super::roles::{parameter_name, Role, Roles};
use crate::client_server::syntax::{At, FileId, Program, Value};
use crate::tool_ends::names::are_tools;

/// Parameters looked at for the arguments.
const MAX_PARAMETERS: usize = 8;

/// Say which parameters hold the name of a tool, and give back the files of those functions.
/// `described`: the names the model is told.
pub(super) fn hand(
    program: &Program<'_>,
    roles: &Roles<'_, '_>,
    described: &BTreeSet<&str>,
) -> Vec<FileId> {
    // The texts each parameter is held against.
    let mut asked: BTreeMap<(At, usize), BTreeSet<String>> = BTreeMap::new();
    for (file, module) in program.files() {
        let tree = &module.tree;
        let here = |node| At { node, file };
        let mut ask = |value, texts: Vec<_>| {
            let value = here(module.bare(value));
            let Value::Param(at, param) = program.value(value) else {
                return;
            };
            if at != file || !param.path.is_empty() {
                return;
            }
            if matches!(roles.of(value), None | Some(Role::Name)) {
                let texts = texts.into_iter().map(here);
                let texts = texts.filter_map(|text| constant(program, text));
                let function = here(param.function);
                let known = asked.entry((function, param.index)).or_default();
                known.extend(texts);
            }
        };
        for node in tree.subtree(tree.root()) {
            let child = |field| tree.child(node, field);
            match tree.kind(node) {
                "switch_statement" => {
                    if let (Some(value), Some(body)) = (child("value"), child("body")) {
                        let cases = tree.children(body);
                        ask(
                            value,
                            cases.filter_map(|one| tree.child(one, "value")).collect(),
                        );
                    }
                }
                "binary_expression" => {
                    let operator = child("operator").map_or("", |o| tree.text(o));
                    if let (Some(left), Some(right), "===" | "==") =
                        (child("left"), child("right"), operator)
                    {
                        ask(left, vec![right]);
                    }
                }
                _ => {}
            }
        }
    }
    asked.retain(|(function, _), texts| {
        are_tools(texts, described) && gets_arguments(program, roles, *function)
    });
    for (function, index) in asked.keys() {
        roles.hand(*function, *index, Role::Name);
    }
    asked
        .into_keys()
        .map(|(function, _)| function.file)
        .collect()
}

/// Whether a parameter of the function holds the arguments of a tool call.
fn gets_arguments(program: &Program<'_>, roles: &Roles<'_, '_>, function: At) -> bool {
    let Some(module) = program.module(function.file) else {
        return false;
    };
    (0..MAX_PARAMETERS).any(|index| {
        let name = parameter_name(module, function.node, index);
        let key = name.and_then(|(_, name)| module.key_of(module.tree.text(name), name));
        let places = key.map_or(&[][..], |key| module.places_of(key));
        places.iter().any(|node| {
            let role = roles.of(At {
                node: *node,
                ..function
            });
            role.is_some_and(|role| {
                role == Role::Raw || role.is_sifted() || matches!(role, Role::Args(_))
            })
        })
    })
}
