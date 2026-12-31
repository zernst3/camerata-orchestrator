//! The fields that have their place where the arguments go as a whole, when the code there is not
//! followed: the columns of a table they are written to, and the keys of the type they get.

use std::collections::BTreeSet;

use super::super::objects::{members, object};
use super::super::roles::{parameter_name, Role};
use super::super::types;
use super::Uses;
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Program, Value};

/// Steps up from the arguments to the call that writes them.
const MAX_UP: usize = 6;

impl<'s> Uses<'_, '_, '_, 's> {
    /// The fields with a place where the arguments at `at` go.
    pub(super) fn takes(&self, module: &Module<'s>, at: At) -> BTreeSet<String> {
        let mut found = columns(self.program(), module, at).unwrap_or_default();
        found.extend(self.read_outside(module, at));
        let mut inner = module.function_of(at.node);
        while let Some(function) = inner {
            for index in 0.. {
                let Some((written, name)) = parameter_name(module, function, index) else {
                    break;
                };
                let kind = module.tree.child(written, "type");
                let kind = kind.filter(|_| self.is_whole(module, At { node: name, ..at }));
                let kind = kind.map(|node| At { node, ..at });
                found.extend(
                    kind.and_then(|kind| types::keys(self.program(), kind))
                        .into_iter()
                        .flatten(),
                );
            }
            inner = module.function_of(module.tree.parent(function));
        }
        found
    }

    /// Whether a parameter gets the arguments: `(params)`, `({ id, ...rest })`.
    fn is_whole(&self, module: &Module<'s>, name: At) -> bool {
        let tree = &module.tree;
        let is_args = |node| {
            let role = self.flow.roles.of(At { node, ..name });
            matches!(role, Some(Role::Args(_)))
        };
        if !tree.is(name.node, "object_pattern") {
            return is_args(name.node);
        }
        let mut parts = tree.children(name.node);
        let rest = parts.find(|part| tree.is(*part, "rest_pattern"));
        rest.and_then(|rest| tree.children(rest).next())
            .is_some_and(is_args)
    }
}

/// The columns of the table in `db.insert(orders).values(args)` and `db.update(orders).set(args)`
/// of `drizzle-orm`.
fn columns(program: &Program<'_>, module: &Module<'_>, at: At) -> Option<BTreeSet<String>> {
    let tree = &module.tree;
    let mut node = at.node;
    for _ in 0..MAX_UP {
        let up = tree.parent(node);
        match tree.kind(up) {
            "spread_element" | "object" | "arguments" | "as_expression" => node = up,
            "call_expression" => {
                let callee = tree.child(up, "function")?;
                let method = tree.text(tree.child(callee, "property")?);
                if !matches!(method, "values" | "set") {
                    return None;
                }
                let from = tree.child(callee, "object")?;
                let begins = tree.text(tree.child(tree.child(from, "function")?, "property")?);
                if !matches!(begins, "insert" | "update") {
                    return None;
                }
                let table = *module.arguments(from).first()?;
                return table_columns(program, At { node: table, ..at });
            }
            _ => return None,
        }
    }
    None
}

/// The keys in `pgTable("orders", { id: uuid(), .. })`, or in what a function gives back there.
fn table_columns(program: &Program<'_>, table: At) -> Option<BTreeSet<String>> {
    let Value::Code(made) = program.value(table) else {
        return None;
    };
    let module = program.module(made.file)?;
    let callee: NodeId = module.tree.child(made.node, "function")?;
    let is_table = module.tree.text(callee).ends_with("Table");
    let given = *module.arguments(made.node).get(1).filter(|_| is_table)?;
    let columns = members(
        program,
        object(
            program,
            At {
                node: given,
                ..made
            },
        )?,
    );
    let keys = columns.list.iter().map(|(key, _)| key.to_string());
    Some(keys.collect())
}
