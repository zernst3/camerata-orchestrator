//! What has the value in it: a name another file reads, an object, a class and its instances, a
//! promise.

use super::forms::is_static;
use super::{At, Given, Held, Open, Walk, INSTANCE, RESULT};
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::syntax::module::{is_class, is_function, Binding, Module};
use crate::client_server::syntax::readers::Reader;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::Value;

impl<'s> Walk<'_, 's> {
    /// The names other files have for an object that holds the value.
    pub(super) fn holder_names(&mut self, holder: At, held: &Held<'s>) {
        for (file, name) in self.program.names_of(holder) {
            self.open.push(Open::Name(*file, *name, held.clone()));
        }
    }

    /// The name a function or a class is declared with.
    pub(super) fn declared(&mut self, at: At, held: &Held<'s>) {
        let Some(module) = self.program.module(at.file) else {
            return;
        };
        let tree = &module.tree;
        if !tree.kind(at.node).ends_with("_declaration") {
            return;
        }
        let name = tree
            .child(at.node, "name")
            .and_then(|n| module.key_of(tree.text(n), tree.parent(at.node)));
        if let Some(name) = name {
            self.open.push(Open::Name(at.file, name, held.clone()));
        }
    }

    /// Other files read what holds the value.
    pub(super) fn read_elsewhere(&mut self, given: Given<'s>, held: &Held<'s>) {
        let program = self.program;
        for reader in program.readers().of(given, || self.step()) {
            if !self.step() {
                return;
            }
            let with = |key| {
                let mut held = held.clone();
                held.inside.insert(0, key);
                held
            };
            self.open.push(match reader {
                Reader::Name((file, name)) => Open::Name(file, name, held.clone()),
                Reader::Whole((file, name), key) => Open::Name(file, name, with(key)),
                Reader::Call(call, key) => Open::Place(call, with(key)),
            });
        }
    }

    /// The value is behind `key` of the class `member` stands in.
    pub(super) fn member_of_class(
        &mut self,
        module: &Module<'s>,
        member: At,
        key: &'s str,
        mut held: Held<'s>,
    ) {
        if self.reach.everywhere {
            self.open.push(Open::Key(key, held.clone()));
        }
        let Some(class) = self.program.class_of(member) else {
            return self.lost(&held, None);
        };
        held.inside.insert(0, key);
        if is_static(module, member.node) {
            // The class itself holds it, and what extends it.
            self.in_this(class, &held);
            self.holder_names(class, &held);
            self.declared(class, &held);
            return self.open.push(Open::Place(class, held));
        }
        self.open.push(Open::Class(class, held));
    }

    /// Every instance of `class` has the value in it.
    pub(super) fn class(&mut self, class: At, held: &Held<'s>) {
        self.in_this(class, held);
        let mut held = held.clone();
        held.inside.insert(0, INSTANCE);
        self.holder_names(class, &held);
        self.declared(class, &held);
        self.open.push(Open::Place(class, held));
    }

    /// Every `this` and `super` inside `holder`. That of an inner function may be another one: it
    /// is looked at all the same.
    fn in_this(&mut self, holder: At, held: &Held<'s>) {
        let Some(module) = self.program.module(holder.file) else {
            return self.lost(held, None);
        };
        for node in module.owns_in(holder.node) {
            if !self.step() {
                return;
            }
            let at = At {
                file: holder.file,
                node,
            };
            self.open.push(Open::Place(at, held.clone()));
        }
    }

    /// The methods of an object that holds the value reach it through `this`.
    pub(super) fn holder_is(&mut self, object: At, held: &Held<'s>) {
        self.holder_names(object, held);
        self.in_this(object, held);
    }

    /// `owner.key = value`: whoever has the owner has the value.
    pub(super) fn kept_by(
        &mut self,
        module: &Module<'s>,
        owner: At,
        key: &'s str,
        mut held: Held<'s>,
    ) {
        if self.reach.everywhere {
            self.open.push(Open::Key(key, held.clone()));
        }
        let everywhere = self.reach.everywhere;
        held.inside.insert(0, key);
        let tree = &module.tree;
        let mut node = module.bare(owner.node);
        for _ in 0..MAX_FOLLOW {
            match tree.kind(node) {
                "member_expression" => {
                    let (Some(object), Some(key)) =
                        (tree.child(node, "object"), tree.child(node, "property"))
                    else {
                        break;
                    };
                    held.inside.insert(0, tree.text(key));
                    node = module.bare(object);
                }
                "this" => {
                    let at = At { node, ..owner };
                    match self.program.class_of(at) {
                        Some(class) => return self.open.push(Open::Class(class, held)),
                        None => break,
                    }
                }
                "identifier" => {
                    let Some(name) = module.key_of(tree.text(node), node) else {
                        break;
                    };
                    self.open.push(Open::Name(owner.file, name, held.clone()));
                    let made_here = match module.binding_at(name) {
                        Some(Binding::Value(value)) => matches!(
                            tree.kind(module.bare(*value)),
                            "object" | "array" | "new_expression" | "arrow_function"
                        ),
                        Some(Binding::Declared(_)) => true,
                        _ => false,
                    };
                    if made_here {
                        return;
                    }
                    break;
                }
                _ => break,
            }
        }
        // Who else has the owner is not shown. A client is looked for by its key in every file.
        if !everywhere {
            self.lost(&held, None);
        }
    }

    /// Whether the member `key` called at `call` is that of a promise that gives the value.
    pub(super) fn is_promise(&self, call: At, key: &str, held: &Held<'s>) -> bool {
        matches!(key, "then" | "catch" | "finally")
            && held.inside.first() != Some(&RESULT)
            && self.program.callee(call).is_none()
    }

    /// `promise.then(handler)`: the handler gets the value, and what it gives back goes on.
    pub(super) fn settled(
        &mut self,
        module: &Module<'s>,
        call: At,
        method: &str,
        mut held: Held<'s>,
    ) {
        if method != "then" {
            // `catch` and `finally` give on what they are called on.
            return self.open.push(Open::Place(call, held));
        }
        let handler = module.arguments(call.node).first().copied();
        let handler = handler.map(|node| {
            self.program.value(At {
                file: call.file,
                node,
            })
        });
        match handler {
            None | Some(Value::Absent) => self.open.push(Open::Place(call, held)),
            Some(Value::Global(path)) if path.as_slice() == ["undefined"] => {
                self.open.push(Open::Place(call, held));
            }
            Some(Value::Code(at)) if matches!(self.program.kind(at), "null" | "undefined") => {
                self.open.push(Open::Place(call, held));
            }
            Some(Value::Code(function))
                if is_function(self.program.kind(function)) && held.via.len() < MAX_FOLLOW =>
            {
                held.via.push((function, call));
                self.param(function, 0, held);
            }
            _ => self.lost(&held, Some(call)),
        }
    }

    /// `super(value)`: the constructor of the class above gets it.
    pub(super) fn constructor_above(&self, module: &Module<'s>, call: At) -> Option<At> {
        let function = module.tree.child(call.node, "function")?;
        if !module.tree.is(function, "super") {
            return None;
        }
        let class = self.program.class_of(call)?;
        let above = self.program.base_class(class)?;
        self.constructor_of(above)
    }

    pub(super) fn constructor_of(&self, class: At) -> Option<At> {
        match self.program.member_of(Value::Code(class), "constructor") {
            Value::Code(at) if is_function(self.program.kind(at)) => Some(at),
            _ => None,
        }
    }

    /// The class behind a value, when it is one of the repository.
    pub(super) fn class_behind(&self, value: &Value<'s>) -> Option<At> {
        match value {
            Value::Code(at) if is_class(self.program.kind(*at)) => Some(*at),
            _ => None,
        }
    }
}

/// A node with the file it is in.
pub(super) fn in_file(file: At, node: NodeId) -> At {
    At {
        file: file.file,
        node,
    }
}
