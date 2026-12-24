//! The calls that follow each other on one query: `.select(...).eq(...).order(...)`, also when
//! the query stands in a name and gets more of them later.

use std::collections::BTreeSet;

use crate::client_server::limits::MAX_USES;
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;

/// One call on a query, with its arguments.
#[derive(Debug, Clone)]
pub(super) struct Link<'s> {
    pub(super) method: &'s str,
    pub(super) arguments: Vec<NodeId>,
}

/// Every call on the query that starts with the call `start`, and the last line of them.
pub(super) fn links<'s>(module: &Module<'s>, start: NodeId) -> (Vec<Link<'s>>, u32) {
    let tree = &module.tree;
    let mut found = Vec::new();
    let mut last = tree.end_line(start);
    let mut open = vec![start];
    let mut seen = BTreeSet::from([start]);
    while let Some(from) = open.pop() {
        let mut at = from;
        loop {
            let parent = tree.parent(at);
            let field = tree.field(at);
            if parent == at {
                break;
            }
            match tree.kind(parent) {
                "parenthesized_expression"
                | "as_expression"
                | "satisfies_expression"
                | "non_null_expression" => at = parent,
                // `const query = all ? orders.select("*") : orders.select("id")`
                "ternary_expression" if field != "condition" => at = parent,
                "member_expression" if field == "object" => {
                    let call = tree.parent(parent);
                    let is_called =
                        tree.is(call, "call_expression") && tree.field(parent) == "function";
                    let Some(method) = tree.child(parent, "property").filter(|_| is_called) else {
                        break;
                    };
                    found.push(Link {
                        method: tree.text(method),
                        arguments: module.arguments(call),
                    });
                    if from == start {
                        last = tree.end_line(call);
                    }
                    at = call;
                }
                "variable_declarator" if field == "value" => {
                    open.extend(
                        uses(module, tree.child(parent, "name")).filter(|u| seen.insert(*u)),
                    );
                    break;
                }
                "assignment_expression" if field == "right" => {
                    open.extend(
                        uses(module, tree.child(parent, "left")).filter(|u| seen.insert(*u)),
                    );
                    break;
                }
                _ => break,
            }
        }
    }
    (found, last)
}

/// Every place the query is used under this name. None when the name also stands for another one.
fn uses(module: &Module<'_>, name: Option<NodeId>) -> impl Iterator<Item = NodeId> {
    let tree = &module.tree;
    let name = name.filter(|n| tree.is(*n, "identifier"));
    let found = name.map_or_else(Vec::new, |at| {
        let (uses, all) = module.uses_of(tree.text(at), at, MAX_USES);
        let is_own = |target: &NodeId| -> bool {
            let parent = tree.parent(*target);
            let is_given =
                tree.is(parent, "assignment_expression") && tree.field(*target) == "left";
            // `query = query.eq(...)`
            !is_given
                || tree
                    .child(parent, "right")
                    .is_some_and(|r| starts_with(module, r, at))
        };
        // The one place that gives the name its first query.
        let given = tree.is(tree.parent(at), "assignment_expression");
        if all
            && uses
                .iter()
                .filter(|u| Some(**u) != given.then_some(at))
                .all(is_own)
        {
            uses
        } else {
            Vec::new()
        }
    });
    found.into_iter()
}

/// Whether the calls in `value` start on the name at `name`.
fn starts_with(module: &Module<'_>, value: NodeId, name: NodeId) -> bool {
    let tree = &module.tree;
    let mut at = module.bare(value);
    loop {
        let inner = match tree.kind(at) {
            "call_expression" => tree.child(at, "function"),
            "member_expression" => tree.child(at, "object"),
            _ => None,
        };
        match inner {
            Some(inner) => at = module.bare(inner),
            None => return tree.is(at, "identifier") && tree.text(at) == tree.text(name),
        }
    }
}
