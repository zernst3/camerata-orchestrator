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
    let calls = held.calls.iter().map(|call| {
        let mut given = given(program, *call, function).into_iter();
        let argument = given.find(|(own, _)| *own == index);
        argument.map_or(Gives::Other, |(_, argument)| {
            gives(program, argument, MAX_STEPS)
        })
    });
    let calls: Vec<Gives> = calls.collect();
    let is_shown = calls.is_empty() || calls.contains(&Gives::AsItIs);
    (is_shown && !calls.contains(&Gives::Remade)).then_some(index)
}

/// What a call hands in, when nobody sees whether it comes from a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Gives {
    /// What the code got itself.
    AsItIs,
    /// What another function made: `tool.handler(reshaped(arguments))`.
    Remade,
    /// Something of the code's own: `tool.handler({"status": "failed"})`.
    Other,
}

fn gives(program: &PythonProgram<'_>, at: At, left: usize) -> Gives {
    let Some(left) = left.checked_sub(1) else {
        return Gives::Remade;
    };
    let at = bare(program, at);
    let here = |node| At { node, ..at };
    match program.kind(at) {
        "identifier" => {
            let name = program.name_at(at);
            let bound = name
                .into_iter()
                .flat_map(|name| program.bound(at.file, name));
            let mut all = bound.filter_map(|bound| match bound {
                Bound::Value(value) => Some(gives(program, here(*value), left)),
                _ => None,
            });
            let first = all.next().unwrap_or(Gives::AsItIs);
            all.fold(
                first,
                |known, next| if known == next { known } else { Gives::Remade },
            )
        }
        "attribute" | "subscript" => Gives::AsItIs,
        "boolean_operator" => {
            let first = program.child(at, "left");
            first.map_or(Gives::Other, |first| gives(program, first, left))
        }
        "call" => match outside(program, at).as_deref() {
            Some("json.loads" | "builtins.dict") => Gives::AsItIs,
            _ => Gives::Remade,
        },
        "await" | "dictionary_comprehension" => Gives::Remade,
        _ => Gives::Other,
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
