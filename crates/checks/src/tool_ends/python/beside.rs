//! The other functions a tool holds beside the code that runs it: see `ecma/beside.rs`.

use std::collections::{BTreeMap, BTreeSet};

use super::dicts::function;
use crate::client_server::syntax::At;
use crate::extract::python_program::PythonProgram;
use crate::tool_ends::form::{Need, Read, Run};

/// Put what the functions beside `own` do into the `run` of the tool that holds them. `described`:
/// the fields of the tool.
pub(super) fn settle(
    program: &PythonProgram<'_>,
    own: At,
    described: &BTreeMap<String, bool>,
    run: &mut Run,
) {
    let (makes, takes) = of(program, own);
    for (key, at) in takes {
        if described.contains_key(&key) {
            let read = || Read::new(Need::Copes, program.place(at));
            run.reads.entry(key).or_insert_with(read);
        }
    }
    for key in makes {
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

/// The keys of the dicts they make, and the keys they take out of what they get.
fn of(program: &PythonProgram<'_>, own: At) -> (BTreeSet<String>, BTreeMap<String, At>) {
    let (mut makes, mut takes) = (BTreeSet::new(), BTreeMap::new());
    let around = |at: At| {
        let tree = program.tree(at.file)?;
        let entry = tree.parent(at.node);
        let is_entry = matches!(tree.kind(entry), "pair" | "keyword_argument");
        is_entry.then(|| (tree, entry, tree.parent(entry)))
    };
    let Some((tree, entry, list)) = around(own) else {
        return (makes, takes);
    };
    for other in tree.children(list).filter(|node| *node != entry) {
        let value = tree.child(other, "value").map(|node| At { node, ..own });
        let code = value.and_then(|at| function(program, at));
        let code = code.filter(|code| !program.parameters(*code).is_empty());
        let Some((code, tree)) = code.and_then(|code| Some((code, program.tree(code.file)?)))
        else {
            continue;
        };
        for node in tree.subtree(code.node) {
            let at = At { node, ..code };
            let text = |node| program.text(At { node, ..code });
            match tree.kind(node) {
                "pair" => makes.extend(tree.child(node, "key").and_then(text)),
                "keyword_argument" => {
                    makes.extend(
                        tree.child(node, "name")
                            .map(|name| tree.text(name).to_string()),
                    );
                }
                "subscript" => {
                    if let Some(key) = tree.child(node, "subscript").and_then(text) {
                        if tree.field(node) == "left" {
                            makes.insert(key);
                        } else {
                            takes.entry(key).or_insert(at);
                        }
                    }
                }
                "call" => {
                    let callee = tree.child(node, "function").map_or("", |c| tree.text(c));
                    let first = program.arguments(at).first().map(|a| a.value);
                    let key =
                        first.filter(|_| callee.ends_with(".get") || callee.ends_with(".pop"));
                    if let Some(key) = key.and_then(text) {
                        takes.entry(key).or_insert(at);
                    }
                }
                _ => {}
            }
        }
    }
    (makes, takes)
}
