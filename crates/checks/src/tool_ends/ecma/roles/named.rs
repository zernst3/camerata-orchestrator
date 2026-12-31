//! What a name and a pattern stand for.

use super::*;

/// Parameters of one function that are looked at.
const MAX_PARAMETERS: usize = 40;

impl<'p, 's> Roles<'p, 's> {
    pub(super) fn name(&self, module: &Module<'s>, at: At) -> Option<Role<'s>> {
        let tree = &module.tree;
        let name = tree.text(at.node);
        let key = module.key_of(name, at.node)?;
        let here = |node| At {
            file: at.file,
            node,
        };
        let binding = module.binding_at(key)?;
        let declared = match binding {
            Binding::Value(node) => self
                .of(here(*node))
                .or_else(|| keeps_calls(self, module, key, here(*node)).then_some(Role::Calls))
                .or_else(|| self.filled(module, key, here(*node))),
            Binding::Taken { from, path } => match path.last() {
                Some(key) if is_list(key) => Some(Role::Calls),
                _ => self
                    .of(here(*from))
                    .and_then(|role| path.iter().try_fold(role, |role, key| part(&role, key)))
                    .or_else(|| match path.as_slice() {
                        [key] => self.of_result(here(*from), key),
                        _ => None,
                    }),
            },
            Binding::Param(param) => self.param(module, at, param, name),
            Binding::Other if tree.is(key.0, "for_in_statement") => {
                self.loop_variable(module, here(key.0), name)
            }
            _ => self.rest(module, at),
        };
        let declared = declared.or_else(|| self.taken_apart(module, binding, here(key.0), name));
        // `let args; try { args = JSON.parse(...) } catch { ... }`.
        let given: Vec<(NodeId, NodeId)> = module
            .places_of(key)
            .iter()
            .map(|place| (*place, tree.parent(*place)))
            .filter(|(place, parent)| {
                tree.is(*parent, "assignment_expression")
                    && tree.child(*parent, "left") == Some(*place)
            })
            .filter_map(|(_, parent)| Some((parent, tree.child(parent, "right")?)))
            .collect();
        let reached = Reached::new(tree, at.node, key.0);
        let renews: Vec<NodeId> = given.iter().map(|(assignment, _)| *assignment).collect();
        // `if (typeof args === "string") args = JSON.parse(args)`: from there on they are parsed.
        let is_parsed = |(assignment, value): &(NodeId, NodeId)| {
            reached.after(*assignment, &renews) != Before::Never
                && matches!(self.of(here(*value)), Some(Role::Args(_)))
        };
        let declared = declared.filter(|role| *role != Role::Raw || !given.iter().any(is_parsed));
        let is_declared = declared.is_some();
        let is_by_now = |(assignment, _): &&(NodeId, NodeId)| {
            reached.after(*assignment, &renews) != Before::Never
        };
        let role = |(_, value): &(NodeId, NodeId)| self.of(here(*value));
        // A value it gets only later says nothing, unless no other does.
        let found = declared
            .or_else(|| given.iter().filter(is_by_now).find_map(role))
            .or_else(|| given.iter().find_map(role))?;
        // The arguments of a call are an object, so nothing gets here with them.
        if found.is_whole() && is_a_list(tree, at.node) {
            return None;
        }
        // `result = args.id` in one branch says nothing about `result` in the next.
        let by_now = given.iter().filter(is_by_now).count();
        let is_one = by_now + usize::from(is_declared) == 1;
        if matches!(found, Role::Field(..)) && !is_one {
            return None;
        }
        let Role::Args(first) = found else {
            return Some(found);
        };
        // Only what stands before this place has set a key by now.
        let mut values: Vec<(Before, Added<&'s str>)> = Vec::new();
        let mut renewed: Vec<(NodeId, Added<&'s str>)> = Vec::new();
        if is_declared {
            values.push((Before::Always, first));
        }
        for (assignment, value) in &given {
            let when = reached.after(*assignment, &renews);
            if when == Before::Never {
                continue;
            }
            let keys = match self.of(here(*value)) {
                Some(Role::Args(added)) => Some(added),
                Some(role) if role.is_sifted() => Some(Added::default()),
                _ => None,
            };
            renewed.push((*assignment, keys.clone().unwrap_or_default()));
            values.extend(keys.map(|keys| (when, keys)));
        }
        let mut added = Added::of_values(&values);
        let writes = self.writes(at.file, key);
        for write in writes.iter() {
            added.write(reached.after(write.node, &renews), &write.keys);
        }
        let writes: Vec<_> = writes.iter().map(|w| (w.node, &w.keys)).collect();
        added.settle(&reached, &renewed, &writes);
        Some(Role::Args(added))
    }

    /// `const copy = {}; for (const [key, value] of Object.entries(args)) copy[key] = value`.
    pub(super) fn filled(
        &self,
        module: &Module<'s>,
        name: Scoped<'s>,
        made: At,
    ) -> Option<Role<'s>> {
        let copy = copies::filled(module, name, made)?;
        self.copied(&copy, object(self.program, made))
    }

    /// A copy of the arguments has their fields, and those of `own`, which was there before.
    pub(super) fn copied(&self, copy: &Copy, own: Option<At>) -> Option<Role<'s>> {
        let mut added = match self.of(copy.from)? {
            Role::Args(added) => added,
            role if role.is_sifted() => return Some(role),
            _ => return None,
        };
        if let Some(own) = own {
            self.keys(own).for_each(|key| added.set(key, false));
        }
        if !copy.is_same {
            added.set(ANY, false);
        }
        Some(Role::Args(added))
    }

    /// `rest` in `const { id, ...rest } = args` and in `({ id, ...rest }) => ...`: the arguments.
    pub(super) fn rest(&self, module: &Module<'s>, name: At) -> Option<Role<'s>> {
        let pattern = pattern_of_rest(module, name.node)?;
        match self.of_pattern(
            module,
            At {
                node: pattern,
                ..name
            },
        )? {
            Role::Args(added) => Some(Role::Args(added)),
            Role::Checked(..) | Role::Sifted => Some(Role::Args(Added::default())),
            _ => None,
        }
    }

    /// What the pattern at `pattern` takes apart.
    fn of_pattern(&self, module: &Module<'s>, pattern: At) -> Option<Role<'s>> {
        let tree = &module.tree;
        let up = tree.parent(pattern.node);
        if tree.is(up, "variable_declarator") {
            let node = tree.child(up, "value")?;
            return self.of(At { node, ..pattern });
        }
        // `({ input: { id, ...rest }, context }) => ..`
        if tree.is(up, "pair_pattern") {
            let key = tree.child(up, "key")?;
            let key = (!tree.is(key, "computed_property_name")).then(|| tree.text(key))?;
            let around = At {
                node: tree.parent(up),
                ..pattern
            };
            return part(&self.of_pattern(module, around)?, plain_key(key));
        }
        let function = module.function_of(pattern.node)?;
        let index = (0..MAX_PARAMETERS).find(|index| {
            let own = parameter_name(module, function, *index);
            own.is_some_and(|(_, own)| own == pattern.node)
        })?;
        let whole = Param {
            function,
            index,
            path: Vec::new(),
            default: None,
        };
        self.param(module, pattern, &whole, "")
    }

    /// The field that the pattern at `inner` takes apart: `definition` in
    /// `const { berth, definition: { filter } } = args`. With whether it has a default.
    pub(in crate::tool_ends::ecma) fn field_apart(
        &self,
        module: &Module<'s>,
        inner: At,
    ) -> Option<(&'s str, By, bool)> {
        let tree = &module.tree;
        // `{ kind: way }` only gives it another name.
        if !tree.kind(inner.node).ends_with("_pattern") {
            return None;
        }
        let up = tree.parent(inner.node);
        let has_default = tree.is(up, "assignment_pattern") && tree.field(inner.node) == "left";
        let pair = if has_default { tree.parent(up) } else { up };
        if !tree.is(pair, "pair_pattern") {
            return None;
        }
        let key = tree.child(pair, "key")?;
        let key = (!tree.is(key, "computed_property_name")).then(|| plain_key(tree.text(key)))?;
        let around = At {
            node: tree.parent(pair),
            ..inner
        };
        match self.of_pattern(module, around)? {
            Role::Args(added) => Some((key, added.by(key)?, has_default)),
            _ => None,
        }
    }

    /// Whether a pattern takes the arguments apart without hiding what is left over. What a pattern
    /// inside leaves over is of one field: `{ berth, query: { sort, ...query } }`.
    pub(in crate::tool_ends::ecma) fn shows_rest(&self, module: &Module<'s>, pattern: At) -> bool {
        let tree = &module.tree;
        tree.children(pattern.node)
            .all(|part| match tree.kind(part) {
                // `{ [PROJECT]: _, ...rest }`: `PROJECT` is a text of the code.
                "pair_pattern" => tree.child(part, "key").is_none_or(|key| {
                    !tree.is(key, "computed_property_name")
                        || tree.children(key).next().is_some_and(|name| {
                            constant(
                                self.program,
                                At {
                                    node: name,
                                    ..pattern
                                },
                            )
                            .is_some()
                        })
                }),
                "rest_pattern" => tree.children(part).next().is_some_and(|name| {
                    self.of(At {
                        node: name,
                        ..pattern
                    })
                    .is_some()
                }),
                _ => true,
            })
    }
}
