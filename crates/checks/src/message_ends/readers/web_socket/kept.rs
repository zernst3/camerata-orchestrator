//! Connections that the server keeps to send on them later: `clients[id] = socket`,
//! `people.set(id, { socket, name })`.

use super::*;
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;
use crate::message_ends::fields::taken::parameters;

/// Where connections are kept, by name.
#[derive(Default)]
pub(super) struct Kept<'s> {
    /// The keys of objects that hold one, each with the tables that these objects are in.
    /// `None` is an object that is put somewhere else.
    keys: BTreeMap<&'s str, BTreeSet<Option<&'s str>>>,
    /// The tables, lists and sets of them.
    tables: HashSet<&'s str>,
    /// The end of the connections in them. Two are told apart by no name.
    parts: BTreeSet<Part>,
}

impl<'s> Kept<'s> {
    pub(super) fn is_empty(&self) -> bool {
        self.keys.is_empty() && self.tables.is_empty()
    }

    pub(super) fn part(&self) -> Option<Part> {
        let only = self.parts.first().copied();
        only.filter(|_| self.parts.len() == 1)
    }
}

impl<'s> Walk<'_, '_, 's> {
    /// Looks where the first parameter of `function` is put.
    pub(super) fn keep(&mut self, function: At, part: Part) {
        self.kept.parts.insert(part);
        let Some(module) = self.code.program.module(function.file) else {
            return;
        };
        let tree = &module.tree;
        let Some(first) = parameters(module, function.node).first().copied() else {
            return;
        };
        let name = tree.child(first, "pattern").unwrap_or(first);
        let Some(key) = module.key_of(tree.text(name), name) else {
            return;
        };
        for place in module.places_of(key) {
            let up = tree.parent(*place);
            if tree.is(*place, "shorthand_property_identifier") {
                self.keep_key(module, tree.text(*place), up);
            } else if tree.is(up, "pair") && tree.child(up, "value") == Some(*place) {
                if let Some(key) = tree.child(up, "key") {
                    self.keep_key(module, plain_key(tree.text(key)), tree.parent(up));
                }
            } else {
                self.kept.tables.extend(table_of(module, *place));
            }
        }
    }

    /// `clients[id] = { ws }`, `const player = { ws }; clients[id] = player;`
    fn keep_key(&mut self, module: &Module<'s>, key: &'s str, object: NodeId) {
        let tree = &module.tree;
        let up = tree.parent(object);
        let name = tree.child(up, "name");
        let name = name.filter(|_| tree.is(up, "variable_declarator"));
        let name = name.and_then(|name| module.key_of(tree.text(name), name));
        let own = [object];
        let places = name.map_or(own.as_slice(), |name| module.places_of(name));
        let tables: BTreeSet<_> = places.iter().map(|at| table_of(module, *at)).collect();
        // The declaration itself puts it nowhere.
        let is_known = tables.iter().any(Option::is_some);
        let tables = tables
            .into_iter()
            .filter(|table| !is_known || table.is_some());
        self.kept.keys.entry(key).or_default().extend(tables);
    }

    /// Whether an object with a key of kept connections comes out of a table without any.
    pub(super) fn is_of_another_table(&self, object: At) -> bool {
        let Some(module) = self.code.program.module(object.file) else {
            return false;
        };
        let tree = &module.tree;
        let node = module.bare(object.node);
        let key = tree.child(node, "property").map_or("", |p| tree.text(p));
        let Some(tables) = self.kept.keys.get(key) else {
            return false;
        };
        let of = tree.child(node, "object").and_then(|of| {
            let file = object.file;
            match self.code.program.value(At { file, node: of }) {
                // `const printer = printers.get(id)`
                Value::Code(made) if made.file == file => out_of(module, module.bare(made.node)),
                _ => out_of(module, module.bare(of)),
            }
        });
        of.is_some_and(|table| !tables.contains(&None) && !tables.contains(&Some(table)))
    }

    /// Whether a function of the app gets the connection: `send(clients[id].ws, text)`. Then
    /// whether every call of it does.
    pub(super) fn is_handed_in(&self, object: At, left: usize) -> Option<bool> {
        let Value::Param(file, param) = self.code.program.value(object) else {
            return None;
        };
        let left = left.checked_sub(1)?;
        let function = At {
            file,
            node: param.function,
        };
        let is_whole = param.path.is_empty() && !self.kept.is_empty();
        let calls = self.code.callers_of(function).filter(|_| is_whole)?;
        let given = calls.0.iter().map(|call| {
            let given = self.code.argument(*call, param.index);
            given.and_then(|at| match self.is_kept(at) {
                true => Some(true),
                false => self.is_handed_in(at, left),
            })
        });
        let given: Vec<Option<bool>> = given.collect();
        let is_any = given.iter().any(Option::is_some);
        is_any.then(|| calls.1 && given.iter().all(|one| *one == Some(true)))
    }

    /// Whether an expression takes a connection out of where they are kept.
    pub(super) fn is_kept(&self, object: At) -> bool {
        if self.kept.is_empty() {
            return false;
        }
        let Some(module) = self.code.program.module(object.file) else {
            return false;
        };
        let tree = &module.tree;
        let node = module.bare(object.node);
        match tree.kind(node) {
            "member_expression" => {
                let key = tree.child(node, "property").map_or("", |p| tree.text(p));
                self.kept.keys.contains_key(key) && !self.is_of_another_table(object)
            }
            "subscript_expression" => {
                let of = tree.child(node, "object");
                of.is_some_and(|of| self.is_table(module, of))
            }
            "call_expression" => {
                let called = tree.child(node, "function");
                let method = called.and_then(|c| tree.child(c, "property"));
                let of = called.and_then(|c| tree.child(c, "object"));
                method.is_some_and(|m| matches!(tree.text(m), "get" | "at"))
                    && of.is_some_and(|of| self.is_table(module, of))
            }
            "identifier" => self.is_one_of_a_table(module, node),
            _ => false,
        }
    }

    /// `clients`, `this.clients`, `clients.values()`, `Object.values(clients)`, `[...clients]`
    fn is_table(&self, module: &Module<'s>, node: NodeId) -> bool {
        let tree = &module.tree;
        let node = module.bare(node);
        match tree.kind(node) {
            "identifier" => self.kept.tables.contains(tree.text(node)),
            "member_expression" => {
                let key = tree.child(node, "property").map_or("", |p| tree.text(p));
                self.kept.tables.contains(key)
            }
            "call_expression" => {
                let called = tree.child(node, "function");
                let first = tree
                    .child(node, "arguments")
                    .and_then(|a| tree.children(a).next());
                let of = match called.map_or("", |c| tree.text(c)) {
                    "Object.values" | "Array.from" => first,
                    called_as if called_as.ends_with(".values") => {
                        called.and_then(|c| tree.child(c, "object"))
                    }
                    _ => None,
                };
                of.is_some_and(|of| self.is_table(module, of))
            }
            "array" => {
                let mut all = tree.children(node);
                let only = all.next().filter(|n| tree.is(*n, "spread_element"));
                let of = only.and_then(|n| tree.children(n).next());
                all.next().is_none() && of.is_some_and(|of| self.is_table(module, of))
            }
            _ => false,
        }
    }

    /// `for (const client of clients)`, `clients.forEach((client) => ...)`
    fn is_one_of_a_table(&self, module: &Module<'s>, name: NodeId) -> bool {
        let tree = &module.tree;
        let text = tree.text(name);
        let mut node = name;
        loop {
            let up = tree.parent(node);
            if up == node {
                return false;
            }
            if tree.is(up, "for_in_statement") {
                let left = tree.child(up, "left").map_or("", |l| tree.text(l));
                if left == text {
                    let over = tree.child(up, "right");
                    return over.is_some_and(|over| self.is_table(module, over));
                }
            }
            if tree.is(up, "arguments") {
                let own = parameters(module, node).first().copied();
                let own = own.map(|own| tree.child(own, "pattern").unwrap_or(own));
                if own.is_some_and(|own| tree.text(own) == text) {
                    let called = tree.child(tree.parent(up), "function");
                    let method = called.and_then(|c| tree.child(c, "property"));
                    let of = called.and_then(|c| tree.child(c, "object"));
                    return method.is_some_and(|m| tree.text(m) == "forEach")
                        && of.is_some_and(|of| self.is_table(module, of));
                }
            }
            node = up;
        }
    }
}

/// The table that a value is put in: `clients[id] = socket`, `clients.set(id, socket)`.
fn table_of<'s>(module: &Module<'s>, value: NodeId) -> Option<&'s str> {
    let tree = &module.tree;
    let last = |node: NodeId| match tree.kind(node) {
        "identifier" => Some(tree.text(node)),
        "member_expression" => Some(tree.text(tree.child(node, "property")?)),
        _ => None,
    };
    let up = tree.parent(value);
    match tree.kind(up) {
        "assignment_expression" if tree.child(up, "right") == Some(value) => {
            let left = tree.child(up, "left")?;
            let is_table = tree.is(left, "subscript_expression");
            is_table.then(|| last(tree.child(left, "object")?))?
        }
        "arguments" => {
            let called = tree.child(tree.parent(up), "function")?;
            let method = tree.text(tree.child(called, "property")?);
            let is_put = matches!(method, "set" | "add" | "push");
            is_put.then(|| last(tree.child(called, "object")?))?
        }
        _ => None,
    }
}

/// The table that an expression takes something out of: `clients[id]`, `clients.get(id)`.
fn out_of<'s>(module: &Module<'s>, node: NodeId) -> Option<&'s str> {
    let tree = &module.tree;
    let table = match tree.kind(node) {
        "subscript_expression" => tree.child(node, "object")?,
        "call_expression" => {
            let called = tree.child(node, "function")?;
            let is_it = tree.text(tree.child(called, "property")?) == "get";
            tree.child(called, "object").filter(|_| is_it)?
        }
        _ => return None,
    };
    let table = module.bare(table);
    match tree.kind(table) {
        "identifier" => Some(tree.text(table)),
        "member_expression" => Some(tree.text(tree.child(table, "property")?)),
        _ => None,
    }
}
