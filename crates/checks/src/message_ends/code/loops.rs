//! Names that a loop takes out of a table: `for (const [name, show] of Object.entries(handlers))`.

use super::*;

/// What a loop has in its hand.
enum Table {
    /// The keys of an object, with what stands behind each.
    Keys(At),
    /// The items of a list.
    Items(At),
}

impl<'p, 's> Code<'p, 's> {
    /// The names an expression has in a loop over a table that is written out. `None` when it is
    /// no name of a loop, or when the table is not all shown.
    pub(super) fn names_of_a_loop(&self, at: At) -> Option<Vec<Written>> {
        let module = self.program.module(at.file)?;
        let tree = &module.tree;
        let node = module.bare(at.node);
        if !tree.is(node, "identifier") {
            return None;
        }
        let name = tree.text(node);
        let (pattern, table) = self.loop_around(module, at.file, node, name)?;
        let position = match tree.kind(pattern) {
            "array_pattern" => tree.children(pattern).position(|n| tree.text(n) == name),
            "identifier" => None,
            _ => return None,
        };
        if tree.is(pattern, "identifier") && tree.text(pattern) != name {
            return None;
        }
        match table {
            Table::Keys(object) => {
                let is_key = position.is_none_or(|n| n == 0);
                is_key.then(|| self.keys_as_names(object)).flatten()
            }
            Table::Items(list) => {
                let mut found = Vec::new();
                for item in self.items(list)? {
                    let (item, beside) = match position {
                        None => (item, None),
                        Some(n) => {
                            let Value::Code(pair) = self.program.value(item) else {
                                return None;
                            };
                            let parts = self.items(pair)?;
                            (*parts.get(n)?, parts.get(n + 1).copied())
                        }
                    };
                    let names = self.names(item).into_iter();
                    found.extend(names.map(|name| Written { beside, ..name }));
                }
                (!found.is_empty()).then_some(found)
            }
        }
    }

    /// The innermost loop around `node` that gives it its value: the names it takes and what it
    /// goes over.
    fn loop_around(
        &self,
        module: &Module<'s>,
        file: FileId,
        node: NodeId,
        name: &str,
    ) -> Option<(NodeId, Table)> {
        let tree = &module.tree;
        let takes = |pattern: NodeId| {
            let mut names = tree.subtree(pattern).filter(|n| tree.is(*n, "identifier"));
            names.any(|n| tree.text(n) == name)
        };
        let mut up = tree.parent(node);
        loop {
            if tree.is(up, "for_in_statement") {
                let left = tree.child(up, "left")?;
                if takes(left) {
                    let right = At {
                        file,
                        node: tree.child(up, "right")?,
                    };
                    let is_in = tree.child(up, "operator").map(|o| tree.text(o)) == Some("in");
                    return Some((left, self.table(right, is_in)?));
                }
            }
            if is_function(tree.kind(up)) {
                let parameters = tree
                    .child(up, "parameters")
                    .or(tree.child(up, "parameter"))?;
                if takes(parameters) {
                    return self.loop_by_call(module, file, up, parameters);
                }
            }
            let next = tree.parent(up);
            if next == up {
                return None;
            }
            up = next;
        }
    }

    /// `Object.entries(handlers).forEach(([name, show]) => ...)`.
    fn loop_by_call(
        &self,
        module: &Module<'s>,
        file: FileId,
        function: NodeId,
        parameters: NodeId,
    ) -> Option<(NodeId, Table)> {
        let tree = &module.tree;
        let call = At {
            file,
            node: tree.parent(tree.parent(function)),
        };
        let (list, "forEach" | "map") = self.method(call)? else {
            return None;
        };
        let first = match tree.kind(parameters) {
            "formal_parameters" => tree.children(parameters).next()?,
            _ => parameters,
        };
        let pattern = tree.child(first, "pattern").unwrap_or(first);
        // A plain list is followed with the function's parameter.
        match self.table(list, false)? {
            Table::Items(_) if tree.is(pattern, "identifier") => None,
            table => Some((pattern, table)),
        }
    }

    fn table(&self, over: At, is_in: bool) -> Option<Table> {
        if is_in {
            return self.object(over).map(Table::Keys);
        }
        let Value::Code(over) = self.program.value(over) else {
            return None;
        };
        if self.program.kind(over) == "array" {
            return Some(Table::Items(over));
        }
        let (of, "entries" | "keys") = self.method(over)? else {
            return None;
        };
        if self.last_name(of) != Some("Object") {
            return None;
        }
        self.object(self.argument(over, 0)?).map(Table::Keys)
    }

    /// The object that is written out here.
    pub(in crate::message_ends) fn object(&self, at: At) -> Option<At> {
        match self.program.value(at) {
            Value::Code(found) if self.program.kind(found) == "object" => Some(found),
            _ => None,
        }
    }

    fn keys_as_names(&self, object: At) -> Option<Vec<Written>> {
        let tree = &self.program.module(object.file)?.tree;
        let mut found = Vec::new();
        for part in tree.children(object.node) {
            let (key, value) = match tree.kind(part) {
                "shorthand_property_identifier" => (part, part),
                "pair" => (tree.child(part, "key")?, tree.child(part, "value")?),
                "method_definition" => (tree.child(part, "name")?, part),
                "comment" => continue,
                _ => return None,
            };
            let here = |node| At { node, ..object };
            let names = match tree.child(key, "expression").or(tree.children(key).next()) {
                Some(inner) if tree.is(key, "computed_property_name") => self.names(here(inner)),
                _ => vec![Written::of(Pattern::text(plain_key(tree.text(key))))],
            };
            found.extend(names.into_iter().map(|mut name| {
                name.from.push(here(key));
                name.beside = Some(here(value));
                name
            }));
        }
        (!found.is_empty()).then_some(found)
    }
}
