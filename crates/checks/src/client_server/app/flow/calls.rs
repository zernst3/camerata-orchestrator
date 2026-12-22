//! Where a value goes when it is handed to a call or a `new`, or given back by a function.

use super::forms::{goes_over, is_harmless, is_harmless_class, is_wrapper};
use super::{Act, Held, Open, Took, Walk, ANY, ITEM, RESULT};
use crate::client_server::app::request::is_library_call;
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::server::routers::reads_options;
use crate::client_server::syntax::module::{is_class, is_function, Binding, Module};
use crate::client_server::syntax::{plain_key, At, Value};

impl<'s> Walk<'_, 's> {
    /// The value is the argument `index` of a call or a `new`. `argument` is its place.
    pub(super) fn argument(&mut self, call: At, argument: At, index: usize, held: Held<'s>) {
        let Some(module) = self.program.module(call.file) else {
            return self.leaves(&held.path, Some(call));
        };
        let tree = &module.tree;
        if tree.is(argument.node, "spread_element") {
            return self.leaves(&held.path, Some(call));
        }
        if tree.is(call.node, "new_expression") {
            return self.made_with(module, call, index, held);
        }
        let name = tree
            .child(call.node, "function")
            .map_or("", |f| tree.text(f));
        let gives_it_back = |walk: &mut Self, held: Held<'s>| {
            walk.open.push(Open::Place(call, held));
        };
        match name {
            "Object.assign" if index == 0 => {
                if held.inside.is_empty() {
                    for source in module.arguments(call.node).into_iter().skip(1) {
                        self.assigned(module, call.file, source, &held.path);
                    }
                }
                return gives_it_back(self, held);
            }
            "Object.assign" => {
                if !held.inside.is_empty() {
                    return self.leaves(&held.path, Some(call));
                }
                self.found(&held.path, Act::Copied);
                if self.reach.copies && held.path.is_empty() {
                    let others = module.arguments(call.node);
                    for (at, source) in others.into_iter().enumerate() {
                        if at != index {
                            self.assigned(module, call.file, source, &[]);
                        }
                    }
                    gives_it_back(self, held);
                }
                return;
            }
            "Object.defineProperty" if index == 0 => {
                let key = module.arguments(call.node).get(1).copied();
                let key = match key {
                    Some(key) if tree.is(key, "string") => plain_key(tree.text(key)),
                    _ => ANY,
                };
                let mut held = held;
                match held.take(key) {
                    Took::It => self.found(&held.path, Act::Written(None)),
                    Took::Another => {}
                    Took::Perhaps => self.leaves(&held.path, Some(call)),
                }
                return;
            }
            "Object.freeze" | "Object.seal" | "Promise.resolve" => {
                return gives_it_back(self, held);
            }
            _ => {}
        }
        if held.inside.first() == Some(&RESULT) && index == 0 {
            match name.rsplit('.').next() {
                Some("useMemo") => {
                    let mut held = held;
                    held.inside.remove(0);
                    return gives_it_back(self, held);
                }
                Some("useCallback" | "cache") => return gives_it_back(self, held),
                _ => {}
            }
        }
        if is_harmless(name) {
            if !held.inside.is_empty() && name.starts_with("Object.") {
                self.leaves(&held.path, Some(call));
            }
            return;
        }
        if self.is_setter(module, call)
            || is_library_call(self.program, call)
            || reads_options(self.program, call)
        {
            return;
        }
        if let Some(promise) = self.resolves(module, call) {
            return self.open.push(Open::Place(promise, held));
        }
        let Some(function) = self.program.callee(call) else {
            return self.leaves(&held.path, Some(call));
        };
        if held.via.iter().any(|(passed, _)| *passed == function) {
            // It calls itself, and is being read already.
            return;
        }
        if held.via.len() >= MAX_FOLLOW {
            return self.leaves(&held.path, Some(call));
        }
        let mut held = held;
        held.via.push((function, call));
        self.param(function, index, held);
    }

    /// `new Service(value)`.
    pub(super) fn made_with(
        &mut self,
        module: &Module<'s>,
        call: At,
        index: usize,
        mut held: Held<'s>,
    ) {
        let tree = &module.tree;
        let Some(class) = tree.child(call.node, "constructor") else {
            return self.leaves(&held.path, Some(call));
        };
        if is_harmless_class(tree.text(class)) && held.inside.is_empty() && !self.reach.everywhere {
            return;
        }
        let class = self.program.value(At {
            file: call.file,
            node: class,
        });
        let made_by = match class {
            Value::Code(class) if is_class(self.program.kind(class)) => class,
            _ => return self.leaves(&held.path, Some(call)),
        };
        match self.program.member_of(Value::Code(made_by), "constructor") {
            Value::Code(function) if is_function(self.program.kind(function)) => {
                held.via.push((function, call));
                self.param(function, index, held);
            }
            _ => self.leaves(&held.path, Some(call)),
        }
    }

    /// Whether the call sets a state of React, which keeps the value as it is.
    pub(super) fn is_setter(&self, module: &Module<'s>, call: At) -> bool {
        let tree = &module.tree;
        let Some(name) = tree
            .child(call.node, "function")
            .filter(|f| tree.is(*f, "identifier"))
        else {
            return false;
        };
        let Some(key) = module.key_of(tree.text(name), name) else {
            return false;
        };
        module.places_of(key).iter().any(|place| {
            let pattern = tree.parent(*place);
            let declared = tree.parent(pattern);
            tree.is(pattern, "array_pattern")
                && tree.children(pattern).nth(1) == Some(*place)
                && tree
                    .child(declared, "value")
                    .and_then(|v| tree.child(module.bare(v), "function"))
                    .is_some_and(|f| matches!(tree.text(f), "useState" | "React.useState"))
        })
    }

    /// The `new Promise(...)` a call of its `resolve` settles.
    pub(super) fn resolves(&self, module: &Module<'s>, call: At) -> Option<At> {
        let tree = &module.tree;
        let name = tree
            .child(call.node, "function")
            .filter(|f| tree.is(*f, "identifier"))?;
        let Some(Binding::Param(param)) = module.binding(tree.text(name), name) else {
            return None;
        };
        let made = tree.parent(tree.parent(param.function));
        let is_promise = param.index == 0
            && tree.is(made, "new_expression")
            && tree
                .child(made, "constructor")
                .is_some_and(|c| tree.text(c) == "Promise");
        is_promise.then_some(At {
            file: call.file,
            node: made,
        })
    }

    /// A method is called on something that holds the value: `[value].forEach((v) => ...)`.
    pub(super) fn holder_called(
        &mut self,
        module: &Module<'s>,
        call: At,
        method: &str,
        mut held: Held<'s>,
    ) {
        let first = module.arguments(call.node).first().copied();
        let handler = first.map(|node| {
            self.program.value(At {
                file: call.file,
                node,
            })
        });
        match handler {
            Some(Value::Code(function))
                if goes_over(method)
                    && is_function(self.program.kind(function))
                    && held.inside.first() == Some(&ITEM) =>
            {
                // `find` gives the item itself back, `filter` a list of them.
                if method == "filter" {
                    self.open.push(Open::Place(call, held.clone()));
                }
                held.inside.remove(0);
                if method == "find" {
                    self.open.push(Open::Place(call, held.clone()));
                }
                self.param(function, 0, held);
            }
            _ => self.leaves(&held.path, Some(call)),
        }
    }

    /// A function gives the value back.
    pub(super) fn returned(&mut self, module: &Module<'s>, function: At, mut held: Held<'s>) {
        let tree = &module.tree;
        if held.via.last().is_some_and(|(f, _)| *f == function) {
            if let Some((_, call)) = held.via.pop() {
                self.open.push(Open::Place(call, held));
            }
            return;
        }
        let mut outer = tree.parent(function.node);
        while is_wrapper(tree.kind(outer)) {
            outer = tree.parent(outer);
        }
        let around = tree.parent(outer);
        let here = |node| At {
            file: function.file,
            node,
        };
        // `(async () => value)()`.
        if tree.is(outer, "call_expression") {
            return self.open.push(Open::Place(here(outer), held));
        }
        if tree.is(outer, "arguments") {
            let method = tree
                .child(around, "function")
                .and_then(|f| tree.child(f, "property"))
                .map_or("", |p| tree.text(p));
            match method {
                "then" | "catch" => return self.open.push(Open::Place(here(around), held)),
                "finally" | "forEach" => return,
                _ => {}
            }
        }
        if !self.reach.everywhere && self.starts_in(module, function) {
            // Each call makes one of its own, and what its caller does with it comes after.
            return;
        }
        self.given_by(module, function, held);
    }

    /// Whether the value is made, or comes in, inside `function`.
    pub(super) fn starts_in(&self, module: &Module<'s>, function: At) -> bool {
        self.home.is_some_and(|home| {
            let (start, end) = module.tree.span(function.node);
            let (from, to) = match self.program.module(home.file) {
                Some(m) => m.tree.span(home.node),
                None => return false,
            };
            home.file == function.file && start <= from && to <= end
        })
    }

    /// `function` gives the value back: whoever calls it has it.
    pub(super) fn given_by(&mut self, module: &Module<'s>, function: At, mut held: Held<'s>) {
        let tree = &module.tree;
        held.inside.insert(0, RESULT);
        self.holder_names(function, &held);
        let name = tree
            .child(function.node, "name")
            .filter(|n| tree.is(*n, "identifier"))
            .and_then(|n| module.key_of(tree.text(n), tree.parent(function.node)));
        match name {
            Some(name) if tree.kind(function.node).ends_with("_declaration") => {
                self.open.push(Open::Name(function.file, name, held));
            }
            _ => self.open.push(Open::Place(function, held)),
        }
    }

    /// `<Orders client={value} />`.
    pub(super) fn in_markup(&mut self, module: &Module<'s>, expression: At, held: Held<'s>) {
        let tree = &module.tree;
        let attribute = tree.parent(expression.node);
        if !tree.is(attribute, "jsx_attribute") {
            // `<b>{value}</b>` shows it, `<b {...value}>` hands its keys on.
            return;
        }
        if !self.reach.everywhere {
            // React forbids a component to change what it is given.
            return;
        }
        let tag = tree
            .child(tree.parent(attribute), "name")
            .map(|node| At { node, ..expression });
        let own = tag.is_some_and(|t| matches!(self.program.value(t), Value::Code(_)));
        match tree.children(attribute).next().map(|n| tree.text(n)) {
            Some(name) if own => self.open.push(Open::Key(name, held)),
            _ => self.leaves(&held.path, None),
        }
    }
}
