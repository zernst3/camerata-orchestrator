//! A handler that only sends on what it got: `ws.on("message", (data) => client.send(data))`.

use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::At;
use crate::message_ends::code::Code;
use crate::message_ends::fields::taken::parameters;

/// Places of one name.
const MAX_USES: usize = 50;
/// Names for names.
const MAX_NAMES: usize = 4;

/// Whether each place that has the message sends it, or only writes it down. `field` holds the
/// text in the value at `index`.
pub(super) fn is_only_sent_on(
    code: &Code<'_, '_>,
    handler: At,
    (field, index): (&str, usize),
) -> bool {
    let known = code.function(handler).zip(code.bound(handler));
    let module = known.and_then(|(function, _)| code.program.module(function.file));
    let Some(((function, own), module)) = known.zip(module) else {
        return false;
    };
    let all = parameters(module, function.node);
    let Some(parameter) = all.get(index + own) else {
        return false;
    };
    let tree = &module.tree;
    let name = tree.child(*parameter, "pattern").unwrap_or(*parameter);
    let mut is_sent = false;
    let is_only =
        tree.is(name, "identifier") && follow(module, name, field, MAX_NAMES, &mut is_sent);
    is_only && is_sent
}

fn follow(module: &Module<'_>, name: NodeId, field: &str, left: usize, is_sent: &mut bool) -> bool {
    let tree = &module.tree;
    let (uses, all) = module.uses_of(tree.text(name), name, MAX_USES);
    all && left > 0
        && uses.into_iter().all(|node| {
            let mut node = node;
            if !field.is_empty() {
                node = tree.parent(node);
                let key = tree.child(node, "property").map(|key| tree.text(key));
                if key != Some(field) {
                    return false;
                }
            }
            goes_out(module, node, left, is_sent)
        })
}

fn goes_out(module: &Module<'_>, node: NodeId, left: usize, is_sent: &mut bool) -> bool {
    let tree = &module.tree;
    let mut node = node;
    loop {
        let up = tree.parent(node);
        let is = |field: &str| tree.child(up, field) == Some(node);
        match tree.kind(up) {
            // `data.toString()`
            "member_expression" if is("object") => {
                let key = tree.child(up, "property").map_or("", |key| tree.text(key));
                node = tree.parent(up);
                if key != "toString" || !tree.is(node, "call_expression") {
                    return false;
                }
            }
            "ternary_expression" if is("condition") => return false,
            "ternary_expression"
            | "parenthesized_expression"
            | "template_substitution"
            | "template_string" => node = up,
            "variable_declarator" if is("value") => {
                let name = tree.child(up, "name");
                let name = name.filter(|name| tree.is(*name, "identifier"));
                return name.is_some_and(|name| follow(module, name, "", left - 1, is_sent));
            }
            "arguments" => {
                let call = tree.parent(up);
                let called = tree.child(call, "function").map_or("", |c| tree.text(c));
                match called {
                    "String" => node = call,
                    _ if called.ends_with(".send") => {
                        *is_sent = true;
                        return true;
                    }
                    _ => return called.starts_with("console."),
                }
            }
            _ => return false,
        }
    }
}
