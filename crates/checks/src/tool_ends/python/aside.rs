//! Tool calls that are put aside in a list and run later: `later.append(call)`, and then
//! `for call in later`.

use super::roles::{Role, Roles};
use crate::client_server::syntax::At;
use crate::extract::python_program::{Name, PythonProgram};

/// Whether all that goes into the empty list `list` with this name is a tool call.
pub(super) fn keeps_calls<'s>(
    program: &PythonProgram<'s>,
    roles: &Roles<'_, 's>,
    name: Name<'s>,
    list: At,
) -> bool {
    let Some(tree) = program.tree(list.file) else {
        return false;
    };
    if !tree.is(list.node, "list") || tree.children(list.node).next().is_some() {
        return false;
    }
    let mut is_any = false;
    for place in program.places(list.file, name) {
        let member = tree.parent(place);
        let call = tree.parent(member);
        let is_added = tree.is(member, "attribute")
            && tree.child(member, "object") == Some(place)
            && tree
                .child(member, "attribute")
                .is_some_and(|method| tree.text(method) == "append")
            && tree.is(call, "call")
            && tree.child(call, "function") == Some(member);
        if !is_added {
            continue;
        }
        let arguments = program.arguments(At { node: call, ..list });
        let mut roles = arguments.iter().map(|argument| {
            roles.of(At {
                node: argument.value,
                ..list
            })
        });
        if !roles.all(|role| role == Some(Role::Call)) {
            return false;
        }
        is_any = true;
    }
    is_any
}
