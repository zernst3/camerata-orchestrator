//! Functions that give back what they get, or a copy of it: `withoutEmpty(args)`.
//!
//! Many tools and other code may use one, so what a call gives comes from what that call hands in.

use super::{copies, parameter_name, Role, Roles, Write};
use crate::client_server::syntax::module::{Binding, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Value};
use crate::tool_ends::added::{Added, ANY};
use crate::tool_ends::ecma::objects::{
    at_times, either, members, object, pattern_of_rest, says_nothing,
};
use crate::tool_ends::order::{one_runs_always, runs_always, Before};

/// Steps from what a function gives back to its parameter.
pub(in crate::tool_ends::ecma) const MAX_HELPER_STEPS: usize = 12;

/// Which parameter a function gives back, with the keys it sets in it.
pub(in crate::tool_ends::ecma) type Given<'s> = Option<(usize, Added<&'s str>)>;

impl<'s> Roles<'_, 's> {
    /// What a call of a function gives that hands on one of its parameters. The outer `None`:
    /// this is no such function.
    pub(super) fn handed_on(
        &self,
        module: &Module<'s>,
        call: At,
        to: At,
    ) -> Option<Option<Role<'s>>> {
        let (index, keys) = self.gives_back(to, MAX_HELPER_STEPS)?;
        let argument = *module.arguments(call.node).get(index)?;
        if module.tree.is(argument, "spread_element") {
            return None;
        }
        Some(
            match self.of(At {
                node: argument,
                ..call
            }) {
                Some(Role::Args(mut added)) => {
                    added.put(&keys);
                    Some(Role::Args(added))
                }
                Some(role) if role.is_sifted() && !keys.is_empty() => Some(Role::Args(keys)),
                // A part of the arguments stays no more than that.
                Some(Role::Field(..)) => None,
                role => role,
            },
        )
    }

    /// `found` in `visible({ found, id })`, for a function that takes its parameter apart and gives
    /// that part back: `({ found, id }) => found`. The outer `None`: this is no such function. The
    /// inner one: this call gives nothing under that name.
    pub(super) fn given_under(
        &self,
        module: &Module<'s>,
        call: At,
        function: At,
        given: At,
    ) -> Option<Option<At>> {
        let Value::Param(file, param) = self.program.value(given) else {
            return None;
        };
        let [key] = param.path.as_slice() else {
            return None;
        };
        if file != function.file || param.function != function.node || param.default.is_some() {
            return None;
        }
        let argument = *module.arguments(call.node).get(param.index)?;
        let argument = At {
            node: argument,
            ..call
        };
        let all = members(self.program, object(self.program, argument)?);
        match all.get(key) {
            Some(own) => Some(Some(own)),
            None => all.whole.then_some(None),
        }
    }

    /// Whether other calls hand a tool call to `function` and this one hands it none:
    /// `shown(row)` beside `shown(args)`.
    pub(super) fn only_others_give(&self, module: &Module<'s>, call: At, function: At) -> bool {
        let mut open = module.arguments(call.node);
        while let Some(node) = open.pop() {
            let tree = &module.tree;
            match self.of(At { node, ..call }) {
                // Single fields of a tool call are not the arguments.
                Some(Role::Field(..) | Role::Name) => {}
                Some(_) => return false,
                // `args.address.id`
                None if matches!(
                    tree.kind(node),
                    "member_expression" | "subscript_expression"
                ) => {}
                None => open.extend(tree.children(node)),
            }
        }
        let Some(module) = self.program.module(function.file) else {
            return false;
        };
        let mut inside = module.tree.subtree(function.node);
        inside.any(|node| {
            let at = At { node, ..function };
            module.tree.kind(node).contains("identifier")
                && matches!(
                    self.program.value(at),
                    Value::Param(file, param)
                        if file == function.file && param.function == function.node
                )
                // `toolCall.arguments` shows by itself what the parameter is.
                && matches!(
                    self.of(at),
                    Some(Role::Args(_) | Role::Checked(..) | Role::Sifted)
                )
        })
    }

    /// Whether what `function` gives back at `given` has to do with the tool call here. One that
    /// only checks a parameter, `(row) => schema.parse(row)`, checks for other code as well.
    pub(super) fn checks_what_it_gets(
        &self,
        module: &Module<'s>,
        call: At,
        function: At,
        given: At,
    ) -> bool {
        let checked = || {
            let Value::Code(check) = self.program.value(given) else {
                return None;
            };
            let from = self.program.module(check.file)?;
            let node = from.bare(check.node);
            let callee = from.tree.child(node, "function")?;
            let method = from.tree.text(from.tree.child(callee, "property")?);
            let first = *from.arguments(node).first()?;
            let first = At {
                node: first,
                ..check
            };
            let is_check = matches!(
                method,
                "parse" | "parseAsync" | "safeParse" | "safeParseAsync"
            );
            is_check.then(|| self.parameter_at(first, function, MAX_HELPER_STEPS))?
        };
        let Some((index, _)) = checked() else {
            return true;
        };
        let arguments = module.arguments(call.node);
        let given = arguments.get(index).map(|node| At {
            node: *node,
            ..call
        });
        given.is_none_or(|at| self.of(at).is_some())
    }

    fn gives_back(&self, function: At, left: usize) -> Given<'s> {
        if let Some(known) = self.helpers.borrow().get(&function) {
            return known.clone();
        }
        let left = left.checked_sub(1)?;
        // One that calls itself is not told by going round once more.
        self.helpers.borrow_mut().insert(function, None);
        let returns = self.program.returns(function).into_iter();
        // `const copy = {}` says nothing where it is made, and is filled later.
        let is_nothing = |at: &At| matches!(self.program.text(*at), "undefined" | "null" | "");
        let returns = returns.filter(|at| !is_nothing(at));
        let found = self.one_parameter(returns.map(|at| self.parameter_at(at, function, left)));
        self.helpers.borrow_mut().insert(function, found.clone());
        found
    }

    /// The parameter that all of them are, with the keys of each.
    fn one_parameter(&self, all: impl Iterator<Item = Given<'s>>) -> Given<'s> {
        let mut found: Given<'s> = None;
        for one in all {
            let (index, keys) = one?;
            found = Some(match found {
                None => (index, keys),
                Some((known, _)) if known != index => return None,
                Some((_, mut all)) => {
                    all.meet(keys);
                    (index, all)
                }
            });
        }
        found
    }

    /// The parameter of `function` that stands at `at`, by itself or as a copy.
    pub(in crate::tool_ends::ecma) fn parameter_at(
        &self,
        at: At,
        function: At,
        left: usize,
    ) -> Given<'s> {
        let left = left.checked_sub(1)?;
        let module = self.program.module(at.file)?;
        let tree = &module.tree;
        let here = |node| At { node, ..at };
        let node = module.bare(at.node);
        match tree.kind(node) {
            "identifier" => self.name_of_parameter(module, here(node), function, left),
            "object" => self.spread_of_parameter(module, here(node), function, left),
            "ternary_expression" => {
                let sides = ["consequence", "alternative"].map(|field| tree.child(node, field));
                let sides = sides.into_iter().flatten().map(here);
                self.one_parameter(sides.map(|side| self.parameter_at(side, function, left)))
            }
            "call_expression" => {
                let first = module.arguments(node).first().copied();
                let copy = first.filter(|_| {
                    let callee = tree.child(node, "function");
                    callee.is_some_and(|callee| tree.text(callee) == "Object.fromEntries")
                });
                if let Some(copy) = copy.and_then(|first| copies::put_together(module, here(first)))
                {
                    let (index, mut keys) = self.parameter_at(copy.from, function, left)?;
                    if !copy.is_same {
                        keys.set(ANY, false);
                    }
                    return Some((index, keys));
                }
                let (index, more) = self.gives_back(self.callee(here(node))?, left)?;
                let argument = *module.arguments(node).get(index)?;
                let (index, mut keys) = self.parameter_at(here(argument), function, left)?;
                keys.put(&more);
                Some((index, keys))
            }
            _ => None,
        }
    }

    fn name_of_parameter(
        &self,
        module: &Module<'s>,
        at: At,
        function: At,
        left: usize,
    ) -> Given<'s> {
        let tree = &module.tree;
        let key = module.key_of(tree.text(at.node), at.node)?;
        let places = module.places_of(key);
        let is_given_again = |place: &NodeId| {
            tree.field(*place) == "left" && tree.kind(tree.parent(*place)).contains("assignment")
        };
        if at.file != function.file || places.iter().any(is_given_again) {
            return None;
        }
        let here = |node| At { node, ..at };
        // The places that copy the fields of the parameter one by one set nothing of their own.
        let mut copied: Vec<NodeId> = Vec::new();
        let rest = places
            .iter()
            .find_map(|place| pattern_of_rest(module, *place));
        if let Some(pattern) = rest {
            return self.rest_of_parameter(module, here(pattern), function, left);
        }
        let (index, mut keys) = match module.binding_at(key)? {
            Binding::Param(param) if param.function == function.node && param.path.is_empty() => {
                (param.index, Added::default())
            }
            Binding::Value(value) => {
                let copies = places.iter().filter_map(|place| {
                    let copy = copies::written(module, here(*place))?;
                    let (index, _) = self.parameter_at(copy.from, function, left)?;
                    Some((*place, index, copy.is_same))
                });
                let copies: Vec<(NodeId, usize, bool)> = copies.collect();
                match copies.first() {
                    Some((_, index, _)) if tree.is(module.bare(*value), "object") => {
                        let mut keys = Added::default();
                        for key in self.keys(here(module.bare(*value))) {
                            keys.set(key, false);
                        }
                        for (place, own, is_same) in &copies {
                            if own != index {
                                return None;
                            }
                            if *is_same {
                                copied.push(*place);
                            }
                        }
                        (*index, keys)
                    }
                    _ => self.parameter_at(here(*value), function, left)?,
                }
            }
            _ => return None,
        };
        let writes = places.iter().filter(|place| !copied.contains(place));
        let writes = writes.map(|place| Write {
            node: tree.parent(tree.parent(*place)),
            keys: self.set_at(at.file, module, *place, left),
        });
        let writes: Vec<Write<'s>> = writes.filter(|write| !write.keys.is_empty()).collect();
        for write in &writes {
            let when = match runs_always(tree, write.node, function.node) {
                true => Before::Always,
                false => Before::Maybe,
            };
            keys.write(when, &write.keys);
        }
        let writes: Vec<_> = writes.iter().map(|w| (w.node, &w.keys)).collect();
        keys.settle_by(&writes, |nodes| one_runs_always(tree, nodes, function.node));
        Some((index, keys))
    }

    /// The parameter in `const { id, ...rest } = parameter` and `({ id, ...rest }) => ..`.
    fn rest_of_parameter(
        &self,
        module: &Module<'s>,
        pattern: At,
        function: At,
        left: usize,
    ) -> Given<'s> {
        let tree = &module.tree;
        let up = tree.parent(pattern.node);
        if tree.is(up, "variable_declarator") {
            let node = tree.child(up, "value")?;
            return self.parameter_at(At { node, ..pattern }, function, left);
        }
        let index = (0..MAX_HELPER_STEPS).find(|index| {
            let own = parameter_name(module, function.node, *index);
            own.is_some_and(|(_, own)| own == pattern.node)
        })?;
        Some((index, Added::default()))
    }

    /// `{ ...parameter, limit: 10 }`.
    fn spread_of_parameter(
        &self,
        module: &Module<'s>,
        at: At,
        function: At,
        left: usize,
    ) -> Given<'s> {
        let tree = &module.tree;
        let here = |node| At { node, ..at };
        let mut found: Given<'s> = None;
        let mut hides = false;
        for part in tree.children(at.node) {
            if tree.is(part, "pair") {
                let key = tree.child(part, "key");
                hides |= key.is_some_and(|key| tree.is(key, "computed_property_name"));
            }
            let from = tree.children(part).next().map(here);
            let Some(from) = from.filter(|_| tree.is(part, "spread_element")) else {
                continue;
            };
            match self.parameter_at(from, function, left) {
                Some(own) if found.is_none() => found = Some(own),
                Some(_) => return None,
                None => {
                    let is_shown = either(self.program, from).is_some()
                        || object(self.program, from)
                            .is_some_and(|object| members(self.program, object).whole)
                        || matches!(self.program.value(from), Value::Code(_))
                            && says_nothing(self.program, from);
                    hides |= !is_shown;
                }
            }
        }
        let (index, mut keys) = found?;
        keys.set_all(self.keys(at));
        for (key, _) in at_times(self.program, at) {
            keys.set(key, false);
        }
        if hides {
            keys.set(ANY, false);
        }
        Some((index, keys))
    }
}
