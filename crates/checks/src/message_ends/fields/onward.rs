//! A message that goes on to code that no name leads to: `take(message)` with a function that a
//! caller gives, a table of functions that fills up later, or a state of React.

use super::taken::{parameters, Condition, From, Look, Way};
use crate::client_server::syntax::module::{is_function, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At};

/// Places that something is handed on to, one after the other.
const MAX_ONWARD: usize = 6;

/// A table that was asked with a part of a message: its names, each with the function.
#[derive(Debug, Clone)]
pub(super) struct Asked {
    pub(super) table: At,
    pub(super) all: Vec<(At, String, At)>,
    pub(super) complete: bool,
}

impl<'c, 'p, 's> Look<'c, 'p, 's> {
    /// Follows a message into what `called` may be. `false` when nothing is known of it.
    pub(super) fn onward(&mut self, call: At, called: At, index: usize, from: &From) -> bool {
        if from.calls >= MAX_ONWARD {
            return false;
        }
        if self.kept_by_react(call, called, index, from) {
            return true;
        }
        let behind = self.code.behind(called, self.callers);
        if behind.found.is_empty() {
            return false;
        }
        let mut complete = behind.complete;
        let mut all = Vec::new();
        for one in &behind.found {
            match (one.under, behind.asked) {
                (Some(key), Some(_)) => match self.keys_at(key) {
                    Some(names) => {
                        all.extend(names.into_iter().map(|name| (key, name, one.function)))
                    }
                    None => complete = false,
                },
                _ => self.into(one.function, None, call, index, from),
            }
        }
        if let Some(asked) = behind.asked {
            for (_, name, function) in &all {
                self.into(*function, Some((asked, name)), call, index, from);
            }
            let known = self.asked.entry(asked).or_insert_with(|| Asked {
                table: behind.table.unwrap_or(called),
                all: Vec::new(),
                complete: true,
            });
            known.complete &= complete;
            for one in all {
                if !known.all.contains(&one) {
                    known.all.push(one);
                }
            }
        }
        if !complete {
            self.goes_on(from);
        }
        true
    }

    /// The names that a key of a table stands for.
    fn keys_at(&self, key: At) -> Option<Vec<String>> {
        let module = self.module(key.file)?;
        let tree = &module.tree;
        let up = tree.parent(key.node);
        let is_written = matches!(tree.kind(up), "pair" | "method_definition" | "object")
            && !tree.is(key.node, "computed_property_name");
        if is_written {
            return Some(vec![plain_key(tree.text(key.node)).to_string()]);
        }
        let names = self.code.names(key);
        let names: Option<Vec<String>> = names
            .iter()
            .map(|name| name.pattern.plain().map(ToString::to_string))
            .collect();
        names.filter(|names| !names.is_empty())
    }

    fn into(
        &mut self,
        function: At,
        under: Option<(At, &str)>,
        call: At,
        index: usize,
        from: &From,
    ) {
        let Some(module) = self.module(function.file) else {
            return self.goes_on(from);
        };
        let Some(parameter) = parameters(module, function.node).get(index).copied() else {
            return;
        };
        let mut inner = from.clone();
        inner.calls += 1;
        inner.by.push(call);
        inner.depends_on.extend(under.map(|(on, name)| Condition {
            on: Some(on),
            way: Way::Named(name.to_string()),
        }));
        self.parameter(function, parameter, &inner);
    }

    // ── React ────────────────────────────────────────────────────────────────

    /// `setLast(message)` with `useState`, `dispatch(message)` with `useReducer`.
    fn kept_by_react(&mut self, call: At, called: At, index: usize, from: &From) -> bool {
        let Some(module) = self.module(called.file).filter(|_| index == 0) else {
            return false;
        };
        let tree = &module.tree;
        let here = |node| At { node, ..called };
        let name = tree.is(called.node, "identifier");
        let Some(name) = name
            .then(|| module.key_of(tree.text(called.node), called.node))
            .flatten()
        else {
            return false;
        };
        let found = module.places_of(name).iter().find_map(|place| {
            let pattern = tree.parent(*place);
            let all: Vec<NodeId> = tree.children(pattern).collect();
            let is_it = tree.is(pattern, "array_pattern") && all.last() == Some(place);
            let made = tree
                .child(tree.parent(pattern), "value")
                .filter(|_| is_it)?;
            let first = all.first().copied().filter(|first| first != place);
            Some((first, here(module.bare(made))))
        });
        let Some((state, made)) = found else {
            return false;
        };
        if self.code.is_of_react(made, "useReducer") {
            let reducer = self.code.argument(made, 0);
            let Some(reducer) = reducer.and_then(|reducer| self.code.function(reducer)) else {
                return false;
            };
            self.into(reducer, None, call, 1, from);
            return true;
        }
        if !self.code.is_of_react(made, "useState") {
            return false;
        }
        let state = state.filter(|state| tree.is(*state, "identifier"));
        let state = state.and_then(|state| module.key_of(tree.text(state), state));
        // `const [, setLast] = useState()`: nobody reads it.
        let Some(state) = state else {
            return true;
        };
        let inner = From {
            calls: from.calls + 1,
            by: Vec::new(),
            ..from.clone()
        };
        self.name(called.file, state, &inner);
        true
    }

    // ── what a function gives back ───────────────────────────────────────────

    /// `return { last }`, `return last`, `return [last, send]`: goes on to everything that calls
    /// the function. `false` when the place is none of these.
    pub(super) fn given_to_callers(&mut self, at: At, from: &From) -> bool {
        let Some(module) = self.module(at.file) else {
            return false;
        };
        let Some((function, key)) = given_back(module, at.node) else {
            return false;
        };
        if from.calls >= MAX_ONWARD {
            return false;
        }
        let function = At {
            node: function,
            ..at
        };
        let Some((calls, complete)) = self.code.callers_of(function) else {
            return false;
        };
        if !complete {
            self.goes_on(from);
        }
        let inner = From {
            calls: from.calls + 1,
            ..from.clone()
        };
        for call in calls {
            self.taken_from(call, key.as_deref(), &inner);
        }
        true
    }

    /// What is done with `call`, or with the part `key` of what it gives.
    fn taken_from(&mut self, call: At, key: Option<&str>, from: &From) {
        let Some(key) = key else {
            return self.place(call, from);
        };
        let Some(module) = self.module(call.file) else {
            return self.goes_on(from);
        };
        let tree = &module.tree;
        let here = |node| At { node, ..call };
        let up = tree.parent(call.node);
        let is_key = |member: NodeId| {
            let of = tree
                .child(member, "property")
                .or_else(|| tree.child(member, "index"));
            of.is_some_and(|of| plain_key(tree.text(of)) == key)
        };
        // `useLive().last`
        if tree.child(up, "object") == Some(call.node) {
            if is_key(up) {
                self.place(here(up), from);
            }
            return;
        }
        let name = tree
            .child(up, "name")
            .filter(|_| tree.is(up, "variable_declarator"));
        let Some(name) = name else {
            return self.goes_on(from);
        };
        match tree.kind(name) {
            "object_pattern" => {
                for member in tree.children(name) {
                    let (own, value) = match tree.kind(member) {
                        "pair_pattern" => (tree.child(member, "key"), tree.child(member, "value")),
                        "object_assignment_pattern" => (tree.child(member, "left"), Some(member)),
                        "rest_pattern" => return self.goes_on(from),
                        _ => (Some(member), Some(member)),
                    };
                    if own.is_some_and(|own| plain_key(tree.text(own)) == key) {
                        if let Some(value) = value {
                            self.pattern(call.file, value, from);
                        }
                    }
                }
            }
            "array_pattern" => {
                let at = key.parse::<usize>().ok();
                let value = at.and_then(|at| tree.children(name).nth(at));
                if let Some(value) = value {
                    self.pattern(call.file, value, from);
                }
            }
            "identifier" => {
                let places = module.key_of(tree.text(name), name);
                for place in places.map_or(&[][..], |name| module.places_of(name)) {
                    let up = tree.parent(*place);
                    if *place == name {
                        continue;
                    }
                    match tree.child(up, "object") == Some(*place) {
                        true if is_key(up) => self.place(here(up), from),
                        true => {}
                        false => self.goes_on(from),
                    }
                }
            }
            _ => self.goes_on(from),
        }
    }
}

/// The function that gives a place back, and the key it has there.
fn given_back(module: &Module<'_>, node: NodeId) -> Option<(NodeId, Option<String>)> {
    let tree = &module.tree;
    let mut key = None;
    let (mut node, mut up) = (node, tree.parent(node));
    match tree.kind(up) {
        "object" => {
            key = Some(tree.text(node).to_string());
            (node, up) = (up, tree.parent(up));
        }
        "pair" if tree.child(up, "value") == Some(node) => {
            key = Some(plain_key(tree.text(tree.child(up, "key")?)).to_string());
            node = tree.parent(up);
            up = tree.parent(node);
        }
        "array" => {
            key = Some(tree.children(up).position(|one| one == node)?.to_string());
            (node, up) = (up, tree.parent(up));
        }
        _ => {}
    }
    while tree.is(up, "parenthesized_expression") || tree.is(up, "as_expression") {
        (node, up) = (up, tree.parent(up));
    }
    let function = match tree.kind(up) {
        "return_statement" => module.function_of(up)?,
        kind if is_function(kind) && tree.child(up, "body") == Some(node) => up,
        _ => return None,
    };
    Some((function, key))
}
