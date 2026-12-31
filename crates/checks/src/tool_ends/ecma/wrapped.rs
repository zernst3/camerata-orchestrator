//! The code of a tool that a wrapper of the app calls: `checked(shape, code)` gives back a function
//! that checks what it gets and then runs `code(args)`.

use super::makers::code_behind;
use super::objects::function;
use super::roles::Roles;
use crate::client_server::syntax::{At, Program, Value};

/// A function that a tool gives to its wrapper, and the call in there that runs it.
pub(super) struct Inner {
    call: At,
    pub(super) function: At,
}

/// What the wrapper in `handler: checked(shape, code)` runs. `at`: what stands after `handler:`.
pub(super) fn inner(program: &Program<'_>, at: At) -> Vec<Inner> {
    let found = || {
        let Value::Code(made) = program.value(at) else {
            return None;
        };
        let wrapper = program.callee(made)?;
        let given = program.module(made.file)?.arguments(made.node);
        // What the wrapper gives back, and not the code itself.
        let outer = code_behind(program, at).filter(|outer| outer.file == wrapper.file)?;
        let module = program.module(outer.file)?;
        let calls = module.tree.subtree(outer.node).filter_map(|node| {
            let call = At { node, ..outer };
            let callee = module.tree.child(node, "function");
            let callee = callee.filter(|_| module.tree.is(node, "call_expression"))?;
            let callee = At {
                node: callee,
                ..outer
            };
            let Value::Param(file, param) = program.value(callee) else {
                return None;
            };
            let is_its = At {
                file,
                node: param.function,
            } == wrapper
                && param.path.is_empty();
            let own = given.get(param.index).filter(|_| is_its)?;
            let function = function(program, At { node: *own, ..made })?;
            Some(Inner { call, function })
        });
        Some(calls.collect())
    };
    found().unwrap_or_default()
}

/// Hand each of them what the wrapper gives it.
pub(super) fn hand(program: &Program<'_>, roles: &Roles<'_, '_>, all: &[Inner]) {
    for one in all {
        let Some(module) = program.module(one.call.file) else {
            continue;
        };
        for (index, node) in module.arguments(one.call.node).into_iter().enumerate() {
            if let Some(role) = roles.of(At { node, ..one.call }) {
                roles.hand(one.function, index, role);
            }
        }
    }
}
