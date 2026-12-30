//! Code that hands the arguments back in its answer: `return {"plan": {**args}}`. Whoever gets the
//! answer has every field, so none of them is lost.

use super::dicts::bare;
use super::roles::Roles;
use crate::client_server::syntax::At;
use crate::extract::python_program::PythonProgram;

pub(super) fn answers_all(
    program: &PythonProgram<'_>,
    roles: &Roles<'_, '_>,
    function: At,
) -> bool {
    let Some(tree) = program.tree(function.file) else {
        return false;
    };
    let answers = tree.subtree(function.node).filter(|node| {
        let at = At {
            node: *node,
            ..function
        };
        tree.is(*node, "return_statement") && program.function_of(at) == Some(function)
    });
    let mut open: Vec<_> = answers.flat_map(|answer| tree.children(answer)).collect();
    while let Some(node) = open.pop() {
        let at = bare(program, At { node, ..function });
        if at.file != function.file {
            continue;
        }
        let role = roles.of(at);
        if role.is_some_and(|role| role.is_whole() && !role.is_a_call()) {
            return true;
        }
        match tree.kind(at.node) {
            "dictionary" | "list" | "tuple" | "dictionary_splat" | "expression_list" => {
                open.extend(tree.children(at.node));
            }
            "pair" => open.extend(tree.child(at.node, "value")),
            _ => {}
        }
    }
    false
}
