//! Tools of the code's own whose code nothing is seen to call with the arguments.

use super::dicts::{bare, outside};
use super::makers::WHOLE;
use super::passed::given;
use super::reads::{calls_of_own, gives_arguments};
use super::roles::Roles;
use crate::client_server::syntax::At;
use crate::extract::python_program::{Bound, PythonProgram, Star};
use crate::tool_ends::added::{Added, ANY};
use crate::tool_ends::form::DescribedFields;

/// Steps from an argument to where its value is made.
const MAX_STEPS: usize = 6;

/// What the code does with what its tools hold under one key.
pub(super) struct Held {
    /// The call that gives it the arguments of a tool call.
    pub(super) call: Option<At>,
    /// Every call of it.
    calls: Vec<At>,
    /// What it may get beside what the model gave.
    pub(super) added: Added<String>,
}

pub(super) fn held(program: &PythonProgram<'_>, roles: &Roles<'_, '_>, key: &str) -> Held {
    let calls = calls_of_own(program, key);
    Held {
        call: calls
            .iter()
            .copied()
            .find(|call| gives_arguments(program, roles, *call)),
        added: given_under(program, key),
        calls,
    }
}

/// Which parameter of the code of a tool gets the arguments, when no call shows it: one of a usual
/// name that holds an object and is no field itself.
pub(super) fn gets_arguments(
    program: &PythonProgram<'_>,
    function: At,
    fields: &DescribedFields,
    held: &Held,
) -> Option<usize> {
    let parameters = program.parameters(function);
    let index = parameters.iter().position(|parameter| {
        let name = parameter.name.trim_start_matches('_');
        let name = name.strip_prefix("raw_").unwrap_or(name);
        let is_simple = parameter.annotation.is_some_and(|node| {
            let text = program.source(At { node, ..function });
            let text = text.trim_matches(['"', '\'']);
            ["str", "int", "float", "bool", "bytes", "list", "List"]
                .iter()
                .any(|simple| text == *simple || text.starts_with(&format!("{simple}[")))
        });
        parameter.star == Star::None
            && WHOLE.contains(&name)
            && !is_simple
            && !fields.needed.contains_key(parameter.name)
    })?;
    // `tool.handler(reshaped(arguments))` gives it something else.
    let is_as_given = held.calls.iter().all(|call| {
        let mut given = given(program, *call, function).into_iter();
        let argument = given.find(|(own, _)| *own == index);
        argument.is_some_and(|(_, argument)| is_as_given(program, argument, MAX_STEPS))
    });
    is_as_given.then_some(index)
}

/// Whether nothing is seen that makes a new value at `at`.
fn is_as_given(program: &PythonProgram<'_>, at: At, left: usize) -> bool {
    let Some(left) = left.checked_sub(1) else {
        return false;
    };
    let at = bare(program, at);
    let here = |node| At { node, ..at };
    match program.kind(at) {
        "identifier" => {
            let name = program.name_at(at);
            let mut bound = name
                .into_iter()
                .flat_map(|name| program.bound(at.file, name));
            bound.all(|bound| match bound {
                Bound::Value(value) => is_as_given(program, here(*value), left),
                _ => true,
            })
        }
        "attribute" | "subscript" => true,
        "boolean_operator" => {
            let first = program.child(at, "left");
            first.is_some_and(|first| is_as_given(program, first, left))
        }
        "call" => {
            let full = outside(program, at);
            matches!(full.as_deref(), Some("json.loads" | "builtins.dict"))
        }
        _ => false,
    }
}

/// What the code under `key` gets. Where the app puts other code there afterwards,
/// `tool.handler = with_user(tool.handler)`, that code may give more than the model did.
fn given_under(program: &PythonProgram<'_>, key: &str) -> Added<String> {
    let mut added = Added::default();
    let mut sets = program.all("assignment");
    let is_changed = sets.any(|set| {
        let left = program.child(set, "left");
        let name = left.and_then(|left| match program.kind(left) {
            "attribute" => {
                let name = program.source(program.child(left, "attribute")?);
                let is_own =
                    program.child(left, "object").map(|on| program.source(on)) == Some("self");
                Some(name.to_string()).filter(|_| !is_own)
            }
            "subscript" => program.text(program.child(left, "subscript")?),
            _ => None,
        });
        name.as_deref() == Some(key)
    });
    if is_changed {
        added.set(ANY.to_string(), false);
    }
    added
}
