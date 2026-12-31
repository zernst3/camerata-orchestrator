//! What becomes of a tool call, its name or its arguments as the argument of a call.

use super::super::dispatch::called;
use super::super::libraries::{callee_of, library_of, MAX_INNER};
use super::super::mended::asks_for_none;
use super::super::needs::{is_hash, is_log};
use super::super::roles::{copies, parameter_name, Role};
use super::quiet::is_thrown;
use super::{Fate, Uses, MAX_STEPS};
use crate::client_server::syntax::module::{Binding, Module};
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::{At, Value};
use crate::tool_ends::reasons::{is_callback, What, KEYS_READ, LOADED, LOOKED_UP};
use crate::tool_ends::watching::{asks_leave, does, Does};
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
        let role = self.flow.roles.of(argument);
        let is_a_call = matches!(
            role,
            Some(Role::Call | Role::Calls | Role::Asked | Role::Message)
        );
        match path.as_slice() {
            // `const print = JSON.stringify(request.params)`: a text of the whole call.
            ["JSON", "stringify"] | ["String"] if !held && is_a_call => Ok((call, What::Said)),
            // The same value in another form.
            ["JSON", "stringify"]
            | ["String" | "encodeURIComponent" | "structuredClone"]
            | ["Promise", "resolve" | "all"] => {
                Ok((call, if of_name { What::OfName } else { what }))
            }
            // How many there are, or whether any is set.
            ["Object", of @ ("keys" | "values" | "entries")]
                if what == What::Whole && is_counted(tree, call, *of == "values") =>
            {
                Err(Understood)
            }
            // `Object.fromEntries(Object.entries(args))`: a copy, which is followed.
            ["Object", "entries" | "keys"]
                if !held
                    && self.is_copied(
                        module,
                        At {
                            node: call,
                            ..argument
                        },
                    ) =>
            {
                Err(Understood)
            }
            // The same names with other values, or a text of all of them. Where that goes counts.
            ["Object", "entries"] if what == What::Whole && !held && is_made_anew(tree, call) => {
                Ok((call, What::Said))
            }
            // A list of some values, without their names: what is hidden in a log.
            ["Object", "entries"] if what == What::Whole && !held => {
                match values_alone(tree, call) {
                    Some(list) => Ok((list, What::Said)),
                    None => Err(self.argument(module, argument, what, held)),
                }
            }
            ["Object", "fromEntries"] if what == What::Said => Ok((call, what)),
            ["Number" | "parseInt" | "parseFloat"] => Ok((call, what)),
            // `/^\s*$/.test(raw)`.
            _ if matches!(what, What::Whole | What::Said)
                && self.is_only_tested(module, call, argument) =>
            {
                Err(Understood)
            }
            ["Boolean"] | ["Array", "isArray"] | ["Number", _] | ["isNaN"] => Err(Understood),
            // `calls.set(id, { print, answer })`: only to know the same call again.
            _ if what == What::Said && callee.is_some_and(|c| is_kept_here(module, c.node)) => {
                Err(Understood)
            }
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
                    Loose(_) | Fate::Outside(_)
                        if matches!(what, What::OfName | What::Said) && !held =>
                    {
                        self.text_into(module, argument, what, left)
                    }
                    fate => fate,
                })
            }
        }
    }

    /// Whether the entries or keys that `call` gives only make a copy, which is followed.
    pub(super) fn is_copied(&self, module: &Module<'s>, call: At) -> bool {
        let tree = &module.tree;
        let is_followed = |node| {
            let role = self.flow.roles.of(At { node, ..call });
            matches!(role, Some(Role::Args(_) | Role::Checked(..)))
        };
        if copies::end_of_chain(module, call.node).is_some_and(is_followed) {
            return true;
        }
        let Some(key) = copies::key_of_pass(module, call.node) else {
            return false;
        };
        let mut uses = module.places_of(key).iter().filter(|place| {
            let up = tree.parent(**place);
            let is_declared = matches!(
                tree.kind(up),
                "array_pattern" | "for_in_statement" | "formal_parameters" | "required_parameter"
            );
            !is_declared
        });
        uses.all(|place| {
            self.is_only_copied(
                module,
                At {
                    node: *place,
                    ..call
                },
                is_followed,
            )
        })
    }

    /// Whether the key of a field at `key` only names the same field in a copy, takes its value,
    /// or is told to somebody.
    fn is_only_copied(
        &self,
        module: &Module<'s>,
        key: At,
        is_followed: impl Fn(NodeId) -> bool,
    ) -> bool {
        let tree = &module.tree;
        let up = tree.parent(key.node);
        match tree.kind(up) {
            "subscript_expression" => {
                let on = tree.child(up, "object");
                on.is_some_and(is_followed)
            }
            // `key === "id"` names a field.
            "template_substitution" => {
                matches!(
                    self.fate(module, key, What::Said, false, MAX_STEPS),
                    Understood
                )
            }
            _ => false,
        }
    }

    /// A pattern that names no field is looked for in the arguments as the model wrote them.
    fn is_only_tested(&self, module: &Module<'s>, call: NodeId, argument: At) -> bool {
        let tree = &module.tree;
        let here = |node| At { node, ..argument };
        let callee = tree.child(call, "function").map(|c| module.bare(c));
        callee.is_some_and(|callee| {
            let method = tree.child(callee, "property").map(|p| tree.text(p));
            let on = tree.child(callee, "object");
            method == Some("test") && on.is_some_and(|on| asks_for_none(self.program(), here(on)))
        })
    }

    /// A text made from the name or the arguments goes into a function of the repository.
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
        let into = self.flow.roles.callee(call).and_then(|function| {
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
        let places = module.places_of(key).iter();
        let places = places.filter(|place| **place != name.node);
        Fate::of_all(places.map(|place| {
            let at = At {
                node: *place,
                ..name
            };
            self.fate(module, at, what, false, left / 2)
        }))
    }

    /// What becomes of an argument. Where any tool may be called, a function out of sight that
    /// gives nothing back is only told of the call.
    pub(super) fn argument(
        &self,
        module: &Module<'s>,
        argument: At,
        what: What,
        held: bool,
    ) -> Fate {
        let fate = self.argument_of(module, argument, what, held);
        let (Loose(reason) | Fate::Outside(reason)) = fate else {
            return fate;
        };
        let tree = &module.tree;
        let call = tree.parent(tree.parent(argument.node));
        let callee = tree.child(call, "function").map(|c| module.bare(c));
        let here = |node| At { node, ..argument };
        // `if (!(await approve(name, args))) continue;`: a person is asked and nothing runs there.
        if callee.is_some_and(|c| asks_leave(tree.text(c))) && only_decides(module, here(call)) {
            return Fate::Told(reason);
        }
        let names = self.flow.names(argument);
        let for_any = names.listed().is_none() && !names.is_rest();
        let (Some(callee), true) = (callee, for_any && what != What::Calls) else {
            return self.goes_out(
                At {
                    node: call,
                    ..argument
                },
                reason,
            );
        };
        let mut up = tree.parent(call);
        while matches!(tree.kind(up), "await_expression" | "unary_expression") {
            up = tree.parent(up);
        }
        // `complete(args)` may put more into them.
        let may_change = what == What::Whole
            && tree.children(tree.parent(argument.node)).next() == Some(argument.node)
            && !matches!(
                tree.kind(argument.node),
                "object" | "array" | "call_expression" | "template_string"
            );
        match (does(tree.text(callee)), tree.is(up, "expression_statement")) {
            (Does::Keeps, true) => Understood,
            (Does::Keeps, false) => Fate::Told(reason),
            (Does::NotSaid, true) if !may_change => Fate::Told(reason),
            _ => self.goes_out(
                At {
                    node: call,
                    ..argument
                },
                reason,
            ),
        }
    }

    /// It goes to code that is not read: a package, or code of the repository that is not found.
    fn goes_out(&self, call: At, reason: String) -> Fate {
        let is_outside = callee_of(self.program(), call).is_some_and(|at| {
            matches!(self.program().value(at), Value::Global(_))
                || library_of(self.program(), at, MAX_INNER).is_some()
        });
        if is_outside {
            Fate::Outside(reason)
        } else {
            Loose(reason)
        }
    }

    fn argument_of(&self, module: &Module<'s>, argument: At, what: What, held: bool) -> Fate {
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
        if is_log(text) || is_hash(text) || is_thrown(module, call.node) {
            return Understood;
        }
        // `later.push(call)`: what runs from that list later is looked at there.
        let puts_aside = |callee| {
            let is_push = |key| matches!(tree.text(key), "push" | "unshift");
            tree.child(callee, "property").is_some_and(is_push)
        };
        let into = callee.filter(|callee| puts_aside(*callee));
        let into = into.and_then(|callee| tree.child(callee, "object"));
        if into.is_some_and(|list| self.flow.roles.of(here(list)) == Some(Role::Calls)) {
            return Understood;
        }
        if text == "import" || text == "require" {
            return Loose(LOADED.to_string());
        }
        // `Object.assign(args, more)` and `Object.hasOwn(args, "note")`.
        if what == What::Whole && text == "Object.hasOwn" && first {
            return Understood;
        }
        // `Object.hasOwn(schemas, name)` with a table that the code shows.
        let asks_a_table = what == What::Name && text == "Object.hasOwn" && !first && !held;
        if asks_a_table && self.flow.decides(call).holds.listed().is_some() {
            return Understood;
        }
        if what == What::Whole && !held && text == "Object.assign" {
            return Understood;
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
        if let Some(function) = self.flow.roles.callee(call).filter(|_| !is_spread) {
            return self.into(
                function,
                tree.children(list).position(|a| a == argument.node),
                what,
                held,
            );
        }
        let choices = self.flow.roles.choices(call);
        if !choices.is_empty() && !is_spread {
            let index = tree.children(list).position(|a| a == argument.node);
            let mut fates = choices
                .iter()
                .map(|function| self.into(*function, index, what, held));
            let unclear = fates.find(|fate| !matches!(fate, Understood));
            return unclear.unwrap_or(Understood);
        }
        if matches!(what, What::Name | What::OfName | What::Said)
            && self.adds_to_a_list(module, call)
        {
            return Understood;
        }
        // `tool.confirm(args)`: looked at with the tool that holds it.
        if what == What::Whole && !held && !self.flow.roles.tools_of(call).is_empty() {
            return Understood;
        }
        let is_own = method.is_some_and(|m| self.known.own_keys.contains(m));
        if is_own && what == What::Whole {
            return Fate::OwnCode(what.goes_to(text));
        }
        let mut up = tree.parent(call.node);
        if tree.is(up, "await_expression") {
            up = tree.parent(up);
        }
        if tree.is(up, "expression_statement") && is_callback(text) {
            return Fate::Told(what.goes_to(text));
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
        if matches!(what, What::OfName | What::Said) {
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

/// Whether the answer of a call is only asked for: in a condition, or under a name that is.
fn only_decides(module: &Module<'_>, call: At) -> bool {
    let tree = &module.tree;
    let mut node = call.node;
    loop {
        let up = tree.parent(node);
        match tree.kind(up) {
            "parenthesized_expression" | "await_expression" | "unary_expression" => node = up,
            // `=== true`, and `needed && approve(..)`.
            "binary_expression" => node = up,
            // `answer.approved`.
            "member_expression" if tree.field(node) == "object" => node = up,
            "variable_declarator" => {
                let name = tree.child(up, "name").filter(|n| tree.is(*n, "identifier"));
                let key = name.and_then(|name| module.key_of(tree.text(name), name));
                let places = key.map_or(&[][..], |key| module.places_of(key));
                let mut read = places.iter().filter(|place| Some(**place) != name);
                return read.all(|place| is_condition(tree, *place));
            }
            _ => return is_condition(tree, node),
        }
    }
}

/// Whether what stands at `node` is all or part of what a branch asks.
fn is_condition(tree: &Syntax<'_>, node: NodeId) -> bool {
    let mut node = node;
    loop {
        let up = tree.parent(node);
        match tree.kind(up) {
            "parenthesized_expression" | "unary_expression" | "binary_expression" => node = up,
            "member_expression" if tree.field(node) == "object" => node = up,
            _ => return tree.field(node) == "condition",
        }
    }
}

/// `Object.entries(args).map(([key, value]) => [key, hidden(value)])`.
fn is_made_anew(tree: &Syntax<'_>, call: NodeId) -> bool {
    let up = tree.parent(call);
    let method = tree.child(up, "property").map(|p| tree.text(p));
    let all = tree.child(tree.parent(up), "arguments");
    let callback = all.and_then(|all| tree.children(all).next());
    let body = callback.and_then(|callback| tree.child(callback, "body"));
    method == Some("map")
        && body.is_some_and(|body| matches!(tree.kind(body), "array" | "template_string"))
}

/// The list in `Object.entries(args).filter(([key]) => ..).map(([, value]) => value)`.
fn values_alone(tree: &Syntax<'_>, call: NodeId) -> Option<NodeId> {
    let next = |node| {
        let up = tree.parent(node);
        let method = tree.child(up, "property").map(|p| tree.text(p))?;
        let call = tree.parent(up);
        let all = tree.child(call, "arguments")?;
        Some((method, tree.children(all).next()?, call))
    };
    let mut node = call;
    while let Some(("filter", _, filtered)) = next(node) {
        node = filtered;
    }
    let (_, callback, list) = next(node).filter(|(method, ..)| *method == "map")?;
    let taken = tree.children(tree.child(callback, "parameters")?).next()?;
    let taken = tree.child(taken, "pattern").unwrap_or(taken);
    // `[, value]`: the name is left out.
    let mut parts = tree.children(taken);
    let only = parts.next().filter(|_| parts.next().is_none())?;
    let is_value = tree.is(taken, "array_pattern")
        && tree
            .text(taken)
            .trim_start_matches('[')
            .trim_start()
            .starts_with(',')
        && tree.child(callback, "body").map(|body| tree.text(body)) == Some(tree.text(only));
    is_value.then_some(list)
}

/// `Object.keys(args).length`, and `Object.values(args).some((v) => v !== undefined)`.
fn is_counted(tree: &Syntax<'_>, call: NodeId, are_values: bool) -> bool {
    let up = tree.parent(call);
    let key = tree.child(up, "property").filter(|key| *key != call);
    key.is_some_and(|key| match tree.text(key) {
        "length" => true,
        "some" | "every" => tree.is(tree.parent(up), "call_expression"),
        // `.filter((key) => args[key] !== undefined)`: the names of those that are set.
        "filter" => !are_values && tree.text(tree.parent(up)).contains("undefined"),
        _ => false,
    })
}

/// Whether `callee` puts a text into a list or a map of this file, where nothing makes anything but
/// a text of one again.
fn is_kept_here(module: &Module<'_>, callee: NodeId) -> bool {
    let tree = &module.tree;
    let (Some(on), Some(method)) = (tree.child(callee, "object"), tree.child(callee, "property"))
    else {
        return false;
    };
    let made = module.key_of(tree.text(on), on);
    let made = made.and_then(|key| match module.binding_at(key) {
        Some(Binding::Value(value)) => Some(module.bare(*value)),
        _ => None,
    });
    let is_own = made.is_some_and(|made| {
        let class = tree
            .child(made, "constructor")
            .map(|class| tree.text(class));
        tree.is(made, "array") || class.is_some_and(|class| matches!(class, "Map" | "Set"))
    });
    is_own
        && matches!(
            tree.text(method),
            "set" | "add" | "push" | "has" | "get" | "includes"
        )
        && !tree.text(tree.root()).contains("JSON.parse")
}
