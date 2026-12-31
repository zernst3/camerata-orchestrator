//! Servers of the Model Context Protocol that read its messages without a package:
//! `if (message.method === "tools/call") return run(message.params.name, ..)`.
//!
//! Read on 2026-12-31 in the protocol's own pages (`server/tools`): the message is
//! `{ jsonrpc, id, method: "tools/call", params: { name, arguments } }`, the arguments are an
//! object, and `tools/list` is answered with `{ tools: [..] }`.

use crate::client_server::syntax::tree::{NodeId, Syntax};

/// Enclosing conditions looked at.
const MAX_UP: usize = 6;

/// The code of one file that answers the two messages about tools.
#[derive(Default)]
pub(super) struct Answers {
    /// What runs when a tool is called.
    pub(super) calls: Vec<NodeId>,
    /// What runs when the tools are asked for.
    pub(super) lists: Vec<NodeId>,
}

impl Answers {
    /// A file that only knows the call may pass it on or write it down, so both must stand there.
    pub(super) fn of(tree: &Syntax<'_>) -> Self {
        let text = tree.text(tree.root());
        if !(text.contains("tools/call") && text.contains("tools/list")) {
            return Answers::default();
        }
        let mut found = Answers::default();
        for node in tree.subtree(tree.root()) {
            if !tree.is(node, "string") {
                continue;
            }
            match tree.text(node).trim_matches(['"', '\'']) {
                "tools/call" => found.calls.extend(runs_after(tree, node)),
                "tools/list" => found.lists.extend(runs_after(tree, node)),
                _ => {}
            }
        }
        if found.calls.is_empty() || found.lists.is_empty() {
            return Answers::default();
        }
        found
    }

    /// Whether `node` runs because a tool is called.
    pub(super) fn is_in_a_call(&self, tree: &Syntax<'_>, node: NodeId) -> bool {
        self.calls.iter().any(|region| tree.holds(*region, node))
    }
}

/// What runs when the method of a message is the text at `name`.
fn runs_after(tree: &Syntax<'_>, name: NodeId) -> Vec<NodeId> {
    let up = tree.parent(name);
    match tree.kind(up) {
        "switch_case" if tree.field(name) == "value" => vec![up],
        "case_pattern" => vec![tree.parent(up)],
        "binary_expression" | "comparison_operator" => compared(tree, name, up),
        _ => Vec::new(),
    }
}

/// `method === "tools/call"`, and `if (method !== "tools/call") return;` before the rest.
fn compared(tree: &Syntax<'_>, name: NodeId, test: NodeId) -> Vec<NodeId> {
    let sides = tree.children(test);
    let sides: Vec<NodeId> = sides
        .filter(|n| !tree.field(*n).starts_with("operator"))
        .collect();
    let is_method = sides.len() == 2
        && sides.iter().any(|side| {
            let text = tree.text(*side).trim_end_matches([')', ']', '"', '\'']);
            *side != name && text.ends_with("method")
        });
    if !is_method {
        return Vec::new();
    }
    let between = tree.text(test);
    let is_other = between.contains("!=");
    if !is_other && !between.contains("==") {
        return Vec::new();
    }
    // `a && b` runs what follows only when both are true, `a || b` leaves when one of them is.
    let mut node = test;
    for _ in 0..MAX_UP {
        let up = tree.parent(node);
        let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
        let goes_on = match tree.kind(up) {
            "parenthesized_expression" => true,
            "binary_expression" | "boolean_operator" if is_other => {
                matches!(operator, "||" | "or")
            }
            "binary_expression" | "boolean_operator" => matches!(operator, "&&" | "and"),
            _ => false,
        };
        if !goes_on {
            break;
        }
        node = up;
    }
    let up = tree.parent(node);
    let is_condition = matches!(
        tree.kind(up),
        "if_statement" | "elif_clause" | "ternary_expression"
    ) && tree.field(node) == "condition";
    let Some(then) = tree.child(up, "consequence").filter(|_| is_condition) else {
        return Vec::new();
    };
    if !is_other {
        return vec![then];
    }
    if !tree.is(up, "if_statement")
        || tree.child(up, "alternative").is_some()
        || !leaves(tree, then)
    {
        return Vec::new();
    }
    let rest = tree.children(tree.parent(up));
    rest.skip_while(|node| *node != up).skip(1).collect()
}

/// Whether nothing after it runs.
fn leaves(tree: &Syntax<'_>, block: NodeId) -> bool {
    let is_way_out = |node| {
        matches!(
            tree.kind(node),
            "return_statement" | "throw_statement" | "raise_statement" | "continue_statement"
        )
    };
    is_way_out(block) || tree.children(block).last().is_some_and(is_way_out)
}
