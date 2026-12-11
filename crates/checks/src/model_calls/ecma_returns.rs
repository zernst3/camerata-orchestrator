//! JavaScript and TypeScript: the functions a file defines and what they return, so a client a
//! same-file function makes and returns (`const c = makeClient()`) is followed to its class
//! (#998). [`super::ecma`] reads each returned value.

use std::collections::HashMap;

use tree_sitter::Node;

use super::ecma::unwrap;
use crate::extract::ecma_walk::{named_children, text};

/// The functions `nodes` define, by name: `function f() {}`, and `const f = () => ...` or
/// `const f = function () {}`.
pub(super) fn local_functions<'t>(
    nodes: &[Node<'t>],
    source: &str,
) -> HashMap<String, Vec<Node<'t>>> {
    let mut out: HashMap<String, Vec<Node<'t>>> = HashMap::new();
    for node in nodes {
        let (name, function) = match node.kind() {
            "function_declaration" => (node.child_by_field_name("name"), Some(*node)),
            "variable_declarator" => (
                node.child_by_field_name("name")
                    .filter(|n| n.kind() == "identifier"),
                node.child_by_field_name("value").map(unwrap).filter(|v| {
                    matches!(
                        v.kind(),
                        "arrow_function" | "function_expression" | "function"
                    )
                }),
            ),
            _ => continue,
        };
        if let (Some(name), Some(function)) = (name, function) {
            out.entry(text(name, source).to_string())
                .or_default()
                .push(function);
        }
    }
    out
}

/// The values a function returns: the argument of each `return` in its body, outside the
/// functions nested in it, or an arrow function's expression body.
pub(super) fn returned_values(function: Node<'_>) -> Vec<Node<'_>> {
    let Some(body) = function.child_by_field_name("body") else {
        return Vec::new();
    };
    if body.kind() != "statement_block" {
        return vec![body];
    }
    fn walk<'t>(node: Node<'t>, out: &mut Vec<Node<'t>>) {
        for child in named_children(node) {
            if crate::extract::ecma_walk::is_function_like(child)
                || matches!(child.kind(), "class_declaration" | "class")
            {
                continue;
            }
            if child.kind() == "return_statement" {
                out.extend(named_children(child).into_iter().next());
                continue;
            }
            walk(child, out);
        }
    }
    let mut out = Vec::new();
    walk(body, &mut out);
    out
}
