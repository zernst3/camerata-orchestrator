//! The name the code makes a model use, beside the tools it gives it:
//! `tools=TOOLS, tool_choice={"type": "tool", "name": "x"}`. A model that gets no such tool answers
//! with an error.

use std::collections::{BTreeSet, HashMap};

use super::dicts::{dict, members};
use crate::client_server::syntax::At;
use crate::extract::python_program::{PythonProgram, Value};
use crate::tool_ends::asked::keeps_its_items;
use crate::tool_ends::form::{Asked, Described};

/// Kinds of a choice that names one of the tools beside it.
const NAMES_ONE: &[&str] = &["tool", "function", "custom"];

/// The names that none of the tools beside them has. `known`: the tool written at each place.
pub(super) fn read(
    program: &PythonProgram<'_>,
    known: &HashMap<At, Option<usize>>,
    described: &[Described],
) -> Vec<Asked> {
    let entries = ["pair", "keyword_argument"].map(|kind| program.all(kind));
    let choices = entries.into_iter().flatten().filter_map(|entry| {
        let choice = under(program, entry, "tool_choice")?;
        let (name, place) = name_in(program, choice)?;
        let tree = program.tree(entry.file)?;
        let mut beside = tree.children(tree.parent(entry.node));
        let tools = beside.find_map(|node| under(program, At { node, ..entry }, "tools"))?;
        let (names, whole) = names(program, known, described, tools)?;
        (!names.contains(&name)).then(|| Asked {
            name,
            place: program.place(place),
            tools: program.place(tools),
            names,
            whole,
        })
    });
    choices.collect()
}

/// The value that an entry of a dict or a call has under `key`.
fn under(program: &PythonProgram<'_>, entry: At, key: &str) -> Option<At> {
    let name = program
        .child(entry, "key")
        .or_else(|| program.child(entry, "name"))?;
    let is_it = program.source(name).trim_matches(['"', '\'']) == key;
    program.child(entry, "value").filter(|_| is_it)
}

fn name_in(program: &PythonProgram<'_>, choice: At) -> Option<(String, At)> {
    let parts = members(program, dict(program, choice)?);
    let kind = program.text(parts.get("type")?)?;
    let at = match parts.get("function") {
        Some(inner) => members(program, dict(program, inner)?).get("name")?,
        None => parts.get("name")?,
    };
    let name = program.text(at)?;
    NAMES_ONE.contains(&kind.as_str()).then_some((name, at))
}

/// The names of the tools in a list, and whether those are all. `None`: none of them is known.
fn names(
    program: &PythonProgram<'_>,
    known: &HashMap<At, Option<usize>>,
    described: &[Described],
    tools: At,
) -> Option<(BTreeSet<String>, bool)> {
    let Value::Code(list) = program.value(tools) else {
        return None;
    };
    let tree = program
        .tree(list.file)
        .filter(|tree| tree.is(list.node, "list"))?;
    let of_one = |node| match program.value(At { node, ..list }) {
        Value::Code(one) => {
            let tool = (*known.get(&one)?)?;
            Some(described[tool].name.clone())
        }
        _ => None,
    };
    let all: Vec<Option<String>> = tree.children(list.node).map(of_one).collect();
    let is_plain = |file| {
        let name = program.source(tools);
        let is_name = program.kind(tools) == "identifier";
        !is_name
            || program
                .tree(file)
                .is_some_and(|tree| keeps_its_items(tree, name))
    };
    let stays = is_plain(list.file) && is_plain(tools.file);
    let whole = stays && all.iter().all(Option::is_some);
    let names: BTreeSet<String> = all.into_iter().flatten().collect();
    (!names.is_empty()).then_some((names, whole))
}
