//! The arguments as the model wrote them, cut or mended before they are read.

use super::roles::{Role, Roles};
use crate::client_server::syntax::module::{Binding, Module};
use crate::client_server::syntax::{At, Program, Value};
use crate::tool_ends::words::{keeps_text, names_a_field};

/// Steps from what is parsed back to the arguments.
const MAX_STEPS: usize = 12;

/// Whether what is parsed at `at` is the text of the arguments, or the part of it that holds them:
/// `raw.trim()`, `raw.slice(raw.indexOf("{"))`, `raw.match(/\{.*\}/)[0]`, `BLOCK.exec(raw)`.
pub(super) fn is_mended(program: &Program<'_>, roles: &Roles<'_, '_>, at: At) -> bool {
    let Some(module) = program.module(at.file) else {
        return false;
    };
    let mut from = at;
    for step in 0..MAX_STEPS {
        let inner = earlier(program, module, from);
        // The place itself was asked for its role before.
        if step > 0 && roles.of(from) == Some(Role::Raw) {
            return true;
        }
        match inner {
            Some(inner) => from = inner,
            None => return false,
        }
    }
    false
}

/// What the text at `at` was cut from.
fn earlier(program: &Program<'_>, module: &Module<'_>, at: At) -> Option<At> {
    let tree = &module.tree;
    let here = |node| At { node, ..at };
    let node = module.bare(at.node);
    if node != at.node {
        return Some(here(node));
    }
    match tree.kind(node) {
        "identifier" => match module.binding_at(module.key_of(tree.text(node), node)?)? {
            Binding::Value(value) => Some(here(*value)),
            _ => None,
        },
        "subscript_expression" => {
            let index = tree.child(node, "index")?;
            tree.is(index, "number").then_some(())?;
            Some(here(tree.child(node, "object")?))
        }
        "binary_expression" | "ternary_expression" => {
            let part = ["left", "consequence"]
                .iter()
                .find_map(|field| tree.child(node, field));
            Some(here(part?))
        }
        "call_expression" => {
            let callee = module.bare(tree.child(node, "function")?);
            let on = here(tree.child(callee, "object")?);
            let method = tree.text(tree.child(callee, "property")?);
            let arguments = module.arguments(node);
            if method == "exec" {
                return Some(here(*arguments.first()?)).filter(|_| asks_for_none(program, on));
            }
            let mut asked = arguments.iter();
            let is_cut =
                keeps_text(method) && asked.all(|node| asks_for_none(program, here(*node)));
            is_cut.then_some(on)
        }
        _ => None,
    }
}

/// Whether what is looked for, written here or under a name, is none of the fields.
pub(super) fn asks_for_none(program: &Program<'_>, at: At) -> bool {
    let at = match program.value(at) {
        Value::Code(code) => code,
        _ => at,
    };
    let text = program
        .module(at.file)
        .map_or("", |module| module.tree.text(at.node));
    !names_a_field(text)
}
