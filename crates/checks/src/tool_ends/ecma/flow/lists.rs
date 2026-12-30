//! Lists and maps that hold a tool for each name: which name leads to what.

use super::{method, Flow};
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::{At, Value};
use crate::tool_ends::ecma::objects::{constant, members, object};

/// Lists put into one another.
const MAX_LISTS: usize = 8;

impl<'s> Flow<'_, '_, 's> {
    /// The texts of `["a", "b"]` or `new Set(["a", "b"])`, when all are shown and nothing is
    /// added.
    pub(super) fn texts(&self, at: At) -> Option<Vec<String>> {
        let Value::Code(mut list) = self.program.value(at) else {
            return None;
        };
        let module = self.program.module(list.file)?;
        let tree = &module.tree;
        if self.is_filled(module, list) {
            return None;
        }
        if tree.is(list.node, "new_expression") {
            let is_set = tree.child(list.node, "constructor").map(|c| tree.text(c)) == Some("Set");
            let first = module.arguments(list.node).first().copied()?;
            list.node = is_set.then_some(first)?;
        }
        if tree.is(list.node, "call_expression") {
            return self.texts_by(module, list);
        }
        let named = self.items_by(list, &[], MAX_LISTS)?;
        Some(named.into_iter().map(|(name, _)| name).collect())
    }

    /// `tools.map((tool) => tool.name)`.
    fn texts_by(&self, module: &Module<'s>, made: At) -> Option<Vec<String>> {
        let tree = &module.tree;
        let callee = tree.child(made.node, "function")?;
        let list = tree.child(callee, "object")?;
        let callback = module.arguments(made.node).first().copied()?;
        let (item, path) = path_of(tree, module.bare(tree.child(callback, "body")?))?;
        let is_map = tree.child(callee, "property").map(|p| tree.text(p)) == Some("map");
        if !is_map || !takes(tree, callback, tree.text(item)) {
            return None;
        }
        let named = self.items_by(At { node: list, ..made }, &path, MAX_LISTS)?;
        Some(named.into_iter().map(|(name, _)| name).collect())
    }

    /// Whether code of the same file puts something into the list or the map made at `made`.
    pub(super) fn is_filled(&self, module: &Module<'s>, made: At) -> bool {
        ["set", "add", "push", "unshift", "splice"]
            .iter()
            .any(|method| {
                module.members_called(method).iter().any(|m| {
                    let on = module.tree.child(*m, "object");
                    on.is_some_and(|node| {
                        let value = self.program.value(At { node, ..made });
                        matches!(value, Value::Code(on) if on == made)
                    })
                })
            })
    }

    /// The items of a list with their names, for a callback `(x) => x.name === name`. `None` when
    /// the callback asks for something else.
    pub(super) fn found_in(
        &self,
        module: &Module<'s>,
        list: At,
        callback: At,
    ) -> Option<Option<Vec<(String, At)>>> {
        let tree = &module.tree;
        let body = module.bare(tree.child(callback.node, "body")?);
        let operator = tree.child(body, "operator").map(|o| tree.text(o))?;
        let sides = (tree.child(body, "left")?, tree.child(body, "right")?);
        let other = match sides {
            (one, other) if self.is_name(At { node: one, ..list }) => other,
            (other, one) if self.is_name(At { node: one, ..list }) => other,
            _ => return None,
        };
        let (root, path) = path_of(tree, other)?;
        let text = tree.text(root);
        if !matches!(operator, "===" | "==") || !takes(tree, callback.node, text) {
            return None;
        }
        Some(self.items_by(list, &path, MAX_LISTS))
    }

    /// The items of a list, each with the text it has under `path`. A list put into another one
    /// counts with its own items.
    fn items_by(&self, list: At, path: &[&str], left: usize) -> Option<Vec<(String, At)>> {
        let left = left.checked_sub(1)?;
        let Value::Code(list) = self.program.value(list) else {
            return None;
        };
        let module = self.program.module(list.file)?;
        let mut found = Vec::new();
        // `one.concat(other)`.
        if let Some((on, "concat")) = method(self.program, list) {
            found.extend(self.items_by(on, path, left)?);
            for node in module.arguments(list.node) {
                found.extend(self.items_by(At { node, ..list }, path, left)?);
            }
            return Some(found);
        }
        if !module.tree.is(list.node, "array") || self.is_filled(module, list) {
            return None;
        }
        for node in module.tree.children(list.node) {
            let item = At { node, ..list };
            if module.tree.is(node, "spread_element") {
                let node = module.tree.children(node).next()?;
                found.extend(self.items_by(At { node, ..list }, path, left)?);
                continue;
            }
            let mut at = item;
            for key in path {
                at = members(self.program, object(self.program, at)?).get(key)?;
            }
            found.push((constant(self.program, at)?, item));
        }
        Some(found)
    }

    /// The entries of `new Map([["name", function], ...])` that nothing is added to.
    pub(super) fn map_entries(&self, map: At) -> Option<Vec<(String, At)>> {
        let Value::Code(made) = self.program.value(map) else {
            return None;
        };
        let module = self.program.module(made.file)?;
        let tree = &module.tree;
        let here = |node| At { node, ..made };
        let is_map = tree.is(made.node, "new_expression")
            && tree.child(made.node, "constructor").map(|c| tree.text(c)) == Some("Map");
        if !is_map || self.is_filled(module, made) {
            return None;
        }
        let first = module.arguments(made.node).first().copied()?;
        if !tree.is(first, "array") {
            return self.pairs_of(here(first));
        }
        tree.children(first)
            .map(|pair| {
                let mut parts = tree.children(pair);
                let (key, value) = (parts.next()?, parts.next()?);
                let key = constant(self.program, here(key)).filter(|_| tree.is(pair, "array"))?;
                Some((key, here(value)))
            })
            .collect()
    }

    /// The entries of `Object.fromEntries(tools.map((tool) => [tool.name, tool]))`.
    pub(super) fn made_entries(&self, table: At) -> Option<Vec<(String, At)>> {
        let Value::Code(made) = self.program.value(table) else {
            return None;
        };
        let module = self.program.module(made.file)?;
        let (on, name) = method(self.program, made)?;
        let is_made = name == "fromEntries" && module.tree.text(on.node) == "Object";
        if !is_made || self.is_filled(module, made) {
            return None;
        }
        let node = module.arguments(made.node).first().copied()?;
        self.pairs_of(At { node, ..made })
    }

    /// What `tools.map((tool) => [tool.spec.name, tool.run])` gives: each name with its value.
    fn pairs_of(&self, call: At) -> Option<Vec<(String, At)>> {
        let module = self.program.module(call.file)?;
        let tree = &module.tree;
        let (list, "map") = method(self.program, call)? else {
            return None;
        };
        let callback = module.arguments(call.node).first().copied()?;
        let pair = module.bare(tree.child(callback, "body")?);
        let mut parts = tree.children(pair).filter(|_| tree.is(pair, "array"));
        let (key, value) = (parts.next()?, module.bare(parts.next()?));
        let (root, path) = path_of(tree, module.bare(key))?;
        let (held, to) = path_of(tree, value).unwrap_or((value, Vec::new()));
        let one = tree.text(root);
        let is_same = tree.is(held, "identifier") && tree.text(held) == one;
        if !is_same || !takes(tree, callback, one) {
            return None;
        }
        let items = self.items_by(list, &path, MAX_LISTS)?;
        let values = items.into_iter().map(|(name, item)| {
            let mut at = item;
            for key in &to {
                at = members(self.program, object(self.program, at)?).get(key)?;
            }
            Some((name, at))
        });
        values.collect()
    }
}

/// Whether a callback has a parameter of this name.
fn takes(tree: &Syntax<'_>, callback: NodeId, name: &str) -> bool {
    let one = tree.child(callback, "parameter");
    let list = tree.child(callback, "parameters").into_iter();
    let mut all = list.flat_map(|list| tree.children(list)).chain(one);
    all.any(|p| tree.text(tree.child(p, "pattern").unwrap_or(p)) == name)
}

/// The name in front of `tool.function.name`, and the keys after it.
fn path_of<'s>(tree: &Syntax<'s>, at: NodeId) -> Option<(NodeId, Vec<&'s str>)> {
    let mut path = Vec::new();
    let mut node = at;
    while tree.is(node, "member_expression") {
        path.push(tree.text(tree.child(node, "property")?));
        node = tree.child(node, "object")?;
    }
    path.reverse();
    (!path.is_empty()).then_some((node, path))
}
