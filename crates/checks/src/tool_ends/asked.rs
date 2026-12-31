//! Whether the code asks at one place if a value is there, in any of the languages read.

use crate::client_server::syntax::tree::{NodeId, Syntax};

/// Enclosing expressions looked at.
const MAX_UP: usize = 30;

/// Whether the value at `value` is held against nothing, or decides what runs next:
/// `args.id === undefined`, `args.id || other`, `if not args.get("id"):`.
pub(super) fn is_asked(tree: &Syntax<'_>, value: NodeId) -> bool {
    let mut node = value;
    for _ in 0..MAX_UP {
        let up = tree.parent(node);
        if up == node {
            return false;
        }
        let field = tree.field(node);
        let is_first = tree.children(up).next() == Some(node);
        match tree.kind(up) {
            "if_statement" | "elif_clause" | "ternary_expression" | "while_statement"
            | "do_statement" => return field == "condition",
            // `a if value else b`.
            "conditional_expression" => return tree.children(up).nth(1) == Some(node),
            "assert_statement" => return is_first,
            "boolean_operator" if field == "left" => return true,
            "binary_expression" | "comparison_operator" => {
                let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
                if field == "left" && matches!(operator, "&&" | "||" | "??") {
                    return true;
                }
                let is_nothing = |node| {
                    matches!(
                        tree.text(node),
                        "undefined" | "null" | "None" | "\"undefined\""
                    )
                };
                if tree
                    .children(up)
                    .any(|other| other != node && is_nothing(other))
                {
                    return true;
                }
                // `one.line === line`: any value will do, a missing one as well.
                let is_same = matches!(operator, "===" | "==" | "!==" | "!=")
                    || tree.text(up).contains(" == ");
                let is_code = |node| {
                    matches!(
                        tree.kind(node),
                        "identifier"
                            | "member_expression"
                            | "attribute"
                            | "call_expression"
                            | "call"
                    )
                };
                if is_same && tree.children(up).any(|o| o != node && is_code(o)) {
                    return false;
                }
            }
            "member_expression"
                if field == "object" && tree.child(up, "optional_chain").is_some() =>
            {
                return true;
            }
            // `z.string().nullable().parse(args.revision)` looks at it.
            "arguments" => {
                let callee = tree.child(tree.parent(up), "function");
                let callee = callee.map_or("", |callee| tree.text(callee));
                return callee != "JSON.parse"
                    && (callee.ends_with(".parse") || callee.ends_with(".safeParse"));
            }
            "statement_block"
            | "block"
            | "expression_statement"
            | "return_statement"
            | "arrow_function"
            | "lambda"
            | "program"
            | "module" => return false,
            _ => {}
        }
        node = up;
    }
    false
}
