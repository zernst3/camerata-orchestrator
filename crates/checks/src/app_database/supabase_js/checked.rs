//! A value behind a check of its shape, which gives back what it was given.

use crate::client_server::syntax::module::Binding;
use crate::client_server::syntax::{At, Program, Value};

/// The value of `keys().url`, where `keys` gives back an object that only a check of its shape
/// stands around: `schema.parse({ url: process.env.SUPABASE_URL })`.
pub(super) fn behind_a_check(program: &Program<'_>, at: At) -> Option<At> {
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let mut node = module.bare(at.node);
    if tree.is(node, "identifier") {
        // `const url = keys().url;`
        let Binding::Value(value) = module.binding(tree.text(node), node)? else {
            return None;
        };
        node = module.bare(*value);
    }
    let key = tree.text(tree.child(node, "property")?);
    let object = tree.child(node, "object")?;
    let mut value = program.value(At { node: object, ..at });
    for _ in 0..4 {
        let Value::Code(made) = value else {
            return None;
        };
        let module = program.module(made.file)?;
        let tree = &module.tree;
        if tree.is(made.node, "object") {
            return match program.member_of(value, key) {
                Value::Code(found) => Some(found),
                // The variable itself is no value of the code.
                _ => {
                    let mut pairs = tree.children(made.node);
                    let pair = pairs
                        .find(|p| tree.child(*p, "key").is_some_and(|k| tree.text(k) == key))?;
                    let node = tree.child(pair, "value")?;
                    Some(At { node, ..made })
                }
            };
        }
        if !tree.is(made.node, "call_expression") {
            return None;
        }
        let callee = module.bare(tree.child(made.node, "function")?);
        let method = tree.child(callee, "property").map(|p| tree.text(p));
        let next = if matches!(method, Some("parse")) {
            At {
                node: *module.arguments(made.node).first()?,
                ..made
            }
        } else {
            let returns = program.returns(program.callee(made)?);
            let [only] = returns.as_slice() else {
                return None;
            };
            let module = program.module(only.file)?;
            At {
                node: module.bare(only.node),
                ..*only
            }
        };
        value = match program.value(next) {
            Value::Code(at) => Value::Code(at),
            _ => Value::Code(next),
        };
    }
    None
}
