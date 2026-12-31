//! The arguments go into a variable that stands outside the function: `nonlocal result` and
//! `result = args` in the code of a tool, and `return result` below. What is done with it there is
//! not in the code of the tool.

use std::collections::BTreeSet;

use super::Uses;
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::At;
use crate::extract::python_program::PythonProgram;

impl<'s> Uses<'_, '_, '_, 's> {
    /// Whether code outside of the function uses the variable that gets a value at `name`, for more
    /// than to ask whether it is there.
    pub(super) fn is_used_outside(&self, tree: &Syntax<'s>, name: At) -> bool {
        !uses(self.program(), tree, name).is_empty()
    }

    /// The fields that this code reads out of it.
    pub(super) fn read_outside(&self, tree: &Syntax<'s>, value: At) -> BTreeSet<String> {
        let set = tree.parent(value.node);
        let name = tree.child(set, "left");
        let name = name.filter(|_| tree.is(set, "assignment"));
        let uses = name.map(|node| uses(self.program(), tree, At { node, ..value }));
        uses.into_iter().flatten().flatten().collect()
    }
}

/// Each use outside of the function `name` stands in, with the field it reads.
fn uses(program: &PythonProgram<'_>, tree: &Syntax<'_>, name: At) -> Vec<Option<String>> {
    let here = |node| At { node, ..name };
    let Some(function) = program.function_of(name) else {
        return Vec::new();
    };
    let is_within = |node: NodeId| {
        let (from, to) = tree.span(function.node);
        let (start, end) = tree.span(node);
        from <= start && end <= to
    };
    let key = program.name_at(name);
    let Some(key) = key.filter(|(scope, _)| *scope == tree.root() || !is_within(*scope)) else {
        return Vec::new();
    };
    let places = program.places(name.file, key);
    let places = places.filter(|place| !is_within(*place));
    let used = places.filter_map(|place| {
        let up = tree.parent(place);
        let field = tree.field(place);
        match tree.kind(up) {
            "assignment" if matches!(field, "left" | "type") => None,
            "parenthesized_expression"
            | "not_operator"
            | "if_statement"
            | "elif_clause"
            | "comparison_operator"
            | "global_statement"
            | "nonlocal_statement" => None,
            "boolean_operator" if field == "left" => {
                let operator = tree.child(up, "operator").map(|o| tree.text(o));
                (operator != Some("and")).then_some(None)
            }
            "subscript" if field == "value" => {
                let key = tree.child(up, "subscript");
                Some(key.and_then(|key| program.text(here(key))))
            }
            "attribute" => {
                let member = tree.child(up, "attribute").map(|key| tree.text(key));
                let call = tree.parent(up);
                if member != Some("get") || !tree.is(call, "call") {
                    return Some(member.map(str::to_string));
                }
                let given = program.arguments(here(call));
                Some(given.first().and_then(|one| program.text(here(one.value))))
            }
            _ => Some(None),
        }
    });
    used.collect()
}
