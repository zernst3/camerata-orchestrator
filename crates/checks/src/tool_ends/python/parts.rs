//! Where the description of a tool, or a part of it, stands after it was written.

mod objects;
mod used;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use super::dicts::{bare, dict, first_argument, holds_a_value, is_dict, members, outside};
use super::held::Held;
use super::protocol::Handlers;
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::{At, FileId};
use crate::extract::python_program::{is_function, Bound, Name, PythonProgram, Value};
use crate::tool_ends::form::{Described, Unsure};
use crate::tool_ends::parts::{open, Level, Named, Part, SCHEMAS, TOOLS};
use crate::tool_ends::quick::ByPlace;

/// Expressions followed into one another.
const MAX_DEPTH: usize = 40;

/// Functions of Python that give back what they get, or its items in another order.
const SAME: &[&str] = &[
    "builtins.list",
    "builtins.tuple",
    "builtins.sorted",
    "builtins.reversed",
    "builtins.iter",
    "copy.copy",
    "copy.deepcopy",
];

struct Parts<'p, 's> {
    program: &'p PythonProgram<'s>,
    /// Functions that a server answers with.
    answers: &'p HashSet<At>,
    /// The descriptions, and the dicts they are made of.
    written: ByPlace<Part>,
    known: RefCell<ByPlace<Option<Part>>>,
    /// What each name holds, and each field. Only what was asked for by itself: in the middle of a
    /// question some answers are missing.
    names: RefCell<HashMap<(FileId, Name<'s>), Option<Part>>>,
    held_as: RefCell<HashMap<&'s str, Option<Part>>>,
    given_back: RefCell<ByPlace<Option<Part>>>,
    /// Functions that get the items of a list one by one: `map(convert, TOOLS)`.
    callbacks: HashMap<At, Part>,
    /// The methods that give a description back, by their names: `tool.to_params()`.
    methods: HashMap<&'s str, Vec<At>>,
    /// The names of all methods that are called.
    called: HashSet<&'s str>,
    /// What the code puts into the list or the dict that a name holds.
    added: HashMap<(FileId, Name<'s>), Vec<NodeId>>,
    /// Fields of objects that hold a part of a description.
    fields: HashMap<&'s str, Vec<At>>,
    held: &'p Held,
    /// What the change that is looked at names.
    named: Named,
    depth: Cell<usize>,
}

/// Leave the tools open whose description is changed later, or goes where it is not followed.
/// `written` says where each of them stands. Gives back the dicts that are made of one.
pub(super) fn read(
    program: &PythonProgram<'_>,
    (handlers, held): (&Handlers, &Held),
    written: &HashMap<At, Option<usize>>,
    described: &mut [Described],
) -> Vec<At> {
    if described.is_empty() {
        return Vec::new();
    }
    let mut copies = Vec::new();
    let mut parts = Parts {
        program,
        answers: &handlers.lists,
        held,
        written: ByPlace::default(),
        known: RefCell::default(),
        names: RefCell::default(),
        held_as: RefCell::default(),
        given_back: RefCell::default(),
        callbacks: HashMap::new(),
        methods: methods(program, written),
        called: called(program),
        added: added(program),
        fields: HashMap::new(),
        named: Named::default(),
        depth: Cell::new(0),
    };
    // Always in one order: what is found first can decide what is said.
    let mut written: Vec<_> = written.iter().collect();
    written.sort_unstable();
    for (at, tool) in written {
        if let Some(tool) = tool {
            parts.add(*at, Part::one(Level::Tool, *tool));
        }
    }
    parts.find_fields();
    parts.callbacks();
    for (file, tree) in program.files() {
        for node in tree.subtree(tree.root()) {
            let at = At { file, node };
            // Wrappers around it are walked over from the inside.
            let is_plain = bare(program, at) == at;
            let Some(part) = is_plain.then(|| parts.of(at)).flatten() else {
                continue;
            };
            if part.level == Level::Tool && tree.is(node, "dictionary") {
                copies.push(at);
            }
            parts.named.give(described, None);
            if let Some((opens, reason)) = parts.used(tree, at, &part) {
                let few = parts.changed_there(tree, at, part.clone());
                if few != part {
                    for tool in &few.tools {
                        described[*tool].changed_alone = true;
                    }
                }
                let part = few;
                if parts.named.give(described, Some(&part)) {
                    continue;
                }
                let place = program.place(at);
                open(described, &part, opens, &Unsure { place, reason });
            }
        }
    }
    copies
}

impl<'s> Parts<'_, 's> {
    /// Remember where a description stands, with the dicts and lists inside it.
    fn add(&mut self, at: At, part: Part) {
        let program = self.program;
        let inside: Vec<(At, Part)> = dict_at(program, at)
            .into_iter()
            .filter_map(|(key, value)| {
                let part = part.clone().under(Some(&key))?;
                match program.value(value) {
                    Value::Code(code) => {
                        let holds = is_dict(program, code) || program.kind(code) == "list";
                        holds.then_some((code, part))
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

    fn callbacks(&mut self) {
        let mut found = HashMap::new();
        for call in self.program.all("call") {
            let arguments = self.program.arguments(call);
            let [first, second, ..] = arguments.as_slice() else {
                continue;
            };
            let name = outside(self.program, call).unwrap_or_default();
            if !matches!(name.as_str(), "builtins.map" | "builtins.filter") {
                continue;
            }
            let here = |node| At { node, ..call };
            if let Value::Code(function) = self.program.value(here(first.value)) {
                let part = self.of(here(second.value));
                let part = part.filter(|part| part.level == Level::List);
                if is_function(self.program.kind(function)) {
                    found.extend(part.map(|part| (function, part.at(Level::Tool))));
                }
            }
        }
        self.callbacks = found;
        self.forget();
    }

    /// What was worked out without something may be wrong with it.
    fn forget(&self) {
        self.known.borrow_mut().clear();
        self.names.borrow_mut().clear();
        self.held_as.borrow_mut().clear();
        self.given_back.borrow_mut().clear();
    }

    /// The part of a description that the expression at `at` is.
    fn of(&self, at: At) -> Option<Part> {
        let at = bare(self.program, at);
        if let Some(part) = self.written.get(&at) {
            return Some(part.clone());
        }
        if let Some(known) = self.known.borrow().get(&at) {
            return known.clone();
        }
        if !holds_a_value(self.program.kind(at)) || self.depth.get() >= MAX_DEPTH {
            return None;
        }
        // A value made from itself is nothing more by going round once more.
        self.known.borrow_mut().insert(at, None);
        self.depth.set(self.depth.get() + 1);
        let tree = self.program.tree(at.file);
        let found = tree.and_then(|tree| self.look(tree, at));
        self.depth.set(self.depth.get() - 1);
        self.known.borrow_mut().insert(at, found.clone());
        found
    }

    fn look(&self, tree: &Syntax<'s>, at: At) -> Option<Part> {
        let here = |node| At { node, ..at };
        let child = |field| tree.child(at.node, field).map(here);
        let join = |parts: &mut dyn Iterator<Item = Option<Part>>| parts.fold(None, Part::join);
        match tree.kind(at.node) {
            "identifier" => self.name(tree, at),
            // `self.tools`, `module.TOOLS`.
            "attribute" => self.of_value(at).or_else(|| self.field(at)),
            "subscript" => {
                let part = self.of(child("value")?)?;
                let index = child("subscript")?;
                if self.program.kind(index) == "slice" {
                    return (part.level == Level::List).then_some(part);
                }
                part.under(self.program.text(index).as_deref())
            }
            "list" | "tuple" | "set" => {
                let items = tree.children(at.node).map(|node| {
                    let is_spread = tree.is(node, "list_splat");
                    let inner = match is_spread {
                        true => tree.children(node).next()?,
                        false => node,
                    };
                    let part = self.of(here(inner))?;
                    match part.level {
                        Level::List | Level::Tool => Some(part.at(Level::List)),
                        Level::Fields if is_spread => Some(part),
                        _ => None,
                    }
                });
                join(&mut items.into_iter())
            }
            "list_comprehension" | "generator_expression" | "set_comprehension" => {
                let part = self.of(child("body")?)?;
                (part.level <= Level::Tool).then(|| part.at(Level::List))
            }
            // `{tool["name"]: tool for tool in TOOLS}`.
            "dictionary_comprehension" if self.picked_from(tree, at).is_some() => {
                self.of(self.picked_from(tree, at)?)
            }
            "dictionary_comprehension" => {
                let part = self.of(here(tree.child(tree.child(at.node, "body")?, "value")?))?;
                (part.level <= Level::Tool).then(|| part.at(Level::List))
            }
            "dictionary" => self.merged(at),
            "conditional_expression" => {
                let nodes: Vec<NodeId> = tree.children(at.node).collect();
                let [then, _, other] = nodes.as_slice() else {
                    return None;
                };
                Part::join(self.of(here(*then)), self.of(here(*other)))
            }
            "boolean_operator" => Part::join(self.of(child("left")?), self.of(child("right")?)),
            "binary_operator" => match tree.text(tree.child(at.node, "operator")?) {
                "+" | "|" => Part::join(self.of(child("left")?), self.of(child("right")?)),
                _ => None,
            },
            "call" => self.called(tree, at),
            _ => None,
        }
    }

    /// A dict made of parts: `{**tool, "input_schema": more}`, `{"tools": TOOLS}`.
    fn merged(&self, at: At) -> Option<Part> {
        let entries = self.entries(at);
        let has_schema = entries.iter().any(|(entry, _)| match entry {
            Entry::Key(key) => SCHEMAS.contains(&key.as_str()),
            Entry::Spread => true,
            Entry::Hidden => false,
        });
        let mut found: Option<Part> = None;
        for (entry, value) in entries {
            let part = self.of(value).and_then(|part| {
                let level = match &entry {
                    Entry::Spread => part.level,
                    Entry::Key(key) => part.level.around(Some(key))?,
                    Entry::Hidden => part.level.around(None)?,
                };
                Some(part.at(level))
            });
            let is_name = has_schema && matches!(&entry, Entry::Key(key) if key == "name");
            let part = part.or_else(|| is_name.then(|| self.of_name(value))?);
            found = Part::mix(found, part);
        }
        found
    }

    /// The dict of which a comprehension takes some entries: `{key: tool[key] for key in KEYS}`
    /// and `{key: value for key, value in tool.items() if key != "run"}`.
    fn picked_from(&self, tree: &Syntax<'s>, at: At) -> Option<At> {
        let here = |node| At { node, ..at };
        let body = tree.child(at.node, "body")?;
        let (key, value) = (tree.child(body, "key")?, tree.child(body, "value")?);
        let from = if tree.is(value, "subscript") {
            let index = tree.child(value, "subscript")?;
            let is_same = tree.text(index) == tree.text(key);
            is_same.then(|| tree.child(value, "value"))??
        } else {
            let each = tree.child_of_kind(at.node, "for_in_clause")?;
            let pair: Vec<&str> = tree
                .children(tree.child(each, "left")?)
                .map(|node| tree.text(node))
                .collect();
            let method = tree.child(tree.child(each, "right")?, "function")?;
            let is_items = tree.child(method, "attribute").map(|m| tree.text(m)) == Some("items");
            let is_same = pair == [tree.text(key), tree.text(value)];
            (is_items && is_same).then(|| tree.child(method, "object"))??
        };
        let is_one = |part: Part| matches!(part.level, Level::Tool | Level::Schema);
        self.of(here(from)).is_some_and(is_one).then(|| here(from))
    }

    /// The entries of a dict as written, `dict(tool, key=value)` included.
    fn entries(&self, at: At) -> Vec<(Entry, At)> {
        let Some(tree) = self.program.tree(at.file) else {
            return Vec::new();
        };
        let here = |node| At { node, ..at };
        if tree.is(at.node, "call") {
            let entry = |a: crate::extract::python_program::Argument<'s>| {
                let entry = a.name.map_or(Entry::Spread, |k| Entry::Key(k.to_string()));
                (entry, here(a.value))
            };
            return self.program.arguments(at).into_iter().map(entry).collect();
        }
        let entry = |node| match tree.kind(node) {
            "pair" => {
                let key = self.program.text(here(tree.child(node, "key")?));
                let entry = key.map_or(Entry::Hidden, Entry::Key);
                Some((entry, here(tree.child(node, "value")?)))
            }
            "dictionary_splat" => Some((Entry::Spread, here(tree.children(node).next()?))),
            _ => None,
        };
        tree.children(at.node).filter_map(entry).collect()
    }

    /// The tool whose name an expression is: `tool["name"]`.
    fn of_name(&self, at: At) -> Option<Part> {
        let at = bare(self.program, at);
        let on = match self.program.kind(at) {
            "subscript" => {
                let index = self.program.child(at, "subscript")?;
                let is_name = self.program.text(index).as_deref() == Some("name");
                is_name.then(|| self.program.child(at, "value"))??
            }
            "call" => {
                let method = self.program.child(at, "function")?;
                let key = first_argument(self.program, at)?;
                let is_name = self.program.text(key).as_deref() == Some("name");
                is_name.then(|| self.program.child(method, "object"))??
            }
            "attribute" => return self.named_by_field(at),
            _ => return None,
        };
        self.of(on).filter(|part| part.level == Level::Tool)
    }

    /// What the program says an expression stands for.
    fn of_value(&self, at: At) -> Option<Part> {
        match self.program.value(at) {
            Value::Code(code) if code != at => self.of(code),
            Value::Param { function, index } => self.param(function, index),
            _ => None,
        }
    }

    fn name(&self, tree: &Syntax<'s>, at: At) -> Option<Part> {
        let here = |node| At { node, ..at };
        let name = self.program.name_at(at)?;
        if let Some(known) = self.names.borrow().get(&(at.file, name)) {
            return known.clone();
        }
        let mut found = None;
        for bound in self.program.bound(at.file, name) {
            let part = match bound {
                Bound::Value(node) | Bound::Definition(node) => self.of(here(*node)),
                Bound::Param { function, index } => self.param(here(*function), *index),
                Bound::Import { .. } => self.of_value(at),
                Bound::Other(node) => self.target(tree, here(*node)),
            };
            found = Part::join(found, part);
        }
        for more in self.added.get(&(at.file, name)).into_iter().flatten() {
            let part = self.of(here(*more));
            let part = part.filter(|part| part.level <= Level::Tool);
            found = Part::join(found, part.map(|part| part.at(Level::List)));
        }
        if self.depth.get() == 1 {
            let mut names = self.names.borrow_mut();
            names.insert((at.file, name), found.clone());
        }
        found
    }

    /// A name that a loop gives its value.
    fn target(&self, tree: &Syntax<'s>, at: At) -> Option<Part> {
        let here = |node| At { node, ..at };
        let up = tree.parent(at.node);
        let is_loop = |n| matches!(tree.kind(n), "for_statement" | "for_in_clause");
        if is_loop(up) {
            let part = self.of(here(tree.child(up, "right")?))?;
            return (part.level == Level::List).then(|| part.at(Level::Tool));
        }
        let around = tree.parent(up);
        if !is_loop(around) || tree.children(up).last() != Some(at.node) {
            return None;
        }
        let from = self.pairs(here(tree.child(around, "right")?))?;
        Some(self.of(from)?.at(Level::Tool))
    }

    /// The list whose tools stand second in `enumerate(TOOLS)` and `TOOLS.items()`.
    fn pairs(&self, call: At) -> Option<At> {
        let from = if outside(self.program, call).as_deref() == Some("builtins.enumerate") {
            first_argument(self.program, call)?
        } else {
            let method = self.program.child(call, "function")?;
            let name = self.program.child(method, "attribute")?;
            let is_items = self.program.source(name) == "items";
            is_items.then(|| self.program.child(method, "object"))??
        };
        let is_list = self.of(from).is_some_and(|part| part.level == Level::List);
        is_list.then_some(from)
    }

    fn param(&self, function: At, index: usize) -> Option<Part> {
        let parameters = self.program.parameters(function);
        let default = parameters.get(index)?.default;
        let mut found = default.and_then(|node| self.of(At { node, ..function }));
        if index == 0 {
            found = Part::join(found, self.callbacks.get(&function).cloned());
        }
        for call in self.held.callers(self.program, function) {
            let given = self.program.given(*call, function).into_iter();
            for (_, at) in given.filter(|(i, _)| *i == index) {
                found = Part::join(found, self.of(at));
            }
        }
        found
    }

    fn called(&self, tree: &Syntax<'s>, call: At) -> Option<Part> {
        let here = |node| At { node, ..call };
        let arguments = self.program.arguments(call);
        let argument = |i: usize| arguments.get(i).map(|a| here(a.value));
        if let Some(name) = outside(self.program, call) {
            let name = name.as_str();
            return match name {
                _ if SAME.contains(&name) => self.of(argument(0)?),
                "typing.cast" => self.of(argument(1)?),
                "builtins.next" => Some(self.of(argument(0)?)?.at(Level::Tool)),
                "builtins.filter" => self.of(argument(1)?),
                "builtins.map" => {
                    let Value::Code(function) = self.program.value(argument(0)?) else {
                        return None;
                    };
                    let part = self.given_back(function)?;
                    (part.level <= Level::Tool).then(|| part.at(Level::List))
                }
                "itertools.chain" => {
                    let all = arguments.iter().map(|a| self.of(here(a.value)));
                    all.fold(None, Part::join)
                }
                "builtins.dict" => self.merged(call),
                // A copy by way of a text.
                "json.loads" => {
                    let text = argument(0)?;
                    let is_text = outside(self.program, text).as_deref() == Some("json.dumps");
                    is_text.then(|| self.of(first_argument(self.program, text)?))?
                }
                _ if is_dict(self.program, call) => self.merged(call),
                _ => None,
            };
        }
        let method = here(tree.child(call.node, "function")?);
        if let Some(on) = tree.child(method.node, "object") {
            if let Some(part) = self.of(here(on)) {
                let name = tree.text(tree.child(method.node, "attribute")?);
                let key = || argument(0).and_then(|at| self.program.text(at));
                return match (name, part.level) {
                    ("copy" | "__copy__", _) | ("values", Level::List) => Some(part),
                    ("get" | "pop" | "setdefault", _) => part.under(key().as_deref()),
                    _ => None,
                };
            }
        }
        match self.held.callee(self.program, call) {
            Some(function) => self.given_back(function),
            None => {
                let name = tree.text(tree.child(method.node, "attribute")?);
                let parts = self.methods.get(name)?.iter().map(|m| self.given_back(*m));
                parts.fold(None, Part::join)
            }
        }
    }

    fn given_back(&self, function: At) -> Option<Part> {
        if let Some(known) = self.given_back.borrow().get(&function) {
            return known.clone();
        }
        let returns = self.held.returns(self.program, function);
        let found = returns.iter().map(|at| self.of(*at)).fold(None, Part::join);
        if self.depth.get() <= 1 {
            let mut given_back = self.given_back.borrow_mut();
            given_back.insert(function, found.clone());
        }
        found
    }

    /// Whether an argument is a request that gives a model its tools.
    fn is_request(&self, at: At) -> bool {
        let request = dict(self.program, at).map(|at| members(self.program, at));
        request.is_some_and(|request| TOOLS.iter().any(|key| request.get(key).is_some()))
    }
}

fn called<'s>(program: &PythonProgram<'s>) -> HashSet<&'s str> {
    let calls = program.all("call");
    calls
        .filter_map(|call| program.child(program.child(call, "function")?, "attribute"))
        .map(|name| program.source(name))
        .collect()
}

/// The methods in which a described tool stands, by their names.
fn methods<'s>(
    program: &PythonProgram<'s>,
    written: &HashMap<At, Option<usize>>,
) -> HashMap<&'s str, Vec<At>> {
    let mut found: HashMap<&str, Vec<At>> = HashMap::new();
    let mut tools: Vec<At> = written
        .iter()
        .filter_map(|(at, t)| t.map(|_| *at))
        .collect();
    tools.sort_unstable();
    for function in tools.into_iter().filter_map(|at| program.function_of(at)) {
        let is_method = program.class_of_method(function).is_some();
        if let Some(name) = program.child(function, "name").filter(|_| is_method) {
            let all = found.entry(program.source(name)).or_default();
            if !all.contains(&function) {
                all.push(function);
            }
        }
    }
    found
}

/// What is put into each name: `tools.append(tool)`, `tools += more`, `registry[name] = tool`.
fn added<'s>(program: &PythonProgram<'s>) -> HashMap<(FileId, Name<'s>), Vec<NodeId>> {
    let mut found: HashMap<_, Vec<NodeId>> = HashMap::new();
    for on in program.all("identifier") {
        let Some(tree) = program.tree(on.file) else {
            continue;
        };
        let up = tree.parent(on.node);
        let around = tree.parent(up);
        let value = match (tree.kind(up), tree.field(on.node)) {
            ("augmented_assignment", "left") => tree.child(up, "right"),
            ("subscript", "value") if tree.field(up) == "left" => tree.child(around, "right"),
            ("attribute", "object") if tree.is(around, "call") => {
                let method = tree.child(up, "attribute").map(|m| tree.text(m));
                let is_added = matches!(method, Some("append" | "extend" | "insert"));
                let call = At { node: around, ..on };
                let last = is_added.then(|| program.arguments(call).into_iter().last());
                last.flatten().map(|last| last.value)
            }
            _ => None,
        };
        if let (Some(value), Some(name)) = (value, program.name_at(on)) {
            found.entry((on.file, name)).or_default().push(value);
        }
    }
    found
}

/// One entry of a dict.
enum Entry {
    Key(String),
    Spread,
    /// Its key is made while the app runs.
    Hidden,
}

/// The entries of the dict written at `at`, or none.
fn dict_at(program: &PythonProgram<'_>, at: At) -> Vec<(String, At)> {
    if is_dict(program, at) {
        members(program, at).list
    } else {
        Vec::new()
    }
}
