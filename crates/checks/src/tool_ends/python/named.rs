//! The fields under `"properties"`, with those a description only has at times:
//! `{"note": {..}, **({"code": {..}} if codes else {})}`, `ALL if is_open else {}`.

use super::dicts::{bare, dict, entry, members};
use crate::client_server::syntax::At;
use crate::extract::python_program::{PythonProgram, Value};

/// Dicts inside one another that are followed.
const MAX_INNER: usize = 6;

pub(super) struct Named {
    pub(super) list: Vec<(String, At)>,
    /// What only some ways have. It is described, and nothing more is sure about it.
    pub(super) at_times: Vec<String>,
    pub(super) whole: bool,
}

pub(super) fn named(program: &PythonProgram<'_>, at: At) -> Option<Named> {
    named_in(program, at, MAX_INNER)
}

fn named_in(program: &PythonProgram<'_>, at: At, left: usize) -> Option<Named> {
    let left = left.checked_sub(1)?;
    if let Some(written) = dict(program, at) {
        let parts = members(program, written);
        let more = match parts.whole {
            true => Some(Vec::new()),
            false => at_times(program, written, left),
        };
        return Some(Named {
            whole: more.is_some(),
            at_times: more.unwrap_or_default(),
            list: parts.list,
        });
    }
    let Value::Code(code) = program.value(at) else {
        return None;
    };
    Some(Named {
        list: Vec::new(),
        at_times: either(program, code, left)?,
        whole: true,
    })
}

/// The names in `{..} if a else {..}`, when both are shown.
fn either(program: &PythonProgram<'_>, at: At, left: usize) -> Option<Vec<String>> {
    let at = bare(program, at);
    let tree = program.tree(at.file)?;
    if !tree.is(at.node, "conditional_expression") {
        return None;
    }
    let sides: Vec<_> = tree.children(at.node).collect();
    let [then, _, other] = sides.as_slice() else {
        return None;
    };
    let mut found = Vec::new();
    for node in [*then, *other] {
        let side = named_in(program, At { node, ..at }, left).filter(|side| side.whole)?;
        found.extend(side.list.into_iter().map(|(key, _)| key));
        found.extend(side.at_times);
    }
    Some(found)
}

/// The names that the spreads of a dict add at times. `None`: something else in it is not shown.
fn at_times(program: &PythonProgram<'_>, written: At, left: usize) -> Option<Vec<String>> {
    let tree = program.tree(written.file)?;
    let here = |node| At { node, ..written };
    let is_set_by_name = |change: &At| {
        entry(program, *change).is_some_and(|(on, ..)| program.value(on) == Value::Code(written))
    };
    if !tree.is(written.node, "dictionary") || !program.changes(written).iter().all(is_set_by_name)
    {
        return None;
    }
    let mut found = Vec::new();
    for node in tree.children(written.node) {
        match tree.kind(node) {
            "pair" => {
                program.text(here(tree.child(node, "key")?))?;
            }
            "dictionary_splat" => {
                let from = here(tree.children(node).next()?);
                match either(program, from, left) {
                    Some(keys) => found.extend(keys),
                    None => {
                        let inner = named_in(program, from, left).filter(|inner| inner.whole)?;
                        found.extend(inner.at_times);
                    }
                }
            }
            "comment" => {}
            _ => return None,
        }
    }
    Some(found)
}
