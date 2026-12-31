//! Which expressions are a tool call of a model, its name and its arguments.
//!
//! A tool call is known by how the SDKs give it: an item whose `type` the code compares with
//! `tool_use` or `function_call`, one out of `tool_calls`, or one of the SDKs' types. From there
//! the name and the arguments are followed through names and the parameters of the repository's
//! own functions. An expression that is not reached from such a place has no role.

mod carriers;
pub(super) mod copies;
mod helpers;
mod results;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use self::carriers::Carrier;
use self::results::PartOf;
use super::aside::keeps_calls;
use super::dicts::{bare, dict, first_argument, holds_a_value, members, outside};
use super::held::Held;
use super::mended::is_mended;
use super::passed::given;
use super::protocol::Handlers;
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::{At, FileId};
use crate::extract::python_program::{Bound, Name, PythonProgram, Star, Value};
use crate::tool_ends::added::{Added, By, Writes, ANY, OTHERS};
use crate::tool_ends::order::{one_runs_always, runs_always, Before, Reached};
use crate::tool_ends::quick::ByPlace;
use crate::tool_ends::words::{self, is_call_class, is_call_type, is_list, Part};

/// Expressions followed into one another for one question.
const MAX_DEPTH: usize = 40;
/// Functions followed for the keys they add to a dict they are given.
const MAX_ADDING: usize = 3;

/// What an expression is in a tool call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Role {
    /// Several tool calls.
    Calls,
    /// One tool call, or its `function` part.
    Call,
    /// The `params` of a message that asks a server for a tool, with the arguments as an object.
    Asked,
    Name,
    /// The arguments as the text the model wrote.
    Raw,
    /// The arguments, with the keys the code has added or replaced itself.
    Args(Added<String>),
    /// The arguments as an object of this class of the repository, with the keys the code has added
    /// before.
    Checked(At, Added<String>),
    /// One field of the arguments, and who gives it.
    Field(String, By),
}

impl Role {
    pub(super) fn args() -> Self {
        Role::Args(Added::default())
    }

    /// The tool call or its arguments as a whole.
    pub(super) fn is_whole(&self) -> bool {
        matches!(
            self,
            Role::Call | Role::Asked | Role::Raw | Role::Args(_) | Role::Checked(..)
        )
    }

    /// A tool call, by itself or among others.
    pub(super) fn is_a_call(&self) -> bool {
        matches!(self, Role::Calls | Role::Call | Role::Asked)
    }
}

pub(super) struct Roles<'p, 's> {
    program: &'p PythonProgram<'s>,
    known: RefCell<ByPlace<Option<Role>>>,
    /// Names that are no part of a tool call wherever they stand, and what each parameter gets.
    /// Only what was asked for by itself: in the middle of a question some answers are missing.
    nothing: RefCell<HashSet<(FileId, Name<'s>)>>,
    params: RefCell<HashMap<(At, usize), Option<Role>>>,
    /// Whether the code in a region tests the type of a name.
    compared: RefCell<HashMap<(At, Option<String>), bool>>,
    /// What a parameter gets from code that calls the function through a table.
    handed: RefCell<HashMap<(At, usize), Role>>,
    /// Where code writes to the dict a name holds.
    writes: Writes<Name<'s>, Write>,
    /// The functions that give back what they get.
    helpers: RefCell<HashMap<At, helpers::Given>>,
    /// The classes of the repository that keep a tool call.
    carriers: RefCell<Option<Rc<Vec<Carrier<'s>>>>>,
    held: Held,
    depth: Cell<usize>,
}

/// A place that sets keys in a dict.
struct Write {
    /// The assignment or the call.
    node: NodeId,
    keys: Added<String>,
}

impl<'p, 's> Roles<'p, 's> {
    pub(super) fn new(program: &'p PythonProgram<'s>, handlers: &Handlers) -> Self {
        let calls = handlers.calls.iter().cloned();
        let handed = calls.map(|(code, index, role)| ((code, index), role));
        Roles {
            program,
            known: RefCell::default(),
            nothing: RefCell::default(),
            params: RefCell::default(),
            compared: RefCell::default(),
            handed: RefCell::new(handed.collect()),
            writes: RefCell::default(),
            helpers: RefCell::default(),
            carriers: RefCell::default(),
            held: Held::default(),
            depth: Cell::new(0),
        }
    }

    /// The files with functions that something hands a part of a tool call, always in one order:
    /// what a place is said to be can depend on which one is looked at first.
    pub(super) fn files_handed(&self) -> BTreeSet<FileId> {
        self.handed.borrow().keys().map(|(to, _)| to.file).collect()
    }

    pub(super) fn held(&self) -> &Held {
        &self.held
    }

    /// The function of the repository a call runs, also through something that holds it.
    pub(super) fn callee(&self, call: At) -> Option<At> {
        self.held.callee(self.program, call)
    }

    /// The functions a call may run, when there are several.
    pub(super) fn choices(&self, call: At) -> &[At] {
        self.held.choices(self.program, call)
    }

    /// Every call of a function of the repository.
    pub(super) fn callers(&self, function: At) -> &[At] {
        self.held.callers(self.program, function)
    }

    /// Whether the code at `function` runs a tool that something hands it.
    pub(super) fn is_handed(&self, function: At) -> bool {
        self.handed.borrow().keys().any(|(to, _)| *to == function)
    }

    /// Say that parameter `index` of `function` holds the name of a tool.
    pub(super) fn hand_name(&self, function: At, index: usize) {
        let key = (function, index);
        if self.handed.borrow().get(&key) != Some(&Role::Name) {
            self.handed.borrow_mut().insert(key, Role::Name);
            self.forget();
        }
    }

    /// Say that `call` runs `function`, which the code does not show in the usual way. True when
    /// that is new.
    pub(super) fn hand(&self, call: At, function: At) -> bool {
        let mut is_new = false;
        for (index, role) in self.given(call, function) {
            let key = (function, index);
            if self.handed.borrow().get(&key) != Some(&role) {
                self.handed.borrow_mut().insert(key, role);
                is_new = true;
            }
        }
        if is_new {
            // What was worked out without it may be wrong now.
            self.forget();
        }
        is_new
    }

    /// Say that a library gives `function` the arguments as its parameter `index`.
    pub(super) fn give(&self, function: At, index: usize, role: Role) {
        let mut handed = self.handed.borrow_mut();
        handed.insert((function, index), role);
        self.forget();
    }

    /// What was worked out without something may be wrong with it.
    fn forget(&self) {
        self.known.borrow_mut().clear();
        self.nothing.borrow_mut().clear();
        self.params.borrow_mut().clear();
        self.writes.borrow_mut().clear();
    }

    /// The roles a call gives to the parameters of the function it runs.
    fn given(&self, call: At, function: At) -> Vec<(usize, Role)> {
        let given = given(self.program, call, function);
        let mut roles: Vec<(usize, Role)> = given
            .iter()
            .filter_map(|(index, at)| Some((*index, self.of(*at)?)))
            .collect();
        // `f(user=user, **args)` puts what no other parameter takes into `**more`.
        let parameters = self.program.parameters(function);
        let rest = parameters.iter().position(|p| p.star == Star::Two);
        if let (Some(rest), Some(Role::Args(mut added))) = (rest, self.spread_into(call)) {
            // They can be filled by their name as well.
            let taken = parameters.iter().filter(|p| p.star == Star::None);
            added.set_all(taken.map(|p| p.name.to_string()));
            roles.push((rest, Role::Args(added)));
        }
        roles
    }

    /// The arguments that a call takes apart: `f(user=user, **args)`, with the keys that are
    /// given beside them.
    pub(super) fn spread_into(&self, call: At) -> Option<Role> {
        let arguments = self.program.arguments(call);
        let mut added = Added::default();
        let mut is_spread = false;
        for argument in arguments.iter().filter(|a| a.star == Star::Two) {
            let at = At {
                node: argument.value,
                ..call
            };
            match self.of(at) {
                Some(Role::Args(more)) => {
                    is_spread = true;
                    added.join(more);
                }
                _ => added.set_all(self.keys(at)),
            }
        }
        added.set_all(arguments.iter().filter_map(|a| a.name).map(str::to_string));
        is_spread.then_some(Role::Args(added))
    }

    /// What the expression at `at` is.
    pub(super) fn of(&self, at: At) -> Option<Role> {
        let at = bare(self.program, at);
        if self.depth.get() == 0 && self.carriers.borrow().is_none() {
            // They are looked for first: in the middle of a question some answers are missing.
            self.carriers();
        }
        if let Some(known) = self.known.borrow().get(&at) {
            return known.clone();
        }
        if !holds_a_value(self.program.kind(at)) || self.depth.get() >= MAX_DEPTH {
            return None;
        }
        // A value made from itself has no role by going round once more.
        self.known.borrow_mut().insert(at, None);
        self.depth.set(self.depth.get() + 1);
        let tree = self.program.tree(at.file);
        let found = tree.and_then(|tree| {
            let found = self.look(tree, at);
            // `args["id"] = ..` writes it.
            found.filter(|role| !matches!(role, Role::Field(..)) || !is_set(tree, at.node))
        });
        self.depth.set(self.depth.get() - 1);
        self.known.borrow_mut().insert(at, found.clone());
        found
    }

    fn look(&self, tree: &Syntax<'s>, at: At) -> Option<Role> {
        let here = |node| At { node, ..at };
        let child = |field| tree.child(at.node, field).map(here);
        match tree.kind(at.node) {
            "identifier" => self.name(tree, at),
            "attribute" => {
                // `args.items` in `args.items()` is no field.
                let is_method =
                    tree.is(tree.parent(at.node), "call") && tree.field(at.node) == "function";
                let key = tree.text(tree.child(at.node, "attribute")?);
                (!is_method).then(|| self.part(at, child("object")?, key))?
            }
            "subscript" => {
                let (on, index) = (child("value")?, child("subscript")?);
                if let Some(key) = self.program.text(index) {
                    return self.part(at, on, &key);
                }
                let role = self.of(on)?;
                (role == Role::Calls).then(|| match self.program.kind(index) {
                    "slice" => Role::Calls,
                    _ => Role::Call,
                })
            }
            "boolean_operator" => self.of(child("left")?).or_else(|| self.of(child("right")?)),
            "conditional_expression" => {
                let mut parts = tree.children(at.node);
                let then = self.of(here(parts.next()?));
                let other = self.of(here(parts.nth(1)?));
                match (then, other) {
                    // `args["action"] if name == "computer" else name` is the name of any other.
                    (Some(Role::Field(..)), Some(Role::Name)) => Some(Role::Name),
                    (then, other) => parsed(then, other),
                }
            }
            "binary_operator" => {
                let operator = tree.child(at.node, "operator")?;
                match (tree.text(operator), self.of(child("left")?)?) {
                    ("|", Role::Args(mut added)) => {
                        added.set_all(self.keys(child("right")?));
                        Some(Role::Args(added))
                    }
                    ("+", Role::Calls) => Some(Role::Calls),
                    _ => None,
                }
            }
            "list_comprehension" | "generator_expression" => {
                (self.of(child("body")?)? == Role::Call).then_some(Role::Calls)
            }
            "call" => self.called(tree, at),
            "dictionary" => self.merged(at),
            "dictionary_comprehension" => {
                self.copied(copies::comprehended(self.program, at)?, None)
            }
            _ => None,
        }
    }

    /// A copy of the arguments has their fields, and those of `own`, which was there before.
    fn copied(&self, copy: copies::Copy, own: Option<At>) -> Option<Role> {
        let mut added = match self.of(copy.from)? {
            Role::Args(added) => added,
            _ => return None,
        };
        for key in own.into_iter().flat_map(|own| self.keys(own)) {
            added.set(key, false);
        }
        if !copy.is_same {
            added.set(ANY.to_string(), false);
        }
        Some(Role::Args(added))
    }

    /// The part `key` of what `on` is, as `on.key` or `on["key"]`.
    fn part(&self, at: At, on: At, key: &str) -> Option<Role> {
        if is_list(key) {
            return Some(Role::Calls);
        }
        if let Some(role) = self.of(on) {
            return part(&role, key);
        }
        // `call.function.name` beside `call.function.arguments`, wherever the call comes from.
        let inner = self.program.source(on);
        if matches!(key, "name" | "arguments") && inner.ends_with(".function") {
            let around = self.program.function_of(at).unwrap_or(At {
                node: self.program.tree(at.file)?.root(),
                ..at
            });
            let reads = format!("{inner}.arguments");
            if self.program.source(around).contains(&reads) {
                return part(&Role::Call, key);
            }
        }
        if let Value::Code(value) = self.program.value(at) {
            if value != at {
                return self.of(value);
            }
        }
        self.of_result(on, PartOf::Key(key))
            .or_else(|| self.carried(at, inner, key))
    }

    /// `{**args, "user_id": user.id}`: the arguments, with keys the code sets.
    fn merged(&self, at: At) -> Option<Role> {
        let tree = self.program.tree(at.file)?;
        let mut spreads = tree
            .children(at.node)
            .filter(|n| tree.is(*n, "dictionary_splat"))
            .filter_map(|n| tree.children(n).next())
            .map(|node| At { node, ..at });
        let mut added = spreads.find_map(|from| match self.of(from)? {
            Role::Args(added) => Some(added),
            _ => None,
        })?;
        added.set_all(self.keys(at));
        Some(Role::Args(added))
    }

    /// The keys a dict has beside those of the arguments, [`ANY`] for ones not shown.
    fn keys(&self, at: At) -> BTreeSet<String> {
        let Some(at) = dict(self.program, at) else {
            return BTreeSet::from([ANY.to_string()]);
        };
        let found = members(self.program, at);
        let mut keys: BTreeSet<String> = found.list.into_iter().map(|(key, _)| key).collect();
        let tree = self.program.tree(at.file);
        let hidden = tree.is_none_or(|tree| {
            tree.children(at.node).any(|n| match tree.kind(n) {
                "pair" => tree
                    .child(n, "key")
                    .is_none_or(|node| self.program.text(At { node, ..at }).is_none()),
                "dictionary_splat" => tree.children(n).next().is_none_or(|node| {
                    let from = At { node, ..at };
                    self.of(from).is_none()
                        && dict(self.program, from)
                            .is_none_or(|from| !members(self.program, from).whole)
                }),
                _ => false,
            })
        });
        if hidden {
            keys.insert(ANY.to_string());
        }
        keys
    }

    fn called(&self, tree: &Syntax<'s>, at: At) -> Option<Role> {
        let here = |node| At { node, ..at };
        let callee = here(tree.child(at.node, "function")?);
        let arguments = self.program.arguments(at);
        let argument = |i: usize| arguments.get(i).map(|a| here(a.value));
        let first = argument(0);
        if tree.is(callee.node, "attribute") {
            let on = here(tree.child(callee.node, "object")?);
            let method = tree.text(tree.child(callee.node, "attribute")?);
            if let Some(role) = self.method(at, on, method, first) {
                return Some(role);
            }
        }
        if let Some(name) = outside(self.program, at) {
            return match name.as_str() {
                "builtins.getattr" => self.part(at, first?, &self.program.text(argument(1)?)?),
                "builtins.next" => (self.of(first?)? == Role::Calls).then_some(Role::Call),
                "builtins.list" | "builtins.tuple" | "builtins.iter" | "builtins.reversed"
                | "copy.copy" | "copy.deepcopy" => self.of(first?),
                "builtins.filter" => {
                    let picks = self.compares_type(first?, None);
                    (picks || self.of(argument(1)?) == Some(Role::Calls)).then_some(Role::Calls)
                }
                "typing.cast" => self.of(argument(1)?),
                "builtins.dict" => {
                    if arguments.first()?.name.is_some() {
                        return self.spread_into(at);
                    }
                    let Role::Args(mut added) = self.of(first?)? else {
                        return None;
                    };
                    for more in &arguments[1..] {
                        match more.name {
                            Some(name) => added.set(name.to_string(), true),
                            None => added.set_all(self.keys(here(more.value))),
                        }
                    }
                    Some(Role::Args(added))
                }
                name if name.ends_with(".loads") => match self.of(first?) {
                    Some(Role::Raw) => Some(Role::args()),
                    None if is_mended(self.program, self, first?) => Some(Role::args()),
                    other => other,
                },
                _ => None,
            };
        }
        // `Model(**args)`.
        if let Value::Code(class) = self.program.value(callee) {
            if self.program.kind(class) == "class_definition" {
                let Role::Args(mut added) = self.spread_into(at)? else {
                    return None;
                };
                // Which field one without a name fills is not worked out.
                if arguments
                    .iter()
                    .any(|a| a.name.is_none() && a.star != Star::Two)
                {
                    added.set(ANY.to_string(), true);
                }
                return (self.program.callee(at).is_none()).then_some(Role::Checked(class, added));
            }
        }
        // `parse_arguments(call)`.
        let function = self.callee(at)?;
        // `clean(value)` inside of `clean` gets a part of what `clean` was called with.
        if self.program.function_of(at) == Some(function) {
            arguments.iter().find_map(|a| self.of(here(a.value)))?;
        }
        if let Some(role) = self.handed_on(at, function) {
            return role;
        }
        let returns = self.held.returns(self.program, function);
        let returns = returns.iter();
        let mut returns = returns.filter(|r| self.checks_what_it_gets(at, function, **r));
        returned(returns.by_ref().filter_map(|r| self.of(*r)))
    }

    fn method(&self, at: At, on: At, method: &str, first: Option<At>) -> Option<Role> {
        match method {
            "get" | "pop" | "setdefault" => {
                let key = self.program.text(first?)?;
                self.part(at, on, &key)
            }
            // What a checked object gives back holds what its class says.
            "copy" | "model_dump" | "to_dict" | "dict" => self
                .of(on)
                .filter(|role| !matches!(role, Role::Checked(..))),
            "model_validate" | "model_validate_json" | "parse_obj" | "parse_raw" => {
                let added = match self.of(first?)? {
                    Role::Args(added) => added,
                    Role::Raw => Added::default(),
                    _ => return None,
                };
                match self.program.value(on) {
                    Value::Code(class) if self.program.kind(class) == "class_definition" => {
                        Some(Role::Checked(class, added))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Whether the code in `region` asks whether `name`, or anything when no name is given, is a
    /// tool call.
    fn compares_type(&self, region: At, name: Option<&str>) -> bool {
        let key = (region, name.map(str::to_string));
        if let Some(known) = self.compared.borrow().get(&key) {
            return *known;
        }
        let found = self.has_a_type_test(region, name);
        self.compared.borrow_mut().insert(key, found);
        found
    }

    fn has_a_type_test(&self, region: At, name: Option<&str>) -> bool {
        let Some(tree) = self.program.tree(region.file) else {
            return false;
        };
        let here = |node| At { node, ..region };
        let is_it = |n: Option<NodeId>| n.is_some_and(|n| name.is_none_or(|w| tree.text(n) == w));
        let says_type = |n| self.program.text(here(n)).as_deref() == Some("type");
        let is_type = |n: NodeId| {
            let n = bare(self.program, here(n)).node;
            match tree.kind(n) {
                "attribute" => {
                    is_it(tree.child(n, "object"))
                        && tree
                            .child(n, "attribute")
                            .is_some_and(|k| tree.text(k) == "type")
                }
                "subscript" => {
                    is_it(tree.child(n, "value"))
                        && tree.child(n, "subscript").is_some_and(says_type)
                }
                // `block.get("type")`, `getattr(block, "type", None)`.
                "call" => {
                    let arguments = self.program.arguments(here(n));
                    let on = tree
                        .child(n, "function")
                        .and_then(|f| tree.child(f, "object"));
                    let on = on.or(arguments.first().map(|a| a.value));
                    is_it(on) && arguments.iter().take(2).any(|a| says_type(a.value))
                }
                _ => false,
            }
        };
        let is_call = |n: NodeId| {
            tree.subtree(n).any(|n| {
                tree.is(n, "string") && is_call_type(tree.text(n).trim_matches(['"', '\'']))
            })
        };
        tree.subtree(region.node).any(|n| match tree.kind(n) {
            "comparison_operator" => {
                let sides: Vec<NodeId> = operands(tree, n);
                matches!(sides.as_slice(), [a, b]
                    if (is_type(*a) && is_call(*b)) || (is_call(*a) && is_type(*b)))
            }
            "match_statement" => {
                let subject = tree.child(n, "subject");
                let mut patterns = tree.subtree(n).filter(|n| tree.is(*n, "case_pattern"));
                let mut classes = tree.subtree(n).filter(|n| tree.is(*n, "class_pattern"));
                (subject.is_some_and(is_type) && patterns.any(is_call))
                    || (is_it(subject) && classes.any(|class| is_call_pattern(tree, class)))
            }
            "call" => {
                let arguments = self.program.arguments(here(n));
                tree.child(n, "function").map(|f| tree.text(f)) == Some("isinstance")
                    && is_it(arguments.first().map(|a| a.value))
                    && arguments.get(1).is_some_and(|a| {
                        tree.text(a.value)
                            .split(|c: char| !c.is_alphanumeric())
                            .any(is_call_class)
                    })
            }
            _ => false,
        })
    }

    fn name(&self, tree: &Syntax<'s>, at: At) -> Option<Role> {
        let name = self.program.name_at(at)?;
        if self.nothing.borrow().contains(&(at.file, name)) {
            return None;
        }
        let here = |node| At { node, ..at };
        let bounds = self.program.bound(at.file, name);
        let renews: Vec<NodeId> = bounds.iter().filter_map(|b| renewed_at(tree, b)).collect();
        let reached = Reached::new(tree, at.node, name.0);
        let when = |bound: &Bound<'s>| match renewed_at(tree, bound) {
            Some(assignment) if bounds.len() > 1 => reached.after(assignment, &renews),
            _ => Before::Always,
        };
        let role = |bound: &Bound<'s>| match bound {
            Bound::Value(node) => self.of(here(*node)).or_else(|| {
                let made = here(*node);
                let calls = keeps_calls(self.program, self, name, made).then_some(Role::Calls);
                calls.or_else(|| {
                    let copy = copies::filled(self.program, name, made)?;
                    self.copied(copy, dict(self.program, made))
                })
            }),
            Bound::Other(node) => self.target(tree, here(*node)),
            Bound::Param { function, index } => self.param(here(*function), *index, name.1),
            Bound::Import { .. } => match self.program.value(at) {
                Value::Code(value) => self.of(value),
                _ => None,
            },
            Bound::Definition(_) => None,
        };
        // A value it gets only later says nothing, unless no other does.
        let (later, before): (Vec<_>, Vec<_>) = bounds
            .iter()
            .map(|bound| (when(bound), bound))
            .partition(|(when, _)| *when == Before::Never);
        type Given = (Before, Option<NodeId>, Role);
        let given = |bounds: &[(Before, &Bound<'s>)]| -> Vec<Given> {
            let roles = bounds.iter();
            roles
                .filter_map(|(when, bound)| Some((*when, renewed_at(tree, bound), role(bound)?)))
                .collect()
        };
        let mut given_roles = given(&before);
        if given_roles.is_empty() {
            given_roles = given(&later);
        }
        if given_roles.is_empty() && self.depth.get() == 1 {
            self.nothing.borrow_mut().insert((at.file, name));
        }
        // `if isinstance(args, str): args = json.loads(args)`: from there on they are parsed.
        if (given_roles.iter()).any(|(_, _, role)| matches!(role, Role::Args(_))) {
            given_roles.retain(|(_, _, role)| *role != Role::Raw);
        }
        let first = given_roles.first().map(|(_, _, role)| role.clone())?;
        // `result = args["id"]` in one branch says nothing about `result` in the next.
        // What it gets later says nothing about this place.
        let is_one = before.len() == 1 || bounds.len() == 1;
        if matches!(first, Role::Field(..)) && !is_one {
            return None;
        }
        if !matches!(first, Role::Args(_)) {
            return Some(first);
        }
        // Only what stands before this place has set a key by now.
        let mut renewed: HashMap<NodeId, Added<String>> = before
            .iter()
            .filter_map(|(_, bound)| Some((renewed_at(tree, bound)?, Added::default())))
            .collect();
        let mut values: Vec<(Before, Added<String>)> = Vec::new();
        for (when, node, role) in given_roles {
            let keys = match role {
                Role::Args(added) => added,
                _ => Added::default(),
            };
            if let Some(known) = node.and_then(|node| renewed.get_mut(&node)) {
                known.clone_from(&keys);
            }
            values.push((when, keys));
        }
        let mut added = Added::of_values(&values);
        let writes = self.writes(at.file, name);
        for write in writes.iter() {
            added.write(reached.after(write.node, &renews), &write.keys);
        }
        let writes: Vec<_> = writes.iter().map(|w| (w.node, &w.keys)).collect();
        // `args |= {..}` gives the name a value and keeps what it has.
        let is_kept = |node: &NodeId| {
            let up = tree.parent(*node);
            tree.is(*node, "augmented_assignment") || tree.is(up, "augmented_assignment")
        };
        renewed.retain(|node, _| !is_kept(node));
        let mut renewed: Vec<_> = renewed.into_iter().collect();
        renewed.sort_unstable_by_key(|(node, _)| *node);
        added.settle(&reached, &renewed, &writes);
        Some(Role::Args(added))
    }

    /// Where code writes to the dict `name` holds: `args["user_id"] = ..`, `args.update(..)`, and
    /// a call of a function that does it.
    fn writes(&self, file: FileId, name: Name<'s>) -> Rc<Vec<Write>> {
        if let Some(known) = self.writes.borrow().get(&(file, name)) {
            return Rc::clone(known);
        }
        let found = Rc::new(self.written(file, name, MAX_ADDING));
        let mut writes = self.writes.borrow_mut();
        writes.insert((file, name), Rc::clone(&found));
        found
    }

    fn written(&self, file: FileId, name: Name<'s>, left: usize) -> Vec<Write> {
        let (Some(tree), Some(left)) = (self.program.tree(file), left.checked_sub(1)) else {
            return Vec::new();
        };
        let places = self.program.places(file, name);
        let writes = places
            .into_iter()
            .map(|place| self.set_at(tree, At { file, node: place }, left));
        writes.filter(|write| !write.keys.is_empty()).collect()
    }

    /// What the code around `place` sets in the dict there.
    fn set_at(&self, tree: &Syntax<'s>, place: At, left: usize) -> Write {
        let here = |node| At { node, ..place };
        let place = place.node;
        let up = tree.parent(place);
        let around = tree.parent(up);
        let mut keys = Added::default();
        let mut node = around;
        match (tree.kind(up), tree.field(place)) {
            ("subscript", "value")
                if tree.field(up) == "left"
                    && matches!(tree.kind(around), "assignment" | "augmented_assignment") =>
            {
                let key = tree.child(up, "subscript").map(here);
                let key = key.and_then(|key| self.program.text(key));
                // `copy[key] = value`: what the model gave, under its own name.
                let is_filled = key.is_none() && copies::is_filled_at(self.program, here(place));
                // `args["count"] += 1` reads what the model gave first.
                let is_new = tree.is(around, "assignment");
                if !is_filled {
                    keys.set(key.unwrap_or_else(|| ANY.to_string()), is_new);
                }
            }
            // `args |= {"user_id": user.id}`.
            ("augmented_assignment", "left") => {
                node = up;
                let more = tree.child(up, "right").map(here);
                keys.set_all(more.map_or_else(BTreeSet::new, |more| self.keys(more)));
            }
            ("attribute", "object") if tree.is(around, "call") => {
                let method = tree.child(up, "attribute").map(|m| tree.text(m));
                let arguments = self.program.arguments(here(around));
                match method {
                    Some("setdefault") => {
                        let key = arguments.first().map(|a| here(a.value));
                        let key = key.and_then(|k| self.program.text(k));
                        keys.set(key.unwrap_or_else(|| ANY.to_string()), false);
                    }
                    Some("update") => {
                        for argument in arguments {
                            match argument.name {
                                Some(name) => keys.set(name.to_string(), true),
                                None => keys.set_all(self.keys(here(argument.value))),
                            }
                        }
                    }
                    _ => {}
                }
            }
            ("argument_list" | "keyword_argument", _) => {
                if tree.is(up, "keyword_argument") {
                    node = tree.parent(around);
                }
                keys = self.set_by(here(node), place, left);
            }
            _ => {}
        }
        Write { node, keys }
    }

    /// The keys that the function which `call` runs sets in the dict it gets as `argument`.
    fn set_by(&self, call: At, argument: NodeId, left: usize) -> Added<String> {
        let mut keys = Added::default();
        let Some(function) = self.callee(call) else {
            return keys;
        };
        let parameters = self.program.parameters(function);
        let given = given(self.program, call, function);
        let index = given.iter().find(|(_, g)| g.node == argument);
        let parameter = index.and_then(|(index, _)| parameters.get(*index));
        if let (Some(parameter), Some(tree)) = (parameter, self.program.tree(function.file)) {
            let writes = self.written(function.file, (function.node, parameter.name), left);
            for write in &writes {
                let when = match runs_always(tree, write.node, function.node) {
                    true => Before::Always,
                    false => Before::Maybe,
                };
                keys.write(when, &write.keys);
            }
            let writes: Vec<_> = writes.iter().map(|w| (w.node, &w.keys)).collect();
            keys.settle_by(&writes, |nodes| one_runs_always(tree, nodes, function.node));
        }
        keys
    }

    /// A name that gets its value from a loop, a pattern or an unpacked list.
    fn target(&self, tree: &Syntax<'s>, at: At) -> Option<Role> {
        let here = |node| At { node, ..at };
        let name = tree.text(at.node);
        let mut node = at.node;
        loop {
            let up = tree.parent(node);
            match tree.kind(up) {
                "for_statement" | "for_in_clause" => {
                    let mut from = here(tree.child(up, "right")?);
                    if node != at.node {
                        // `for i, call in enumerate(calls)`.
                        let last = tree.children(node).last();
                        let counts = outside(self.program, from)? == "builtins.enumerate";
                        if last != Some(at.node) || !counts {
                            return None;
                        }
                        from = first_argument(self.program, from)?;
                    }
                    let region = match tree.kind(up) {
                        "for_statement" => up,
                        _ => tree.parent(up),
                    };
                    let is_call = self.of(from) == Some(Role::Calls)
                        || self.compares_type(here(region), Some(name));
                    return is_call.then_some(Role::Call);
                }
                "assignment" => {
                    // `name, args = call.name, call.input`.
                    let index = tree.children(node).position(|n| n == at.node)?;
                    let right = tree.child(up, "right")?;
                    if !matches!(tree.kind(right), "expression_list" | "tuple") {
                        return self.of_result(here(right), PartOf::Place(index));
                    }
                    return self.of(here(tree.children(right).nth(index)?));
                }
                "as_pattern_target" => {
                    let pattern = tree.parent(up);
                    return self.of(here(tree.children(pattern).next()?));
                }
                "keyword_pattern" | "dict_pattern" => {
                    return self.taken(tree, here(up), node);
                }
                "case_pattern"
                | "dotted_name"
                | "pattern_list"
                | "tuple_pattern"
                | "parenthesized_expression"
                | "tuple" => node = up,
                _ => return None,
            }
        }
    }

    /// `case ToolUseBlock(name=name, input=args)` and
    /// `case {"type": "tool_use", "name": name, "input": args}`.
    fn taken(&self, tree: &Syntax<'s>, pattern: At, value: NodeId) -> Option<Role> {
        if tree.is(pattern.node, "keyword_pattern") {
            let key = tree.text(tree.children(pattern.node).next()?);
            let class = tree.parent(tree.parent(pattern.node));
            return is_call_pattern(tree, class).then(|| part(&Role::Call, key))?;
        }
        let parts: Vec<NodeId> = tree.children(pattern.node).collect();
        let says = |n: &NodeId| tree.text(*n).trim_matches(['"', '\'']);
        let around = self.of_pattern(tree, pattern);
        let is_call = parts
            .windows(2)
            .any(|pair| says(&pair[0]) == "type" && is_call_type(says(&pair[1])));
        let index = parts.iter().position(|n| *n == value)?;
        let key = says(parts.get(index.checked_sub(1)?)?);
        if is_call {
            return part(&Role::Call, key);
        }
        part(&around?, key)
    }

    /// What the pattern at `at` is held against: a part of the pattern around it, or what `match`
    /// is given.
    fn of_pattern(&self, tree: &Syntax<'s>, at: At) -> Option<Role> {
        let mut node = at.node;
        loop {
            let up = tree.parent(node);
            match tree.kind(up) {
                "case_pattern" | "union_pattern" => node = up,
                "keyword_pattern" | "dict_pattern" => {
                    return self.taken(tree, At { node: up, ..at }, node);
                }
                "case_clause" => {
                    let mut around = tree.parent(up);
                    if !tree.is(around, "match_statement") {
                        around = tree.parent(around);
                    }
                    let subject = tree.child(around, "subject")?;
                    return self.of(At {
                        node: subject,
                        ..at
                    });
                }
                _ => return None,
            }
        }
    }

    /// Whether a function takes this parameter as a dict: a text that the code before it did not
    /// show to be parsed is parsed by then.
    fn is_an_object(&self, function: At, index: usize, name: &str) -> bool {
        let parameters = self.program.parameters(function);
        let kind = parameters.get(index).and_then(|p| p.annotation);
        if let Some(node) = kind {
            let kind = self.program.source(At { node, ..function });
            return ["dict", "Dict", "Mapping"]
                .iter()
                .any(|word| kind.contains(word))
                && !kind.contains("str |")
                && !kind.contains("| str")
                && !kind.contains("Union[");
        }
        let source = self.program.source(function);
        [".get(", ".items(", ".pop("]
            .iter()
            .any(|method| source.contains(&format!("{name}{method}")))
    }

    fn param(&self, function: At, index: usize, name: &str) -> Option<Role> {
        if let Some(known) = self.params.borrow().get(&(function, index)) {
            return known.clone();
        }
        let found = self.param_of(function, index, name);
        if self.depth.get() == 1 {
            let mut params = self.params.borrow_mut();
            params.insert((function, index), found.clone());
        }
        found
    }

    fn param_of(&self, function: At, index: usize, name: &str) -> Option<Role> {
        if let Some(role) = self.handed.borrow().get(&(function, index)).cloned() {
            return Some(role);
        }
        let mut found: Option<Role> = None;
        // When one gives a field and another all of the arguments, what the function reads may
        // be a field of either.
        let mut parts: BTreeSet<String> = BTreeSet::new();
        for call in self.callers(function) {
            let given = self.given(*call, function);
            let role = given.into_iter().find(|(i, _)| *i == index);
            match role.map(|(_, role)| role) {
                Some(Role::Field(key, by)) => {
                    parts.insert(key.clone());
                    found = found.or(Some(Role::Field(key, by)));
                }
                Some(role) if matches!(found, Some(Role::Field(..))) => found = Some(role),
                role => found = join(found, role),
            }
        }
        match &mut found {
            Some(Role::Args(added)) if !parts.is_empty() => {
                added.set(OTHERS.to_string(), false);
            }
            Some(Role::Checked(..)) if !parts.is_empty() => {
                let mut added = Added::default();
                added.set(OTHERS.to_string(), false);
                found = Some(Role::Args(added));
            }
            Some(Role::Field(..)) if parts.len() > 1 => return None,
            _ => {}
        }
        if found == Some(Role::Raw) && self.is_an_object(function, index, name) {
            return Some(Role::args());
        }
        if found.is_some() {
            return found;
        }
        let parameters = self.program.parameters(function);
        let annotation = parameters.get(index)?.annotation;
        let has_type = annotation.is_some_and(|node| {
            let written = self.program.source(At { node, ..function });
            let last = written.trim_matches(['"', '\'']).rsplit('.').next();
            last.is_some_and(is_call_class)
        });
        (has_type || self.compares_type(function, Some(name))).then_some(Role::Call)
    }
}

/// Whether the place gets a value and is not read.
fn is_set(tree: &Syntax<'_>, node: NodeId) -> bool {
    tree.field(node) == "left" && tree.is(tree.parent(node), "assignment")
}

/// Where a name gets a value once more. `None` for one it has from the start.
fn renewed_at(tree: &Syntax<'_>, bound: &Bound<'_>) -> Option<NodeId> {
    match bound {
        Bound::Value(node) => Some(tree.parent(*node)),
        Bound::Other(node) => Some(*node),
        _ => None,
    }
}

/// What a name is that gets both: the keys the code adds on any way count as added.
fn join(one: Option<Role>, other: Option<Role>) -> Option<Role> {
    match (one, other) {
        (Some(Role::Args(mut all)), Some(Role::Args(more))) => {
            all.join(more);
            Some(Role::Args(all))
        }
        (one, other) => parsed(one, other),
    }
}

/// The arguments that are a text on one way and parsed on the other: code that takes both apart
/// looks at them once they are parsed.
fn parsed(one: Option<Role>, other: Option<Role>) -> Option<Role> {
    match (&one, &other) {
        (Some(Role::Raw), Some(Role::Args(_))) => other,
        _ => one.or(other),
    }
}

/// The two sides of a comparison.
pub(super) fn operands(tree: &Syntax<'_>, comparison: NodeId) -> Vec<NodeId> {
    let sides = tree.children(comparison);
    sides.filter(|n| tree.field(*n) != "operators").collect()
}

/// Whether `case Class(..)` takes a tool call of one of the SDKs.
pub(super) fn is_call_pattern(tree: &Syntax<'_>, class: NodeId) -> bool {
    tree.is(class, "class_pattern")
        && tree
            .child_of_kind(class, "dotted_name")
            .and_then(|n| tree.text(n).rsplit('.').next())
            .is_some_and(is_call_class)
}
/// What a function gives back that gives back one of these. The text of the arguments beside them
/// parsed is one that was parsed before.
fn returned(roles: impl Iterator<Item = Role>) -> Option<Role> {
    roles.reduce(|one, other| match (one, other) {
        (Role::Raw, Role::Args(added)) | (Role::Args(added), Role::Raw) => Role::Args(added),
        // What one way sets may be there.
        (Role::Args(added), Role::Args(more)) => Role::Args(Added::of_values(&[
            (Before::Maybe, added),
            (Before::Maybe, more),
        ])),
        (one, _) => one,
    })
}

/// The part `key` of a tool call or of its arguments.
fn part(role: &Role, key: &str) -> Option<Role> {
    match (role, key) {
        (Role::Call, key) => Some(match words::part(key)? {
            Part::Name => Role::Name,
            Part::Inner => Role::Call,
            Part::Object => Role::args(),
            Part::Text => Role::Raw,
        }),
        (Role::Asked, "name") => Some(Role::Name),
        (Role::Asked, "arguments") => Some(Role::args()),
        (Role::Args(added), key) => {
            let by = added.by(key)?;
            Some(Role::Field(key.to_string(), by))
        }
        (Role::Checked(..), key) => Some(Role::Field(key.to_string(), By::Model)),
        _ => None,
    }
}
