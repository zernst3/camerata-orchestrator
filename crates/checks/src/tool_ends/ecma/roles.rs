//! Which expressions are a tool call of a model, its name and its arguments.
//!
//! A tool call is known by how the SDKs give it: an item whose `type` the code compares with
//! `tool_use` or `function_call`, or one out of `tool_calls`. From there the name and the
//! arguments are followed through names, patterns and the parameters of the repository's own
//! functions. An expression that is not reached from such a place has no role.

use std::cell::{Cell, OnceCell, Ref, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

mod carriers;
pub(super) mod copies;
mod forms;
mod helpers;
mod results;
pub(super) use self::helpers::MAX_HELPER_STEPS;

use self::carriers::Carrier;
use self::copies::{put_together, Copy};
use self::forms::{is_a_list, returned};
use super::aside::{keeps_calls, list_of, Lists};
use super::held::Held;
use super::mended::is_mended;
use super::objects::{at_times, constant, either, members, object, pattern_of_rest, says_nothing};
use super::parts::OfTools;
use super::protocol::Handlers;
use crate::client_server::syntax::module::{is_function, Binding, Module, Param, Scoped};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, FileId, Program, Value};
use crate::client_server::text::{given, Given, ParamRef};
use crate::tool_ends::added::{Added, By, Writes, ANY, OTHERS};
use crate::tool_ends::order::{one_runs_always, runs_always, Before, Reached};
use crate::tool_ends::quick::ByPlace;
use crate::tool_ends::words::{self, is_call_class, is_call_type, is_list, Part};

/// Stands for fields of several names.
const NO_NAME: &str = "";
/// Expressions followed into one another for one question.
const MAX_DEPTH: usize = 40;

/// Functions followed for the keys they add to an object they are given.
const MAX_ADDING: usize = 3;

/// What an expression is in a tool call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Role<'s> {
    /// Several tool calls.
    Calls,
    /// One tool call, or its `function` part.
    Call,
    /// The message that asks a server for a tool: `{ params: { name, arguments } }`.
    Message,
    /// The `params` of such a message, with the arguments as an object.
    Asked,
    Name,
    /// The arguments as the text the model wrote.
    Raw,
    /// The arguments, with the keys the code has added or replaced itself.
    Args(Added<&'s str>),
    /// What a check of the arguments gives: `safeParse(...)`, with the schema.
    Result(At, Added<&'s str>),
    /// The arguments after a check by this schema.
    /// With what the code sets by itself before the check.
    Checked(At, Added<&'s str>),
    /// The arguments after a check by one of several schemas, which left nothing else in them.
    Sifted,
    /// One field of the arguments, and who gives it.
    Field(&'s str, By),
    /// An object with the arguments under this key.
    Around(&'static str),
}

impl Role<'_> {
    /// A tool call, by itself or among others.
    pub(super) fn is_a_call(&self) -> bool {
        matches!(self, Role::Calls | Role::Call | Role::Message | Role::Asked)
    }

    /// The tool call or its arguments as a whole.
    pub(super) fn is_whole(&self) -> bool {
        matches!(
            self,
            Role::Call
                | Role::Message
                | Role::Asked
                | Role::Raw
                | Role::Args(_)
                | Role::Checked(..)
                | Role::Sifted
                | Role::Result(..)
        )
    }

    /// Only fields that a schema of the code names are left in it.
    pub(super) fn is_sifted(&self) -> bool {
        matches!(self, Role::Checked(..) | Role::Sifted)
    }
}

pub(super) struct Roles<'p, 's> {
    program: &'p Program<'s>,
    known: RefCell<ByPlace<Option<Role<'s>>>>,
    /// What a parameter gets from code that calls the function through a table.
    handed: RefCell<HashMap<(At, usize), Role<'s>>>,
    of_tools: RefCell<OfTools>,
    /// Where code writes to the object a name holds.
    writes: Writes<Scoped<'s>, Write<'s>>,
    /// The functions that give back what they get.
    helpers: RefCell<HashMap<At, helpers::Given<'s>>>,
    /// The forms of an object that keeps a tool call.
    carriers: RefCell<Option<Rc<Vec<Carrier<'s>>>>>,
    held: Held<'s>,
    lists: OnceCell<Lists>,
    handlers: Handlers,
    depth: Cell<usize>,
}

/// A place that sets keys in an object.
struct Write<'s> {
    /// The assignment or the call.
    node: NodeId,
    keys: Added<&'s str>,
}

impl<'p, 's> Roles<'p, 's> {
    pub(super) fn new(program: &'p Program<'s>) -> Self {
        Roles {
            program,
            known: RefCell::default(),
            handed: RefCell::default(),
            of_tools: RefCell::default(),
            writes: RefCell::default(),
            helpers: RefCell::default(),
            carriers: RefCell::default(),
            held: Held::default(),
            lists: OnceCell::default(),
            handlers: Handlers::new(program),
            depth: Cell::new(0),
        }
    }

    /// Say that parameter `index` of `function` gets `role`. True when that is new.
    pub(super) fn hand(&self, function: At, index: usize, role: Role<'s>) -> bool {
        let is_new = self.handed.borrow().get(&(function, index)) != Some(&role);
        if is_new {
            self.handed.borrow_mut().insert((function, index), role);
            // What was worked out without it may be wrong now.
            self.known.borrow_mut().clear();
        }
        is_new
    }

    /// Where the code takes the schema out of a described tool, whichever it is.
    pub(super) fn own_schemas(&self) -> Ref<'_, HashSet<At>> {
        Ref::map(self.of_tools.borrow(), |of| &of.schemas)
    }

    /// The tools of which `call` may call a function beside the one that runs them.
    pub(super) fn tools_of(&self, call: At) -> BTreeSet<usize> {
        let of_tools = self.of_tools.borrow();
        of_tools.calls.get(&call).cloned().unwrap_or_default()
    }

    pub(super) fn know_of_tools(&self, taken: OfTools) {
        self.of_tools.replace(taken);
    }

    pub(super) fn handlers(&self) -> &Handlers {
        &self.handlers
    }

    /// Whether the code at `function` runs a tool that something hands it.
    pub(super) fn is_handed(&self, function: At) -> bool {
        self.handed.borrow().keys().any(|(to, _)| *to == function)
    }

    /// What the expression at `at` is.
    pub(super) fn of(&self, at: At) -> Option<Role<'s>> {
        let module = self.program.module(at.file)?;
        let at = At {
            file: at.file,
            node: module.bare(at.node),
        };
        if self.depth.get() == 0 && self.carriers.borrow().is_none() {
            // They are looked for first: in the middle of a question some answers are missing.
            self.carriers();
        }
        if let Some(known) = self.known.borrow().get(&at) {
            return known.clone();
        }
        if self.depth.get() >= MAX_DEPTH {
            return None;
        }
        // A value made from itself has no role by going round once more.
        self.known.borrow_mut().insert(at, None);
        self.depth.set(self.depth.get() + 1);
        // `args.id = ...` writes it.
        let tree = &module.tree;
        let is_set =
            tree.field(at.node) == "left" && tree.is(tree.parent(at.node), "assignment_expression");
        let found = self.look(module, at);
        let found = found.filter(|role| !is_set || !matches!(role, Role::Field(..)));
        self.depth.set(self.depth.get() - 1);
        self.known.borrow_mut().insert(at, found.clone());
        found
    }

    fn look(&self, module: &Module<'s>, at: At) -> Option<Role<'s>> {
        let tree = &module.tree;
        let here = |node| At {
            file: at.file,
            node,
        };
        let child = |field| tree.child(at.node, field).map(here);
        match tree.kind(at.node) {
            "identifier" | "shorthand_property_identifier" => self.name(module, at),
            "member_expression" => {
                let object = child("object")?;
                let key = tree.text(tree.child(at.node, "property")?);
                // `args.toString` in `args.toString()` is no field.
                let up = tree.parent(at.node);
                let is_method = tree.is(up, "call_expression") && tree.field(at.node) == "function";
                let found = self.member(module, at, object, key);
                found.filter(|role| !(is_method && matches!(role, Role::Field(..))))
            }
            "subscript_expression" => {
                let object = child("object")?;
                let index = tree.child(at.node, "index")?;
                if tree.is(index, "string") {
                    return self.member(module, at, object, plain_key(tree.text(index)));
                }
                matches!(self.of(object)?, Role::Calls).then_some(Role::Call)
            }
            "binary_expression" => {
                let operator = tree.text(tree.child(at.node, "operator")?);
                if !matches!(operator, "??" | "||") {
                    return None;
                }
                self.one_of(child("left")?, child("right")?)
            }
            "ternary_expression" => self.one_of(child("consequence")?, child("alternative")?),
            "call_expression" => self.called(module, at),
            "object" => self.spread(module, at),
            _ => None,
        }
    }

    /// `earlier ?? args`: the arguments, or something whose keys are the code's own.
    fn one_of(&self, one: At, other: At) -> Option<Role<'s>> {
        match (self.of(one), self.of(other)) {
            (Some(Role::Args(mut added)), None) => {
                self.mix(&mut added, other);
                Some(Role::Args(added))
            }
            (None, Some(Role::Args(mut added))) => {
                self.mix(&mut added, one);
                Some(Role::Args(added))
            }
            // `typeof args === "string" ? JSON.parse(args) : args`, either way round.
            (Some(Role::Raw), Some(Role::Args(added))) => Some(Role::Args(added)),
            (one, other) => one.or(other),
        }
    }

    fn mix(&self, added: &mut Added<&'s str>, other: At) {
        if !says_nothing(self.program, other) {
            added.set(ANY, false);
        }
    }

    /// `{ ...args, userId }`: the arguments, with keys the code sets.
    fn spread(&self, module: &Module<'s>, at: At) -> Option<Role<'s>> {
        let tree = &module.tree;
        let spreads = tree
            .children(at.node)
            .filter(|n| tree.is(*n, "spread_element"));
        let mut added =
            spreads
                .filter_map(|n| tree.children(n).next())
                .find_map(|node| {
                    match self.of(At {
                        file: at.file,
                        node,
                    })? {
                        Role::Args(added) => Some(added),
                        Role::Checked(..) | Role::Sifted => Some(Added::default()),
                        _ => None,
                    }
                })?;
        added.set_all(self.keys(at));
        for (key, _) in at_times(self.program, at) {
            added.set(key, false);
        }
        if self.hides_keys(at) {
            added.set(ANY, false);
        }
        Some(Role::Args(added))
    }

    /// `Object.assign({}, args, { userId })`: the same.
    fn assigned(&self, module: &Module<'s>, call: At) -> Option<Role<'s>> {
        let parts = module.arguments(call.node);
        let mut added = None;
        for node in &parts {
            match self.of(At {
                node: *node,
                ..call
            }) {
                Some(Role::Args(keys)) => added = Some(keys),
                Some(role) if role.is_sifted() => added = Some(Added::default()),
                _ => {}
            }
        }
        let mut added = added?;
        for node in parts {
            let at = At { node, ..call };
            match object(self.program, at) {
                Some(object) => {
                    added.set_all(self.keys(object));
                    if self.hides_keys(object) {
                        added.set(ANY, false);
                    }
                }
                None if self.of(at).is_none() => added.set(ANY, false),
                None => {}
            }
        }
        Some(Role::Args(added))
    }

    /// Whether the object at `at` gets keys that the code does not show: `[key]: value`, or a
    /// spread of something else than the arguments and an object written out.
    fn hides_keys(&self, at: At) -> bool {
        let Some(module) = self.program.module(at.file) else {
            return true;
        };
        let tree = &module.tree;
        tree.children(at.node).any(|part| match tree.kind(part) {
            "spread_element" => tree.children(part).next().is_some_and(|from| {
                let from = At { node: from, ..at };
                self.of(from).is_none()
                    && either(self.program, from).is_none()
                    && object(self.program, from)
                        .is_none_or(|object| !members(self.program, object).whole)
            }),
            "pair" => tree
                .child(part, "key")
                .is_some_and(|key| tree.is(key, "computed_property_name")),
            _ => false,
        })
    }

    fn keys(&self, object: At) -> impl Iterator<Item = &'s str> {
        let keys = members(self.program, object).list.into_iter();
        keys.map(|(key, _)| key)
    }

    fn member(&self, module: &Module<'s>, at: At, object: At, key: &'s str) -> Option<Role<'s>> {
        if is_list(key) {
            return Some(Role::Calls);
        }
        if let Some(role) = self.of(object) {
            return part(&role, key);
        }
        let tree = &module.tree;
        if is_a_list(tree, object.node) {
            return None;
        }
        // `call.function.name` beside `call.function.arguments`, wherever the call comes from.
        let inner = module.bare(object.node);
        if matches!(key, "name" | "arguments")
            && tree.is(inner, "member_expression")
            && tree
                .child(inner, "property")
                .is_some_and(|p| tree.text(p) == "function")
            && self.reads_function_arguments(module, at.node)
        {
            return part(&Role::Call, key);
        }
        // `const call = { name: block.name, input: block.input }`.
        match self.program.value(at) {
            Value::Code(value) if value != at => {
                let role = self.of(value)?;
                Some(self.set_since(at.file, key, role))
            }
            // `options.body` of a function that is called with `{ body: args }`.
            Value::Param(file, param) if file == at.file && !param.path.is_empty() => {
                let node = param.function;
                let given = self.given_by_callers(At { file, node }, &param);
                let given = given.map(|role| self.set_since(at.file, key, role));
                given.or_else(|| self.carried(module, at, object, key))
            }
            _ => self
                .of_result(object, key)
                .or_else(|| self.carried(module, at, object, key)),
        }
    }

    /// Whether the function around `node` reads `<something>.function.arguments`.
    fn reads_function_arguments(&self, module: &Module<'s>, node: NodeId) -> bool {
        let tree = &module.tree;
        let around = module.function_of(node).unwrap_or(tree.root());
        let (start, end) = tree.span(around);
        module.members_called("arguments").iter().any(|n| {
            let (from, to) = tree.span(*n);
            start <= from
                && to <= end
                && tree.child(*n, "object").is_some_and(|o| {
                    let text = tree.text(o);
                    text.ends_with(".function") || text.ends_with("?.function")
                })
        })
    }

    fn called(&self, module: &Module<'s>, at: At) -> Option<Role<'s>> {
        let tree = &module.tree;
        let here = |node| At {
            file: at.file,
            node,
        };
        let first = module.arguments(at.node).first().copied().map(here);
        let callee = module.bare(tree.child(at.node, "function")?);
        if tree.is(callee, "member_expression") {
            let on = here(tree.child(callee, "object")?);
            let method = tree.text(tree.child(callee, "property")?);
            if method == "parse" && tree.text(on.node) == "JSON" {
                return match self.of(first?) {
                    Some(Role::Raw) => Some(Role::Args(Added::default())),
                    None if is_mended(self.program, self, first?) => {
                        Some(Role::Args(Added::default()))
                    }
                    other => other,
                };
            }
            if method == "assign" && tree.text(on.node) == "Object" {
                return self.assigned(module, at);
            }
            // `Object.fromEntries(Object.entries(args))` has the same keys.
            if method == "fromEntries" && tree.text(on.node) == "Object" {
                return self.copied(&put_together(module, first?)?, None);
            }
            match method {
                "parse" | "parseAsync" | "safeParse" | "safeParseAsync" => {
                    let checks = first.and_then(|first| self.of(first));
                    if let Some(role) = checks.filter(Role::is_whole) {
                        let added = match role {
                            Role::Args(added) => added,
                            _ => Added::default(),
                        };
                        return Some(if method.starts_with("safe") {
                            Role::Result(on, added)
                        } else {
                            Role::Checked(on, added)
                        });
                    }
                }
                "find" | "findLast" | "filter" => {
                    let picks = first.is_some_and(|f| self.compares_type(module, f.node, None));
                    if picks || self.of(on) == Some(Role::Calls) {
                        return Some(if method == "filter" {
                            Role::Calls
                        } else {
                            Role::Call
                        });
                    }
                }
                "at" | "shift" | "pop" if self.of(on) == Some(Role::Calls) => {
                    return Some(Role::Call);
                }
                "slice" | "splice" | "toReversed" | "concat"
                    if self.of(on) == Some(Role::Calls) =>
                {
                    return Some(Role::Calls);
                }
                _ => {}
            }
        }
        if tree.text(callee) == "structuredClone" {
            return self.of(first?);
        }
        // `parseArguments(call.function.arguments)`.
        let function = self.callee(at)?;
        // `clean(value)` inside of `clean` gets a part of what `clean` was called with.
        let is_within = function.file == at.file && {
            let (from, to) = tree.span(function.node);
            let (start, end) = tree.span(at.node);
            from <= start && end <= to
        };
        if is_within {
            first.and_then(|first| self.of(first))?;
        }
        if let Some(role) = self.handed_on(module, at, function) {
            return role;
        }
        let returns = self.program.returns(function).into_iter();
        let mut returns = returns.filter(|r| self.checks_what_it_gets(module, at, function, *r));
        returned(returns.by_ref().filter_map(|r| self.of(r)))
    }

    /// Whether the code in `node` compares the `type` of `name`, or of anything when no name is
    /// given, with the type of a tool call.
    fn compares_type(&self, module: &Module<'s>, node: NodeId, name: Option<&str>) -> bool {
        let tree = &module.tree;
        let is_type = |n: NodeId| {
            let n = module.bare(n);
            tree.is(n, "member_expression")
                && tree
                    .child(n, "property")
                    .is_some_and(|p| tree.text(p) == "type")
                && name.is_none_or(|name| {
                    tree.child(n, "object")
                        .is_some_and(|o| tree.text(o) == name)
                })
        };
        let is_call = |n: NodeId| tree.is(n, "string") && is_call_type(plain_key(tree.text(n)));
        tree.subtree(node).any(|n| match tree.kind(n) {
            "binary_expression" => match (tree.child(n, "left"), tree.child(n, "right")) {
                (Some(l), Some(r)) => (is_type(l) && is_call(r)) || (is_call(l) && is_type(r)),
                _ => false,
            },
            "switch_statement" => {
                tree.child(n, "value").is_some_and(is_type)
                    && tree.child(n, "body").is_some_and(|body| {
                        tree.children(body)
                            .filter_map(|c| tree.child(c, "value"))
                            .any(is_call)
                    })
            }
            _ => false,
        })
    }

    fn name(&self, module: &Module<'s>, at: At) -> Option<Role<'s>> {
        let tree = &module.tree;
        let name = tree.text(at.node);
        let key = module.key_of(name, at.node)?;
        let here = |node| At {
            file: at.file,
            node,
        };
        let binding = module.binding_at(key)?;
        let declared = match binding {
            Binding::Value(node) => self
                .of(here(*node))
                .or_else(|| keeps_calls(self, module, key, here(*node)).then_some(Role::Calls))
                .or_else(|| self.filled(module, key, here(*node))),
            Binding::Taken { from, path } => match path.last() {
                Some(key) if is_list(key) => Some(Role::Calls),
                _ => self
                    .of(here(*from))
                    .and_then(|role| path.iter().try_fold(role, |role, key| part(&role, key)))
                    .or_else(|| match path.as_slice() {
                        [key] => self.of_result(here(*from), key),
                        _ => None,
                    }),
            },
            Binding::Param(param) => self.param(module, at, param, name),
            Binding::Other if tree.is(key.0, "for_in_statement") => {
                self.loop_variable(module, here(key.0), name)
            }
            _ => self.rest(module, at),
        };
        let declared = declared.or_else(|| self.taken_apart(module, binding, here(key.0), name));
        // `let args; try { args = JSON.parse(...) } catch { ... }`.
        let given: Vec<(NodeId, NodeId)> = module
            .places_of(key)
            .iter()
            .map(|place| (*place, tree.parent(*place)))
            .filter(|(place, parent)| {
                tree.is(*parent, "assignment_expression")
                    && tree.child(*parent, "left") == Some(*place)
            })
            .filter_map(|(_, parent)| Some((parent, tree.child(parent, "right")?)))
            .collect();
        let reached = Reached::new(tree, at.node, key.0);
        let renews: Vec<NodeId> = given.iter().map(|(assignment, _)| *assignment).collect();
        // `if (typeof args === "string") args = JSON.parse(args)`: from there on they are parsed.
        let is_parsed = |(assignment, value): &(NodeId, NodeId)| {
            reached.after(*assignment, &renews) != Before::Never
                && matches!(self.of(here(*value)), Some(Role::Args(_)))
        };
        let declared = declared.filter(|role| *role != Role::Raw || !given.iter().any(is_parsed));
        let is_declared = declared.is_some();
        let is_by_now = |(assignment, _): &&(NodeId, NodeId)| {
            reached.after(*assignment, &renews) != Before::Never
        };
        let role = |(_, value): &(NodeId, NodeId)| self.of(here(*value));
        // A value it gets only later says nothing, unless no other does.
        let found = declared
            .or_else(|| given.iter().filter(is_by_now).find_map(role))
            .or_else(|| given.iter().find_map(role))?;
        // The arguments of a call are an object, so nothing gets here with them.
        if found.is_whole() && is_a_list(tree, at.node) {
            return None;
        }
        // `result = args.id` in one branch says nothing about `result` in the next.
        let by_now = given.iter().filter(is_by_now).count();
        let is_one = by_now + usize::from(is_declared) == 1;
        if matches!(found, Role::Field(..)) && !is_one {
            return None;
        }
        let Role::Args(first) = found else {
            return Some(found);
        };
        // Only what stands before this place has set a key by now.
        let mut values: Vec<(Before, Added<&'s str>)> = Vec::new();
        let mut renewed: Vec<(NodeId, Added<&'s str>)> = Vec::new();
        if is_declared {
            values.push((Before::Always, first));
        }
        for (assignment, value) in &given {
            let when = reached.after(*assignment, &renews);
            if when == Before::Never {
                continue;
            }
            let keys = match self.of(here(*value)) {
                Some(Role::Args(added)) => Some(added),
                Some(role) if role.is_sifted() => Some(Added::default()),
                _ => None,
            };
            renewed.push((*assignment, keys.clone().unwrap_or_default()));
            values.extend(keys.map(|keys| (when, keys)));
        }
        let mut added = Added::of_values(&values);
        let writes = self.writes(at.file, key);
        for write in writes.iter() {
            added.write(reached.after(write.node, &renews), &write.keys);
        }
        let writes: Vec<_> = writes.iter().map(|w| (w.node, &w.keys)).collect();
        added.settle(&reached, &renewed, &writes);
        Some(Role::Args(added))
    }

    /// `const copy = {}; for (const [key, value] of Object.entries(args)) copy[key] = value`.
    fn filled(&self, module: &Module<'s>, name: Scoped<'s>, made: At) -> Option<Role<'s>> {
        let copy = copies::filled(module, name, made)?;
        self.copied(&copy, object(self.program, made))
    }

    /// A copy of the arguments has their fields, and those of `own`, which was there before.
    fn copied(&self, copy: &Copy, own: Option<At>) -> Option<Role<'s>> {
        let mut added = match self.of(copy.from)? {
            Role::Args(added) => added,
            role if role.is_sifted() => return Some(role),
            _ => return None,
        };
        if let Some(own) = own {
            self.keys(own).for_each(|key| added.set(key, false));
        }
        if !copy.is_same {
            added.set(ANY, false);
        }
        Some(Role::Args(added))
    }

    /// `rest` in `const { id, ...rest } = args` and in `({ id, ...rest }) => ...`: the arguments.
    fn rest(&self, module: &Module<'s>, name: At) -> Option<Role<'s>> {
        let pattern = pattern_of_rest(module, name.node)?;
        match self.of_pattern(
            module,
            At {
                node: pattern,
                ..name
            },
        )? {
            Role::Args(added) => Some(Role::Args(added)),
            Role::Checked(..) | Role::Sifted => Some(Role::Args(Added::default())),
            _ => None,
        }
    }

    /// What the pattern at `pattern` takes apart.
    fn of_pattern(&self, module: &Module<'s>, pattern: At) -> Option<Role<'s>> {
        let tree = &module.tree;
        let up = tree.parent(pattern.node);
        if tree.is(up, "variable_declarator") {
            let node = tree.child(up, "value")?;
            return self.of(At { node, ..pattern });
        }
        let function = module.function_of(pattern.node)?;
        let index = (0..MAX_DEPTH).find(|index| {
            let own = parameter_name(module, function, *index);
            own.is_some_and(|(_, own)| own == pattern.node)
        })?;
        let whole = Param {
            function,
            index,
            path: Vec::new(),
            default: None,
        };
        self.param(module, pattern, &whole, "")
    }

    /// The field that the pattern at `inner` takes apart: `definition` in
    /// `const { berth, definition: { filter } } = args`. With whether it has a default.
    pub(super) fn field_apart(
        &self,
        module: &Module<'s>,
        inner: At,
    ) -> Option<(&'s str, By, bool)> {
        let tree = &module.tree;
        let up = tree.parent(inner.node);
        let has_default = tree.is(up, "assignment_pattern") && tree.field(inner.node) == "left";
        let pair = if has_default { tree.parent(up) } else { up };
        if !tree.is(pair, "pair_pattern") {
            return None;
        }
        let key = tree.child(pair, "key")?;
        let key = (!tree.is(key, "computed_property_name")).then(|| plain_key(tree.text(key)))?;
        let around = At {
            node: tree.parent(pair),
            ..inner
        };
        match self.of_pattern(module, around)? {
            Role::Args(added) => Some((key, added.by(key)?, has_default)),
            _ => None,
        }
    }

    /// Whether a pattern takes the arguments apart without hiding what is left over. What a pattern
    /// inside leaves over is of one field: `{ berth, query: { sort, ...query } }`.
    pub(super) fn shows_rest(&self, module: &Module<'s>, pattern: At) -> bool {
        let tree = &module.tree;
        tree.children(pattern.node)
            .all(|part| match tree.kind(part) {
                // `{ [PROJECT]: _, ...rest }`: `PROJECT` is a text of the code.
                "pair_pattern" => tree.child(part, "key").is_none_or(|key| {
                    !tree.is(key, "computed_property_name")
                        || tree.children(key).next().is_some_and(|name| {
                            constant(
                                self.program,
                                At {
                                    node: name,
                                    ..pattern
                                },
                            )
                            .is_some()
                        })
                }),
                "rest_pattern" => tree.children(part).next().is_some_and(|name| {
                    self.of(At {
                        node: name,
                        ..pattern
                    })
                    .is_some()
                }),
                _ => true,
            })
    }

    /// Where code writes to the object `name` holds: `args.userId = ...`,
    /// `Object.assign(args, { userId })`, and a call of a function that does it.
    fn writes(&self, file: FileId, name: Scoped<'s>) -> Rc<Vec<Write<'s>>> {
        if let Some(known) = self.writes.borrow().get(&(file, name)) {
            return Rc::clone(known);
        }
        let found = Rc::new(self.written(file, name, MAX_ADDING));
        let mut writes = self.writes.borrow_mut();
        writes.insert((file, name), Rc::clone(&found));
        found
    }

    fn written(&self, file: FileId, name: Scoped<'s>, left: usize) -> Vec<Write<'s>> {
        let (Some(module), Some(left)) = (self.program.module(file), left.checked_sub(1)) else {
            return Vec::new();
        };
        let places = module.places_of(name).iter();
        let writes = places.map(|place| Write {
            node: module.tree.parent(module.tree.parent(*place)),
            keys: self.set_at(file, module, *place, left),
        });
        writes.filter(|write| !write.keys.is_empty()).collect()
    }

    /// The keys that the code around `place` sets in the object there.
    fn set_at(
        &self,
        file: FileId,
        module: &Module<'s>,
        place: NodeId,
        left: usize,
    ) -> Added<&'s str> {
        let tree = &module.tree;
        let here = |node| At { node, file };
        let up = tree.parent(place);
        let around = tree.parent(up);
        let mut keys = Added::default();
        match tree.kind(up) {
            "member_expression" | "subscript_expression"
                if tree.field(up) == "left"
                    && matches!(
                        tree.kind(around),
                        "assignment_expression" | "augmented_assignment_expression"
                    ) =>
            {
                let key = tree
                    .child(up, "property")
                    .or_else(|| tree.child(up, "index").filter(|i| tree.is(*i, "string")));
                // `args.count += 1` and `args.lang ||= "en"` read what the model gave first.
                let is_new = tree.is(around, "assignment_expression");
                match key {
                    Some(key) => keys.set(plain_key(tree.text(key)), is_new),
                    // What the model gave, under its own name.
                    None if copies::is_filled_at(module, here(place)) => {}
                    None => keys.set(ANY, false),
                }
            }
            "arguments" => {
                let arguments = module.arguments(around);
                let callee = tree.child(around, "function").map(|c| tree.text(c));
                if callee == Some("Object.assign") {
                    for more in arguments.iter().skip(1) {
                        match object(self.program, here(*more)) {
                            Some(object) => keys.set_all(self.keys(object)),
                            None => keys.set(ANY, false),
                        }
                    }
                } else if let Some(index) = arguments.iter().position(|a| *a == place) {
                    keys = self.set_by(here(around), index, left);
                }
            }
            _ => {}
        }
        keys
    }

    /// The keys that the function which `call` runs sets in the object it gets as argument `index`.
    fn set_by(&self, call: At, index: usize, left: usize) -> Added<&'s str> {
        let mut keys = Added::default();
        let Some(function) = self.callee(call) else {
            return keys;
        };
        let name = self.program.module(function.file).and_then(|module| {
            let tree = &module.tree;
            let list = tree.child(function.node, "parameters")?;
            let written = tree.children(list).nth(index)?;
            let pattern = tree.child(written, "pattern").unwrap_or(written);
            tree.is(pattern, "identifier")
                .then(|| (tree, tree.text(pattern)))
        });
        if let Some((tree, name)) = name {
            let writes = self.written(function.file, (function.node, name), left);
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

    /// `for (const call of calls)`, also with a pattern in place of the name.
    fn loop_variable(&self, module: &Module<'s>, each: At, name: &'s str) -> Option<Role<'s>> {
        let tree = &module.tree;
        let left = tree.child(each.node, "left")?;
        let right = At {
            file: each.file,
            node: tree.child(each.node, "right")?,
        };
        let is_call = self.of(right) == Some(Role::Calls)
            || self.compares_type(module, each.node, Some(tree.text(left)));
        if !is_call {
            return None;
        }
        let role = Role::Call;
        if tree.is(left, "identifier") {
            return Some(role);
        }
        // Only the first level of a pattern: `{ name, input }`.
        tree.children(left).find_map(|part_of| {
            let (key, to) = match tree.kind(part_of) {
                "shorthand_property_identifier_pattern" => (part_of, part_of),
                "pair_pattern" => (tree.child(part_of, "key")?, tree.child(part_of, "value")?),
                _ => return None,
            };
            (tree.text(to) == name).then(|| part(&role, plain_key(tree.text(key))))?
        })
    }

    fn param(
        &self,
        module: &Module<'s>,
        at: At,
        param: &Param<'s>,
        name: &'s str,
    ) -> Option<Role<'s>> {
        let function = At {
            file: at.file,
            node: param.function,
        };
        let along = |role: Role<'s>| {
            param
                .path
                .iter()
                .try_fold(role, |role, key| part(&role, key))
        };
        if let Some(role) = self.handed.borrow().get(&(function, param.index)).cloned() {
            return along(role);
        }
        if param.index == 0 && self.handlers.takes_a_call(function) {
            return along(Role::Message);
        }
        if let Some(role) = self.item_of_list(module, function, param) {
            return along(role);
        }
        if let Some(role) = self.given_by_callers(function, param) {
            // What takes an object gets one, wherever the text was parsed.
            let is_object = role == Role::Raw && is_typed_as_object(module, param);
            return Some(if is_object {
                Role::Args(Added::default())
            } else {
                role
            });
        }
        let is_call = (param.index == 0 && !self.goes_through(function).is_empty())
            || self.has_type_of_call(module, param)
            || (param.path.is_empty() && self.compares_type(module, param.function, Some(name)));
        if is_call {
            along(Role::Call)
        } else {
            None
        }
    }

    /// `calls.map((call) => ...)`, or a list whose items the callback asks for their type.
    fn item_of_list(
        &self,
        module: &Module<'s>,
        function: At,
        param: &Param<'s>,
    ) -> Option<Role<'s>> {
        let tree = &module.tree;
        let arguments = tree.parent(function.node);
        if param.index != 0 || !tree.is(arguments, "arguments") {
            return None;
        }
        let callee = tree.child(tree.parent(arguments), "function")?;
        if !tree.is(callee, "member_expression") {
            return None;
        }
        let method = tree.text(tree.child(callee, "property")?);
        let list = At {
            file: function.file,
            node: tree.child(callee, "object")?,
        };
        (matches!(
            method,
            "map" | "forEach" | "flatMap" | "filter" | "find" | "some" | "every"
        ) && self.of(list) == Some(Role::Calls))
        .then_some(Role::Call)
    }

    /// What the code that calls the function gives this parameter. Keys that any of the callers
    /// adds to the arguments count as added. When one gives a field and another gives something
    /// else, what the function reads belongs to neither of them, unless the other gives all of the
    /// arguments: then it may be a field of them.
    fn given_by_callers(&self, function: At, param: &Param<'s>) -> Option<Role<'s>> {
        let mut found: Option<Role<'s>> = None;
        for call in self.callers_of(function) {
            let Some(module) = self.program.module(call.file) else {
                continue;
            };
            let arguments: Vec<At> = module
                .arguments(call.node)
                .into_iter()
                .map(|node| At {
                    file: call.file,
                    node,
                })
                .collect();
            let whole = arguments
                .get(param.index)
                .and_then(|a| self.of(*a))
                .and_then(|role| {
                    param
                        .path
                        .iter()
                        .try_fold(role, |role, key| part(&role, key))
                });
            // `call({ body: args })` for `options.body`.
            let written = || {
                let (key, rest) = param.path.split_first()?;
                let object = object(self.program, *arguments.get(param.index)?)?;
                let role = self.of(members(self.program, object).get(key)?)?;
                rest.iter().try_fold(role, |role, key| part(&role, key))
            };
            let role = whole.or_else(written).or_else(|| {
                let wanted = ParamRef::new(function.file, param);
                match given(self.program, &wanted, &arguments) {
                    Given::Code(at) => self.of(at),
                    _ => None,
                }
            });
            found = match (found, role) {
                (Some(Role::Args(mut all)), Some(Role::Args(more))) => {
                    all.join(more);
                    Some(Role::Args(all))
                }
                (None, role) => role,
                (Some(Role::Raw), Some(Role::Args(all))) => Some(Role::Args(all)),
                (Some(one), Some(other)) if one.is_sifted() && other.is_sifted() => {
                    Some(if one == other { one } else { Role::Sifted })
                }
                // One that is not checked may bring any field.
                (Some(one), Some(Role::Args(all))) if one.is_sifted() => Some(Role::Args(all)),
                (Some(Role::Args(mut all)), Some(Role::Field(..)))
                | (Some(Role::Field(..)), Some(Role::Args(mut all))) => {
                    all.set(OTHERS, false);
                    Some(Role::Args(all))
                }
                (Some(one), Some(Role::Field(..))) | (Some(Role::Field(..)), Some(one))
                    if one.is_sifted() =>
                {
                    let mut all = Added::default();
                    all.set(OTHERS, false);
                    Some(Role::Args(all))
                }
                (Some(one), Some(other))
                    if one != other
                        && [&one, &other].iter().any(|r| matches!(r, Role::Field(..))) =>
                {
                    // One further on may give all of the arguments.
                    Some(Role::Field(NO_NAME, By::Others))
                }
                (found, _) => found,
            };
        }
        found.filter(|role| !matches!(role, Role::Field(NO_NAME, _)))
    }

    /// Whether code changes the list, the table or the object made at `made`.
    pub(super) fn is_changed(&self, made: At) -> bool {
        self.held.changed.has(self.program, made)
    }

    /// Whether code may give the object made at `made` something else under `key`.
    pub(super) fn is_key_changed(&self, made: At, key: &str) -> bool {
        self.held.changed.has_key(self.program, made, key)
    }

    pub(super) fn held(&self) -> &Held<'s> {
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
    pub(super) fn callers_of(&self, function: At) -> &[At] {
        self.held.callers_of(self.program, function)
    }

    /// The calls that give `function` the tool calls of a list one by one: `calls.map(run)`.
    pub(super) fn goes_through(&self, function: At) -> Vec<At> {
        let calls = self.lists().of(function).iter();
        let calls = calls.filter(|call| self.is_list_of_calls(**call));
        calls.copied().collect()
    }

    /// The function that gets each tool call of a list at `call`.
    pub(super) fn gets_each(&self, call: At) -> Option<At> {
        let function = self.lists().function(call)?;
        self.is_list_of_calls(call).then_some(function)
    }

    fn lists(&self) -> &Lists {
        self.lists.get_or_init(|| Lists::read(self.program))
    }

    fn is_list_of_calls(&self, call: At) -> bool {
        let module = self.program.module(call.file);
        let list = module.and_then(|module| list_of(module, call));
        list.is_some_and(|list| self.of(list) == Some(Role::Calls))
    }

    fn has_type_of_call(&self, module: &Module<'s>, param: &Param<'s>) -> bool {
        let Some(written) = parameter(module, param) else {
            return false;
        };
        module
            .tree
            .child(written, "type")
            .map(|t| module.tree.text(t))
            .is_some_and(|text| {
                let last = text.trim_start_matches(':').trim().rsplit('.').next();
                last.is_some_and(is_call_class)
            })
    }
}

/// Whether the type of a parameter says it is an object and no text.
fn is_typed_as_object(module: &Module<'_>, param: &Param<'_>) -> bool {
    let tree = &module.tree;
    let written = parameter(module, param).filter(|_| param.path.is_empty());
    let kind = written.and_then(|written| tree.child(written, "type"));
    kind.is_some_and(|kind| {
        let kind = tree.text(kind).trim_start_matches(':');
        !kind
            .split('|')
            .any(|one| matches!(one.trim(), "string" | "unknown" | "any"))
    })
}

/// The node of a function's list of parameters that declares `param`.
pub(super) fn parameter(module: &Module<'_>, param: &Param<'_>) -> Option<NodeId> {
    let tree = &module.tree;
    if !is_function(tree.kind(param.function)) {
        return None;
    }
    let list = tree.child(param.function, "parameters")?;
    tree.children(list).nth(param.index)
}

/// The node that declares parameter `index` of a function, and its name or pattern without a type
/// or a default.
pub(super) fn parameter_name(
    module: &Module<'_>,
    function: NodeId,
    index: usize,
) -> Option<(NodeId, NodeId)> {
    let tree = &module.tree;
    let written = match tree.child(function, "parameters") {
        Some(list) => tree.children(list).nth(index)?,
        None => tree.child(function, "parameter").filter(|_| index == 0)?,
    };
    let name = tree.child(written, "pattern").unwrap_or(written);
    Some((written, tree.child(name, "left").unwrap_or(name)))
}

/// The part `key` of a tool call or of its arguments.
fn part<'s>(role: &Role<'s>, key: &'s str) -> Option<Role<'s>> {
    match (role, key) {
        (Role::Call, key) => match words::part(key)? {
            Part::Name => Some(Role::Name),
            Part::Object => Some(Role::Args(Added::default())),
            Part::Text => Some(Role::Raw),
            Part::Inner => Some(Role::Call),
        },
        (Role::Message, "params") => Some(Role::Asked),
        (Role::Asked, "name") => Some(Role::Name),
        (Role::Asked, "arguments") => Some(Role::Args(Added::default())),
        (Role::Around(around), key) => (*around == key).then(|| Role::Args(Added::default())),
        (Role::Result(schema, added), "data") => Some(Role::Checked(*schema, added.clone())),
        (Role::Args(added), key) => added.by(key).map(|by| Role::Field(key, by)),
        (Role::Checked(_, added), key) => added.by(key).map(|by| Role::Field(key, by)),
        (Role::Sifted, key) => Some(Role::Field(key, By::Model)),
        _ => None,
    }
}
