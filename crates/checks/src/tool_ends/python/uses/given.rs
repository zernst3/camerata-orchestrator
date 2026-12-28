//! What becomes of a tool call, its name or its arguments as the argument of a call.

use super::super::dicts::{is_dict, is_log, members, outside};
use super::quiet::is_raised;
use super::{Fate, Uses};
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::At;
use crate::extract::python_program::{Star, Value};
use crate::tool_ends::reasons::{What, KEYS_READ, LOADED};
use Fate::{Loose, Understood};

impl<'s> Uses<'_, '_, '_, 's> {
    /// The value is an argument. What goes on with it after the call, or the end.
    pub(super) fn passed(
        &self,
        tree: &Syntax<'s>,
        value: At,
        what: What,
        held: bool,
        left: usize,
    ) -> Result<(NodeId, What), Fate> {
        let program = self.program();
        let call = call_around(tree, value);
        let of_name = matches!(what, What::Name | What::OfName);
        let made = if of_name { What::OfName } else { what };
        let arguments = program.arguments(call);
        let index = arguments.iter().position(|a| a.value == value.node);
        let name = outside(program, call).unwrap_or_default();
        let has_role = !held && self.flow.roles.of(call).is_some();
        match name.as_str() {
            "builtins.str" | "builtins.repr" | "builtins.format" | "json.dumps"
            | "urllib.parse.quote" => return Ok((call.node, made)),
            "builtins.int" | "builtins.float" | "builtins.min" | "builtins.max"
            | "builtins.sum" | "builtins.abs" | "builtins.round"
                if what == What::Field =>
            {
                return Ok((call.node, what));
            }
            "builtins.len"
            | "builtins.bool"
            | "builtins.isinstance"
            | "builtins.hasattr"
            | "builtins.type"
            | "builtins.id"
            | "builtins.callable" => return Err(Understood),
            "builtins.getattr" | "builtins.globals" if of_name && index != Some(0) => {
                return Err(Loose(LOADED.to_string()));
            }
            "builtins.getattr" if !has_role => return Err(Loose(KEYS_READ.to_string())),
            "importlib.import_module" | "builtins.__import__" => {
                return Err(Loose(LOADED.to_string()));
            }
            "builtins.sorted" | "builtins.set" | "builtins.list" | "builtins.tuple"
            | "builtins.enumerate" | "builtins.map" | "builtins.any" | "builtins.all"
            | "builtins.next" | "builtins.filter"
                if !has_role =>
            {
                return match what {
                    What::Whole if !held => Err(Loose(KEYS_READ.to_string())),
                    What::Calls => Err(Understood),
                    _ => Ok((call.node, what)),
                };
            }
            _ => {}
        }
        // `"... {}".format(name)` and `", ".join([name])`.
        let on = program
            .child(call, "function")
            .and_then(|c| program.child(c, "object"));
        let is_text = on.is_some_and(
            |on| matches!(program.value(on), Value::Code(c) if program.kind(c) == "string"),
        );
        if is_text {
            return Ok((call.node, made));
        }
        // One of the types of the SDKs is a dict with names for its keys.
        if is_dict(program, call) && !has_role {
            return if self.is_message(&members(program, call)) {
                Err(Understood)
            } else {
                Err(Loose(what.goes_to(&name)))
            };
        }
        Err(match self.argument(tree, value, what, held) {
            Loose(_) if what == What::OfName && !held => self.text_into(call, value, left),
            fate => fate,
        })
    }

    /// A text made from the name goes into a function of the repository.
    pub(super) fn text_into(&self, call: At, value: At, left: usize) -> Fate {
        let program = self.program();
        let into = program.callee(call).and_then(|function| {
            let given = program.given(call, function);
            let (index, _) = given.into_iter().find(|(_, at)| *at == value)?;
            let name = program.parameters(function).get(index)?.name;
            Some((program.tree(function.file)?, function, name))
        });
        match into {
            Some((tree, function, name)) => {
                let key = (function.node, name);
                self.everywhere(tree, function.file, key, What::OfName, false, left)
            }
            None => {
                let callee = program.child(call, "function");
                Loose(What::OfName.goes_to(callee.map_or("", |c| program.source(c))))
            }
        }
    }

    /// `value` is the value of an argument, or the `*list` or `**dict` around it.
    pub(super) fn argument(&self, tree: &Syntax<'s>, value: At, what: What, held: bool) -> Fate {
        let program = self.program();
        let call = call_around(tree, value);
        let callee = program.child(call, "function");
        let text = callee.map_or("", |c| program.source(c));
        let star = match tree.kind(value.node) {
            "list_splat" => Star::One,
            "dictionary_splat" => Star::Two,
            _ => Star::None,
        };
        if is_log(text) || is_raised(tree, call.node) {
            return Understood;
        }
        if !held && self.flow.roles.of(call).is_some() {
            return Understood;
        }
        if self.known.table_calls.contains(&call) && star != Star::One {
            return if held {
                Loose(what.goes_to(text))
            } else {
                Understood
            };
        }
        let method = callee
            .and_then(|c| program.child(c, "attribute"))
            .map(|m| program.source(m));
        let is_first = program.arguments(call).first().map(|a| a.value) == Some(value.node);
        if method == Some("get") && what == What::Name && is_first && !held {
            return self.index(tree, call, what);
        }
        if let Some(function) = program.callee(call).filter(|_| star != Star::One) {
            return self.into(call, function, value, star, what, held);
        }
        if matches!(what, What::Name | What::OfName) && self.adds_to_a_list(call) {
            return Understood;
        }
        let key = callee.and_then(|c| program.child(c, "subscript"));
        let key = key.and_then(|k| program.text(k));
        let is_own = [method, key.as_deref()]
            .into_iter()
            .flatten()
            .any(|key| self.known.own_keys.contains(key));
        if is_own && what == What::Whole {
            return Fate::OwnCode(what.goes_to(text));
        }
        Loose(what.goes_to(text))
    }

    /// It goes into a function of the repository, whose own uses of it are looked at there.
    pub(super) fn into(
        &self,
        call: At,
        function: At,
        value: At,
        star: Star,
        what: What,
        held: bool,
    ) -> Fate {
        let program = self.program();
        let name = program
            .child(function, "name")
            .map_or("a function", |n| program.source(n));
        if held || what == What::OfName {
            return Loose(what.goes_to(name));
        }
        if star == Star::Two {
            // Its parameters are the fields.
            return Understood;
        }
        let given = program.given(call, function);
        let parameters = program.parameters(function);
        let Some((index, _)) = given.into_iter().find(|(_, at)| *at == value) else {
            let takes_more = parameters.iter().any(|p| p.star != Star::None);
            return if takes_more {
                Loose(what.goes_to(name))
            } else {
                Understood
            };
        };
        let Some(parameter) = parameters.get(index) else {
            return Loose(what.goes_to(name));
        };
        // Where it arrives it has a role, or nothing is known about what is done with it.
        let mut places = program
            .places(function.file, (function.node, parameter.name))
            .filter(|node| *node != parameter.node)
            .map(|node| At { node, ..function })
            .peekable();
        let is_understood =
            places.peek().is_none() || places.any(|at| self.flow.roles.of(at).is_some());
        if is_understood {
            Understood
        } else {
            Loose(what.goes_to(name))
        }
    }
}

/// The call that `value` is an argument of.
fn call_around(tree: &Syntax<'_>, value: At) -> At {
    let mut node = tree.parent(value.node);
    while !tree.is(node, "call") && node != tree.root() {
        node = tree.parent(node);
    }
    At { node, ..value }
}
