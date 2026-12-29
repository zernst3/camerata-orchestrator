//! What becomes of a tool call, its name or its arguments as the argument of a call.

use super::super::dispatch::called;
use super::super::needs::is_log;
use super::super::objects::{members, object};
use super::super::roles::parameter_name;
use super::quiet::is_thrown;
use super::{Fate, Uses};
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Value};
use crate::tool_ends::reasons::{What, KEYS_ADDED, KEYS_READ, LOADED, LOOKED_UP};
use Fate::{Loose, Understood};

impl<'s> Uses<'_, '_, '_, 's> {
    /// The value is an argument. What goes on with it after the call, or the end.
    pub(super) fn passed(
        &self,
        module: &Module<'s>,
        argument: At,
        what: What,
        held: bool,
        left: usize,
    ) -> Result<(NodeId, What), Fate> {
        let tree = &module.tree;
        let call = tree.parent(tree.parent(argument.node));
        let callee = tree
            .child(call, "function")
            .map(|node| At { node, ..argument });
        let path = match callee.map(|c| self.program().value(c)) {
            Some(Value::Global(path)) => path,
            _ => Vec::new(),
        };
        let of_name = matches!(what, What::Name | What::OfName);
        match path.as_slice() {
            // The same value in another form.
            ["JSON", "stringify"]
            | ["String" | "encodeURIComponent" | "structuredClone"]
            | ["Promise", "resolve" | "all"] => {
                Ok((call, if of_name { What::OfName } else { what }))
            }
            ["Number" | "parseInt" | "parseFloat"] => Ok((call, what)),
            ["Boolean"] | ["Array", "isArray"] | ["Number", _] | ["isNaN"] => Err(Understood),
            _ => {
                let text = callee.map_or("", |c| tree.text(module.bare(c.node)));
                let asks = [".includes", ".has", ".indexOf"]
                    .iter()
                    .any(|m| text.ends_with(m));
                if of_name && asks {
                    let decides = self.flow.decides(At {
                        node: call,
                        ..argument
                    });
                    if decides.holds.listed().is_some() {
                        return Err(Understood);
                    }
                    return Ok((call, What::OfName));
                }
                Err(match self.argument(module, argument, what, held) {
                    Loose(_) if what == What::OfName && !held => {
                        self.text_into(module, argument, what, left)
                    }
                    fate => fate,
                })
            }
        }
    }

    /// A text made from the name goes into a function of the repository.
    pub(super) fn text_into(
        &self,
        module: &Module<'s>,
        argument: At,
        what: What,
        left: usize,
    ) -> Fate {
        let tree = &module.tree;
        let list = tree.parent(argument.node);
        let call = At {
            node: tree.parent(list),
            ..argument
        };
        let index = tree.children(list).position(|a| a == argument.node);
        let into = self.program().callee(call).and_then(|function| {
            let module = self.program().module(function.file)?;
            let (_, parameter) = parameter_name(module, function.node, index?)?;
            let name = At {
                file: function.file,
                node: parameter,
            };
            module
                .tree
                .is(parameter, "identifier")
                .then_some((module, function, name))
        });
        let Some((module, function, name)) = into else {
            let callee = tree.child(call.node, "function");
            return Loose(what.goes_to(callee.map_or("", |c| tree.text(c))));
        };
        let key = (function.node, module.tree.text(name.node));
        for place in module.places_of(key) {
            if *place == name.node {
                continue;
            }
            let at = At {
                node: *place,
                ..name
            };
            match self.fate(module, at, what, false, left / 2) {
                Understood => {}
                fate => return fate,
            }
        }
        Understood
    }

    /// The arguments put together with these parts: whether the code shows the keys they add.
    pub(super) fn with_keys_of(&self, parts: impl Iterator<Item = At>) -> Fate {
        let is_shown = |part: At| {
            let from = self.program().module(part.file).and_then(|m| {
                let tree = &m.tree;
                match tree.kind(part.node) {
                    "spread_element" => tree.children(part.node).next(),
                    // `{ ...args, [key]: value }`.
                    "pair" => tree
                        .child(part.node, "key")
                        .is_some_and(|k| tree.is(k, "computed_property_name"))
                        .then_some(part.node),
                    "shorthand_property_identifier" | "method_definition" | "comment" => None,
                    _ => Some(part.node),
                }
            });
            from.map(|node| At { node, ..part }).is_none_or(|from| {
                self.flow.roles.of(from).is_some()
                    || object(self.program(), from)
                        .is_some_and(|object| members(self.program(), object).whole)
            })
        };
        let mut parts = parts;
        if parts.all(is_shown) {
            Understood
        } else {
            Loose(KEYS_ADDED.to_string())
        }
    }

    pub(super) fn argument(
        &self,
        module: &Module<'s>,
        argument: At,
        what: What,
        held: bool,
    ) -> Fate {
        let tree = &module.tree;
        let here = |node| At { node, ..argument };
        let list = tree.parent(argument.node);
        let call = here(tree.parent(list));
        let callee = tree
            .child(call.node, "function")
            .or_else(|| tree.child(call.node, "constructor"))
            .map(|c| module.bare(c));
        let text = callee.map_or("", |c| tree.text(c));
        let first = tree.children(list).next() == Some(argument.node);
        if is_log(text) || is_thrown(module, call.node) {
            return Understood;
        }
        if text == "import" || text == "require" {
            return Loose(LOADED.to_string());
        }
        // `Object.assign(args, more)` and `Object.hasOwn(args, "note")`.
        if what == What::Whole && text == "Object.hasOwn" && first {
            return Understood;
        }
        if what == What::Whole && !held && text == "Object.assign" {
            let more = tree.children(list).filter(|n| *n != argument.node);
            return self.with_keys_of(more.map(here));
        }
        if !held && self.flow.roles.of(call).is_some() {
            return Understood;
        }
        let is_spread = tree.is(argument.node, "spread_element");
        if self.known.table_calls.contains(&call) && !is_spread {
            return if held {
                Loose(what.goes_to(text))
            } else {
                Understood
            };
        }
        let method = callee
            .filter(|c| tree.is(*c, "member_expression"))
            .and_then(|c| tree.child(c, "property"))
            .map(|p| tree.text(p));
        if method == Some("get") && what == What::Name && first && !held {
            let is_shown = self.flow.decides(call).holds.listed().is_some();
            return if is_shown || called(module, call).is_none() {
                Understood
            } else {
                Loose(LOOKED_UP.to_string())
            };
        }
        if let Some(function) = self.program().callee(call).filter(|_| !is_spread) {
            return self.into(
                function,
                tree.children(list).position(|a| a == argument.node),
                what,
                held,
            );
        }
        if matches!(what, What::Name | What::OfName) && self.adds_to_a_list(module, call) {
            return Understood;
        }
        let is_own = method.is_some_and(|m| self.known.own_keys.contains(m));
        if is_own && what == What::Whole {
            return Fate::OwnCode(what.goes_to(text));
        }
        Loose(what.goes_to(text))
    }

    /// It goes into a function of the repository, whose own uses of it are looked at there.
    pub(super) fn into(&self, function: At, index: Option<usize>, what: What, held: bool) -> Fate {
        let (Some(module), Some(index)) = (self.program().module(function.file), index) else {
            return Loose(what.is_used());
        };
        let tree = &module.tree;
        let name = tree
            .child(function.node, "name")
            .map_or("a function", |n| tree.text(n));
        let Some((_, parameter)) = parameter_name(module, function.node, index) else {
            let all = tree.text(function.node);
            let takes_more = all.contains("arguments[") || all.contains("...");
            return if takes_more {
                Loose(what.goes_to(name))
            } else {
                Understood
            };
        };
        if what == What::OfName {
            // The caller goes on with it.
            return Loose(what.goes_to(name));
        }
        // Where it arrives it has a role, or nothing is known about what is done with it.
        let place = |node| At { node, ..function };
        let roles = self.flow.roles;
        let arrives = |names: &mut dyn Iterator<Item = NodeId>| {
            let mut is_used = false;
            for declared in names {
                for node in module.places_of((function.node, tree.text(declared))) {
                    let up = tree.parent(*node);
                    let is_member = held && tree.is(up, "member_expression");
                    let node = if is_member { up } else { *node };
                    if node == declared {
                        continue;
                    }
                    if self.flow.roles.of(place(node)).is_some() {
                        return true;
                    }
                    is_used = true;
                }
            }
            !is_used
        };
        let is_understood = match tree.kind(parameter) {
            "object_pattern" => {
                let has_rest = tree.subtree(parameter).any(|n| tree.is(n, "rest_pattern"));
                if has_rest && !(what == What::Whole && roles.shows_rest(module, place(parameter)))
                {
                    return if what == What::Whole {
                        Loose(KEYS_READ.to_string())
                    } else {
                        Loose(what.goes_to(name))
                    };
                }
                let names = tree.subtree(parameter).filter(|n| {
                    matches!(
                        tree.kind(*n),
                        "shorthand_property_identifier_pattern" | "identifier"
                    )
                });
                // A key of the arguments that is taken and never used is no use of them.
                arrives(&mut { names }) || (what == What::Whole && !held)
            }
            "identifier" => {
                let is_taken_apart = || {
                    let mut places = module
                        .places_of((function.node, tree.text(parameter)))
                        .iter();
                    places.all(|p| *p == parameter || tree.is(tree.parent(*p), "member_expression"))
                };
                (!held || is_taken_apart()) && arrives(&mut std::iter::once(parameter))
            }
            _ => false,
        };
        if is_understood {
            Understood
        } else {
            Loose(what.goes_to(name))
        }
    }
}
