//! Functions that give back what they get, or a copy of it: `without_empty(args)`.
//!
//! Many tools and other code may use one, so what a call gives comes from what that call hands in.

use super::super::dicts::{bare, dict, members, outside};
use super::super::passed::given;
use super::{copies, Role, Roles};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::At;
use crate::extract::python_program::{Bound, Name, PythonProgram, Star, Value};
use crate::tool_ends::added::{Added, ANY};
use crate::tool_ends::order::{one_runs_always, runs_always, Before};

/// Steps from what a function gives back to its parameter.
pub(in crate::tool_ends::python) const MAX_HELPER_STEPS: usize = 12;

/// Which parameter a function gives back, with the keys it sets in it.
pub(in crate::tool_ends::python) type Given = Option<(usize, Added<String>)>;

impl<'s> Roles<'_, 's> {
    /// What a call of `to` gives when that function hands on one of its parameters. The outer
    /// `None`: it is no such function.
    pub(super) fn handed_on(&self, call: At, to: At) -> Option<Option<Role>> {
        let (index, keys) = self.gives_back(to, MAX_HELPER_STEPS)?;
        let given = given(self.program, call, to);
        let (_, argument) = given.into_iter().find(|(own, _)| *own == index)?;
        Some(match self.of(argument) {
            Some(Role::Args(mut added)) => {
                added.put(&keys);
                Some(Role::Args(added))
            }
            // A part of the arguments stays no more than that.
            Some(Role::Field(..)) => None,
            role => role,
        })
    }

    /// Whether what `to` gives back at `returned` has to do with the tool call here. One that only
    /// checks a parameter, `return Row.model_validate(row)`, checks for other code as well.
    pub(super) fn checks_what_it_gets(&self, call: At, to: At, returned: At) -> bool {
        let program = self.program;
        let checked = || {
            let Value::Code(check) = program.value(returned) else {
                return None;
            };
            let callee = program.child(check, "function")?;
            let first = *program.arguments(check).first()?;
            let method = program.child(callee, "attribute");
            let is_check = method.is_some_and(|method| {
                matches!(
                    program.source(method),
                    "model_validate" | "model_validate_json" | "parse_obj" | "parse_raw"
                )
            });
            let first = At {
                node: first.value,
                ..check
            };
            // `Row(**row)`.
            (is_check || first_is_spread(program, check)).then(|| self.parameter_at(first, to))?
        };
        let Some((index, _)) = checked() else {
            return true;
        };
        let mut given = given(program, call, to).into_iter();
        let given = given.find(|(own, _)| *own == index);
        given.is_none_or(|(_, argument)| self.of(argument).is_some())
    }

    fn gives_back(&self, function: At, left: usize) -> Given {
        if let Some(known) = self.helpers.borrow().get(&function) {
            return known.clone();
        }
        let left = left.checked_sub(1)?;
        // One that calls itself is not told by going round once more.
        self.helpers.borrow_mut().insert(function, None);
        let returns = self.held.returns(self.program, function);
        let is_nothing = |at: &&At| self.program.source(**at) == "None";
        let returns = returns.iter().filter(|at| !is_nothing(at));
        let found = one_parameter(returns.map(|at| self.parameter_in(*at, function, None, left)));
        self.helpers.borrow_mut().insert(function, found.clone());
        found
    }

    /// The parameter of `function` that stands at `at`, by itself or as a copy.
    pub(in crate::tool_ends::python) fn parameter_at(&self, at: At, function: At) -> Given {
        self.parameter_in(at, function, None, MAX_HELPER_STEPS)
    }

    /// `own`: the name of the parameter, while a new value of it is looked at.
    fn parameter_in(&self, at: At, function: At, own: Option<Name<'s>>, left: usize) -> Given {
        let left = left.checked_sub(1)?;
        let at = bare(self.program, at);
        let tree = self.program.tree(at.file)?;
        let here = |node| At { node, ..at };
        let child = |field| tree.child(at.node, field).map(here);
        let inner = |at: At| self.parameter_in(at, function, own, left);
        match tree.kind(at.node) {
            "identifier" => self.name_of_parameter(at, function, own, left),
            "dictionary" => self.spread_of_parameter(at, function, own, left),
            "dictionary_comprehension" => copied(copies::comprehended(self.program, at)?, inner),
            // `source or {}`.
            "boolean_operator" => {
                let right = self.program.source(child("right")?);
                matches!(right, "{}" | "dict()").then(|| inner(child("left")?))?
            }
            "conditional_expression" => {
                let mut parts = tree.children(at.node);
                let sides = [parts.next()?, parts.nth(1)?];
                one_parameter(sides.into_iter().map(|side| inner(here(side))))
            }
            "call" => {
                let arguments = self.program.arguments(at);
                let first = arguments.first().filter(|a| a.name.is_none());
                let first = first.map(|a| here(a.value));
                let callee = tree.child(at.node, "function")?;
                let method = tree.child(callee, "attribute").map(|name| tree.text(name));
                if method == Some("copy") && arguments.is_empty() {
                    return inner(here(tree.child(callee, "object")?));
                }
                match outside(self.program, at).as_deref() {
                    Some("copy.copy" | "copy.deepcopy") => return inner(first?),
                    Some("builtins.dict") => {
                        let (index, mut keys) = inner(first?)?;
                        for more in &arguments[1..] {
                            keys.set(more.name.unwrap_or(ANY).to_string(), true);
                        }
                        return Some((index, keys));
                    }
                    Some(_) => return None,
                    None => {}
                }
                let to = self.callee(at)?;
                let (index, more) = self.gives_back(to, left)?;
                let given = given(self.program, at, to);
                let (_, argument) = given.into_iter().find(|(own, _)| *own == index)?;
                let (index, mut keys) = inner(argument)?;
                keys.put(&more);
                Some((index, keys))
            }
            _ => None,
        }
    }

    fn name_of_parameter(&self, at: At, function: At, own: Option<Name<'s>>, left: usize) -> Given {
        let name = self.program.name_at(at)?;
        if name.0 != function.node || at.file != function.file {
            return None;
        }
        let here = |node| At { node, ..at };
        let mut found: Given = None;
        let mut is_filled = false;
        for bound in self.program.bound(at.file, name) {
            let one = match bound {
                Bound::Param {
                    function: of,
                    index,
                } if *of == function.node => Some((*index, Added::default())),
                // `source = dict(source)`: what it was before.
                Bound::Value(_) if own == Some(name) => continue,
                Bound::Value(value) => {
                    let copy = copies::filled(self.program, name, here(*value));
                    is_filled = copy.is_some();
                    match copy {
                        Some(copy) => {
                            copied(copy, |at| self.parameter_in(at, function, None, left))
                        }
                        None => self.parameter_in(here(*value), function, Some(name), left),
                    }
                }
                _ => None,
            };
            found = one_parameter(found.map(Some).into_iter().chain([one]));
            found.as_ref()?;
        }
        let (index, mut keys) = found?;
        if own == Some(name) {
            return Some((index, keys));
        }
        let tree = self.program.tree(at.file)?;
        let places = self.program.places(at.file, name).map(here);
        let places = places.filter(|place| {
            !(is_filled && copies::written(self.program, *place).is_some_and(|copy| copy.is_same))
        });
        let writes = places.map(|place| self.set_at(tree, place, left));
        let writes: Vec<_> = writes.filter(|write| !write.keys.is_empty()).collect();
        for write in &writes {
            let when = match runs_always(tree, write.node, function.node) {
                true => Before::Always,
                false => Before::Maybe,
            };
            keys.write(when, &write.keys);
        }
        let writes: Vec<(NodeId, _)> = writes.iter().map(|w| (w.node, &w.keys)).collect();
        keys.settle_by(&writes, |nodes| one_runs_always(tree, nodes, function.node));
        Some((index, keys))
    }

    /// `{**source, "limit": 10}`.
    fn spread_of_parameter(
        &self,
        at: At,
        function: At,
        own: Option<Name<'s>>,
        left: usize,
    ) -> Given {
        let tree = self.program.tree(at.file)?;
        let here = |node| At { node, ..at };
        let mut found: Given = None;
        let mut hides = false;
        for part in tree.children(at.node) {
            if tree.is(part, "pair") {
                let key = tree.child(part, "key").map(here);
                hides |= key.is_none_or(|key| self.program.text(key).is_none());
            }
            let from = tree.children(part).next().map(here);
            let Some(from) = from.filter(|_| tree.is(part, "dictionary_splat")) else {
                continue;
            };
            match self.parameter_in(from, function, own, left) {
                Some(one) if found.is_none() => found = Some(one),
                Some(_) => return None,
                None => {
                    let shown = dict(self.program, from);
                    hides |= shown.is_none_or(|from| !members(self.program, from).whole);
                }
            }
        }
        let (index, mut keys) = found?;
        keys.set_all(
            members(self.program, at)
                .list
                .into_iter()
                .map(|(key, _)| key),
        );
        if hides {
            keys.set(ANY.to_string(), false);
        }
        Some((index, keys))
    }
}

fn copied(copy: copies::Copy, inner: impl Fn(At) -> Given) -> Given {
    let (index, mut keys) = inner(copy.from)?;
    if !copy.is_same {
        keys.set(ANY.to_string(), false);
    }
    Some((index, keys))
}

/// The parameter that all of them are, with the keys of each.
fn one_parameter(all: impl Iterator<Item = Given>) -> Given {
    let mut found: Given = None;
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

/// Whether a call gets `**fields` first.
fn first_is_spread(program: &PythonProgram<'_>, call: At) -> bool {
    let arguments = program.arguments(call);
    arguments
        .first()
        .is_some_and(|first| first.star == Star::Two)
}
