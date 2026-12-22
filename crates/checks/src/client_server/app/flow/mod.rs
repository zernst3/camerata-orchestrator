//! Every use of one value: an object, a request client, the settings a hook gets.
//!
//! The question behind the whole map is whether a value still is what its code shows by the time
//! it is used. One walk answers it for all of them: from the place the value is made it goes to
//! every name, key and parameter the value is given to, and says what is done with it there. The
//! rule is one way round only: a use is harmless when it is one of the forms below, and any other
//! use says [`Act::Leaves`], so a form nobody thought of can never read as "unchanged". The same
//! holds for what has the value in it: a class, a function that gives it back, a promise, a copy.
//! Each is followed itself, and when it goes where the walk does not follow the value leaves too.

mod calls;
mod forms;
mod holders;
mod names;
mod react;

use std::collections::{HashMap, HashSet};

pub(crate) use self::forms::only_compares;
use self::forms::{
    declares, is_getter, is_given_to_a_tag, is_logical, is_watched, is_wrapper, only_looks,
};
use crate::client_server::limits::MAX_SCOPES;
use crate::client_server::syntax::module::{is_function, Module, Scoped};
use crate::client_server::syntax::readers::{scoped, Given};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, FileId, Program, Value};

/// A key that is computed: it may be any key.
pub(crate) const ANY: &str = "*";
/// One of the items of a list.
const ITEM: &str = "[]";
/// What a function gives when it is called.
const RESULT: &str = "()";
/// What a class gives with `new`.
const INSTANCE: &str = "new";
/// Keys kept of one path. What is written below them changes the same outer keys.
const MAX_PATH: usize = 8;
/// Keys followed from what holds a value to the value. Past them it leaves.
const MAX_INSIDE: usize = 12;

/// What is done with a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Act {
    /// Given another value, or taken away: the value it is given, where the code shows one.
    Written(Option<At>),
    /// The name for it is given another value from here on. Only said when copies are followed.
    Replaced(At),
    /// The last key of the path is called: the call. With no key the value itself is.
    Called(At),
    /// It goes to code that is not followed: the call it goes to, when it is one.
    Leaves(Option<At>),
    /// An object is made from its keys.
    Copied,
}

/// One use of the value, or of the part of it the keys of `path` lead to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Use<'s> {
    pub(crate) path: Vec<&'s str>,
    pub(crate) act: Act,
}

/// What a walk found.
#[derive(Debug, Default)]
pub(crate) struct Found<'s> {
    pub(crate) uses: Vec<Use<'s>>,
    /// The expressions that stand for the value (no key) or for a part of it. Only kept when
    /// copies are followed.
    pub(crate) places: HashMap<At, Vec<&'s str>>,
}

/// How far a walk goes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Reach {
    /// A value kept under a key is looked for under that key in the whole repository, not only
    /// in the file it is made in.
    pub(crate) everywhere: bool,
    /// `{ ...value }` stands for the value itself, with the other keys written to it.
    pub(crate) copies: bool,
    /// Steps before the walk gives up and says [`Act::Leaves`].
    pub(crate) steps: usize,
}

/// The functions passed on the way to a place, each with the call that led into it.
type Via = Vec<(At, At)>;

/// A place the value, or something that holds it, is known to be.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Held<'s> {
    /// The keys that lead from what is there to the value: `s` in `const s = { d }` has `d`.
    inside: Vec<&'s str>,
    /// The keys that lead from the value to what is there: `x` in `const x = value.data`.
    path: Vec<&'s str>,
    /// How many keys of the path are those of a copy, 0 when it is the value itself. What is
    /// written to a copy stays there, and what lies behind its keys is shared.
    own: usize,
    via: Via,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Open<'s> {
    Name(FileId, Scoped<'s>, Held<'s>),
    /// An expression.
    Place(At, Held<'s>),
    /// Everything called by this key.
    Key(&'s str, Held<'s>),
    /// A class with the value in it.
    Class(At, Held<'s>),
    /// A name no file declares: `window.api = api`.
    Global(&'s str, Held<'s>),
}

/// Where a walk starts.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Start<'s> {
    /// The expression that makes the value. The names that stand for it are found from there.
    Made(At),
    Name(FileId, Scoped<'s>),
    /// The parameter `index` of a function.
    Param(At, usize),
    /// A name no file declares.
    Global(&'s str),
}

/// Every use of the values the walk starts at.
pub(crate) fn uses<'s>(program: &Program<'s>, starts: &[Start<'s>], reach: Reach) -> Found<'s> {
    let mut walk = Walk {
        program,
        reach,
        left: reach.steps,
        home: None,
        open: Vec::new(),
        seen: HashSet::new(),
        found: Found::default(),
    };
    for start in starts {
        walk.start(*start);
    }
    while let Some(next) = walk.open.pop() {
        if !walk.seen.insert(next.clone()) {
            continue;
        }
        match next {
            Open::Name(file, name, held) => walk.name(file, name, &held),
            Open::Place(at, held) => walk.place(at, held),
            Open::Key(key, held) => walk.key(key, &held),
            Open::Class(class, held) => walk.class(class, &held),
            Open::Global(name, held) => walk.global(name, &held),
        }
        if walk.left == 0 {
            walk.leaves(&[], None);
            break;
        }
    }
    program.work.add((reach.steps - walk.left) as u64);
    walk.found
}

struct Walk<'p, 's> {
    program: &'p Program<'s>,
    reach: Reach,
    left: usize,
    /// Where the value is made or comes in.
    home: Option<At>,
    open: Vec<Open<'s>>,
    seen: HashSet<Open<'s>>,
    found: Found<'s>,
}

impl<'s> Walk<'_, 's> {
    fn step(&mut self) -> bool {
        self.left = self.left.saturating_sub(1);
        self.left > 0
    }

    fn start(&mut self, start: Start<'s>) {
        let held = Held {
            inside: Vec::new(),
            path: Vec::new(),
            own: 0,
            via: Vec::new(),
        };
        match start {
            Start::Made(at) => {
                self.home = Some(at);
                self.holder_names(at, &held);
                self.declared(at, &held);
                self.open.push(Open::Place(at, held));
            }
            Start::Name(file, name) => {
                self.home = Some(At { file, node: name.0 });
                self.open.push(Open::Name(file, name, held));
            }
            Start::Param(function, index) => {
                self.home = Some(function);
                self.param(function, index, held);
            }
            Start::Global(name) => self.open.push(Open::Global(name, held)),
        }
    }

    fn found(&mut self, path: &[&'s str], act: Act) {
        self.found.uses.push(Use {
            path: path.to_vec(),
            act,
        });
    }

    fn leaves(&mut self, path: &[&'s str], call: Option<At>) {
        self.found(path, Act::Leaves(call));
    }

    /// What is held is used: a copy keeps to itself what happens to its own keys.
    fn done(&mut self, held: &Held<'s>, act: Act) {
        let keys = held.path.len();
        match act {
            Act::Written(_) | Act::Replaced(_) | Act::Called(_)
                if held.own > 0 && keys <= held.own => {}
            Act::Leaves(call) if keys < held.own => {
                let mut below = held.path.clone();
                below.push(ANY);
                self.leaves(&below, call);
            }
            act => self.found(&held.path, act),
        }
    }

    fn lost(&mut self, held: &Held<'s>, call: Option<At>) {
        self.done(held, Act::Leaves(call));
    }

    fn name(&mut self, file: FileId, name: Scoped<'s>, held: &Held<'s>) {
        let Some(module) = self.program.module(file) else {
            return self.lost(held, None);
        };
        if held.inside.len() > MAX_INSIDE {
            return self.lost(held, None);
        }
        if let Some(given) = scoped(self.program, file, name) {
            self.read_elsewhere(given, held);
        }
        for node in module.places_of(name) {
            if !self.step() {
                return;
            }
            self.open
                .push(Open::Place(At { file, node: *node }, held.clone()));
        }
    }

    fn global(&mut self, name: &'s str, held: &Held<'s>) {
        for (file, module) in self.program.files() {
            for node in module.undeclared(name) {
                if !self.step() {
                    return;
                }
                self.open.push(Open::Place(At { file, node }, held.clone()));
            }
        }
    }

    /// Whether the code shows that what `at` stands for is a value made somewhere else.
    fn is_another(&self, at: At) -> bool {
        let program = self.program;
        match program.value(at) {
            Value::Code(made) => {
                let kind = program.kind(made);
                self.home.is_some_and(|home| made != home)
                    && (is_function(kind) || matches!(kind, "object" | "array" | "string"))
            }
            _ => false,
        }
    }

    fn key(&mut self, key: &'s str, held: &Held<'s>) {
        let home = self.home.map(|h| h.file);
        let files = if self.reach.everywhere {
            self.program.files_with(key)
        } else {
            home.as_slice()
        };
        for file in files.iter().copied() {
            let Some(module) = self.program.module(file) else {
                continue;
            };
            for node in module.members_called(key) {
                if !self.step() {
                    return;
                }
                let at = At { file, node: *node };
                if held.inside.is_empty() && held.path.is_empty() && self.is_another(at) {
                    continue;
                }
                self.open.push(Open::Place(at, held.clone()));
            }
            for node in module.taken_as(key) {
                if !self.step() {
                    return;
                }
                self.bind(module, file, *node, held.clone());
            }
        }
    }

    /// An expression that stands for the value, a part of it, or something that holds it.
    fn place(&mut self, at: At, mut held: Held<'s>) {
        let Some(module) = self.program.module(at.file) else {
            return self.lost(&held, None);
        };
        let tree = &module.tree;
        let here = |node| At {
            file: at.file,
            node,
        };
        if held.inside.len() > MAX_INSIDE {
            return self.lost(&held, None);
        }
        let mut node = at.node;
        // `x = other` gives a name for the value another one, and leaves the value as it is.
        let known = held.path.len();
        for _ in 0..MAX_SCOPES {
            if !self.step() {
                return;
            }
            if self.reach.copies && held.inside.is_empty() && held.own == 0 {
                let known = self.found.places.entry(here(node)).or_default();
                if known.is_empty() {
                    *known = held.path.clone();
                }
            }
            self.read_elsewhere(Given::Node(here(node)), &held);
            let up = tree.parent(node);
            if up == node {
                return;
            }
            let kind = tree.kind(up);
            let is = |field: &str| tree.child(up, field) == Some(node);
            match kind {
                kind if is_wrapper(kind) => {
                    // The type in `x as T` is no value.
                    if tree.children(up).next() != Some(node) {
                        return;
                    }
                    node = up;
                }
                "type_assertion" => {
                    if tree.children(up).last() != Some(node) {
                        return;
                    }
                    node = up;
                }
                "member_expression" | "subscript_expression" => {
                    if !is("object") {
                        return;
                    }
                    let key = if kind == "member_expression" {
                        tree.child(up, "property").map_or(ANY, |p| tree.text(p))
                    } else {
                        match tree.child(up, "index") {
                            Some(key) if tree.is(key, "string") => plain_key(tree.text(key)),
                            Some(key) if tree.is(key, "number") => ITEM,
                            _ => ANY,
                        }
                    };
                    let outer = tree.parent(up);
                    let called = tree.is(outer, "call_expression")
                        && tree.child(outer, "function") == Some(up);
                    if called && self.is_promise(here(outer), key, &held) {
                        return self.settled(module, here(outer), key, held);
                    }
                    match held.take(key) {
                        Took::It => node = up,
                        Took::Another if called => {
                            return self.holder_called(module, here(outer), key, held);
                        }
                        Took::Another => {
                            let written = tree.is(outer, "assignment_expression")
                                && tree.child(outer, "left") == Some(up);
                            if !written && !held.is_beside(key) {
                                self.lost(&held, None);
                            }
                            return;
                        }
                        Took::Perhaps => return self.lost(&held, None),
                    }
                }
                "assignment_expression" if is("left") => {
                    let value = tree.child(up, "right").map(here);
                    if held.inside.is_empty() && held.path.len() > known {
                        self.done(&held, Act::Written(value));
                    } else if let (true, Some(value)) = (self.reach.copies, value) {
                        self.done(&held, Act::Replaced(value));
                    }
                    return;
                }
                "assignment_expression" => {
                    if let Some(target) = tree.child(up, "left") {
                        self.kept_in(module, here(target), held.clone());
                    }
                    node = up;
                }
                // `client ??= axios.create()` gives the client on, whichever side it is.
                "augmented_assignment_expression" => {
                    let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
                    if is("left") && held.inside.is_empty() && held.path.len() > known {
                        self.done(&held, Act::Written(None));
                    }
                    if !is_logical(operator) {
                        // `x += value` makes a text or a number of it.
                        return;
                    }
                    if let Some(target) = tree.child(up, "left").filter(|left| *left != node) {
                        self.kept_in(module, here(target), held.clone());
                    }
                    node = up;
                }
                "update_expression" | "unary_expression" => {
                    let writes = kind == "update_expression" || tree.text(up).starts_with("delete");
                    if writes && held.inside.is_empty() && held.path.len() > known {
                        self.done(&held, Act::Written(None));
                    }
                    return;
                }
                "call_expression" if is("function") => {
                    match held.inside.first() {
                        Some(&RESULT) => {
                            held.inside.remove(0);
                            node = up;
                            continue;
                        }
                        // A class is not called, and what holds the value is no function.
                        Some(_) => self.lost(&held, None),
                        None => self.done(&held, Act::Called(here(up))),
                    }
                    return;
                }
                "new_expression" if is("constructor") => match held.inside.first() {
                    Some(&INSTANCE) => {
                        held.inside.remove(0);
                        node = up;
                    }
                    Some(&(RESULT | ITEM)) => return self.lost(&held, None),
                    // It makes something of its own from a class the value has.
                    _ => return,
                },
                "arguments" => {
                    let call = tree.parent(up);
                    let index = tree.children(up).position(|a| a == node);
                    return match index {
                        Some(index) => self.argument(here(call), here(node), index, held),
                        None => self.lost(&held, None),
                    };
                }
                "pair" => {
                    if !is("value") {
                        return;
                    }
                    let key = match tree.child(up, "key") {
                        Some(key) if tree.is(key, "computed_property_name") => ANY,
                        Some(key) => plain_key(tree.text(key)),
                        None => ANY,
                    };
                    held.inside.insert(0, key);
                    node = tree.parent(up);
                    self.holder_is(here(node), &held);
                }
                // A method that gives the value back.
                "object" | "class_body" if tree.is(node, "method_definition") => {
                    let Some(name) = tree.child(node, "name").map(|n| tree.text(n)) else {
                        return self.lost(&held, None);
                    };
                    // `get client() { return api; }` is read and not called.
                    if held.inside.first() == Some(&RESULT) && is_getter(module, node) {
                        held.inside.remove(0);
                    }
                    if kind == "class_body" {
                        return self.member_of_class(module, here(node), name, held);
                    }
                    held.inside.insert(0, name);
                    node = up;
                    self.holder_is(here(node), &held);
                }
                "object" if tree.is(node, "shorthand_property_identifier") => {
                    held.inside.insert(0, tree.text(node));
                    node = up;
                    self.holder_is(here(node), &held);
                }
                "array" => {
                    if is_watched(module, up) {
                        return;
                    }
                    held.inside.insert(0, ITEM);
                    node = up;
                    self.holder_is(here(node), &held);
                }
                "spread_element" => {
                    let around = tree.parent(up);
                    match tree.kind(around) {
                        "object" if held.inside.is_empty() => {
                            self.done(&held, Act::Copied);
                            if self.reach.copies && held.path.is_empty() {
                                self.written_beside(module, here(around), up);
                            } else {
                                held.copy();
                            }
                            node = around;
                        }
                        "object" => node = around,
                        "array" if held.inside.first() == Some(&ITEM) => node = around,
                        "jsx_expression" if held.inside.is_empty() => {
                            self.done(&held, Act::Copied);
                            held.copy();
                            return self.spread_in_markup(module, here(around), held);
                        }
                        "arguments" => {
                            let call = here(tree.parent(around));
                            return self.lost(&held, Some(call));
                        }
                        _ => return self.lost(&held, None),
                    }
                }
                "variable_declarator" => {
                    if is("name") {
                        return;
                    }
                    return match tree.child(up, "name") {
                        Some(name) => self.bind(module, at.file, name, held),
                        None => self.lost(&held, None),
                    };
                }
                "assignment_pattern" | "object_assignment_pattern" if is("right") => {
                    return match tree.child(up, "left") {
                        Some(name) => self.bind(module, at.file, name, held),
                        None => self.lost(&held, None),
                    };
                }
                "required_parameter" | "optional_parameter" => {
                    if !is("value") {
                        return;
                    }
                    return match tree.child(up, "pattern") {
                        Some(name) => self.bind(module, at.file, name, held),
                        None => self.lost(&held, None),
                    };
                }
                "for_in_statement" => {
                    if !is("right") {
                        return;
                    }
                    let keys = tree.child(up, "operator").map(|o| tree.text(o)) == Some("in");
                    return match (held.take(ITEM), tree.child(up, "left")) {
                        _ if keys => {}
                        (Took::It, Some(name)) => self.bind(module, at.file, name, held),
                        _ => self.lost(&held, None),
                    };
                }
                "public_field_definition" | "field_definition" => {
                    if !is("value") {
                        return;
                    }
                    let name = tree
                        .child(up, "name")
                        .or_else(|| tree.child(up, "property"));
                    return match name {
                        Some(name) => self.member_of_class(module, here(up), tree.text(name), held),
                        None => self.lost(&held, None),
                    };
                }
                "extends_clause" | "class_heritage" if held.inside.first() == Some(&INSTANCE) => {
                    if let Some(below) = self.program.class_of(here(node)) {
                        held.inside.remove(0);
                        self.open.push(Open::Class(below, held));
                    }
                    return;
                }
                // React makes the instance, and calls what it knows of it.
                "jsx_opening_element" | "jsx_self_closing_element" | "jsx_closing_element"
                    if matches!(held.inside.first(), Some(&INSTANCE)) =>
                {
                    return;
                }
                "return_statement" => match module.function_of(up) {
                    Some(function) => return self.returned(module, here(function), held),
                    None => return,
                },
                "arrow_function" => {
                    if is("body") {
                        self.returned(module, here(up), held);
                    }
                    return;
                }
                "binary_expression" => {
                    match tree.child(up, "operator").map_or("", |o| tree.text(o)) {
                        "||" | "??" => node = up,
                        "&&" if is("right") => node = up,
                        "&&" => return,
                        operator if only_compares(operator) => return,
                        _ => return self.lost(&held, None),
                    }
                }
                "ternary_expression" => {
                    if is("condition") {
                        return;
                    }
                    node = up;
                }
                "sequence_expression" => {
                    if tree.children(up).last() != Some(node) {
                        return;
                    }
                    node = up;
                }
                "jsx_expression" => {
                    return self.in_markup(module, here(up), held);
                }
                "template_substitution" if is_given_to_a_tag(module, up) => {
                    return self.lost(&held, None);
                }
                "object_pattern"
                | "pair_pattern"
                | "object_assignment_pattern"
                | "assignment_pattern" => return,
                kind if only_looks(kind) || declares(kind) => return,
                _ => return self.lost(&held, None),
            }
        }
        self.lost(&held, None);
    }

    /// The other members of an object the value is spread into are written to the copy.
    fn written_beside(&mut self, module: &Module<'s>, object: At, spread: NodeId) {
        let tree = &module.tree;
        for member in tree.children(object.node) {
            if !self.step() {
                return;
            }
            if member == spread {
                continue;
            }
            let here = |node| At {
                file: object.file,
                node,
            };
            let (key, value) = match tree.kind(member) {
                "pair" => (tree.child(member, "key"), tree.child(member, "value")),
                "method_definition" => (tree.child(member, "name"), None),
                "shorthand_property_identifier" => (Some(member), Some(member)),
                "comment" => continue,
                _ => (None, None),
            };
            let key = match key {
                Some(key) if !tree.is(key, "computed_property_name") => plain_key(tree.text(key)),
                _ => ANY,
            };
            self.found(&[key], Act::Written(value.map(here)));
        }
    }

    /// The keys of `source` are written to what `path` leads to.
    fn assigned(&mut self, module: &Module<'s>, file: FileId, source: NodeId, path: &[&'s str]) {
        let tree = &module.tree;
        let source = module.bare(source);
        let mut to = path.to_vec();
        if !tree.is(source, "object") {
            to.push(ANY);
            return self.found(&to, Act::Written(None));
        }
        for member in tree.children(source) {
            if !self.step() {
                return;
            }
            let (key, value) = match tree.kind(member) {
                "pair" => (tree.child(member, "key"), tree.child(member, "value")),
                "method_definition" => (tree.child(member, "name"), None),
                "shorthand_property_identifier" => (Some(member), Some(member)),
                "comment" => continue,
                _ => (None, None),
            };
            let key = match key {
                Some(key) if !tree.is(key, "computed_property_name") => plain_key(tree.text(key)),
                _ => ANY,
            };
            to.push(key);
            self.found(&to, Act::Written(value.map(|node| At { file, node })));
            to.pop();
        }
    }
}

/// What one more key does to what is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Took {
    /// It leads to the value or into it.
    It,
    /// It leads to something beside the value.
    Another,
    Perhaps,
}

impl<'s> Held<'s> {
    /// What is held is a copy from here on.
    fn copy(&mut self) {
        self.own = self.own.max(self.path.len() + 1);
    }

    /// Whether `key` of what holds the value is known to lead to something else. A function, a
    /// list and a class have members of their own that lead back to it.
    fn is_beside(&self, key: &str) -> bool {
        match self.inside.first() {
            Some(&(RESULT | ITEM)) => matches!(key, "length" | "name" | "displayName"),
            Some(&INSTANCE) => !matches!(key, "prototype"),
            _ => true,
        }
    }

    fn take(&mut self, key: &'s str) -> Took {
        let Some(first) = self.inside.first().copied() else {
            if self.path.len() < MAX_PATH {
                self.path.push(key);
            }
            return Took::It;
        };
        if first == key && key != ANY {
            self.inside.remove(0);
            Took::It
        } else if first == ANY || key == ANY {
            Took::Perhaps
        } else {
            Took::Another
        }
    }
}
