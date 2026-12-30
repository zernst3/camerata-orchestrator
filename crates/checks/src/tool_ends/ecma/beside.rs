//! The other functions a tool holds beside the code that runs it. One of them may get the
//! arguments first and give back others: `prepare: (args) => ({ args: { path: full(args.file) } })`.

use std::collections::{BTreeMap, BTreeSet};

use super::objects::function;
use super::roles::parameter_name;
use crate::client_server::syntax::{plain_key, At, Program};
use crate::client_server::Place;
use crate::tool_ends::form::{Need, Read, Run};

#[derive(Default)]
struct Beside {
    /// The keys of the objects they make.
    makes: BTreeSet<String>,
    /// The fields they take out of what they get, with the first place of each.
    takes: BTreeMap<String, At>,
}

/// Put what the functions beside `own` do into the `run` of the tool that holds them. `described`:
/// the fields of the tool.
pub(super) fn settle(
    program: &Program<'_>,
    own: At,
    described: &BTreeMap<String, bool>,
    run: &mut Run,
) {
    let beside = of(program, own);
    for (key, at) in beside.takes {
        if described.contains_key(&key) {
            let read = || Read::new(Need::Copes, Place::of(program, at));
            run.reads.entry(key).or_insert_with(read);
        }
    }
    for key in beside.makes {
        run.uses.remove(&key);
        let read = run
            .reads
            .get_mut(&key)
            .filter(|_| !described.contains_key(&key));
        if let Some(read) = read.filter(|read| read.need != Need::Copes) {
            read.need = Need::SetAtTimes;
        }
    }
}

fn of(program: &Program<'_>, own: At) -> Beside {
    let mut found = Beside::default();
    let Some(module) = program.module(own.file) else {
        return found;
    };
    let tree = &module.tree;
    let mut entry = own.node;
    while !tree.is(tree.parent(entry), "object") {
        let up = tree.parent(entry);
        if up == entry
            || !matches!(
                tree.kind(up),
                "pair" | "as_expression" | "satisfies_expression" | "parenthesized_expression"
            )
        {
            return found;
        }
        entry = up;
    }
    for other in tree
        .children(tree.parent(entry))
        .filter(|node| *node != entry)
    {
        let value = match tree.kind(other) {
            "pair" => tree.child(other, "value"),
            "method_definition" | "shorthand_property_identifier" => Some(other),
            _ => None,
        };
        let code = value.and_then(|node| function(program, At { node, ..own }));
        let Some((code, module)) = code.and_then(|code| Some((code, program.module(code.file)?)))
        else {
            continue;
        };
        if parameter_name(module, code.node, 0).is_none() {
            continue;
        }
        let tree = &module.tree;
        for node in tree.subtree(code.node) {
            let at = At { node, ..code };
            let made = match tree.kind(node) {
                "pair" => tree.child(node, "key"),
                "shorthand_property_identifier" => Some(node),
                _ => None,
            };
            if let Some(key) = made {
                found.makes.insert(plain_key(tree.text(key)).to_string());
            }
            let taken = match tree.kind(node) {
                "member_expression" => tree.child(node, "property"),
                "shorthand_property_identifier_pattern" => Some(node),
                "pair_pattern" => tree.child(node, "key"),
                "string" if tree.is(tree.parent(node), "subscript_expression") => Some(node),
                _ => None,
            };
            if let Some(key) = taken {
                let key = plain_key(tree.text(key)).to_string();
                found.takes.entry(key).or_insert(at);
            }
        }
    }
    found
}
