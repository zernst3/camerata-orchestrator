//! Where a value comes from: what is written to a name, patterns and what callers hand in.

use super::*;

impl<'p, 's> Roles<'p, 's> {
    /// Where code writes to the dict `name` holds: `args["user_id"] = ..`, `args.update(..)`, and
    /// a call of a function that does it.
    pub(super) fn writes(&self, file: FileId, name: Name<'s>) -> Rc<Vec<Write>> {
        if let Some(known) = self.writes.borrow().get(&(file, name)) {
            return Rc::clone(known);
        }
        let found = Rc::new(self.written(file, name, MAX_ADDING));
        let mut writes = self.writes.borrow_mut();
        writes.insert((file, name), Rc::clone(&found));
        found
    }

    pub(super) fn written(&self, file: FileId, name: Name<'s>, left: usize) -> Vec<Write> {
        let (Some(tree), Some(left)) = (self.program.tree(file), left.checked_sub(1)) else {
            return Vec::new();
        };
        let places = self.program.places(file, name);
        let writes = places
            .into_iter()
            .map(|place| self.set_at(tree, At { file, node: place }, left));
        writes.filter(|write| !write.keys.is_empty()).collect()
    }

    /// What the code around `place` sets in the dict there.
    pub(super) fn set_at(&self, tree: &Syntax<'s>, place: At, left: usize) -> Write {
        let here = |node| At { node, ..place };
        let place = place.node;
        let up = tree.parent(place);
        let around = tree.parent(up);
        let mut keys = Added::default();
        let mut node = around;
        match (tree.kind(up), tree.field(place)) {
            ("subscript", "value")
                if tree.field(up) == "left"
                    && matches!(tree.kind(around), "assignment" | "augmented_assignment") =>
            {
                let key = tree.child(up, "subscript").map(here);
                let key = key.and_then(|key| self.program.text(key));
                // `copy[key] = value`: what the model gave, under its own name.
                let is_filled = key.is_none() && copies::is_filled_at(self.program, here(place));
                // `args["count"] += 1` reads what the model gave first.
                let is_new = tree.is(around, "assignment");
                if !is_filled {
                    keys.set(key.unwrap_or_else(|| ANY.to_string()), is_new);
                }
            }
            // `args |= {"user_id": user.id}`.
            ("augmented_assignment", "left") => {
                node = up;
                let more = tree.child(up, "right").map(here);
                keys.set_all(more.map_or_else(BTreeSet::new, |more| self.keys(more)));
            }
            ("attribute", "object") if tree.is(around, "call") => {
                let method = tree.child(up, "attribute").map(|m| tree.text(m));
                let arguments = self.program.arguments(here(around));
                match method {
                    Some("setdefault") => {
                        let key = arguments.first().map(|a| here(a.value));
                        let key = key.and_then(|k| self.program.text(k));
                        keys.set(key.unwrap_or_else(|| ANY.to_string()), false);
                    }
                    Some("update") => {
                        for argument in arguments {
                            match argument.name {
                                Some(name) => keys.set(name.to_string(), true),
                                None => keys.set_all(self.keys(here(argument.value))),
                            }
                        }
                    }
                    _ => {}
                }
            }
            ("argument_list" | "keyword_argument", _) => {
                if tree.is(up, "keyword_argument") {
                    node = tree.parent(around);
                }
                keys = self.set_by(here(node), place, left);
            }
            _ => {}
        }
        Write { node, keys }
    }

    /// The keys that the function which `call` runs sets in the dict it gets as `argument`.
    fn set_by(&self, call: At, argument: NodeId, left: usize) -> Added<String> {
        let mut keys = Added::default();
        let Some(function) = self.callee(call) else {
            return keys;
        };
        let parameters = self.program.parameters(function);
        let given = given(self.program, call, function);
        let index = given.iter().find(|(_, g)| g.node == argument);
        let parameter = index.and_then(|(index, _)| parameters.get(*index));
        if let (Some(parameter), Some(tree)) = (parameter, self.program.tree(function.file)) {
            let writes = self.written(function.file, (function.node, parameter.name), left);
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

    /// A name that gets its value from a loop, a pattern or an unpacked list.
    pub(super) fn target(&self, tree: &Syntax<'s>, at: At) -> Option<Role> {
        let here = |node| At { node, ..at };
        let name = tree.text(at.node);
        let mut node = at.node;
        loop {
            let up = tree.parent(node);
            match tree.kind(up) {
                "for_statement" | "for_in_clause" => {
                    let mut from = here(tree.child(up, "right")?);
                    if node != at.node {
                        // `for i, call in enumerate(calls)`.
                        let last = tree.children(node).last();
                        let counts = outside(self.program, from)? == "builtins.enumerate";
                        if last != Some(at.node) || !counts {
                            return None;
                        }
                        from = first_argument(self.program, from)?;
                    }
                    let region = match tree.kind(up) {
                        "for_statement" => up,
                        _ => tree.parent(up),
                    };
                    let is_call = self.of(from) == Some(Role::Calls)
                        || self.compares_type(here(region), Some(name));
                    return is_call.then_some(Role::Call);
                }
                "assignment" => {
                    // `name, args = call.name, call.input`.
                    let index = tree.children(node).position(|n| n == at.node)?;
                    let right = tree.child(up, "right")?;
                    if !matches!(tree.kind(right), "expression_list" | "tuple") {
                        return self.of_result(here(right), PartOf::Place(index));
                    }
                    return self.of(here(tree.children(right).nth(index)?));
                }
                "as_pattern_target" => {
                    let pattern = tree.parent(up);
                    return self.of(here(tree.children(pattern).next()?));
                }
                "keyword_pattern" | "dict_pattern" => {
                    return self.taken(tree, here(up), node);
                }
                "case_pattern"
                | "dotted_name"
                | "pattern_list"
                | "tuple_pattern"
                | "parenthesized_expression"
                | "tuple" => node = up,
                _ => return None,
            }
        }
    }

    /// `case ToolUseBlock(name=name, input=args)` and
    /// `case {"type": "tool_use", "name": name, "input": args}`.
    pub(super) fn taken(&self, tree: &Syntax<'s>, pattern: At, value: NodeId) -> Option<Role> {
        if tree.is(pattern.node, "keyword_pattern") {
            let key = tree.text(tree.children(pattern.node).next()?);
            let class = tree.parent(tree.parent(pattern.node));
            return is_call_pattern(tree, class).then(|| part(&Role::Call, key))?;
        }
        let parts: Vec<NodeId> = tree.children(pattern.node).collect();
        let says = |n: &NodeId| tree.text(*n).trim_matches(['"', '\'']);
        let around = self.of_pattern(tree, pattern);
        let is_call = parts
            .windows(2)
            .any(|pair| says(&pair[0]) == "type" && is_call_type(says(&pair[1])));
        let index = parts.iter().position(|n| *n == value)?;
        let key = says(parts.get(index.checked_sub(1)?)?);
        if is_call {
            return part(&Role::Call, key);
        }
        part(&around?, key)
    }

    /// What the pattern at `at` is held against: a part of the pattern around it, or what `match`
    /// is given.
    fn of_pattern(&self, tree: &Syntax<'s>, at: At) -> Option<Role> {
        let mut node = at.node;
        loop {
            let up = tree.parent(node);
            match tree.kind(up) {
                "case_pattern" | "union_pattern" => node = up,
                "keyword_pattern" | "dict_pattern" => {
                    return self.taken(tree, At { node: up, ..at }, node);
                }
                "case_clause" => {
                    let mut around = tree.parent(up);
                    if !tree.is(around, "match_statement") {
                        around = tree.parent(around);
                    }
                    let subject = tree.child(around, "subject")?;
                    return self.of(At {
                        node: subject,
                        ..at
                    });
                }
                _ => return None,
            }
        }
    }

    /// Whether a function takes this parameter as a dict: a text that the code before it did not
    /// show to be parsed is parsed by then.
    fn is_an_object(&self, function: At, index: usize, name: &str) -> bool {
        let parameters = self.program.parameters(function);
        let kind = parameters.get(index).and_then(|p| p.annotation);
        if let Some(node) = kind {
            let kind = self.program.source(At { node, ..function });
            return ["dict", "Dict", "Mapping"]
                .iter()
                .any(|word| kind.contains(word))
                && !kind.contains("str |")
                && !kind.contains("| str")
                && !kind.contains("Union[");
        }
        let source = self.program.source(function);
        [".get(", ".items(", ".pop("]
            .iter()
            .any(|method| source.contains(&format!("{name}{method}")))
    }

    pub(super) fn param(&self, function: At, index: usize, name: &str) -> Option<Role> {
        if let Some(known) = self.params.borrow().get(&(function, index)) {
            return known.clone();
        }
        let found = self.param_of(function, index, name);
        if self.known.is_sure() {
            let mut params = self.params.borrow_mut();
            params.insert((function, index), found.clone());
        }
        found
    }

    fn param_of(&self, function: At, index: usize, name: &str) -> Option<Role> {
        if let Some(role) = self.handed.borrow().get(&(function, index)).cloned() {
            return Some(role);
        }
        let mut found: Option<Role> = None;
        // When one gives a field and another all of the arguments, what the function reads may
        // be a field of either.
        let mut parts: BTreeSet<String> = BTreeSet::new();
        for call in self.callers(function) {
            let given = self.given(*call, function);
            let role = given.into_iter().find(|(i, _)| *i == index);
            match role.map(|(_, role)| role) {
                Some(Role::Field(key, by)) => {
                    parts.insert(key.clone());
                    found = found.or(Some(Role::Field(key, by)));
                }
                Some(role) if matches!(found, Some(Role::Field(..))) => found = Some(role),
                role => found = join(found, role),
            }
        }
        match &mut found {
            Some(Role::Args(added)) if !parts.is_empty() => {
                added.set(OTHERS.to_string(), false);
            }
            Some(Role::Checked(..)) if !parts.is_empty() => {
                let mut added = Added::default();
                added.set(OTHERS.to_string(), false);
                found = Some(Role::Args(added));
            }
            Some(Role::Field(..)) if parts.len() > 1 => return None,
            _ => {}
        }
        if found == Some(Role::Raw) && self.is_an_object(function, index, name) {
            return Some(Role::args());
        }
        let parameters = self.program.parameters(function);
        let annotation = parameters.get(index).and_then(|p| p.annotation);
        let is_text = annotation.is_some_and(|node| {
            let written = self.program.source(At { node, ..function });
            is_text_type(
                written
                    .trim_start_matches("Optional[")
                    .trim_end_matches(']'),
            )
        });
        // What takes a text gets one made of the call.
        if is_text && found.as_ref().is_some_and(Role::is_a_call) {
            return None;
        }
        if found.is_some() {
            return found;
        }
        let has_type = annotation.is_some_and(|node| {
            let written = self.program.source(At { node, ..function });
            let last = written.trim_matches(['"', '\'']).rsplit('.').next();
            last.is_some_and(is_call_class)
        });
        (has_type || self.compares_type(function, Some(name))).then_some(Role::Call)
    }
}
