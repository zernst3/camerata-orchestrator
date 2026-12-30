//! What a function of the repository gives back beside something else: `return None, "bad json"` at
//! one end and `return args, None` at the other, a dict with both, or an object of a small class.

use super::{returned, Role, Roles};
use crate::client_server::syntax::At;
use crate::extract::python_program::Value;
use crate::tool_ends::python::dicts::{bare, dict, members};
use crate::tool_ends::python::held::given_to_class;

/// Which part of a result is asked for.
#[derive(Clone, Copy)]
pub(super) enum PartOf<'k> {
    /// `args` in `args, error = parse(text)`.
    Place(usize),
    /// `result.args` and `result["args"]`.
    Key(&'k str),
}

/// What one end of the function gives for the part.
enum End {
    Code(At),
    Nothing,
    NotShown,
}

impl Roles<'_, '_> {
    /// The part of what the call behind `on` gives back. An end that has nothing there gives none.
    pub(super) fn of_result(&self, on: At, part: PartOf<'_>) -> Option<Role> {
        let Value::Code(call) = self.program.value(bare(self.program, on)) else {
            return None;
        };
        if self.program.kind(call) != "call" {
            return None;
        }
        let ends = self.program.returns(self.callee(call)?);
        let mut roles = Vec::new();
        for end in ends {
            match self.at_end(bare(self.program, end), part) {
                End::Code(at) => roles.push(self.of(at)?),
                End::Nothing => {}
                End::NotShown => return None,
            }
        }
        // A field that one end gives may come from somewhere else at the other.
        returned(roles.into_iter()).filter(|role| !matches!(role, Role::Field(..)))
    }

    fn at_end(&self, end: At, part: PartOf<'_>) -> End {
        let program = self.program;
        let is_nothing = |at: At| {
            matches!(
                program.source(at),
                "None" | "{}" | "False" | "True" | "\"\"" | "''" | "dict()"
            )
        };
        if is_nothing(end) {
            return End::Nothing;
        }
        let found = match part {
            PartOf::Place(index) => {
                let tree = program.tree(end.file);
                let is_pair = matches!(program.kind(end), "expression_list" | "tuple");
                let node = tree.and_then(|tree| tree.children(end.node).nth(index));
                node.filter(|_| is_pair).map(|node| At { node, ..end })
            }
            PartOf::Key(key) => match dict(program, end) {
                Some(result) => {
                    let parts = members(program, result);
                    match parts.get(key) {
                        None if parts.whole => return End::Nothing,
                        found => found,
                    }
                }
                None => {
                    let made = match program.value(end) {
                        Value::Code(made) if program.kind(made) == "call" => Some(made),
                        _ => None,
                    };
                    // A field that is not given has its default.
                    let is_named = |made: &At| {
                        let arguments = program.arguments(*made);
                        arguments
                            .iter()
                            .all(|a| a.name.is_some_and(|name| name != key))
                    };
                    match made.map(|made| (given_to_class(program, made, key), made)) {
                        Some((None, made)) if is_named(&made) => return End::Nothing,
                        Some((found, _)) => found,
                        None => None,
                    }
                }
            },
        };
        match found {
            Some(at) if is_nothing(at) => End::Nothing,
            Some(at) => End::Code(at),
            None => End::NotShown,
        }
    }
}
