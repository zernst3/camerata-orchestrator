//! The code checks the arguments with the schema of the tool itself, whichever tool it is:
//! `z.object(tool.args).parse(args)`. That says nothing the description does not say.

use std::collections::HashSet;

use super::schema::{is_zod, method, KEEPS_FIELDS};
use crate::client_server::syntax::module::{Binding, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Program, Value};

/// Expressions followed into one another.
const MAX_STEPS: usize = 8;

/// Whether the schema at `schema` is made of the one a tool is described with. `own`: where the
/// code takes that out of a tool.
pub(super) fn is_of_the_tool(program: &Program<'_>, own: &HashSet<At>, schema: At) -> bool {
    !own.is_empty() && made_of(program, own, schema, MAX_STEPS)
}

fn made_of(program: &Program<'_>, own: &HashSet<At>, at: At, left: usize) -> bool {
    let (Some(module), Some(left)) = (program.module(at.file), left.checked_sub(1)) else {
        return false;
    };
    let node = module.bare(at.node);
    let at = At { node, ..at };
    if own.contains(&at) {
        return true;
    }
    if let Some(value) = named(module, node) {
        return made_of(program, own, At { node: value, ..at }, left);
    }
    let code = match program.value(at) {
        Value::Code(code) => code,
        _ => return false,
    };
    let Some(module) = program.module(code.file) else {
        return false;
    };
    let tree = &module.tree;
    let here = |node| At { node, ..code };
    match tree.kind(code.node) {
        "object" => tree.children(code.node).any(|node| {
            let inner = tree.children(node).next();
            tree.is(node, "spread_element")
                && inner.is_some_and(|inner| made_of(program, own, here(inner), left))
        }),
        "call_expression" => {
            if let Some((on, name)) = method(program, code) {
                if matches!(program.value(on), Value::Outside(outside) if is_zod(outside.specifier))
                {
                    let first = module.arguments(code.node).first().copied();
                    return matches!(name, "object" | "strictObject" | "looseObject")
                        && first.is_some_and(|first| made_of(program, own, here(first), left));
                }
                let is_kept = KEEPS_FIELDS.contains(&name)
                    || matches!(name, "extend" | "safeExtend" | "partial" | "passthrough");
                if is_kept && made_of(program, own, on, left) {
                    return true;
                }
            }
            let returns = program.callee(code).map(|made_by| program.returns(made_by));
            returns.is_some_and(|returns| {
                !returns.is_empty() && returns.iter().all(|at| made_of(program, own, *at, left))
            })
        }
        _ => false,
    }
}

/// What a name was given.
fn named(module: &Module<'_>, node: NodeId) -> Option<NodeId> {
    if !module.tree.is(node, "identifier") {
        return None;
    }
    match module.binding_at(module.key_of(module.tree.text(node), node)?)? {
        Binding::Value(value) => Some(*value),
        _ => None,
    }
}
