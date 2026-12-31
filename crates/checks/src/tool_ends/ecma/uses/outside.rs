//! The arguments go into a variable that stands outside the function: `result = args` in the code of
//! a tool, and `return result` below. What is done with it there is not in the code of the tool.

use std::collections::BTreeSet;

use super::super::types;
use super::Uses;
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::At;

impl<'s> Uses<'_, '_, '_, 's> {
    /// Whether code outside of the function uses the variable that gets a value at `name`, for more
    /// than to ask whether it is there.
    pub(super) fn is_used_outside(&self, module: &Module<'s>, name: At) -> bool {
        !uses(module, name.node).is_empty()
    }

    /// The fields that this code reads out of it, and those of the type it is said to have.
    pub(super) fn read_outside(&self, module: &Module<'s>, value: At) -> BTreeSet<String> {
        let tree = &module.tree;
        let mut inner = value.node;
        // `result = { ...args, zone }`.
        while matches!(tree.kind(tree.parent(inner)), "spread_element" | "object") {
            inner = tree.parent(inner);
        }
        let set = tree.parent(inner);
        let name = tree.child(set, "left");
        let name = name.filter(|_| tree.is(set, "assignment_expression"));
        let Some(name) = name else {
            return BTreeSet::new();
        };
        let read = uses(module, name).into_iter().flatten();
        let mut found: BTreeSet<String> = read.map(str::to_string).collect();
        // `let result: Order | null = null`: whoever gets it takes the fields of an order.
        let key = module.key_of(tree.text(name), name);
        let places = key.map(|key| module.places_of(key).iter());
        let kinds = places.into_iter().flatten().filter_map(|place| {
            let up = tree.parent(*place);
            let kind = tree.child(up, "type")?;
            tree.is(up, "variable_declarator").then_some(kind)
        });
        for node in kinds {
            let kind = types::keys(self.program(), At { node, ..value });
            found.extend(kind.into_iter().flatten());
        }
        found
    }
}

/// Each use outside of the function `name` stands in, with the field it reads.
fn uses<'s>(module: &Module<'s>, name: NodeId) -> Vec<Option<&'s str>> {
    let tree = &module.tree;
    let Some(function) = module.function_of(name) else {
        return Vec::new();
    };
    let is_within = |node: NodeId| {
        let (from, to) = tree.span(function);
        let (start, end) = tree.span(node);
        from <= start && end <= to
    };
    let key = module.key_of(tree.text(name), name);
    let Some(key) = key.filter(|(scope, _)| *scope == tree.root() || !is_within(*scope)) else {
        return Vec::new();
    };
    let places = module.places_of(key).iter();
    let places = places.filter(|place| !is_within(**place));
    let used = places.filter_map(|place| {
        let up = tree.parent(*place);
        let field = tree.field(*place);
        match tree.kind(up) {
            "variable_declarator" | "assignment_expression" if matches!(field, "name" | "left") => {
                None
            }
            "parenthesized_expression" | "unary_expression" | "if_statement" => None,
            "ternary_expression" if field == "condition" => None,
            "binary_expression" => {
                let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
                let is_asked = matches!(operator, "===" | "==" | "!==" | "!=")
                    || (operator == "&&" && field == "left");
                (!is_asked).then_some(None)
            }
            "member_expression" => Some(tree.child(up, "property").map(|key| tree.text(key))),
            _ => Some(None),
        }
    });
    used.collect()
}
