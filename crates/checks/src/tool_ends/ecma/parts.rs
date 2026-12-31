//! Where the description of a tool, or a part of it, stands after it was written.

mod around;
mod used;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};

use super::held::Held;
use super::objects::{members, object};
use super::protocol::Handlers;
use crate::client_server::syntax::module::{is_function, Binding, Module, Param};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, FileId, Program, Value};
use crate::client_server::Place;
use crate::tool_ends::form::{Described, Unsure};
use crate::tool_ends::parts::{open, Level, Named, Opens, Part, SCHEMAS, TOOLS};
use crate::tool_ends::quick::ByPlace;
use crate::tool_ends::reasons::CHANGED;

/// Expressions followed into one another.
const MAX_DEPTH: usize = 40;

/// What the language does with a list, and what it gives the function it is handed.
const READS_LIST: &[&str] = &[
    "map",
    "flatMap",
    "forEach",
    "filter",
    "find",
    "findLast",
    "findIndex",
    "some",
    "every",
    "slice",
    "concat",
    "at",
    "includes",
    "indexOf",
    "join",
    "push",
    "unshift",
    "values",
    "entries",
    "keys",
    "get",
    "has",
    "set",
];
/// Those that give one tool back, and those that give a list.
const GIVES_TOOL: &[&str] = &["find", "findLast", "at", "get"];
const GIVES_LIST: &[&str] = &["filter", "slice", "concat", "values"];

/// Where the code takes something out of a described tool, whichever it is.
#[derive(Default)]
pub(super) struct OfTools {
    /// `tool.args`.
    pub(super) schemas: HashSet<At>,
    /// `tool.confirm(args)`, beside the call that runs it, with the tools it may be.
    pub(super) calls: HashMap<At, BTreeSet<usize>>,
}

struct Parts<'p, 's> {
    program: &'p Program<'s>,
    /// Functions that a server answers with.
    answers: &'p HashSet<At>,
    /// The descriptions, and the objects they are made of.
    written: ByPlace<Part>,
    known: RefCell<ByPlace<Option<Part>>>,
    /// Functions that a list is handed to: `tools.map(convert)`.
    callbacks: HashMap<At, Part>,
    held: &'p Held<'s>,
    /// What the change that is looked at names.
    named: Named,
    depth: Cell<usize>,
}

/// Leave the tools open whose description is changed later, or goes where it is not followed.
/// `written` says where each of them stands, and `own` which hold their code. `keys`:
/// where these hold more functions. Gives back the objects that are made of one, and what the code
/// takes out of one.
pub(super) fn read<'s>(
    program: &Program<'s>,
    (handlers, held): (&Handlers, &Held<'s>),
    (written, own, keys): (&HashMap<At, usize>, &HashSet<usize>, &BTreeSet<&str>),
    described: &mut [Described],
) -> (Vec<At>, OfTools) {
    if written.is_empty() {
        return Default::default();
    }
    let mut copies = Vec::new();
    let mut parts = Parts {
        program,
        answers: &handlers.answers,
        written: ByPlace::default(),
        known: RefCell::default(),
        callbacks: HashMap::new(),
        held,
        named: Named::default(),
        depth: Cell::new(0),
    };
    // Always in one order: what is found first can decide what is said.
    let mut written: Vec<_> = written.iter().collect();
    written.sort_unstable();
    for (at, tool) in written {
        parts.add(*at, Part::one(Level::Tool, *tool));
    }
    parts.callbacks();
    for (file, module) in program.files() {
        for node in module.tree.subtree(module.tree.root()) {
            let at = At { file, node };
            // Wrappers around it are walked over from the inside.
            if module.bare(node) != node {
                continue;
            }
            if parts.around(module, at, described) {
                continue;
            }
            let Some(part) = parts.of(at) else {
                continue;
            };
            if part.level == Level::Tool && module.tree.is(node, "object") {
                copies.push(at);
            }
            parts.named.give(described, None);
            if let Some((opens, reason)) = parts.used(module, at, &part) {
                let unsure = Unsure {
                    place: Place::of(program, at),
                    reason,
                };
                if parts.named.give(described, Some(&part)) {
                    continue;
                }
                // The two ends of these stand together. Only a change to the fields counts.
                let is_change = opens == Opens::Fields && unsure.reason == CHANGED;
                let mut part = part;
                part.tools.retain(|tool| is_change || !own.contains(tool));
                open(described, &part, opens, &unsure);
            }
        }
    }
    let of_tools = OfTools {
        schemas: parts.schemas_taken(),
        calls: parts.called_on_a_tool(keys, own),
    };
    (copies, of_tools)
}

impl<'s> Parts<'_, 's> {
    /// Remember where a description stands, with the objects inside it.
    fn add(&mut self, at: At, part: Part) {
        let inside: Vec<(At, Part)> = object(self.program, at)
            .filter(|found| *found == at)
            .map(|at| members(self.program, at).list)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(key, value)| {
                let part = part.clone().under(Some(key))?;
                match self.program.value(value) {
                    Value::Code(code) => {
                        let kind = self.program.kind(code);
                        matches!(kind, "object" | "array").then_some((code, part))
                    }
                    _ => None,
                }
            })
            .collect();
        let known = self.written.remove(&at);
        self.written
            .extend(Part::join(known, Some(part)).map(|part| (at, part)));
        for (at, part) in inside {
            self.add(at, part);
        }
    }

    /// The functions that get the tools of a list one by one, by their name.
    fn callbacks(&mut self) {
        let mut found = HashMap::new();
        for (file, module) in self.program.files() {
            for node in &module.calls {
                let call = At { file, node: *node };
                let Some((on, _)) = method(module, call) else {
                    continue;
                };
                let Some(first) = module.arguments(*node).first().copied() else {
                    continue;
                };
                let first = At { file, node: first };
                let Value::Code(function) = self.program.value(first) else {
                    continue;
                };
                if function != first && is_function(self.program.kind(function)) {
                    let part = self.of(on).filter(|part| part.level == Level::List);
                    found.extend(part.map(|part| (function, part.at(Level::Tool))));
                }
            }
        }
        self.callbacks = found;
        self.known.borrow_mut().clear();
    }

    /// The part of a description that the expression at `at` is.
    fn of(&self, at: At) -> Option<Part> {
        let module = self.program.module(at.file)?;
        let at = At {
            node: module.bare(at.node),
            ..at
        };
        if let Some(part) = self.written.get(&at) {
            return Some(part.clone());
        }
        if let Some(known) = self.known.borrow().get(&at) {
            return known.clone();
        }
        if self.depth.get() >= MAX_DEPTH {
            return None;
        }
        // A value made from itself is nothing more by going round once more.
        self.known.borrow_mut().insert(at, None);
        self.depth.set(self.depth.get() + 1);
        let found = self.look(module, at);
        self.depth.set(self.depth.get() - 1);
        self.known.borrow_mut().insert(at, found.clone());
        found
    }

    fn look(&self, module: &Module<'s>, at: At) -> Option<Part> {
        let tree = &module.tree;
        let here = |node| At { node, ..at };
        let child = |field| tree.child(at.node, field).map(here);
        match tree.kind(at.node) {
            "identifier" | "shorthand_property_identifier" => self.name(module, at),
            "member_expression" | "subscript_expression" => {
                // `tools.map` in `tools.map(..)` is a function.
                let is_method = tree.field(at.node) == "function"
                    && tree.is(tree.parent(at.node), "call_expression");
                if is_method {
                    return None;
                }
                match self.program.value(at) {
                    Value::Code(code) if code != at => self.of(code),
                    Value::Absent => None,
                    _ => self.of(child("object")?)?.under(key_of(module, at.node)),
                }
            }
            "array" => {
                let mut found = None;
                for node in tree.children(at.node) {
                    let (inner, is_spread) = match tree.is(node, "spread_element") {
                        true => (tree.children(node).next().unwrap_or(node), true),
                        false => (node, false),
                    };
                    let part = self.of(here(inner)).filter(|part| match part.level {
                        Level::List | Level::Tool => true,
                        Level::Fields => is_spread,
                        Level::Schema => false,
                    });
                    let part = part.map(|part| match part.level {
                        Level::Tool => part.at(Level::List),
                        _ => part,
                    });
                    found = Part::join(found, part);
                }
                found
            }
            "object" => {
                let entries = entries(module, at.node);
                let has_schema = entries.iter().any(|(entry, _)| match entry {
                    Entry::Key(key) => SCHEMAS.contains(key),
                    Entry::Spread => true,
                    Entry::Hidden => false,
                });
                let mut found: Option<Part> = None;
                for (entry, value) in entries {
                    let part = self.of(here(value)).and_then(|part| {
                        let level = match &entry {
                            Entry::Spread => part.level,
                            Entry::Key(key) => part.level.around(Some(key))?,
                            Entry::Hidden => part.level.around(None)?,
                        };
                        Some(part.at(level))
                    });
                    let is_name = has_schema && matches!(entry, Entry::Key("name"));
                    let part = part.or_else(|| is_name.then(|| self.of_name(here(value)))?);
                    found = Part::mix(found, part);
                }
                found
            }
            "ternary_expression" => Part::join(
                self.of(child("consequence")?),
                self.of(child("alternative")?),
            ),
            "binary_expression" => {
                let operator = tree.text(tree.child(at.node, "operator")?);
                matches!(operator, "??" | "||" | "&&")
                    .then(|| Part::join(self.of(child("left")?), self.of(child("right")?)))?
            }
            "call_expression" => self.called(module, at),
            // `new Map(tools.map((tool) => [tool.name, tool]))`.
            "new_expression" if is_collection(module, at.node) => {
                self.of(here(*module.arguments(at.node).first()?))
            }
            _ => None,
        }
    }

    /// What the program says an expression stands for.
    fn of_value(&self, at: At) -> Option<Part> {
        match self.program.value(at) {
            Value::Code(code) if code != at => self.of(code),
            Value::Param(file, param) => self.param(file, &param),
            _ => None,
        }
    }

    fn name(&self, module: &Module<'s>, at: At) -> Option<Part> {
        let tree = &module.tree;
        let here = |node| At { node, ..at };
        let name = tree.text(at.node);
        let key = module.key_of(name, at.node)?;
        let mut found = match module.binding_at(key)? {
            Binding::Value(node) => self.of(here(*node)),
            Binding::Taken { from, path } => {
                let from = self.of(here(*from));
                let taken = path
                    .iter()
                    .try_fold(from?, |part, key| part.under(Some(key)));
                taken.or_else(|| self.of_value(at))
            }
            Binding::Param(param) => self.param(at.file, param),
            Binding::Import { .. } => self.of_value(at),
            Binding::Other if tree.is(key.0, "for_in_statement") => {
                let left = tree.child(key.0, "left")?;
                let from = self.of(here(tree.child(key.0, "right")?))?;
                let element = (from.level == Level::List).then(|| from.at(Level::Tool))?;
                path_to(module, left, name)
                    .into_iter()
                    .try_fold(element, |part, key| part.under(Some(key)))
            }
            _ => None,
        };
        for place in module.places_of(key) {
            let up = tree.parent(*place);
            let around = tree.parent(up);
            let field = tree.field(*place);
            if field == "left" && tree.is(up, "assignment_expression") {
                let part = tree.child(up, "right").and_then(|node| self.of(here(node)));
                found = Part::join(found, part);
            } else if field == "object" && tree.field(up) == "left" {
                // `registry[tool.name] = tool`.
                let part = tree.child(around, "right").and_then(|n| self.of(here(n)));
                let part = part.filter(|part| part.level <= Level::Tool);
                found = Part::join(found, part.map(|part| part.at(Level::List)));
            } else if field == "object" && tree.field(up) == "function" {
                // `list.push(tool)`, `registry.set(tool.name, tool)`.
                let method = tree.child(up, "property").map(|p| tree.text(p));
                if matches!(method, Some("push" | "unshift" | "set")) {
                    for node in module.arguments(around) {
                        let inner = match tree.is(node, "spread_element") {
                            true => tree.children(node).next().unwrap_or(node),
                            false => node,
                        };
                        let part = self.of(here(inner)).filter(|p| p.level <= Level::Tool);
                        found = Part::join(found, part.map(|part| part.at(Level::List)));
                    }
                }
            }
        }
        found
    }

    fn param(&self, file: FileId, param: &Param<'s>) -> Option<Part> {
        let function = At {
            file,
            node: param.function,
        };
        let module = self.program.module(file)?;
        let mut found = None;
        if let Some(part) = self.callbacks.get(&function).filter(|_| param.index == 0) {
            found = Some(part.clone());
        }
        // A function written where a list takes it.
        if let Some((call, name)) = handed_to(module, function) {
            let index = usize::from(name == "reduce");
            let on = method(module, call).and_then(|(on, _)| self.of(on));
            let on = on.filter(|part| part.level == Level::List && param.index == index);
            found = Part::join(found, on.map(|part| part.at(Level::Tool)));
        }
        for call in self.held.callers_of(self.program, function) {
            let given = self.program.module(call.file)?.arguments(call.node);
            let part = given.get(param.index).and_then(|node| {
                self.of(At {
                    node: *node,
                    ..*call
                })
            });
            found = Part::join(found, part);
        }
        param
            .path
            .iter()
            .try_fold(found?, |part, key| part.under(Some(key)))
    }

    fn called(&self, module: &Module<'s>, call: At) -> Option<Part> {
        let tree = &module.tree;
        let here = |node| At { node, ..call };
        let arguments = module.arguments(call.node);
        let first = arguments.first().copied().map(here);
        let callee = module.bare(tree.child(call.node, "function")?);
        let all = || {
            let given = arguments.iter().map(|node| self.of(here(*node)));
            given.fold(None, Part::join)
        };
        if tree.text(callee) == "structuredClone" {
            return self.of(first?);
        }
        if let Some((on, name)) = method(module, call) {
            match (tree.text(on.node), name) {
                ("Object", "assign") => return all(),
                ("Object", "values" | "entries" | "freeze") | ("Array", "from") => {
                    return self.of(first?);
                }
                // A copy by way of a text.
                ("JSON", "parse") => {
                    let inner = At {
                        node: module.bare(first?.node),
                        ..call
                    };
                    let is_text = tree
                        .child(inner.node, "function")
                        .is_some_and(|f| tree.text(f) == "JSON.stringify");
                    let copied = module.arguments(inner.node).first().copied();
                    return is_text.then(|| self.of(here(copied?)))?;
                }
                _ => {}
            }
            let part = self.of(on);
            if name == "concat" {
                let all = all().filter(|part| part.level <= Level::Tool);
                return Part::join(part, all.map(|part| part.at(Level::List)));
            }
            if let Some(part) = part.filter(|part| part.level == Level::List) {
                if GIVES_TOOL.contains(&name) {
                    return Some(part.at(Level::Tool));
                }
                if GIVES_LIST.contains(&name) || name == "entries" {
                    return Some(part);
                }
                if matches!(name, "map" | "flatMap" | "reduce") {
                    let Value::Code(function) = self.program.value(first?) else {
                        return None;
                    };
                    let made = self.given_back(function)?;
                    return (made.level <= Level::Tool).then(|| made.at(Level::List));
                }
                return None;
            }
        }
        self.given_back(self.held.callee(self.program, call)?)
    }

    fn given_back(&self, function: At) -> Option<Part> {
        let returns = self.program.returns(function);
        returns
            .into_iter()
            .map(|at| self.of(at))
            .fold(None, Part::join)
    }

    /// The tool whose name an expression is: `tool.name`.
    fn of_name(&self, at: At) -> Option<Part> {
        let module = self.program.module(at.file)?;
        let tree = &module.tree;
        let node = module.bare(at.node);
        let here = |node| At { node, ..at };
        let whole = if let Some(on) = tree.child(node, "object") {
            let is_name = key_of(module, node) == Some("name");
            is_name.then(|| self.of(here(on)))?
        } else {
            // `({ name }) => ({ name })`: the key taken from a tool.
            let key = module.key_of(tree.text(node), node)?;
            match module.binding_at(key)? {
                Binding::Param(param) if param.path == ["name"] => {
                    let whole = Param {
                        path: Vec::new(),
                        ..param.clone()
                    };
                    self.param(at.file, &whole)
                }
                Binding::Taken { from, path } if path == &["name"] => self.of(here(*from)),
                _ => None,
            }
        };
        whole.filter(|part| part.level == Level::Tool)
    }
}

/// One entry of an object.
enum Entry<'s> {
    Key(&'s str),
    Spread,
    /// Its key is made while the app runs.
    Hidden,
}

/// The entries of an object literal, with their values.
fn entries<'s>(module: &Module<'s>, object: NodeId) -> Vec<(Entry<'s>, NodeId)> {
    let tree = &module.tree;
    let entry = |node| match tree.kind(node) {
        "pair" => {
            let key = tree.child(node, "key")?;
            let entry = match tree.is(key, "computed_property_name") {
                true => Entry::Hidden,
                false => Entry::Key(plain_key(tree.text(key))),
            };
            Some((entry, tree.child(node, "value")?))
        }
        "shorthand_property_identifier" => Some((Entry::Key(tree.text(node)), node)),
        "spread_element" => Some((Entry::Spread, tree.children(node).next()?)),
        _ => None,
    };
    tree.children(object).filter_map(entry).collect()
}

/// The key of `x.key` and `x["key"]`.
fn key_of<'s>(module: &Module<'s>, member: NodeId) -> Option<&'s str> {
    let tree = &module.tree;
    let index = || {
        tree.child(member, "index")
            .filter(|index| tree.is(*index, "string"))
    };
    let key = tree.child(member, "property").or_else(index)?;
    Some(plain_key(tree.text(key)))
}

/// The object and the name of the method a call calls.
fn method<'s>(module: &Module<'s>, call: At) -> Option<(At, &'s str)> {
    let tree = &module.tree;
    let callee = module.bare(tree.child(call.node, "function")?);
    let on = tree.child(callee, "object")?;
    let name = tree.child(callee, "property")?;
    Some((At { node: on, ..call }, tree.text(name)))
}

/// `new Map(..)` and `new Set(..)`.
fn is_collection(module: &Module<'_>, call: NodeId) -> bool {
    let made = module.tree.child(call, "constructor");
    made.is_some_and(|made| matches!(module.tree.text(made), "Map" | "Set"))
}

/// The method call that a function is written for: `list.map((x) => ..)`.
fn handed_to<'s>(module: &Module<'s>, function: At) -> Option<(At, &'s str)> {
    let tree = &module.tree;
    let arguments = tree.parent(function.node);
    let call = At {
        node: tree.parent(arguments),
        ..function
    };
    let (_, name) = method(module, call).filter(|_| tree.is(arguments, "arguments"))?;
    (READS_LIST.contains(&name) || name == "reduce").then_some((call, name))
}

/// Whether every name of a pattern is followed: no place in a list and no key made at run time.
fn is_followed(module: &Module<'_>, pattern: NodeId) -> bool {
    let tree = &module.tree;
    !tree
        .subtree(pattern)
        .any(|n| matches!(tree.kind(n), "array_pattern" | "computed_property_name"))
}

/// The keys that lead to `name` in a pattern.
fn path_to<'s>(module: &Module<'s>, pattern: NodeId, name: &str) -> Vec<&'s str> {
    let tree = &module.tree;
    let found = tree.subtree(pattern).find(|n| {
        tree.text(*n) == name && tree.field(*n) != "key" && tree.children(*n).next().is_none()
    });
    let mut path = Vec::new();
    let mut node = found.unwrap_or(pattern);
    if tree.is(node, "shorthand_property_identifier_pattern") {
        path.push(tree.text(node));
    }
    for _ in 0..MAX_DEPTH {
        if node == pattern {
            break;
        }
        node = tree.parent(node);
        if let Some(key) = tree.child(node, "key") {
            path.push(plain_key(tree.text(key)));
        }
    }
    path.reverse();
    path
}
