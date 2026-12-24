//! What the name of a tool leads to: a branch, a function, or an object that holds the code.

use super::{holds_code, is_function, is_key, is_name};
use crate::client_server::syntax::tree::{NodeId, Syntax};

/// What leads from a name to code.
pub(super) struct Pick {
    /// The lines the code of this name stands on: a branch, or a function.
    pub(super) first: u32,
    pub(super) last: u32,
    /// The name of the function it leads to, when that stands elsewhere.
    pub(super) code: Option<String>,
    /// What the call looks up under the name. `None`: the name leads to a branch.
    pub(super) held: Option<Held>,
}

/// What stands under the name of a tool, and so how it can be called.
pub(super) enum Held {
    Function,
    /// An object, with the keys that may hold its code.
    Object(Vec<String>),
    /// What stands under another name of the app.
    Named(String),
    /// An instance, or what a call gives.
    Other,
}

/// What the name at `node` leads to.
pub(super) fn pick(tree: &Syntax<'_>, node: NodeId) -> Option<Pick> {
    let lines = |node, code, held| Pick {
        first: tree.line(node),
        last: tree.end_line(node),
        code,
        held,
    };
    let text = |node| Some(tree.text(node).to_string());
    let mut inner = node;
    loop {
        let up = tree.parent(inner);
        if up == inner {
            return None;
        }
        let field = tree.field(inner);
        match tree.kind(up) {
            // A branch for the name.
            "if_statement"
            | "elif_clause"
            | "ternary_expression"
            | "conditional_expression"
            | "switch_case"
            | "case_clause" => {
                let is_asked = match tree.kind(up) {
                    "conditional_expression" => tree.children(up).nth(1) == Some(inner),
                    "case_clause" => !tree.is(inner, "block"),
                    "switch_case" => field == "value",
                    _ => field == "condition",
                };
                if !is_asked {
                    return None;
                }
                let condition = tree.text(inner);
                // `if (name !== "x") return;` leads to what stands after it, and
                // `case "x":` may run what the next one has.
                let goes_on = condition.contains("!=") || condition.contains("not in");
                let is_empty = tree.is(up, "switch_case") && tree.children(up).count() < 2;
                let around = if goes_on || is_empty {
                    tree.parent(up)
                } else {
                    up
                };
                return Some(lines(around, None, None));
            }
            "binary_expression" | "boolean_operator"
                if field == "left"
                    && tree
                        .child(up, "operator")
                        .is_some_and(|o| matches!(tree.text(o), "&&" | "and")) =>
            {
                return Some(lines(up, None, None));
            }
            // `name: code` in a table.
            "pair" => {
                let value = tree.child(up, "value")?;
                if field == "key" {
                    return holds_code(tree, value)
                        .then(|| lines(up, text(value), Some(held(tree, value))));
                }
                return holder(tree, up)
                    .map(|object| lines(object, None, Some(held(tree, object))));
            }
            "shorthand_property_identifier" => return None,
            "object" if tree.is(inner, "shorthand_property_identifier") => {
                return Some(lines(
                    inner,
                    text(inner),
                    Some(Held::Named(tree.text(inner).to_string())),
                ));
            }
            // `handlers["x"] = code`.
            "assignment" | "assignment_expression" if field == "left" => {
                let value = tree.child(up, "right")?;
                return holds_code(tree, value)
                    .then(|| lines(up, text(value), Some(held(tree, value))));
            }
            // A function or a class found by its name.
            "function_definition"
            | "function_declaration"
            | "method_definition"
            | "class_definition"
            | "class_declaration"
                if field == "name" =>
            {
                // A decorator may make another thing of a function.
                let is_plain = !tree.kind(up).starts_with("class")
                    && !tree.is(tree.parent(up), "decorated_definition");
                let held = if is_plain {
                    Held::Function
                } else {
                    Held::Other
                };
                return Some(lines(up, text(inner), Some(held)));
            }
            "class_definition" | "class_declaration" => {
                return Some(lines(up, None, Some(Held::Other)))
            }
            "variable_declarator" if field == "name" => {
                let value = tree.child(up, "value")?;
                return is_function(tree, value)
                    .then(|| lines(up, text(inner), Some(Held::Function)));
            }
            // `@tool("x")` above a function.
            "decorator" => return Some(lines(tree.parent(up), None, Some(Held::Other))),
            // `register("x", code)`, `["x", code]`.
            "arguments" | "argument_list" | "array" | "tuple" => {
                // A topic counts only with the call that sends it: see `is_heard`.
                let callee = tree.child(tree.parent(up), "function");
                if callee.is_some_and(|callee| tree.text(callee).ends_with(".on")) {
                    return None;
                }
                let mut others = tree.children(up).filter(|n| *n != inner);
                if let Some(code) = others.find(|n| is_function(tree, *n) || is_name(tree, *n)) {
                    let is_first = tree.children(up).next() == Some(inner);
                    let is_call = tree.kind(up).starts_with("argument");
                    if is_first && (is_function(tree, code) || is_call) {
                        // A function given to a call may be put under any key.
                        let held = match held(tree, code) {
                            Held::Function if is_call => Held::Other,
                            held => held,
                        };
                        return Some(lines(up, text(code), Some(held)));
                    }
                }
            }
            _ => {}
        }
        inner = up;
    }
}

/// The object that holds the code of a tool: `{ name: "x", run: code }`, or
/// `{ definition: { name: "x" }, run: code }` when that is the only name in it.
fn holder(tree: &Syntax<'_>, name: NodeId) -> Option<NodeId> {
    let mut member = name;
    for _ in 0..3 {
        let object = tree.parent(member);
        let mut others = tree.children(object).filter(|n| *n != member);
        let is_code = |n: NodeId| match tree.child(n, "value") {
            Some(value) => is_function(tree, value),
            None => is_function(tree, n),
        };
        if others.any(is_code) {
            let mut others = tree.children(object).filter(|n| *n != member);
            let has_name = |n: NodeId| {
                let mut keys = tree.subtree(n).filter(|k| is_key(tree, *k));
                !is_code(n) && keys.any(|k| tree.text(k).trim_matches(['"', '\'']) == "name")
            };
            return (member == name || !others.any(has_name)).then_some(object);
        }
        member = tree.parent(object);
        if !tree.is(member, "pair") {
            return None;
        }
    }
    None
}

/// What the value of an entry is.
pub(super) fn held(tree: &Syntax<'_>, value: NodeId) -> Held {
    match tree.kind(value) {
        _ if is_function(tree, value) => Held::Function,
        "identifier" => Held::Named(tree.text(value).to_string()),
        "object" | "dictionary" => {
            let mut keys = Vec::new();
            for member in tree.children(value) {
                if matches!(tree.kind(member), "spread_element" | "dictionary_splat") {
                    return Held::Other;
                }
                let is_data = tree
                    .child(member, "value")
                    .is_some_and(|value| !holds_code(tree, value));
                let key = tree
                    .child(member, "key")
                    .or_else(|| tree.child(member, "name"))
                    .unwrap_or(member);
                if !is_data {
                    keys.push(tree.text(key).trim_matches(['"', '\'']).to_string());
                }
            }
            Held::Object(keys)
        }
        _ => Held::Other,
    }
}
