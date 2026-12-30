//! What a place takes out of a message that only the app's own functions bring there:
//! `switch (message.type)`, or `(name, data) => { if (name === "PAID") ... }`.

use super::taken::{parameters, From, Look};
use super::{Path, Taken};
use crate::client_server::syntax::module::{Binding, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::At;
use crate::message_ends::code::Code;

/// Stands for the name when it is no part of the message. No field is called like this.
const BESIDE: &str = "\0name";

pub(in crate::message_ends) struct Switched<'c, 'p, 's> {
    look: Look<'c, 'p, 's>,
    key: String,
}

impl<'c, 'p, 's> Switched<'c, 'p, 's> {
    /// `what` is compared with the names. `None` when the code doesn't show the message.
    pub(in crate::message_ends) fn on(code: &'c Code<'p, 's>, what: At) -> Option<Self> {
        let module = code.program.module(what.file)?;
        let mut look = Look::new(code);
        let key = follow(&mut look, module, what)?;
        Some(Switched { look, key })
    }

    /// The field with the name, or `None` when the name stands beside the message.
    pub(in crate::message_ends) fn key(&self) -> Option<&str> {
        (self.key != BESIDE).then_some(&self.key)
    }

    pub(in crate::message_ends) fn taken(&self, name: &str) -> Taken {
        self.look.taken_of(&self.key, name)
    }
}

fn follow<'s>(look: &mut Look<'_, '_, 's>, module: &Module<'s>, what: At) -> Option<String> {
    let tree = &module.tree;
    let node = module.bare(what.node);
    let whole = From {
        path: Path::of(0),
        ..From::default()
    };
    // `message.type`
    if let Some(object) = tree.child(node, "object") {
        let object = module.bare(object);
        let key = tree.child(node, "property")?;
        tree.is(object, "identifier").then_some(())?;
        let name = module.key_of(tree.text(object), object)?;
        look.name(what.file, name, &whole);
        return Some(tree.text(key).to_string());
    }
    tree.is(node, "identifier").then_some(())?;
    match module.binding(tree.text(node), node)? {
        Binding::Param(param) => {
            let function = At {
                node: param.function,
                ..what
            };
            let all: Vec<NodeId> = parameters(module, param.function);
            match param.path.as_slice() {
                // `(name, data) => ...`
                [] => {
                    let data = *all.get(param.index + 1)?;
                    let name = module.key_of(tree.text(node), node)?;
                    let beside = From {
                        path: Path {
                            value: 0,
                            fields: vec![BESIDE.to_string()],
                        },
                        ..From::default()
                    };
                    look.name(what.file, name, &beside);
                    look.parameter(function, data, &whole);
                    Some(BESIDE.to_string())
                }
                // `({ type, id }) => ...`
                [key] => {
                    look.parameter(function, *all.get(param.index)?, &whole);
                    Some((*key).to_string())
                }
                _ => None,
            }
        }
        // `const { type, id } = message`
        Binding::Taken { from, path } => {
            let from = module.bare(*from);
            let [key] = path.as_slice() else {
                return None;
            };
            tree.is(from, "identifier").then_some(())?;
            let name = module.key_of(tree.text(from), from)?;
            look.name(what.file, name, &whole);
            Some((*key).to_string())
        }
        // `const type = message.type`
        Binding::Value(value) if *value != node => {
            let value = module.bare(*value);
            tree.child(value, "object")?;
            follow(
                look,
                module,
                At {
                    node: value,
                    ..what
                },
            )
        }
        _ => None,
    }
}
