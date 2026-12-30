//! A field that is read only where another one is missing:
//! `args["id"] if "id" in args else args["code"]`.

use super::dicts::bare;
use super::flow::{operator, Flow};
use super::needs::asked_for;
use super::roles::{operands, Role};
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::At;
use crate::extract::python_program::{is_function, Bound};

/// The other field, when the read at `at` runs only where that one is missing.
pub(super) fn instead_of(flow: &Flow<'_, '_, '_>, at: At, key: &str) -> Option<String> {
    let tree = flow.program.tree(at.file)?;
    let asks = Asks { flow, tree };
    let here = |node| At { node, ..at };
    let mut node = at.node;
    let mut found = Vec::new();
    loop {
        let up = tree.parent(node);
        if up == node || is_function(tree.kind(up)) {
            break;
        }
        match tree.kind(up) {
            "boolean_operator" if tree.field(node) == "right" => {
                let is_and = tree.child(up, "operator").map(|o| tree.text(o)) == Some("and");
                found.extend(asks.missing(here(tree.child(up, "left")?), is_and));
            }
            "conditional_expression" => {
                let parts: Vec<NodeId> = tree.children(up).collect();
                if let [then, condition, _] = parts.as_slice() {
                    if node != *condition {
                        found.extend(asks.missing(here(*condition), node == *then));
                    }
                }
            }
            "if_statement" | "elif_clause" if tree.field(node) != "condition" => {
                let condition = here(tree.child(up, "condition")?);
                found.extend(asks.missing(condition, tree.field(node) == "consequence"));
                // The branches in between were not taken either.
                let before = tree.children(up).take_while(|n| *n != node);
                for one in before.filter(|n| tree.is(*n, "elif_clause")) {
                    found.extend(asks.missing(here(tree.child(one, "condition")?), false));
                }
            }
            // `if "id" in args: return find(args["id"])` before it.
            "block" | "module" => {
                let before = tree.children(up).take_while(|n| *n != node);
                for one in before.filter(|n| tree.is(*n, "if_statement")) {
                    let then = tree.child(one, "consequence");
                    if then.is_some_and(|then| leaves(tree, then)) {
                        let condition = here(tree.child(one, "condition")?);
                        found.extend(asks.missing(condition, false));
                    }
                }
            }
            _ => {}
        }
        node = up;
    }
    found.into_iter().find(|other| other != key)
}

/// Whether code always leaves the block it stands in.
pub(super) fn leaves(tree: &Syntax<'_>, then: NodeId) -> bool {
    tree.children(then).last().is_some_and(|n| {
        matches!(
            tree.kind(n),
            "return_statement" | "raise_statement" | "continue_statement" | "break_statement"
        )
    })
}

struct Asks<'f, 'a, 'p, 's> {
    flow: &'f Flow<'a, 'p, 's>,
    tree: &'f Syntax<'s>,
}

impl Asks<'_, '_, '_, '_> {
    /// The fields that are missing for sure when the condition at `at` is `truth`.
    fn missing(&self, at: At, truth: bool) -> Vec<String> {
        let tree = self.tree;
        let at = bare(self.flow.program, at);
        let here = |node| At { node, ..at };
        let child = |field| tree.child(at.node, field).map(here);
        let asked = asked_for(self.flow, tree, at);
        let asked = asked.and_then(|(_, keys)| <[String; 1]>::try_from(keys).ok());
        if let Some([key]) = asked {
            let is_there = operator(tree, at.node) == "in";
            return if truth == is_there {
                Vec::new()
            } else {
                vec![key]
            };
        }
        match tree.kind(at.node) {
            "not_operator" => {
                child("argument").map_or_else(Vec::new, |inner| self.missing(inner, !truth))
            }
            "boolean_operator" => {
                let is_and = child("operator").map(|o| tree.text(o.node)) == Some("and");
                // Each side is so for sure only this way round.
                match (child("left"), child("right")) {
                    (Some(left), Some(right)) if is_and == truth => {
                        [self.missing(left, truth), self.missing(right, truth)].concat()
                    }
                    _ => Vec::new(),
                }
            }
            "comparison_operator" => {
                let is_nothing = |n: &NodeId| tree.is(*n, "none");
                let sides = operands(tree, at.node);
                let operator = operator(tree, at.node);
                match sides.as_slice() {
                    [one, other] if is_nothing(other) => match operator.as_str() {
                        "is" | "==" if truth => self.missing(here(*one), false),
                        "is not" | "!=" if !truth => self.missing(here(*one), false),
                        _ => Vec::new(),
                    },
                    _ => Vec::new(),
                }
            }
            _ if truth => Vec::new(),
            _ => self.field(at).into_iter().collect(),
        }
    }

    /// The field an expression is, a name that had it first included.
    fn field(&self, at: At) -> Option<String> {
        if let Some(Role::Field(key, _)) = self.flow.roles.of(at) {
            return Some(key);
        }
        let name = self.flow.program.name_at(at)?;
        match self.flow.program.bound(at.file, name).first()? {
            Bound::Value(node) => match self.flow.roles.of(At { node: *node, ..at })? {
                Role::Field(key, _) => Some(key),
                _ => None,
            },
            _ => None,
        }
    }
}
