//! Methods that something sets on an object, or on what makes it, after it was written:
//! `watch(session)` with `function watch(one) { one.create = ...; }`.

use std::collections::{BTreeSet, HashMap};

use super::Code;
use crate::client_server::syntax::module::{is_function, Binding, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Value};

/// The methods that are set anew, by the class, the function or the `new` that they are set on.
/// `None` stands for a method that nobody knows.
pub(super) type Anew = HashMap<At, BTreeSet<Option<String>>>;

impl Code<'_, '_> {
    /// Whether the method that a call runs may have been set anew on its object.
    pub(super) fn is_set_anew(&self, call: At) -> bool {
        let Some((object, method)) = self.method(call) else {
            return false;
        };
        let (made, maker) = match self.program.value(object) {
            Value::Instance(class) => (class, None),
            Value::Code(made) => {
                let module = self.program.module(made.file);
                let of = module.and_then(|m| m.tree.child(made.node, "constructor"));
                let of = of.map(|node| self.program.value(At { node, ..made }));
                match of {
                    Some(Value::Code(maker)) => (made, Some(maker)),
                    _ => (made, None),
                }
            }
            _ => return false,
        };
        let anew = self.anew.get_or_init(|| self.all_set_anew());
        let mut of = [Some(made), maker].into_iter().flatten();
        of.any(|at| {
            let set = anew.get(&at);
            set.is_some_and(|set| set.contains(&None) || set.contains(&Some(method.to_string())))
        })
    }

    /// Whether `Array.prototype.last = ...` stands somewhere, and `last` is not one of `known`.
    pub(in crate::message_ends) fn lists_have_more(&self, known: &[&str]) -> bool {
        const LISTS: &str = "Array.prototype";
        let is_new = |rest: &str| {
            let rest = rest.trim_start_matches([',', ' ', '.', '"', '\'']);
            let end = rest.find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'));
            let (name, after) = rest.split_at(end.unwrap_or(rest.len()));
            let after = after.trim_start_matches(['"', '\'', ' ']);
            let is_set =
                after.starts_with(',') || after.starts_with('=') && !after.starts_with("==");
            is_set && !name.is_empty() && !known.contains(&name)
        };
        *self.lists_have_more.get_or_init(|| {
            self.program.files().any(|(_, module)| {
                let (from, to) = module.tree.span(module.tree.root());
                let text = module.tree.between(from, to);
                text.split(LISTS).skip(1).any(is_new)
            })
        })
    }

    fn all_set_anew(&self) -> Anew {
        let mut found = Anew::new();
        for (file, module) in self.program.files() {
            let tree = &module.tree;
            for node in tree.subtree(tree.root()) {
                for given in handed_to_a_package(module, node) {
                    if !self.is_of_a_package(At { file, node }) {
                        continue;
                    }
                    if let Value::Code(at) = self.program.value(At { file, node: given }) {
                        found.entry(at).or_default().insert(None);
                    }
                }
                let Some((object, method)) = set_at(module, node) else {
                    continue;
                };
                let (of, is_prototype) = match tree.child(object, "object") {
                    Some(of) if ends_with_prototype(module, object) => (of, true),
                    _ => (object, false),
                };
                if !tree.is(of, "identifier") {
                    continue;
                }
                match module.binding(tree.text(of), of) {
                    Some(Binding::Param(param)) if param.path.is_empty() => {
                        let function = At {
                            file,
                            node: param.function,
                        };
                        let calls = self.callers_of(function).map_or(Vec::new(), |(all, _)| all);
                        for call in calls {
                            let given = self.argument(call, param.index);
                            let value = given.map(|given| self.program.value(given));
                            if let Some(Value::Code(at) | Value::Instance(at)) = value {
                                found.entry(at).or_default().insert(method.clone());
                            }
                        }
                    }
                    Some(_) => {
                        let Value::Code(at) = self.program.value(At { file, node: of }) else {
                            continue;
                        };
                        // `Session.prototype.create = ...` beside `function Session() {}` is where
                        // it is written. With `[key]`, or in another file, it is not.
                        let is_function = is_function(self.program.kind(at));
                        let is_written =
                            is_prototype && is_function && at.file == file && method.is_some();
                        if !is_written {
                            found.entry(at).or_default().insert(method);
                        }
                    }
                    _ => {}
                }
            }
        }
        self.set_by_what_a_file_gives(&mut found);
        found
    }

    /// `require("./watch")(Session)`: nothing holds the function that sets the methods.
    fn set_by_what_a_file_gives(&self, found: &mut Anew) {
        for call in self.calls() {
            let Some(module) = self.program.module(call.file) else {
                continue;
            };
            let called = module.tree.child(call.node, "function");
            if !called.is_some_and(|called| module.tree.is(called, "call_expression")) {
                continue;
            }
            let Some(function) = self.program.callee(call) else {
                continue;
            };
            let Some(of) = self.program.module(function.file) else {
                continue;
            };
            for node in of.tree.subtree(function.node) {
                let Some((object, method)) = set_at(of, node) else {
                    continue;
                };
                let object = match of.tree.child(object, "object") {
                    Some(maker) if ends_with_prototype(of, object) => maker,
                    _ => object,
                };
                let binding = of.binding(of.tree.text(object), object);
                let Some(Binding::Param(param)) = binding else {
                    continue;
                };
                if param.function != function.node || !param.path.is_empty() {
                    continue;
                }
                let given = self.argument(call, param.index);
                let value = given.map(|given| self.program.value(given));
                if let Some(Value::Code(at) | Value::Instance(at)) = value {
                    found.entry(at).or_default().insert(method);
                }
            }
        }
    }

    /// Whether a package that isn't read runs the call.
    fn is_of_a_package(&self, call: At) -> bool {
        let module = self.program.module(call.file);
        let called = module.and_then(|m| m.tree.child(call.node, "function"));
        called.is_some_and(|node| {
            let value = self.program.value(At { node, ..call });
            matches!(value, Value::Outside(_) | Value::Unknown)
        })
    }
}

/// What a line hands to a function that may change it, and whose answer nobody takes:
/// `wrap(Session.prototype, "create", more)`, `trace(Session)`.
fn handed_to_a_package(module: &Module<'_>, node: NodeId) -> Vec<NodeId> {
    let tree = &module.tree;
    if !tree.is(node, "call_expression") {
        return Vec::new();
    }
    let called = tree.child(node, "function");
    let name = called.map_or("", |called| tree.text(called));
    let is_left = tree.is(tree.parent(node), "expression_statement");
    // They set nothing, or only what a class takes from another one.
    if name.ends_with("inherits") || name.starts_with("console.") || name.starts_with("Object.") {
        return Vec::new();
    }
    let is_plain = called.is_some_and(|called| tree.is(called, "identifier"));
    let given = module.arguments(node).into_iter().filter_map(|given| {
        if ends_with_prototype(module, given) {
            return tree.child(given, "object");
        }
        (is_left && is_plain && tree.is(given, "identifier")).then_some(given)
    });
    given
        .filter(|given| tree.is(*given, "identifier"))
        .collect()
}

fn ends_with_prototype(module: &Module<'_>, node: NodeId) -> bool {
    let key = module.tree.child(node, "property");
    key.is_some_and(|key| module.tree.text(key) == "prototype")
}

/// The object that gets a method there, and its name when the code says it.
fn set_at(module: &Module<'_>, node: NodeId) -> Option<(NodeId, Option<String>)> {
    let tree = &module.tree;
    match tree.kind(node) {
        "assignment_expression" => {
            let left = tree.child(node, "left")?;
            let right = module.bare(tree.child(node, "right")?);
            let object = tree.child(left, "object")?;
            // A text or a number is no method.
            let may_run = is_function(tree.kind(right))
                || matches!(
                    tree.kind(right),
                    "identifier" | "member_expression" | "call_expression" | "subscript_expression"
                );
            may_run.then_some(())?;
            match tree.child(left, "property") {
                Some(key) => Some((object, Some(tree.text(key).to_string()))),
                None => {
                    let key = tree.child(left, "index")?;
                    let is_text = tree.is(key, "string");
                    // `list[0] = one`
                    (!tree.is(key, "number")).then_some(())?;
                    let name = is_text.then(|| plain_key(tree.text(key)).to_string());
                    Some((object, name))
                }
            }
        }
        "call_expression" => {
            let called = tree.text(tree.child(node, "function")?);
            let given = module.arguments(node);
            let object = *given.first()?;
            match called {
                "Object.assign" | "Object.defineProperties" => Some((object, None)),
                "Object.defineProperty" | "Reflect.set" => {
                    let key = given.get(1).filter(|key| tree.is(**key, "string"));
                    let name = key.map(|key| plain_key(tree.text(*key)).to_string());
                    Some((object, name))
                }
                _ => None,
            }
        }
        _ => None,
    }
}
