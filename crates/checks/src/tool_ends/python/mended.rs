//! The arguments as the model wrote them, cut or mended before they are read.

use std::collections::HashSet;

use super::dicts::{bare, outside};
use super::roles::{Role, Roles};
use crate::client_server::syntax::At;
use crate::extract::python_program::{Bound, PythonProgram, Value};
use crate::tool_ends::words::{keeps_text, names_a_field};

/// Places looked at on the way from what is parsed back to the arguments.
const MAX_STEPS: usize = 12;

/// Whether what is parsed at `at` is the text of the arguments, or the part of it that holds them:
/// `raw.strip()`, `raw[raw.find("{"):]`, `re.search(r"\{.*\}", raw).group(0)`.
pub(super) fn is_mended(program: &PythonProgram<'_>, roles: &Roles<'_, '_>, at: At) -> bool {
    let mut seen = HashSet::from([at]);
    let mut open = earlier(program, at);
    while let Some(from) = open.pop() {
        if seen.len() > MAX_STEPS || !seen.insert(from) {
            continue;
        }
        if roles.of(from) == Some(Role::Raw) {
            return true;
        }
        open.extend(earlier(program, from));
    }
    false
}

/// What the text at `at` was cut from: each place a name gets its value has its own.
fn earlier(program: &PythonProgram<'_>, at: At) -> Vec<At> {
    let here = |node| At { node, ..at };
    let node = bare(program, at);
    match program.kind(node) {
        "identifier" => {
            let bounds = program
                .name_at(node)
                .map(|name| program.bound(at.file, name));
            let bounds = bounds.unwrap_or_default().iter();
            bounds
                .filter_map(|bound| match bound {
                    Bound::Value(value) => Some(here(*value)),
                    _ => None,
                })
                .collect()
        }
        "subscript" => {
            let index = program.child(node, "subscript");
            let is_cut = index.is_some_and(|i| matches!(program.kind(i), "slice" | "integer"));
            program
                .child(node, "value")
                .filter(|_| is_cut)
                .into_iter()
                .collect()
        }
        "boolean_operator" => program.child(node, "left").into_iter().collect(),
        "call" => cut_from(program, node).into_iter().collect(),
        _ => Vec::new(),
    }
}

/// What a method of a text, or a pattern that is looked for in one, leaves a part of.
fn cut_from(program: &PythonProgram<'_>, call: At) -> Option<At> {
    let callee = program.child(call, "function")?;
    let on = program.child(callee, "object")?;
    let method = program.source(program.child(callee, "attribute")?);
    let arguments = program.arguments(call).into_iter();
    let given: Vec<At> = arguments
        .map(|a| At {
            node: a.value,
            ..call
        })
        .collect();
    if let Some(at) = searched(program, call) {
        return Some(at);
    }
    let is_cut = keeps_text(method) && given.iter().all(|at| asks_for_none(program, *at));
    is_cut.then_some(on)
}

/// The text in `re.search(PATTERN, raw)` and `BLOCK.search(raw)`, when the pattern names no field.
pub(super) fn searched(program: &PythonProgram<'_>, call: At) -> Option<At> {
    const FINDS: &[&str] = &["search", "match", "fullmatch", "sub", "findall", "split"];
    let callee = program.child(call, "function")?;
    let method = program.source(program.child(callee, "attribute")?);
    if !FINDS.contains(&method) {
        return None;
    }
    let arguments = program.arguments(call);
    let given = |index: usize| {
        arguments.get(index).map(|a| At {
            node: a.value,
            ..call
        })
    };
    // `re.sub(PATTERN, new, raw)`.
    let last = usize::from(method == "sub");
    if outside(program, call).is_some_and(|name| name.starts_with("re.")) {
        return given(1 + last).filter(|_| given(0).is_some_and(|at| asks_for_none(program, at)));
    }
    let pattern = program.child(callee, "object")?;
    let is_pattern = matches!(program.value(pattern), Value::Code(code)
        if outside(program, code).is_some_and(|name| name == "re.compile"));
    given(last).filter(|_| is_pattern && asks_for_none(program, pattern))
}

/// Whether what is looked for, written here or under a name, is none of the fields.
pub(super) fn asks_for_none(program: &PythonProgram<'_>, at: At) -> bool {
    let at = match program.value(at) {
        Value::Code(code) => code,
        _ => at,
    };
    !names_a_field(program.source(at))
}
