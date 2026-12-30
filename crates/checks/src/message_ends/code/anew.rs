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

    fn all_set_anew(&self) -> Anew {
        let mut found = Anew::new();
        for (file, module) in self.program.files() {
            let tree = &module.tree;
            for node in tree.subtree(tree.root()) {
                let Some((object, method)) = set_at(module, node) else {
                    continue;
                };
                // `Session.prototype.create = ...` is where it is written.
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
                    Some(_) if !is_prototype => {
                        if let Value::Code(at) = self.program.value(At { file, node: of }) {
                            found.entry(at).or_default().insert(method);
                        }
                    }
                    _ => {}
                }
            }
        }
        found
    }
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
