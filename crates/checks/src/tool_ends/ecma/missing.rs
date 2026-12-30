//! A field that is read only where another one is missing: `args.id ?? args.code`.

use super::flow::Flow;
use super::reads::asked_for;
use super::roles::Role;
use crate::client_server::syntax::module::{is_function, Binding, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::At;

/// The other field, when the read at `at` runs only where that one is missing.
pub(super) fn instead_of(flow: &Flow<'_, '_, '_>, at: At, key: &str) -> Option<String> {
    let module = flow.program.module(at.file)?;
    let tree = &module.tree;
    let asks = Asks { flow, module };
    let here = |node| At { node, ..at };
    let mut node = at.node;
    let mut found = Vec::new();
    loop {
        let up = tree.parent(node);
        if up == node || is_function(tree.kind(up)) {
            break;
        }
        let field = tree.field(node);
        match tree.kind(up) {
            "binary_expression" if field == "right" => {
                let operator = tree.child(up, "operator").map(|o| tree.text(o));
                let left = here(tree.child(up, "left")?);
                match operator {
                    Some("??" | "||") => found.extend(asks.missing(left, false)),
                    Some("&&") => found.extend(asks.missing(left, true)),
                    _ => {}
                }
            }
            "ternary_expression" | "if_statement" if field != "condition" => {
                let condition = here(tree.child(up, "condition")?);
                found.extend(asks.missing(condition, field == "consequence"));
            }
            // `if (args.code) return find(args.code); find(args.id)`.
            "statement_block" | "program" | "switch_case" => {
                let before = tree.children(up).take_while(|n| *n != node);
                for one in before.filter(|n| tree.is(*n, "if_statement")) {
                    let then = tree.child(one, "consequence");
                    if then.is_some_and(|then| leaves(module, then)) {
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
pub(super) fn leaves(module: &Module<'_>, then: NodeId) -> bool {
    let tree = &module.tree;
    let last = match tree.is(then, "statement_block") {
        true => tree.children(then).last(),
        false => Some(then),
    };
    last.is_some_and(|n| {
        matches!(
            tree.kind(n),
            "return_statement" | "throw_statement" | "continue_statement" | "break_statement"
        )
    })
}

struct Asks<'f, 'a, 'p, 's> {
    flow: &'f Flow<'a, 'p, 's>,
    module: &'f Module<'s>,
}

impl Asks<'_, '_, '_, '_> {
    /// The fields that are missing for sure when the condition at `at` is `truth`.
    fn missing(&self, at: At, truth: bool) -> Vec<String> {
        let tree = &self.module.tree;
        let at = At {
            node: self.module.bare(at.node),
            ..at
        };
        let child = |field| tree.child(at.node, field).map(|node| At { node, ..at });
        let operator = || child("operator").map_or("", |o| tree.text(o.node));
        let asked = asked_for(self.flow, self.module, at);
        let asked = asked.and_then(|(_, keys)| <[String; 1]>::try_from(keys).ok());
        if let Some([key]) = asked {
            return if truth { Vec::new() } else { vec![key] };
        }
        match tree.kind(at.node) {
            "unary_expression" if operator() == "!" => {
                child("argument").map_or_else(Vec::new, |inner| self.missing(inner, !truth))
            }
            "binary_expression" => {
                let (Some(left), Some(right)) = (child("left"), child("right")) else {
                    return Vec::new();
                };
                let is_nothing =
                    |at: At| matches!(tree.text(at.node), "undefined" | "null" | "\"\"" | "''");
                match operator() {
                    // Each side is so for sure only this way round.
                    "&&" if truth => [self.missing(left, true), self.missing(right, true)].concat(),
                    "||" | "??" if !truth => {
                        [self.missing(left, false), self.missing(right, false)].concat()
                    }
                    "==" | "===" if truth && is_nothing(right) => self.missing(left, false),
                    "!=" | "!==" if !truth && is_nothing(right) => self.missing(left, false),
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
            return Some(key.to_string());
        }
        let name = self.module.tree.text(at.node);
        let key = self.module.key_of(name, at.node)?;
        match self.module.binding_at(key)? {
            Binding::Value(node) => match self.flow.roles.of(At { node: *node, ..at })? {
                Role::Field(key, _) => Some(key.to_string()),
                _ => None,
            },
            _ => None,
        }
    }
}
