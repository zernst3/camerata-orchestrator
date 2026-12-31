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
                            | "binary_operator"
                    ) || is_a_sum(tree, node)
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
                if !callee.is_some_and(|callee| asks_a_list(tree, callee)) {
                    let callee = callee.map_or("", |callee| tree.text(callee));
                    return callee != "JSON.parse"
                        && (callee.ends_with(".parse") || callee.ends_with(".safeParse"));
                }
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

/// `["web", "own"].includes`, `KINDS.includes`, `kinds.has`: the call is a comparison with several.
/// A text that is asked whether it includes something is not.
fn asks_a_list(tree: &Syntax<'_>, callee: NodeId) -> bool {
    let method = tree.child(callee, "property").map_or("", |m| tree.text(m));
    let is_list = |on: NodeId| {
        let name = tree.text(on);
        let has = |is: fn(char) -> bool| name.chars().any(is);
        name.starts_with('[')
            || name.starts_with("([")
            || (tree.is(on, "identifier") && has(char::is_uppercase) && !has(char::is_lowercase))
    };
    method == "has" || (method == "includes" && tree.child(callee, "object").is_some_and(is_list))
}

/// `one.line + 1`.
fn is_a_sum(tree: &Syntax<'_>, node: NodeId) -> bool {
    let operator = tree.child(node, "operator").map_or("", |o| tree.text(o));
    tree.is(node, "binary_expression") && matches!(operator, "+" | "-" | "*" | "/" | "%")
}

/// Whether a list keeps the tools it was written with, as far as the uses of its name in one file
/// say.
pub(super) fn keeps_its_items(tree: &Syntax<'_>, name: &str) -> bool {
    let mut uses = tree.subtree(tree.root()).filter(|node| {
        matches!(
            tree.kind(*node),
            "identifier" | "shorthand_property_identifier"
        ) && tree.text(*node) == name
    });
    uses.all(|node| {
        let up = tree.parent(node);
        let field = tree.field(node);
        match tree.kind(up) {
            "variable_declarator" => field == "name",
            "assignment" => field == "left",
            "pair" => field == "value" && is_tools(tree, tree.child(up, "key")),
            "keyword_argument" => field == "name" || is_tools(tree, tree.child(up, "name")),
            // `{ messages, tools }`.
            "object" => name == "tools",
            "import_specifier" | "export_specifier" | "dotted_name" => true,
            "for_in_statement" | "for_statement" | "for_in_clause" => field == "right",
            _ => false,
        }
    })
}

fn is_tools(tree: &Syntax<'_>, key: Option<NodeId>) -> bool {
    key.is_some_and(|key| tree.text(key).trim_matches(['"', '\'']) == "tools")
}
