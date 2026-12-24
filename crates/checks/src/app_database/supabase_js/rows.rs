//! The names in an object that a query gets: the row or the rows of a write, the arguments of a
//! function.

use std::collections::BTreeSet;

use crate::client_server::limits::MAX_USES;
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Program, Value};

/// The names of every row, and whether these are all.
pub(super) fn names(program: &Program<'_>, at: At) -> (BTreeSet<String>, bool) {
    let mut names = BTreeSet::new();
    let mut all = true;
    let mut open = vec![at];
    let mut steps = MAX_USES;
    while let Some(at) = open.pop() {
        let Some(left) = steps.checked_sub(1) else {
            return (names, false);
        };
        steps = left;
        all &= read(program, at, &mut names, &mut open).is_some();
    }
    (names, all)
}

/// Read what stands at `at`: the names go into `names`, and what is behind it into `open`. `None`
/// when some names are not shown.
fn read(
    program: &Program<'_>,
    at: At,
    names: &mut BTreeSet<String>,
    open: &mut Vec<At>,
) -> Option<()> {
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let node = module.bare(at.node);
    let here = |node| At {
        file: at.file,
        node,
    };
    match tree.kind(node) {
        "object" => {
            let mut all = Some(());
            for member in tree.children(node) {
                all = all.and(own_name(module, member, names, |from| {
                    open.push(here(from))
                }));
            }
            all
        }
        "array" => {
            open.extend(tree.children(node).map(here));
            Some(())
        }
        // A list in a list: `[...lines, last]`.
        "spread_element" => {
            open.push(here(tree.children(node).next()?));
            Some(())
        }
        "null" | "undefined" | "false" => Some(()),
        "ternary_expression" => {
            open.push(here(tree.child(node, "consequence")?));
            open.push(here(tree.child(node, "alternative")?));
            Some(())
        }
        "binary_expression" => {
            // `...(note && { note })`
            if tree.child(node, "operator").map(|o| tree.text(o)) != Some("&&") {
                open.push(here(tree.child(node, "left")?));
            }
            open.push(here(tree.child(node, "right")?));
            Some(())
        }
        // `lines.map((line) => ({ sku: line.sku }))`
        "call_expression" => {
            let function = tree.child(node, "function")?;
            if tree.child(function, "property").map(|p| tree.text(p)) != Some("map") {
                return None;
            }
            let each = program.value(here(*module.arguments(node).first()?));
            let Value::Code(each) = each else {
                return None;
            };
            let returns = program.returns(each);
            open.extend(returns.iter().copied());
            (!returns.is_empty()).then_some(())
        }
        "identifier" => {
            let added = added_later(module, node)?;
            names.extend(added);
            behind(program, here(node), open)
        }
        _ => behind(program, here(node), open),
    }
}

fn behind(program: &Program<'_>, at: At, open: &mut Vec<At>) -> Option<()> {
    match program.value(at) {
        Value::Code(value) if value != at => {
            open.push(value);
            Some(())
        }
        _ => None,
    }
}

fn own_name(
    module: &Module<'_>,
    member: NodeId,
    names: &mut BTreeSet<String>,
    mut open: impl FnMut(NodeId),
) -> Option<()> {
    let tree = &module.tree;
    let name = match tree.kind(member) {
        "pair" => plain_key(
            tree.text(
                tree.child(member, "key")
                    .filter(|key| !tree.is(*key, "computed_property_name"))?,
            ),
        ),
        "shorthand_property_identifier" => tree.text(member),
        "spread_element" => {
            open(tree.children(member).next()?);
            return Some(());
        }
        _ => return None,
    };
    names.insert(name.to_string());
    Some(())
}

/// The names that the code gives the object behind a name after it was made: `row.note = note`.
/// `None` when something else may have changed what is in it.
fn added_later(module: &Module<'_>, name: NodeId) -> Option<Vec<String>> {
    let tree = &module.tree;
    let (uses, all) = module.uses_of(tree.text(name), name, MAX_USES);
    let mut names = Vec::new();
    for one in uses {
        let parent = tree.parent(one);
        match tree.kind(parent) {
            "member_expression" if tree.field(one) == "object" => {
                let key = tree.text(tree.child(parent, "property")?);
                let around = tree.parent(parent);
                let changes_a_list = matches!(key, "push" | "unshift" | "splice" | "fill");
                if changes_a_list || tree.is(around, "unary_expression") {
                    return None;
                }
                if tree.is(around, "assignment_expression") && tree.field(parent) == "left" {
                    names.push(key.to_string());
                }
            }
            // The query itself, or code that gets the object and is not read here.
            "arguments" => {
                let call = tree.parent(parent);
                let function = tree.child(call, "function")?;
                let method = tree.child(function, "property").map(|p| tree.text(p));
                let is_query = matches!(
                    method,
                    Some("insert" | "update" | "upsert" | "match" | "rpc")
                );
                if !is_query {
                    return None;
                }
            }
            "subscript_expression" | "augmented_assignment_expression" => return None,
            _ => {}
        }
    }
    all.then_some(names)
}
