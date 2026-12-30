//! A function that picks among the described tools by what it is given, where nothing on the way
//! shows that this is the name of a tool call: `run(tool.name, args)`.

use std::collections::{BTreeMap, BTreeSet};

use super::flow::operator;
use super::roles::{operands, Role, Roles};
use crate::client_server::syntax::At;
use crate::extract::python_program::{PythonProgram, Value};
use crate::tool_ends::names::are_tools;

/// Say which parameters hold the name of a tool. `described`: the names the model is told.
pub(super) fn hand(program: &PythonProgram<'_>, roles: &Roles<'_, '_>, described: &BTreeSet<&str>) {
    // The texts each parameter is held against.
    let mut asked: BTreeMap<(At, usize), BTreeSet<String>> = BTreeMap::new();
    for (file, tree) in program.files() {
        let here = |node| At { node, file };
        let mut ask = |value, texts: Vec<_>| {
            let value = here(value);
            let Value::Param { function, index } = program.value(value) else {
                return;
            };
            if matches!(roles.of(value), None | Some(Role::Name)) {
                let texts = texts.into_iter().map(here);
                let texts = texts.filter_map(|text| program.text(text));
                asked.entry((function, index)).or_default().extend(texts);
            }
        };
        for node in tree.subtree(tree.root()) {
            match tree.kind(node) {
                "match_statement" => {
                    let body = tree.child(node, "body").into_iter();
                    let cases = body.flat_map(|body| tree.children(body));
                    let patterns = cases.flat_map(|case| tree.children(case));
                    let patterns = patterns.filter(|part| tree.is(*part, "case_pattern"));
                    let texts = patterns.filter_map(|pattern| tree.children(pattern).next());
                    if let Some(value) = tree.child(node, "subject") {
                        ask(value, texts.collect());
                    }
                }
                "comparison_operator" if operator(tree, node) == "==" => {
                    if let [left, right] = operands(tree, node).as_slice() {
                        ask(*left, vec![*right]);
                    }
                }
                _ => {}
            }
        }
    }
    asked.retain(|(function, _), texts| {
        are_tools(texts, described) && gets_arguments(program, roles, *function)
    });
    for (function, index) in asked.into_keys() {
        roles.hand_name(function, index);
    }
}

/// Whether a parameter of the function holds the arguments of a tool call.
fn gets_arguments(program: &PythonProgram<'_>, roles: &Roles<'_, '_>, function: At) -> bool {
    program.parameters(function).iter().any(|parameter| {
        let mut places = program.places(function.file, (function.node, parameter.name));
        places.any(|node| {
            let role = roles.of(At { node, ..function });
            matches!(role, Some(Role::Args(_) | Role::Raw | Role::Checked(..)))
        })
    })
}
