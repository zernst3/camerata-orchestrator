//! Methods in the older way of JavaScript: `Session.prototype.create = function () { ... }`.

use std::collections::HashMap;

use super::Code;
use crate::client_server::syntax::module::{is_function, Binding};
use crate::client_server::syntax::{plain_key, At, FileId, Value};

/// The methods by the file and the name of what makes the object, and by their own name. `None`
/// for one that is set twice.
pub(super) type Methods = HashMap<(FileId, String), HashMap<String, Option<At>>>;

impl<'s> Code<'_, 's> {
    /// The function that a call runs, also when it is a method that stands on a prototype.
    pub(in crate::message_ends) fn callee(&self, call: At) -> Option<At> {
        let known = self.program.callee(call);
        known.or_else(|| self.on_a_prototype(call))
    }

    fn on_a_prototype(&self, call: At) -> Option<At> {
        let (object, method) = self.method(call)?;
        let Value::Code(made) = self.program.value(object) else {
            return None;
        };
        let module = self.program.module(made.file)?;
        let of = module.tree.child(made.node, "constructor")?;
        let maker = At { node: of, ..made };
        let Value::Code(function) = self.program.value(maker) else {
            return None;
        };
        let (file, name) = (function.file, self.name_of_function(function)?);
        let methods = self.methods.get_or_init(|| self.methods_on_prototypes());
        *methods.get(&(file, name))?.get(method)?
    }

    /// `function Session() {}`, `const Session = function () {}`
    fn name_of_function(&self, function: At) -> Option<String> {
        let tree = &self.program.module(function.file)?.tree;
        is_function(tree.kind(function.node)).then_some(())?;
        let own = tree.child(function.node, "name");
        let name = own.or_else(|| tree.child(tree.parent(function.node), "name"))?;
        Some(tree.text(name).to_string())
    }

    fn methods_on_prototypes(&self) -> Methods {
        let mut found = Methods::new();
        for (file, module) in self.program.files() {
            let tree = &module.tree;
            let (from, to) = tree.span(tree.root());
            if !tree.between(from, to).contains(".prototype") {
                continue;
            }
            // `Session` of `Session.prototype`, also when a name holds it.
            let maker = |node| {
                let node = match tree.kind(node) {
                    "identifier" => match module.binding(tree.text(node), node) {
                        Some(Binding::Value(value)) => *value,
                        _ => return None,
                    },
                    _ => node,
                };
                let is_it = tree.is(node, "member_expression")
                    && tree.child(node, "property").map(|p| tree.text(p)) == Some("prototype");
                let of = tree.child(node, "object").filter(|_| is_it)?;
                tree.is(of, "identifier").then(|| tree.text(of).to_string())
            };
            let mut add = |of: String, name: &str, value| {
                let value = At { file, node: value };
                let function = match self.program.value(value) {
                    Value::Code(at) if is_function(self.program.kind(at)) => Some(at),
                    _ => None,
                };
                let of = found.entry((file, of)).or_default();
                let known = of.entry(name.to_string());
                known
                    .and_modify(|method| *method = None)
                    .or_insert(function);
            };
            for node in tree.subtree(tree.root()) {
                if !tree.is(node, "assignment_expression") {
                    continue;
                }
                let sides = tree.child(node, "left").zip(tree.child(node, "right"));
                let Some((left, right)) = sides.filter(|(l, _)| tree.is(*l, "member_expression"))
                else {
                    continue;
                };
                if let Some(of) = tree.child(left, "object").and_then(maker) {
                    let name = tree.child(left, "property").map_or("", |p| tree.text(p));
                    add(of, name, right);
                } else if let Some(of) = maker(left).filter(|_| tree.is(right, "object")) {
                    // `Session.prototype = { create() {} }`
                    for entry in tree.children(right) {
                        let key = tree
                            .child(entry, "key")
                            .or_else(|| tree.child(entry, "name"));
                        let value = tree.child(entry, "value").unwrap_or(entry);
                        if let Some(key) = key {
                            add(of.clone(), plain_key(tree.text(key)), value);
                        }
                    }
                }
            }
        }
        found
    }
}
