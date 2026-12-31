//! The values of an `enum`, or of an object that stands for one.

use std::collections::BTreeSet;

use super::objects::{constant, members, object};
use crate::client_server::syntax::{At, Program, Value};

/// Every value of `enum Kind { Ship = "ship" }` or `{ Ship: "ship" } as const`, when all of them
/// are texts that the code writes out.
pub(super) fn of_enum(program: &Program<'_>, at: At) -> Option<BTreeSet<String>> {
    if let Some(object) = object(program, at) {
        let all = members(program, object);
        let texts = all.list.iter().map(|(_, value)| constant(program, *value));
        return texts.collect::<Option<_>>().filter(|_| all.whole);
    }
    let Value::Code(found) = program.value(at) else {
        return None;
    };
    let tree = &program.module(found.file)?.tree;
    if !tree.is(found.node, "enum_declaration") {
        return None;
    }
    // A member without a value of its own is a number.
    let all = tree.children(tree.child(found.node, "body")?);
    all.map(|member| {
        let value = tree.child(member, "value")?;
        constant(
            program,
            At {
                node: value,
                ..found
            },
        )
    })
    .collect()
}

/// `Object.values(Kind)`.
pub(super) fn of_values(program: &Program<'_>, call: At) -> Option<BTreeSet<String>> {
    let module = program.module(call.file)?;
    let callee = module.tree.child(call.node, "function")?;
    let given = module.arguments(call.node);
    let [of] = given.as_slice() else {
        return None;
    };
    let is_it = module.tree.text(callee) == "Object.values";
    is_it.then(|| of_enum(program, At { node: *of, ..call }))?
}
