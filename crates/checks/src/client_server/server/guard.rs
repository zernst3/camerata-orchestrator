//! The methods a handler answers when one function gets every method: `if (req.method !==
//! "POST") return ...` and `switch (req.method)`.

use std::collections::BTreeSet;

use super::Methods;
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Program};

/// The methods `function` answers: all of them, unless the code compares the method and refuses
/// every other one.
pub(crate) fn methods(program: &Program<'_>, function: At) -> Methods {
    let Some(module) = program.module(function.file) else {
        return Methods::NotShown;
    };
    let tree = &module.tree;
    let mut seen = BTreeSet::new();
    let mut refuses_the_rest = false;
    for node in tree.subtree(function.node) {
        match tree.kind(node) {
            "if_statement" => {
                let Some(condition) = tree.child(node, "condition") else {
                    continue;
                };
                let compared = compared(module, condition);
                if compared.is_empty() {
                    continue;
                }
                let refused = tree
                    .child(node, "consequence")
                    .is_some_and(|b| is_refusal(module, b));
                let others = tree
                    .child(node, "alternative")
                    .is_some_and(|b| is_last_refusal(module, b));
                for (method, is_equal) in compared {
                    match (is_equal, refused) {
                        // `if (method === "DELETE") return 405`: the others are not named.
                        (true, true) => return Methods::Any,
                        (true, false) => {
                            seen.insert(method);
                        }
                        (false, true) => {
                            seen.insert(method);
                            refuses_the_rest = true;
                        }
                        // `if (method !== "GET") { check() }` says nothing about the rest.
                        (false, false) => {}
                    }
                }
                refuses_the_rest |= others;
            }
            "switch_statement" => {
                let is_method = tree
                    .child(node, "value")
                    .is_some_and(|v| is_method(module, module.bare(v)));
                let Some(body) = tree.child(node, "body").filter(|_| is_method) else {
                    continue;
                };
                for case in tree.children(body) {
                    match tree.child(case, "value") {
                        Some(value) => {
                            seen.insert(plain_key(tree.text(value)).to_ascii_uppercase());
                        }
                        None => refuses_the_rest |= is_refusal(module, case),
                    }
                }
            }
            _ => {}
        }
    }
    // `if (get) { ... } if (post) { ... } return 405`: the last statement refuses.
    let last = tree
        .child(function.node, "body")
        .and_then(|b| tree.children(b).last());
    refuses_the_rest |= last.is_some_and(|l| !tree.is(l, "if_statement") && is_refusal(module, l));
    if refuses_the_rest && !seen.is_empty() {
        Methods::Of(seen)
    } else {
        Methods::Any
    }
}

/// `req.method === "POST"` and `!==` in a condition: the method and whether it is `===`.
fn compared(module: &Module<'_>, condition: NodeId) -> Vec<(String, bool)> {
    let tree = &module.tree;
    tree.subtree(condition)
        .filter(|n| tree.is(*n, "binary_expression"))
        .filter_map(|n| {
            let equal = match tree.text(tree.child(n, "operator")?) {
                "===" | "==" => true,
                "!==" | "!=" => false,
                _ => return None,
            };
            let (left, right) = (tree.child(n, "left")?, tree.child(n, "right")?);
            let value = if is_method(module, module.bare(left)) {
                right
            } else if is_method(module, module.bare(right)) {
                left
            } else {
                return None;
            };
            tree.is(value, "string")
                .then(|| (plain_key(tree.text(value)).to_ascii_uppercase(), equal))
        })
        .collect()
}

fn is_method(module: &Module<'_>, node: NodeId) -> bool {
    matches!(
        module.tree.text(node),
        "req.method" | "request.method" | "method" | "_req.method"
    )
}

/// Whether a branch answers 405, 404 or 400 or throws.
fn is_refusal(module: &Module<'_>, branch: NodeId) -> bool {
    let tree = &module.tree;
    tree.subtree(branch).any(|n| match tree.kind(n) {
        "throw_statement" => true,
        "number" => matches!(tree.text(n), "405" | "404" | "400" | "501"),
        _ => false,
    })
}

/// The `else` at the end of an `if` chain.
fn is_last_refusal(module: &Module<'_>, clause: NodeId) -> bool {
    let tree = &module.tree;
    let goes_on = tree.children(clause).any(|c| tree.is(c, "if_statement"));
    !goes_on && is_refusal(module, clause)
}
