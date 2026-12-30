//! Which texts a name is, also through constants and helper functions, and what is sent.

use super::*;

impl<'p, 's> Code<'p, 's> {
    /// Every name an expression may be. A part that a helper function gets from its callers is
    /// filled in from each of them.
    pub(in crate::message_ends) fn names(&self, at: At) -> Vec<Written> {
        if let Some(names) = self.names_of_a_loop(at) {
            return names;
        }
        let reader = Reader::new(self.program);
        let texts = reader.read(at);
        let from = reader.into_seen().into_iter().chain([at]).collect();
        self.filled(texts, from)
    }

    /// The names of the member `key` of an object, or `None` when the object has no such key.
    pub(in crate::message_ends) fn names_of_member(
        &self,
        object: At,
        key: &'s str,
    ) -> Option<Vec<Written>> {
        match self.program.member_of(Value::Code(object), key) {
            Value::Absent => None,
            value => {
                let mut names = self.names_of(&value);
                if let (Some(at), Some(name)) = (self.member_in(object, key), names.first_mut()) {
                    name.from.push(at);
                }
                Some(names)
            }
        }
    }

    /// The expression that an object gives a key: `EVENTS.paid` in `{ name: EVENTS.paid }`.
    pub(in crate::message_ends) fn member_in(&self, object: At, key: &str) -> Option<At> {
        let tree = &self.program.module(object.file)?.tree;
        let node = tree
            .children(object.node)
            .find_map(|part| match tree.kind(part) {
                "shorthand_property_identifier" => (tree.text(part) == key).then_some(part),
                "pair" => {
                    let is_it =
                        tree.child(part, "key").map(|k| plain_key(tree.text(k))) == Some(key);
                    is_it.then(|| tree.child(part, "value")).flatten()
                }
                _ => None,
            })?;
        Some(At { node, ..object })
    }

    pub(in crate::message_ends) fn names_of(&self, value: &Value<'s>) -> Vec<Written> {
        match value {
            Value::Code(at) => self.names(*at),
            Value::Param(file, param) => {
                let param = ParamRef::new(*file, param);
                self.filled(vec![vec![TextPiece::Param(param)]], Vec::new())
            }
            _ => vec![Written::open()],
        }
    }

    /// `from` are the places the texts were read from.
    pub(super) fn filled(&self, texts: Vec<Text<'s>>, from: Vec<At>) -> Vec<Written> {
        let mut found = Vec::new();
        let left = Cell::new(MAX_NAMES);
        self.fill(texts, None, &from, MAX_HELPERS, &left, &mut found);
        if left.get() == 0 {
            return vec![Written {
                from: found.into_iter().flat_map(|one| one.from).collect(),
                ..Written::open()
            }];
        }
        let mut names: Vec<Written> = Vec::new();
        for one in found {
            let is_same = |n: &&mut Written| n.pattern == one.pattern && n.by == one.by;
            match names.iter_mut().find(is_same) {
                Some(known) => known.from.extend(one.from),
                None => names.push(one),
            }
        }
        if names.is_empty() {
            names.push(Written::open());
        }
        names
    }

    pub(super) fn fill(
        &self,
        texts: Vec<Text<'s>>,
        by: Option<By>,
        from: &[At],
        helpers: usize,
        left: &Cell<usize>,
        found: &mut Vec<Written>,
    ) {
        for text in texts {
            if left.get() == 0 {
                return;
            }
            left.set(left.get() - 1);
            if text == [TextPiece::Nothing] {
                continue;
            }
            let params = || {
                text.iter().filter_map(|piece| match piece {
                    TextPiece::Param(param) => Some(param),
                    _ => None,
                })
            };
            let param = params().next().map(|param| param.function);
            let shown = |found: &mut Vec<Written>| {
                found.push(Written {
                    pattern: shown(&text),
                    by,
                    from: from.to_vec(),
                    beside: None,
                });
            };
            let (Some(function), Some(helpers)) = (param, helpers.checked_sub(1)) else {
                shown(found);
                continue;
            };
            let mut with = |arguments: &[At], by: Option<By>| {
                let reader = Reader::new(self.program);
                let texts = reader.filled(std::slice::from_ref(&text), function, arguments);
                let given = params().filter(|p| p.function == function).filter_map(|p| {
                    let argument = *arguments.get(p.index)?;
                    match p.path.as_slice() {
                        [] => Some(argument),
                        [key] => self.member_in(argument, key),
                        _ => None,
                    }
                });
                let from = from.iter().copied().chain(reader.into_seen());
                let from: Vec<At> = from.chain(given).collect();
                self.fill(texts, by, &from, helpers, left, found);
            };
            if let Some(items) = self.items_given_to(function) {
                for item in items {
                    with(&[item], by);
                }
                continue;
            }
            let callers = self.callers(function);
            for call in &callers.calls {
                with(&self.arguments(call.call), Some(through(*call, by)));
            }
            if !callers.complete {
                shown(found);
            }
        }
    }

    /// The items of the list a function goes over: `["a", "b"].forEach((name) => ...)`.
    pub(super) fn items_given_to(&self, function: At) -> Option<Vec<At>> {
        let module = self.program.module(function.file)?;
        let arguments = module.tree.parent(function.node);
        let call = At {
            file: function.file,
            node: module.tree.parent(arguments),
        };
        if !module.tree.is(arguments, "arguments") {
            return None;
        }
        let (list, "forEach" | "map" | "flatMap") = self.method(call)? else {
            return None;
        };
        let Value::Code(list) = self.program.value(list) else {
            return None;
        };
        self.items(list)
    }

    /// The items of a list that is written out.
    pub(in crate::message_ends) fn items(&self, list: At) -> Option<Vec<At>> {
        let module = self.program.module(list.file)?;
        if !module.tree.is(list.node, "array") {
            return None;
        }
        let items: Vec<NodeId> = module.tree.children(list.node).collect();
        let is_plain = |n: &NodeId| !module.tree.is(*n, "spread_element");
        let here = |node| At {
            file: list.file,
            node,
        };
        items
            .iter()
            .all(is_plain)
            .then(|| items.into_iter().map(here).collect())
    }

    /// The objects an expression may stand for, or the items of a list of them.
    pub(in crate::message_ends) fn sent(&self, at: At) -> Vec<Item> {
        let mut found = Vec::new();
        self.sent_in(at, None, MAX_DEPTH, &mut found);
        found
    }

    pub(super) fn sent_in(&self, at: At, by: Option<By>, left: usize, found: &mut Vec<Item>) {
        let program = self.program;
        let (Some(left), true) = (left.checked_sub(1), found.len() < MAX_NAMES) else {
            return found.push(Item::NotShown);
        };
        if let Some(all) = self.stored(at) {
            for one in all {
                if self.storing.borrow().contains(&one) {
                    continue;
                }
                self.storing.borrow_mut().push(one);
                self.sent_in(one, by, left, found);
                self.storing.borrow_mut().pop();
            }
            return;
        }
        let target = match program.value(at) {
            Value::Code(target) => target,
            Value::Param(file, param) => {
                return self.sent_by_callers(&ParamRef::new(file, &param), by, left, found);
            }
            // `JSON.stringify(new Paid(1))` writes what its `toJSON` gives.
            made @ Value::Instance(_) => {
                let written = match program.member_of(made, "toJSON") {
                    Value::Code(method) if is_function(program.kind(method)) => {
                        program.returns(method)
                    }
                    _ => Vec::new(),
                };
                if written.is_empty() {
                    found.push(Item::NotShown);
                }
                for back in written {
                    self.sent_in(back, by, left, found);
                }
                return;
            }
            _ => return found.push(Item::NotShown),
        };
        let Some(module) = program.module(target.file) else {
            return found.push(Item::NotShown);
        };
        let tree = &module.tree;
        let here = |node| At {
            file: target.file,
            node,
        };
        match tree.kind(target.node) {
            "object" => self.object_by_callers(target, by, found),
            "array" => {
                for item in tree.children(target.node) {
                    let inner = if tree.is(item, "spread_element") {
                        tree.children(item).next().unwrap_or(item)
                    } else {
                        item
                    };
                    self.sent_in(here(inner), by, left, found);
                }
                self.added_to(at, by, left, found);
            }
            "ternary_expression" => {
                for side in ["consequence", "alternative"] {
                    if let Some(side) = tree.child(target.node, side) {
                        self.sent_in(here(side), by, left, found);
                    }
                }
            }
            "call_expression" => {
                let made = match self.method(target) {
                    Some((_, "map" | "flatMap")) => {
                        self.argument(target, 0).and_then(|a| self.function(a))
                    }
                    _ => program.callee(target),
                };
                match made {
                    Some(function) => {
                        let returns = program.returns(function);
                        if returns.is_empty() {
                            found.push(Item::NotShown);
                        }
                        for back in returns {
                            // `build(message)` for `(message) => ({ id, ...message })`
                            let param = match program.value(back) {
                                Value::Code(object) => self.spread_param(object),
                                _ => None,
                            };
                            let call = By {
                                call: target,
                                sure: true,
                            };
                            let is_own = param.is_some_and(|p| p.function == function);
                            let by = if is_own { Some(through(call, by)) } else { by };
                            self.sent_in(back, by, left, found);
                        }
                    }
                    None => found.push(Item::Code(target, by)),
                }
            }
            _ => found.push(Item::Code(target, by)),
        }
    }

    /// `list.push(item)` for a list that is made empty first.
    pub(super) fn added_to(&self, list: At, by: Option<By>, left: usize, found: &mut Vec<Item>) {
        let Some(module) = self.program.module(list.file) else {
            return;
        };
        let name = module.bare(list.node);
        if !module.tree.is(name, "identifier") {
            return;
        }
        let (uses, all) = module.uses_of(module.tree.text(name), name, MAX_NAMES);
        if !all {
            found.push(Item::NotShown);
        }
        for node in uses {
            let member = module.tree.parent(node);
            let call = At {
                file: list.file,
                node: module.tree.parent(member),
            };
            let Some((_, "push" | "unshift")) = self.method(call) else {
                continue;
            };
            for argument in self.arguments(call) {
                if self.program.kind(argument) == "spread_element" {
                    found.push(Item::NotShown);
                } else {
                    self.sent_in(argument, by, left, found);
                }
            }
        }
    }

    pub(super) fn sent_by_callers(
        &self,
        param: &ParamRef<'s>,
        by: Option<By>,
        left: usize,
        found: &mut Vec<Item>,
    ) {
        let callers = self.callers(param.function);
        if !callers.complete {
            found.push(Item::NotShown);
        }
        for call in &callers.calls {
            let by = Some(through(*call, by));
            match given(self.program, param, &self.arguments(call.call)) {
                Given::Code(at) => self.sent_in(at, by, left, found),
                Given::Param(param) if left > 0 => {
                    self.sent_by_callers(&param, by, left - 1, found);
                }
                Given::Nothing => {}
                Given::Param(_) | Given::Unknown => found.push(Item::NotShown),
            }
        }
    }
}
