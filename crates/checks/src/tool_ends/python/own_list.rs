//! `for key in schema["required"]: if key not in args: ..`: the code asks for the fields that a
//! description lists, whichever they are. That says nothing about a field it lacks.

use super::dicts::bare;
use crate::client_server::syntax::At;
use crate::extract::python_program::{Bound, PythonProgram};

/// Names that stand for one another.
const MAX_STEPS: usize = 6;
/// The key under which a JSON schema lists them.
const REQUIRED: &str = "required";

/// Whether the name at `key` goes through the `required` list of a schema.
pub(super) fn is_of_the_description(program: &PythonProgram<'_>, key: At) -> bool {
    let bound = program
        .name_at(key)
        .map(|name| program.bound(key.file, name));
    let Some([Bound::Other(node)]) = bound else {
        return false;
    };
    let Some(tree) = program.tree(key.file) else {
        return false;
    };
    let each = tree.parent(*node);
    let is_loop = matches!(tree.kind(each), "for_statement" | "for_in_clause");
    let list = tree.child(each, "right").filter(|_| is_loop);
    list.is_some_and(|node| is_required(program, At { node, ..key }, MAX_STEPS))
}

fn is_required(program: &PythonProgram<'_>, list: At, left: usize) -> bool {
    let Some(left) = left.checked_sub(1) else {
        return false;
    };
    let list = bare(program, list);
    let is_it =
        |key: Option<At>| key.and_then(|key| program.text(key)).as_deref() == Some(REQUIRED);
    match program.kind(list) {
        "attribute" => {
            let key = program.child(list, "attribute");
            key.is_some_and(|key| program.source(key) == REQUIRED)
        }
        "subscript" => is_it(program.child(list, "subscript")),
        // `schema.get("required", [])`
        "call" => {
            let callee = program.child(list, "function");
            let method = callee.and_then(|callee| program.child(callee, "attribute"));
            let arguments = program.arguments(list);
            let first = arguments.first().map(|a| At {
                node: a.value,
                ..list
            });
            method.is_some_and(|method| program.source(method) == "get") && is_it(first)
        }
        "boolean_operator" => program
            .child(list, "left")
            .is_some_and(|list| is_required(program, list, left)),
        "identifier" => {
            let bound = program
                .name_at(list)
                .map(|name| program.bound(list.file, name));
            matches!(bound, Some([Bound::Value(node)])
                if is_required(program, At { node: *node, ..list }, left))
        }
        _ => false,
    }
}
