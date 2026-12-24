//! Whether the code can do without a setting, as far as the place that reads it shows: it has
//! another value (`?? "x"`), or the setting only switches something (`X ? a : b`). An empty text
//! is no other value: `?? ""` often stands there only for the type.

use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;

/// Whether what `node` reads may be missing.
pub(super) fn can_do_without(module: &Module<'_>, node: NodeId) -> bool {
    let tree = &module.tree;
    let (mut node, mut may_stop) = (node, false);
    loop {
        let up = tree.parent(node);
        if up == node {
            return false;
        }
        let is = |field| tree.child(up, field) == Some(node);
        let other = |field| tree.child(up, field);
        match tree.kind(up) {
            "parenthesized_expression"
            | "as_expression"
            | "satisfies_expression"
            | "non_null_expression" => {}
            "binary_expression" => {
                let sign = other("operator").map_or("", |o| tree.text(o));
                let beside = other(if is("left") { "right" } else { "left" });
                match sign {
                    "??" | "||" if is("left") => {
                        return beside.is_some_and(|b| is_value(module, b));
                    }
                    "??" | "||" => {}
                    // `X === "1"`: without it the answer is no.
                    "===" | "==" | "!==" | "!=" => {
                        return beside.is_some_and(|b| {
                            tree.is(module.bare(b), "string") && is_value(module, b)
                        });
                    }
                    _ => return false,
                }
            }
            "unary_expression" if tree.text(up).starts_with('!') => {
                let above = tree.parent(up);
                // `{ reuse: !X }` hands on a yes or a no, and `if (!X)` may stop the program.
                return tree.is(above, "pair")
                    || (tree.is(above, "unary_expression") && tree.text(above).starts_with('!'));
            }
            "ternary_expression" if is("condition") => {
                return other("alternative").is_some_and(|b| !is_call(module, b));
            }
            "ternary_expression" => {}
            // `X?.split(",")` stops where there is nothing, and so does what follows it.
            "member_expression" if is("object") => {
                may_stop |= tree.children(up).any(|n| tree.text(n) == "?.");
                if !may_stop {
                    return false;
                }
            }
            "call_expression" if may_stop && is("function") => {}
            "arguments" => {
                let call = tree.parent(up);
                let callee = tree.child(call, "function").map_or("", |f| tree.text(f));
                match callee {
                    "Boolean" => return true,
                    "Number" | "parseInt" | "parseFloat" | "Number.parseInt"
                    | "Number.parseFloat"
                        if module.arguments(call).first() == Some(&node) =>
                    {
                        node = call;
                        continue;
                    }
                    _ => return false,
                }
            }
            _ => return false,
        }
        node = up;
    }
}

/// Whether the code at `node` is a value to go on with. A call may stop the program instead.
pub(super) fn is_value(module: &Module<'_>, node: NodeId) -> bool {
    let text = module.tree.text(module.bare(node));
    !is_call(module, node) && !matches!(text, "undefined" | "null" | "\"\"" | "''" | "``")
}

fn is_call(module: &Module<'_>, node: NodeId) -> bool {
    matches!(
        module.tree.kind(module.bare(node)),
        "call_expression" | "await_expression" | "new_expression"
    )
}
