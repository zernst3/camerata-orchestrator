//! Where a value goes when it is handed to a call or a `new`, or given back by a function.

use super::forms::{
    goes_over, is_from_react, is_generator, is_harmless, is_harmless_class, is_of_the_language,
    is_wrapper, opens_up,
};
use super::{Act, Held, Open, Took, Walk, ANY, ITEM, RESULT};
use crate::client_server::app::request::{callee, is_known_library_call, split};
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::server::routers::reads_options;
use crate::client_server::syntax::module::{is_function, Binding, Module};
use crate::client_server::syntax::{plain_key, At, Value};

impl<'s> Walk<'_, 's> {
    /// The value is the argument `index` of a call or a `new`. `argument` is its place.
    pub(super) fn argument(&mut self, call: At, argument: At, index: usize, held: Held<'s>) {
        let Some(module) = self.program.module(call.file) else {
            return self.lost(&held, Some(call));
        };
        let tree = &module.tree;
        if tree.is(argument.node, "spread_element") {
            return self.lost(&held, Some(call));
        }
        if tree.is(call.node, "new_expression") {
            return self.made_with(module, call, index, held);
        }
        let function = tree.child(call.node, "function");
        let name = function
            .filter(|f| is_of_the_language(module, *f))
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
                    return self.lost(&held, Some(call));
                }
                self.done(&held, Act::Copied);
                let others = module.arguments(call.node);
                let mut held = held;
                if self.reach.copies && held.path.is_empty() {
                    for (at, source) in others.iter().enumerate() {
                        if at != index {
                            self.assigned(module, call.file, *source, &[]);
                        }
                    }
                } else {
                    held.copy();
                }
                // What it is copied to has it too.
                if let Some(to) = others.first().map(|node| module.bare(*node)) {
                    if !tree.is(to, "object") {
                        let to = At {
                            file: call.file,
                            node: to,
                        };
                        self.kept_in(module, to, held.clone());
                    }
                }
                return gives_it_back(self, held);
            }
            "Object.defineProperty" if index == 0 => {
                let key = module.arguments(call.node).get(1).copied();
                let key = match key {
                    Some(key) if tree.is(key, "string") => plain_key(tree.text(key)),
                    _ => ANY,
                };
                let mut held = held;
                match held.take(key) {
                    Took::It if held.path.is_empty() => {}
                    Took::It => self.done(&held, Act::Written(None)),
                    Took::Another => {}
                    Took::Perhaps => self.lost(&held, Some(call)),
                }
                return;
            }
            "Object.freeze" | "Object.seal" | "Promise.resolve" => {
                return gives_it_back(self, held);
            }
            _ => {}
        }
        if matches!(held.inside.first(), Some(&RESULT) | None) && index == 0 {
            let callee = function.map(|node| {
                self.program.value(At {
                    file: call.file,
                    node,
                })
            });
            let is_react = |names| callee.as_ref().is_some_and(|c| is_from_react(c, names));
            if is_react(&["useMemo"]) && !held.inside.is_empty() {
                let mut held = held;
                held.inside.remove(0);
                return gives_it_back(self, held);
            }
            if is_react(&["useCallback", "cache"]) {
                return gives_it_back(self, held);
            }
        }
        if opens_up(name) {
            let mut held = held;
            if held.inside.is_empty() {
                // The keys are its own, and what lies behind them is handed out.
                held.copy();
            }
            return self.lost(&held, Some(call));
        }
        if is_harmless(name) {
            if !held.inside.is_empty() && name.starts_with("Object.") {
                self.lost(&held, Some(call));
            }
            return;
        }
        if held.inside.is_empty()
            && self.writes_out(function.map(|node| At {
                file: call.file,
                node,
            }))
        {
            return;
        }
        if let Some(state) = self.state_set_by(module, call) {
            return self.given_to_state(module, call, state, held);
        }
        if is_known_library_call(self.program, call) || reads_options(self.program, call) {
            return;
        }
        if let Some(promise) = self.resolves(module, call) {
            return self.open.push(Open::Place(promise, held));
        }
        let above = self.constructor_above(module, call);
        let Some(function) = above.or_else(|| self.program.callee(call)) else {
            return self.lost(&held, Some(call));
        };
        if held.via.iter().any(|(passed, _)| *passed == function) {
            // It calls itself: the value may come in at another place or inside another object.
            // A place it has been at is not gone to again.
            return self.param(function, index, held);
        }
        if held.via.len() >= MAX_FOLLOW {
            return self.lost(&held, Some(call));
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
            return self.lost(&held, Some(call));
        };
        let is_text_only = is_harmless_class(tree.text(class)) && is_of_the_language(module, class);
        if is_text_only && held.inside.is_empty() && !self.reach.everywhere {
            return;
        }
        let class = self.program.value(At {
            file: call.file,
            node: class,
        });
        let made_by = self.class_behind(&class);
        match made_by.and_then(|class| self.constructor_of(class)) {
            Some(function) if held.via.len() < MAX_FOLLOW => {
                held.via.push((function, call));
                self.param(function, index, held);
            }
            _ => self.lost(&held, Some(call)),
        }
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
        if !matches!(held.inside.first(), Some(&(ITEM | RESULT)))
            && self.program.callee(call).is_some()
        {
            // A method of the object or the class that holds it: its `this` is followed.
            return;
        }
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
                // The function gets the list itself too.
                self.param(function, 2, held.clone());
                held.inside.remove(0);
                if method == "find" {
                    self.open.push(Open::Place(call, held.clone()));
                }
                self.param(function, 0, held);
            }
            _ => self.lost(&held, Some(call)),
        }
    }

    /// `res.json(body)`, `reply.code(201).send(body)`, `c.json(body)` and `Response.json(body)`
    /// write what they get to the answer of a server.
    fn writes_out(&self, called: Option<At>) -> bool {
        let program = self.program;
        let Some((mut object, method @ ("json" | "jsonp" | "send"))) =
            called.and_then(|c| split(program, c))
        else {
            return false;
        };
        for _ in 0..MAX_FOLLOW {
            match callee(program, object).and_then(|c| split(program, c)) {
                Some((before, "status" | "code" | "type" | "header" | "headers" | "set")) => {
                    object = before;
                }
                _ => break,
            }
        }
        match program.value(object) {
            // A `json` that takes a value is that of a response, whatever its name. Many things
            // have a `send`.
            Value::Param(..) => {
                method != "send"
                    || matches!(
                        program.text(object),
                        "res" | "response" | "reply" | "rep" | "resp"
                    )
            }
            Value::Global(path) => matches!(path.as_slice(), ["Response" | "NextResponse"]),
            Value::Outside(o) => o.path.last() == Some(&"NextResponse"),
            _ => false,
        }
    }

    /// A function gives the value back.
    pub(super) fn returned(&mut self, module: &Module<'s>, function: At, mut held: Held<'s>) {
        let tree = &module.tree;
        if is_generator(module, function.node) {
            return self.lost(&held, None);
        }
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
        if tree.is(outer, "arguments") && self.program.callee(here(around)).is_none() {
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
        self.given_by(function, held);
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
    pub(super) fn given_by(&mut self, function: At, mut held: Held<'s>) {
        held.inside.insert(0, RESULT);
        self.holder_names(function, &held);
        self.declared(function, &held);
        self.open.push(Open::Place(function, held));
    }
}
