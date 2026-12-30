//! What the function that receives a message hands on: the very message, or something it makes of
//! it, `one(name, { ...data, nick: names[data.id] })`. Then the fields that are read further on
//! needn't be sent.

use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap, HashSet};

use crate::client_server::syntax::module::{is_function, Binding, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, FileId};
use crate::client_server::Place;
use crate::message_ends::code::Code;

/// Functions behind functions, and names behind names.
const MAX_DEPTH: usize = 5;
/// More functions with one name say nothing.
const MAX_NAMED: usize = 4;

/// What may be put into a message between the connection and the places that ask for it.
#[derive(Debug, Clone, Default)]
pub(super) struct Added {
    pub(super) fields: BTreeSet<String>,
    /// Nobody knows which.
    pub(super) any: bool,
}

impl Added {
    pub(super) fn join(&mut self, other: Added) {
        self.fields.extend(other.fields);
        self.any |= other.any;
    }
}

/// What the functions that receive at these places put in.
pub(super) fn added(code: &Code<'_, '_>, places: &[&Place]) -> Added {
    let mut way = Way {
        code,
        found: Added::default(),
        seen: HashSet::new(),
        named: OnceCell::new(),
    };
    for place in places {
        let Some(file) = code.program.file_at(&place.file) else {
            continue;
        };
        let Some(module) = code.program.module(file) else {
            continue;
        };
        let tree = &module.tree;
        for node in tree.subtree(tree.root()) {
            if tree.line(node) != place.line {
                continue;
            }
            let handler = match tree.kind(node) {
                "call_expression" => module.arguments(node).last().copied(),
                "assignment_expression" => tree.child(node, "right"),
                _ => None,
            };
            let function = handler.and_then(|node| code.function(At { file, node }));
            if let Some(function) = function {
                way.follow(function, MAX_DEPTH);
            }
        }
    }
    way.found
}

struct Way<'c, 'p, 's> {
    code: &'c Code<'p, 's>,
    found: Added,
    seen: HashSet<At>,
    /// The functions of the program by the name of the method.
    named: OnceCell<HashMap<&'s str, Vec<At>>>,
}

impl<'s> Way<'_, '_, 's> {
    /// Everything that this function hands to another one.
    fn follow(&mut self, function: At, left: usize) {
        let Some(left) = left.checked_sub(1).filter(|_| self.seen.insert(function)) else {
            return;
        };
        let code = self.code;
        let Some(module) = code.program.module(function.file) else {
            return;
        };
        let tree = &module.tree;
        let here = |node| At { node, ..function };
        for node in tree.subtree(function.node) {
            if !matches!(tree.kind(node), "call_expression") {
                continue;
            }
            let called = tree.child(node, "function").map_or("", |f| tree.text(f));
            if is_harmless(called) {
                continue;
            }
            let given = module.arguments(node);
            if called == "Object.assign" {
                self.assigned(function.file, &given, left);
                continue;
            }
            let mut has_message = false;
            for one in given {
                if is_function(tree.kind(one)) {
                    continue;
                }
                has_message |= self.is_of_message(module, one, left);
                self.handed(here(one), left);
            }
            if has_message {
                for next in self.behind(here(node)) {
                    self.follow(next, left);
                }
            }
        }
    }

    /// The functions that a call may run. A method of nobody knows what is each one of this name.
    fn behind(&self, call: At) -> Vec<At> {
        if let Some(function) = self.code.callee(call) {
            return vec![function];
        }
        let Some((_, method)) = self.code.method(call) else {
            return Vec::new();
        };
        let named = self.named.get_or_init(|| methods(self.code));
        let all = named.get(method).filter(|all| all.len() <= MAX_NAMED);
        all.cloned().unwrap_or_default()
    }

    /// What is given to a function: what does it have that the message didn't?
    fn handed(&mut self, value: At, left: usize) {
        let Some(left) = left.checked_sub(1) else {
            return;
        };
        let code = self.code;
        let Some(module) = code.program.module(value.file) else {
            return;
        };
        let tree = &module.tree;
        let here = |node| At { node, ..value };
        let node = module.bare(value.node);
        match tree.kind(node) {
            "object" => {
                for part in tree.children(node) {
                    let key = match tree.kind(part) {
                        "spread_element" => {
                            let from = tree.children(part).last();
                            if let Some(from) = from {
                                self.put_in(here(from), left);
                            }
                            None
                        }
                        "shorthand_property_identifier" => Some(part),
                        "computed_property_name" => {
                            self.found.any = true;
                            None
                        }
                        _ => tree.child(part, "key").or_else(|| tree.child(part, "name")),
                    };
                    if let Some(key) = key {
                        match tree.is(key, "computed_property_name") {
                            true => self.found.any = true,
                            false => {
                                let key = plain_key(tree.text(key)).to_string();
                                self.found.fields.insert(key);
                            }
                        }
                    }
                }
            }
            "identifier" => {
                let binding = module.binding(tree.text(node), node);
                // `more[key] = ...`
                let name = module.key_of(tree.text(node), node);
                for place in name.map_or(&[][..], |name| module.places_of(name)) {
                    self.set_on(module, value.file, *place, left);
                }
                if let Some(Binding::Value(made)) = binding {
                    self.handed(here(*made), left);
                }
            }
            "call_expression" => {
                let called = tree.child(node, "function").map_or("", |f| tree.text(f));
                let given = module.arguments(node);
                if called == "Object.assign" {
                    self.assigned(value.file, &given, left);
                    return;
                }
                let is_of_it = given
                    .iter()
                    .any(|one| self.is_of_message(module, *one, left));
                if !is_of_it || is_harmless(called) || is_read_from_text(called) {
                    return;
                }
                let Some(function) = code.callee(here(node)) else {
                    self.found.any = true;
                    return;
                };
                if self.seen.insert(function) {
                    let returns = code.program.returns(function);
                    self.found.any |= returns.is_empty();
                    for one in returns {
                        self.handed(one, left);
                    }
                }
            }
            "new_expression" => {
                let given = module.arguments(node);
                let mut given = given.iter();
                self.found.any |= given.any(|one| self.is_of_message(module, *one, left));
            }
            "ternary_expression" | "binary_expression" => {
                for field in ["consequence", "alternative", "left", "right"] {
                    if let Some(one) = tree.child(node, field) {
                        self.handed(here(one), left);
                    }
                }
            }
            "await_expression" | "as_expression" | "satisfies_expression" => {
                if let Some(one) = tree.children(node).next() {
                    self.handed(here(one), left);
                }
            }
            _ => {}
        }
    }

    /// `...more` and `Object.assign(data, more)`: all that `more` has. The message itself has
    /// nothing that wasn't sent.
    fn put_in(&mut self, value: At, left: usize) {
        let Some(module) = self.code.program.module(value.file) else {
            self.found.any = true;
            return;
        };
        let tree = &module.tree;
        let node = module.bare(value.node);
        if tree.is(node, "object") {
            return self.handed(At { node, ..value }, left);
        }
        if tree.is(node, "identifier") {
            match module.binding(tree.text(node), node) {
                Some(Binding::Value(made)) if left > 0 => {
                    return self.put_in(
                        At {
                            node: *made,
                            ..value
                        },
                        left - 1,
                    );
                }
                Some(Binding::Param(_) | Binding::Rest(_)) => return,
                _ => {}
            }
        }
        let is_read = tree.is(node, "call_expression")
            && tree
                .child(node, "function")
                .is_some_and(|called| is_read_from_text(tree.text(called)));
        // A part of the message: `{ ...message.data }`
        let is_part = tree.is(node, "member_expression") && self.is_of_message(module, node, left);
        self.found.any |= !is_read && !is_part;
    }

    fn assigned(&mut self, file: FileId, given: &[NodeId], left: usize) {
        for one in given {
            self.put_in(At { file, node: *one }, left);
        }
    }

    /// `more.nick = ...`, `more[key] = ...`, `Object.assign(more, ...)`
    fn set_on(&mut self, module: &Module<'s>, file: FileId, place: NodeId, left: usize) {
        let tree = &module.tree;
        let up = tree.parent(place);
        let over = tree.parent(up);
        if tree.is(up, "arguments") {
            let called = tree.child(over, "function").map_or("", |f| tree.text(f));
            if called == "Object.assign" && module.arguments(over).first() == Some(&place) {
                self.assigned(file, &module.arguments(over), left);
            }
            return;
        }
        let is_set = matches!(
            tree.kind(over),
            "assignment_expression" | "augmented_assignment_expression"
        ) && tree.child(over, "left") == Some(up)
            && tree.child(up, "object") == Some(place);
        if !is_set {
            return;
        }
        let index = tree.child(up, "index");
        match tree
            .child(up, "property")
            .or(index.filter(|i| tree.is(*i, "string")))
        {
            Some(key) => {
                let key = plain_key(tree.text(key)).to_string();
                self.found.fields.insert(key);
            }
            None => self.found.any = true,
        }
    }

    /// Whether an expression has something of the parameters in it. What the function got is the
    /// message, its name or the event around it.
    fn is_of_message(&self, module: &Module<'s>, node: NodeId, left: usize) -> bool {
        let Some(left) = left.checked_sub(1) else {
            return true;
        };
        let tree = &module.tree;
        tree.subtree(node).any(|part| {
            if !matches!(
                tree.kind(part),
                "identifier" | "shorthand_property_identifier"
            ) {
                return false;
            }
            match module.binding(tree.text(part), part) {
                Some(Binding::Param(_) | Binding::Rest(_)) => true,
                Some(Binding::Value(value)) => {
                    !is_function(tree.kind(*value))
                        && !tree.holds(*value, part)
                        && self.is_of_message(module, *value, left)
                }
                Some(Binding::Taken { from, .. }) => {
                    !tree.holds(*from, part) && self.is_of_message(module, *from, left)
                }
                _ => false,
            }
        })
    }
}

/// The functions of a program that are methods, by their name.
fn methods<'s>(code: &Code<'_, 's>) -> HashMap<&'s str, Vec<At>> {
    let mut found: HashMap<&'s str, Vec<At>> = HashMap::new();
    for (file, module) in code.program.files() {
        let tree = &module.tree;
        for node in tree.subtree(tree.root()) {
            let (name, value) = match tree.kind(node) {
                "method_definition" => (tree.child(node, "name"), Some(node)),
                "pair" => (tree.child(node, "key"), tree.child(node, "value")),
                "assignment_expression" => {
                    let left = tree.child(node, "left");
                    let name = left.and_then(|left| tree.child(left, "property"));
                    (name, tree.child(node, "right"))
                }
                _ => continue,
            };
            let value = value.filter(|value| is_function(tree.kind(*value)));
            if let Some((name, node)) = name.zip(value) {
                let of = found.entry(plain_key(tree.text(name))).or_default();
                of.push(At { file, node });
            }
        }
    }
    found
}

/// `JSON.parse(text)`, `parseMessage(event.data)`: what was sent comes out as it was.
fn is_read_from_text(called: &str) -> bool {
    let method = called.rsplit('.').next().unwrap_or(called).to_lowercase();
    ["parse", "decode", "deserialize", "stringify", "clone"]
        .iter()
        .any(|word| method.contains(word))
}

/// It hands nothing to those that wait for messages.
fn is_harmless(called: &str) -> bool {
    let (object, method) = called.rsplit_once('.').unwrap_or(("", called));
    matches!(
        object.to_lowercase().as_str(),
        "console" | "log" | "logger" | "math" | "json" | "number" | "string" | "array"
    ) || matches!(
        method,
        "String" | "Number" | "Boolean" | "Error" | "isArray" | "includes" | "has"
    )
}
