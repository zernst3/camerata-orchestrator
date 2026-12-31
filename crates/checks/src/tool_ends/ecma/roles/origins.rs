//! Where a value comes from: what is written to a name, the items of a loop and what callers hand in.

use super::*;

impl<'p, 's> Roles<'p, 's> {
    /// Where code writes to the object `name` holds: `args.userId = ...`,
    /// `Object.assign(args, { userId })`, and a call of a function that does it.
    pub(super) fn writes(&self, file: FileId, name: Scoped<'s>) -> Rc<Vec<Write<'s>>> {
        if let Some(known) = self.writes.borrow().get(&(file, name)) {
            return Rc::clone(known);
        }
        let found = Rc::new(self.written(file, name, MAX_ADDING));
        let mut writes = self.writes.borrow_mut();
        writes.insert((file, name), Rc::clone(&found));
        found
    }

    pub(super) fn written(&self, file: FileId, name: Scoped<'s>, left: usize) -> Vec<Write<'s>> {
        let (Some(module), Some(left)) = (self.program.module(file), left.checked_sub(1)) else {
            return Vec::new();
        };
        let places = module.places_of(name).iter();
        let writes = places.map(|place| Write {
            node: module.tree.parent(module.tree.parent(*place)),
            keys: self.set_at(file, module, *place, left),
        });
        writes.filter(|write| !write.keys.is_empty()).collect()
    }

    /// The keys that the code around `place` sets in the object there.
    pub(super) fn set_at(
        &self,
        file: FileId,
        module: &Module<'s>,
        place: NodeId,
        left: usize,
    ) -> Added<&'s str> {
        let tree = &module.tree;
        let here = |node| At { node, file };
        let up = tree.parent(place);
        let around = tree.parent(up);
        let mut keys = Added::default();
        match tree.kind(up) {
            "member_expression" | "subscript_expression"
                if tree.field(up) == "left"
                    && matches!(
                        tree.kind(around),
                        "assignment_expression" | "augmented_assignment_expression"
                    ) =>
            {
                let key = tree
                    .child(up, "property")
                    .or_else(|| tree.child(up, "index").filter(|i| tree.is(*i, "string")));
                // `args.count += 1` and `args.lang ||= "en"` read what the model gave first.
                let is_new = tree.is(around, "assignment_expression");
                match key {
                    Some(key) => keys.set(plain_key(tree.text(key)), is_new),
                    // What the model gave, under its own name.
                    None if copies::is_filled_at(module, here(place)) => {}
                    None => keys.set(ANY, false),
                }
            }
            "arguments" => {
                let arguments = module.arguments(around);
                let callee = tree.child(around, "function").map(|c| tree.text(c));
                if callee == Some("Object.assign") {
                    for more in arguments.iter().skip(1) {
                        match object(self.program, here(*more)) {
                            Some(object) => keys.set_all(self.keys(object)),
                            None => keys.set(ANY, false),
                        }
                    }
                } else if let Some(index) = arguments.iter().position(|a| *a == place) {
                    keys = self.set_by(here(around), index, left);
                }
            }
            _ => {}
        }
        keys
    }

    /// The keys that the function which `call` runs sets in the object it gets as argument `index`.
    fn set_by(&self, call: At, index: usize, left: usize) -> Added<&'s str> {
        let mut keys = Added::default();
        let Some(function) = self.callee(call) else {
            return keys;
        };
        let name = self.program.module(function.file).and_then(|module| {
            let tree = &module.tree;
            let list = tree.child(function.node, "parameters")?;
            let written = tree.children(list).nth(index)?;
            let pattern = tree.child(written, "pattern").unwrap_or(written);
            tree.is(pattern, "identifier")
                .then(|| (tree, tree.text(pattern)))
        });
        if let Some((tree, name)) = name {
            let writes = self.written(function.file, (function.node, name), left);
            for write in &writes {
                let when = match runs_always(tree, write.node, function.node) {
                    true => Before::Always,
                    false => Before::Maybe,
                };
                keys.write(when, &write.keys);
            }
            let writes: Vec<_> = writes.iter().map(|w| (w.node, &w.keys)).collect();
            keys.settle_by(&writes, |nodes| one_runs_always(tree, nodes, function.node));
        }
        keys
    }

    /// `for (const call of calls)`, also with a pattern in place of the name.
    pub(super) fn loop_variable(
        &self,
        module: &Module<'s>,
        each: At,
        name: &'s str,
    ) -> Option<Role<'s>> {
        let tree = &module.tree;
        let left = tree.child(each.node, "left")?;
        let right = At {
            file: each.file,
            node: tree.child(each.node, "right")?,
        };
        let is_call = self.of(right) == Some(Role::Calls)
            || self.compares_type(module, each.node, Some(tree.text(left)));
        if !is_call {
            return None;
        }
        let role = Role::Call;
        if tree.is(left, "identifier") {
            return Some(role);
        }
        // Only the first level of a pattern: `{ name, input }`.
        tree.children(left).find_map(|part_of| {
            let (key, to) = match tree.kind(part_of) {
                "shorthand_property_identifier_pattern" => (part_of, part_of),
                "pair_pattern" => (tree.child(part_of, "key")?, tree.child(part_of, "value")?),
                _ => return None,
            };
            (tree.text(to) == name).then(|| part(&role, plain_key(tree.text(key))))?
        })
    }

    pub(super) fn param(
        &self,
        module: &Module<'s>,
        at: At,
        param: &Param<'s>,
        name: &'s str,
    ) -> Option<Role<'s>> {
        let function = At {
            file: at.file,
            node: param.function,
        };
        let along = |role: Role<'s>| {
            param
                .path
                .iter()
                .try_fold(role, |role, key| part(&role, key))
        };
        if let Some(role) = self.handed.borrow().get(&(function, param.index)).cloned() {
            return along(role);
        }
        if param.index == 0 && self.handlers.takes_a_call(function) {
            return along(Role::Message);
        }
        if let Some(role) = self.item_of_list(module, function, param) {
            return along(role);
        }
        if let Some(role) = self.given_by_callers(function, param) {
            // What takes an object gets one, wherever the text was parsed.
            let is_object = role == Role::Raw && is_typed_as_object(module, param);
            return Some(if is_object {
                Role::Args(Added::default())
            } else {
                role
            });
        }
        let is_call = (param.index == 0 && !self.goes_through(function).is_empty())
            || self.has_type_of_call(module, param)
            || (param.path.is_empty() && self.compares_type(module, param.function, Some(name)));
        if is_call {
            along(Role::Call)
        } else {
            None
        }
    }

    /// `calls.map((call) => ...)`, or a list whose items the callback asks for their type.
    fn item_of_list(
        &self,
        module: &Module<'s>,
        function: At,
        param: &Param<'s>,
    ) -> Option<Role<'s>> {
        let tree = &module.tree;
        let arguments = tree.parent(function.node);
        if param.index != 0 || !tree.is(arguments, "arguments") {
            return None;
        }
        let callee = tree.child(tree.parent(arguments), "function")?;
        if !tree.is(callee, "member_expression") {
            return None;
        }
        let method = tree.text(tree.child(callee, "property")?);
        let list = At {
            file: function.file,
            node: tree.child(callee, "object")?,
        };
        (matches!(
            method,
            "map" | "forEach" | "flatMap" | "filter" | "find" | "some" | "every"
        ) && self.of(list) == Some(Role::Calls))
        .then_some(Role::Call)
    }

    /// What the code that calls the function gives this parameter. Keys that any of the callers
    /// adds to the arguments count as added. When one gives a field and another gives something
    /// else, what the function reads belongs to neither of them, unless the other gives all of the
    /// arguments: then it may be a field of them.
    pub(super) fn given_by_callers(&self, function: At, param: &Param<'s>) -> Option<Role<'s>> {
        let mut found: Option<Role<'s>> = None;
        for call in self.callers_of(function) {
            let Some(module) = self.program.module(call.file) else {
                continue;
            };
            let arguments: Vec<At> = module
                .arguments(call.node)
                .into_iter()
                .map(|node| At {
                    file: call.file,
                    node,
                })
                .collect();
            let whole = arguments
                .get(param.index)
                .and_then(|a| self.of(*a))
                .and_then(|role| {
                    param
                        .path
                        .iter()
                        .try_fold(role, |role, key| part(&role, key))
                });
            // `call({ body: args })` for `options.body`.
            let written = || {
                let (key, rest) = param.path.split_first()?;
                let object = object(self.program, *arguments.get(param.index)?)?;
                let role = self.of(members(self.program, object).get(key)?)?;
                rest.iter().try_fold(role, |role, key| part(&role, key))
            };
            let role = whole.or_else(written).or_else(|| {
                let wanted = ParamRef::new(function.file, param);
                match given(self.program, &wanted, &arguments) {
                    Given::Code(at) => self.of(at),
                    _ => None,
                }
            });
            found = match (found, role) {
                (Some(Role::Args(mut all)), Some(Role::Args(more))) => {
                    all.join(more);
                    Some(Role::Args(all))
                }
                (None, role) => role,
                (Some(Role::Raw), Some(Role::Args(all))) => Some(Role::Args(all)),
                (Some(one), Some(other)) if one.is_sifted() && other.is_sifted() => {
                    Some(if one == other { one } else { Role::Sifted })
                }
                // One that is not checked may bring any field.
                (Some(one), Some(Role::Args(all))) if one.is_sifted() => Some(Role::Args(all)),
                (Some(Role::Args(mut all)), Some(Role::Field(..)))
                | (Some(Role::Field(..)), Some(Role::Args(mut all))) => {
                    all.set(OTHERS, false);
                    Some(Role::Args(all))
                }
                (Some(one), Some(Role::Field(..))) | (Some(Role::Field(..)), Some(one))
                    if one.is_sifted() =>
                {
                    let mut all = Added::default();
                    all.set(OTHERS, false);
                    Some(Role::Args(all))
                }
                (Some(one), Some(other))
                    if one != other
                        && [&one, &other].iter().any(|r| matches!(r, Role::Field(..))) =>
                {
                    // One further on may give all of the arguments.
                    Some(Role::Field(NO_NAME, By::Others))
                }
                (found, _) => found,
            };
        }
        found.filter(|role| !matches!(role, Role::Field(NO_NAME, _)))
    }

    fn has_type_of_call(&self, module: &Module<'s>, param: &Param<'s>) -> bool {
        let Some(written) = parameter(module, param) else {
            return false;
        };
        module
            .tree
            .child(written, "type")
            .map(|t| module.tree.text(t))
            .is_some_and(|text| {
                let last = text.trim_start_matches(':').trim().rsplit('.').next();
                last.is_some_and(is_call_class)
            })
    }
}

/// Whether the type of a parameter says it is an object and no text.
fn is_typed_as_object(module: &Module<'_>, param: &Param<'_>) -> bool {
    let tree = &module.tree;
    let written = parameter(module, param).filter(|_| param.path.is_empty());
    let kind = written.and_then(|written| tree.child(written, "type"));
    kind.is_some_and(|kind| {
        let kind = tree.text(kind).trim_start_matches(':');
        !kind
            .split('|')
            .any(|one| matches!(one.trim(), "string" | "unknown" | "any"))
    })
}
