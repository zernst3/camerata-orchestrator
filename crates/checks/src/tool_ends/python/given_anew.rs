//! What a parameter still holds where the code uses it. `days = str(days)` makes another thing of
//! it, and what the code does with that says nothing about the field.

use super::roles::renewed_at;
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::At;
use crate::extract::python_program::PythonProgram;
use crate::tool_ends::order::{Before, Reached};

/// Methods that give back the text without what stands around it.
const CLEANING: &[&str] = &["strip", "lstrip", "rstrip"];
/// Methods that give back the text in other letters.
const RECASING: &[&str] = &["lower", "upper", "casefold", "title", "capitalize"];

/// What stands at a place where the name of a parameter does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Holds {
    /// What the call gave.
    AsGiven,
    /// The same without spaces, or something of the code's own where there is none:
    /// `port = (port or "").strip()`.
    Cleaned,
    /// In other letters, so it is none of the texts a schema allows.
    Recased,
    Another,
}

pub(super) fn holds(program: &PythonProgram<'_>, at: At) -> Holds {
    let (Some(name), Some(tree)) = (program.name_at(at), program.tree(at.file)) else {
        return Holds::Another;
    };
    let bounds = program.bound(at.file, name);
    let news: Vec<NodeId> = bounds.iter().filter_map(|b| renewed_at(tree, b)).collect();
    let reached = Reached::new(tree, at.node, name.0);
    let of = |new: &NodeId| {
        if reached.after(*new, &news) == Before::Never {
            return Holds::AsGiven;
        }
        let value = tree.child(*new, "right");
        let value = value.filter(|_| tree.is(*new, "assignment"));
        value.map_or(Holds::Another, |value| cleaned(tree, value, name.1))
    };
    news.iter().map(of).max().unwrap_or(Holds::AsGiven)
}

/// `port.strip()`, `(port or "").lower()`, `port.strip() if port else None`.
fn cleaned(tree: &Syntax<'_>, node: NodeId, name: &str) -> Holds {
    let mut inner = tree.children(node);
    let beside = |one: Option<NodeId>, plain: Option<NodeId>| match (one, plain) {
        (Some(one), Some(plain)) if is_plain(tree, plain) => cleaned(tree, one, name),
        _ => Holds::Another,
    };
    match tree.kind(node) {
        "identifier" if tree.text(node) == name => Holds::Cleaned,
        "parenthesized_expression" => inner
            .next()
            .map_or(Holds::Another, |node| cleaned(tree, node, name)),
        "boolean_operator" => {
            let side = |side| tree.child(node, side);
            match side("operator").map(|operator| tree.text(operator)) {
                Some("or") => beside(side("left"), side("right")),
                _ => Holds::Another,
            }
        }
        "conditional_expression" => {
            let (one, other) = (inner.next(), inner.nth(1));
            beside(one, other).min(beside(other, one))
        }
        "call" => {
            let callee = tree.child(node, "function");
            let part = |field| callee.and_then(|callee| tree.child(callee, field));
            let method = part("attribute").map_or("", |method| tree.text(method));
            let on = part("object").map_or(Holds::Another, |on| cleaned(tree, on, name));
            match method {
                method if CLEANING.contains(&method) => on,
                method if RECASING.contains(&method) => on.max(Holds::Recased),
                _ => Holds::Another,
            }
        }
        _ => Holds::Another,
    }
}

fn is_plain(tree: &Syntax<'_>, node: NodeId) -> bool {
    matches!(
        tree.kind(node),
        "string" | "none" | "integer" | "float" | "true" | "false"
    )
}
