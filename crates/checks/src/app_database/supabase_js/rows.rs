//! The names in an object that a query gets: the row or the rows of a write, the arguments of a
//! function.

use std::collections::BTreeSet;

use super::clients::Clients;
use super::made;
use super::typed;
use crate::client_server::limits::MAX_USES;
use crate::client_server::syntax::module::{Binding, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Program, Value};

/// The names of every row.
#[derive(Debug, Default)]
pub(super) struct Names {
    pub(super) names: BTreeSet<String>,
    /// Whether these are all.
    pub(super) all: bool,
    /// Whether a condition decides which of them are there.
    pub(super) varies: bool,
    /// Whether some of them stand only in a type, so that a value may hold more.
    pub(super) by_type: bool,
    /// The tables and functions whose types from the live database a part of it has.
    pub(super) of: BTreeSet<String>,
}

/// How often the value behind a name is read before its type.
const MAX_DEEP: usize = 4;

/// The names of the row or the rows at `at`. `is_own`: whether a type there belongs to this query
/// alone, and not to a helper that writes to more than one table.
pub(super) fn names(program: &Clients<'_, '_>, at: At, is_own: bool) -> Names {
    names_in(program, at, if is_own { MAX_DEEP } else { 0 })
}

fn names_in(program: &Clients<'_, '_>, at: At, deep: usize) -> Names {
    let mut found = Names {
        all: true,
        ..Names::default()
    };
    let mut open = vec![at];
    let mut steps = MAX_USES;
    while let Some(at) = open.pop() {
        let Some(left) = steps.checked_sub(1) else {
            found.all = false;
            break;
        };
        steps = left;
        // What the value shows is exact, and its type is what is left when it shows too little.
        let typed = match deep.checked_sub(1) {
            Some(deep) => match typed::of_value(program, at) {
                Some(typed) => {
                    let by_value = names_behind(program, at, deep);
                    if by_value.all {
                        found.take(by_value);
                    } else {
                        found.names.extend(by_value.names);
                        found.names.extend(typed.names);
                        found.of.extend(typed.of);
                        found.by_type = true;
                    }
                    true
                }
                None => false,
            },
            None => false,
        };
        if !typed {
            found.all &= read(program, at, &mut found, &mut open).is_some();
        }
    }
    found
}

/// The names of the value at `at` alone, without its type.
fn names_behind(program: &Clients<'_, '_>, at: At, deep: usize) -> Names {
    let mut found = Names {
        all: true,
        ..Names::default()
    };
    let mut open = Vec::new();
    found.all = read(program, at, &mut found, &mut open).is_some();
    for one in open {
        found.take(names_in(program, one, deep));
    }
    found
}

impl Names {
    fn take(&mut self, other: Names) {
        self.names.extend(other.names);
        self.of.extend(other.of);
        self.all &= other.all;
        self.varies |= other.varies;
        self.by_type |= other.by_type;
    }
}

/// Read what stands at `at`: the names go into `found`, and what is behind it into `open`. `None`
/// when some names are not shown.
fn read(program: &Program<'_>, at: At, found: &mut Names, open: &mut Vec<At>) -> Option<()> {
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
                all = all.and(own_name(module, member, &mut found.names, |from| {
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
            found.varies = true;
            open.push(here(tree.child(node, "consequence")?));
            open.push(here(tree.child(node, "alternative")?));
            Some(())
        }
        "binary_expression" => {
            found.varies = true;
            // `...(note && { note })`
            if tree.child(node, "operator").map(|o| tree.text(o)) != Some("&&") {
                open.push(here(tree.child(node, "left")?));
            }
            open.push(here(tree.child(node, "right")?));
            Some(())
        }
        "call_expression" => {
            let made = made::by_call(program, here(node))?;
            found.varies |= made.len() > 1;
            open.extend(made);
            Some(())
        }
        // `result.row`, of a function that gives `{ row }` or `{ error }`
        "member_expression" => match made::field(program, here(node)) {
            Some(made) => {
                found.varies |= made.len() > 1;
                open.extend(made);
                Some(())
            }
            None => behind(program, here(node), open),
        },
        "identifier" | "shorthand_property_identifier" => {
            let (added, rows) = added_later(module, node)?;
            open.extend(rows.into_iter().map(here));
            found.varies |= !added.is_empty();
            found.names.extend(added);
            // `{ rows }` with `const rows = [...]`
            if tree.is(node, "shorthand_property_identifier") {
                if let Some(Binding::Value(value)) = module.binding(tree.text(node), node) {
                    open.push(here(*value));
                    return Some(());
                }
            }
            // Before its value: that one says nothing of what a list got later.
            match made::taken_out(program, here(node)) {
                Some(made) => {
                    found.varies |= made.len() > 1;
                    open.extend(made);
                    Some(())
                }
                None => behind(program, here(node), open),
            }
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
        // What is `undefined` is not sent.
        "pair"
            if tree
                .child(member, "value")
                .is_some_and(|v| tree.text(v) == "undefined") =>
        {
            return Some(());
        }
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
///
/// The second list has the rows that it puts into a list: `rows.push({ id })`.
fn added_later(module: &Module<'_>, name: NodeId) -> Option<(Vec<String>, Vec<NodeId>)> {
    let tree = &module.tree;
    let (uses, all) = module.uses_of(tree.text(name), name, MAX_USES);
    let (mut names, mut rows) = (Vec::new(), Vec::new());
    for one in uses {
        let parent = tree.parent(one);
        match tree.kind(parent) {
            "member_expression" if tree.field(one) == "object" => {
                let key = tree.text(tree.child(parent, "property")?);
                let around = tree.parent(parent);
                let is_called = tree.is(around, "call_expression");
                if matches!(key, "push" | "unshift") && is_called {
                    rows.extend(module.arguments(around));
                    continue;
                }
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
    all.then_some((names, rows))
}
