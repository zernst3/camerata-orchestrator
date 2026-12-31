//! What a receiver in JavaScript or TypeScript takes out of a message.

use std::collections::{HashMap, HashSet};

use super::onward::Asked;
use super::rows::{After, EACH};
use super::way_out::is_a_way_out;
use super::{Need, Path, Read, Taken, What, When};
use crate::client_server::syntax::module::{is_function, Binding, Module, Scoped};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, FileId, Value};
use crate::message_ends::branches::LOGS;
use crate::message_ends::code::behind::Callers;
use crate::message_ends::code::Code;

/// Places looked at for one receiver. Past them the message goes on whole.
const MAX_STEPS: usize = 3000;
/// Functions of the repository that a message goes on to, one after the other.
const MAX_CALLS: usize = 4;

/// What the function `handler` takes out of its parameters. The first `skip` are no values of the
/// message. `None` when the code doesn't show the function.
pub(in crate::message_ends) fn taken(
    code: &Code<'_, '_>,
    handler: At,
    skip: usize,
    callers: Callers,
) -> Option<Taken> {
    let function = code.function(handler)?;
    let skip = skip + code.bound(handler)?;
    let module = code.program.module(function.file)?;
    let mut look = Look::new(code);
    look.callers = callers;
    let home = From::default();
    let parameters = parameters(module, function.node);
    for (index, parameter) in parameters.iter().enumerate().skip(skip) {
        let name = module.tree.text(*parameter);
        let is_name = module.tree.is(*parameter, "identifier");
        let name = if is_name { name } else { "" };
        look.found.names.push(name.to_string());
        let home = From {
            path: Path::of(index - skip),
            ..home.clone()
        };
        look.parameter(function, *parameter, &home);
    }
    // `arguments` holds every value.
    let tree = &module.tree;
    let is_all = |node: &NodeId| tree.is(*node, "identifier") && tree.text(*node) == "arguments";
    if tree.subtree(function.node).any(|node| is_all(&node)) {
        for value in 0..parameters.len().max(4) {
            look.found.goes_on.insert(Path::of(value));
        }
    }
    Some(look.done())
}

/// What is taken out of the value that an expression gives: `await socket.emitWithAck(...)`.
/// `None` when it isn't waited for here.
pub(in crate::message_ends) fn taken_at(code: &Code<'_, '_>, at: At) -> Option<Taken> {
    let module = code.program.module(at.file)?;
    let up = module.tree.parent(at.node);
    module.tree.is(up, "await_expression").then_some(())?;
    let mut look = Look::new(code);
    look.place(at, &From::default());
    Some(look.done())
}

/// Whether a function may change its first value, or hands it on to code that may. `None` when it
/// isn't shown. The second says whether it looks at the value at all.
pub(in crate::message_ends) fn changes_first(
    code: &Code<'_, '_>,
    handler: At,
) -> Option<(bool, bool)> {
    let function = code.function(handler)?;
    let module = code.program.module(function.file)?;
    let tree = &module.tree;
    let own = code.bound(handler)?;
    let Some(first) = parameters(module, function.node).get(own).copied() else {
        return Some((false, false));
    };
    let is_name = |node: &NodeId| {
        let kind = tree.kind(*node);
        matches!(kind, "identifier" | "shorthand_property_identifier_pattern")
    };
    let names = tree.subtree(first).filter(is_name);
    let names: HashSet<&str> = names.map(|name| tree.text(name)).collect();
    let mut found = (false, false);
    for node in tree.subtree(tree.child(function.node, "body")?) {
        let is_it = matches!(
            tree.kind(node),
            "identifier" | "shorthand_property_identifier"
        );
        if !is_it || !names.contains(tree.text(node)) {
            continue;
        }
        found.1 = true;
        let (mut of, mut up) = (node, tree.parent(node));
        while matches!(tree.kind(up), "member_expression" | "subscript_expression")
            && tree.child(up, "object") == Some(of)
        {
            (of, up) = (up, tree.parent(up));
        }
        found.0 |= match tree.kind(up) {
            "assignment_expression" | "augmented_assignment_expression" => {
                tree.child(up, "left") == Some(of) || of == node
            }
            "arguments" => {
                let called = tree.child(tree.parent(up), "function");
                !called.is_some_and(|called| is_log(tree.text(called)))
            }
            // Another name for it, or a method of it: `packet.push(user)`
            "variable_declarator" | "call_expression" => true,
            _ => tree.is(node, "shorthand_property_identifier"),
        };
    }
    Some(found)
}

/// Whether a function sets a field of one of its values from the value `first` on. What it hands
/// them to isn't followed.
pub(in crate::message_ends) fn sets_a_field(
    code: &Code<'_, '_>,
    handler: At,
    first: usize,
) -> bool {
    let function = code.function(handler);
    let module = function.and_then(|function| code.program.module(function.file));
    let (Some(function), Some(module)) = (function, module) else {
        return false;
    };
    let tree = &module.tree;
    let own = first + code.bound(handler).unwrap_or(0);
    let values = parameters(module, function.node).into_iter().skip(own);
    let names = values.flat_map(|value| tree.subtree(value));
    let names = names.filter(|node| tree.is(*node, "identifier"));
    let names: HashSet<&str> = names.map(|name| tree.text(name)).collect();
    tree.subtree(function.node).any(|node| {
        let of_it = match tree.kind(node) {
            "assignment_expression" | "augmented_assignment_expression" => {
                let left = tree.child(node, "left");
                left.filter(|left| !tree.is(*left, "identifier"))
            }
            "call_expression" => {
                let called = tree.child(node, "function").map_or("", |f| tree.text(f));
                let first = module.arguments(node).first().copied();
                first.filter(|_| called == "Object.assign")
            }
            _ => None,
        };
        let root = of_it.and_then(|of_it| {
            let mut inner = tree.subtree(of_it);
            inner.find(|node| tree.is(*node, "identifier"))
        });
        root.is_some_and(|root| names.contains(tree.text(root)))
    })
}

pub(in crate::message_ends) fn parameters(module: &Module<'_>, function: NodeId) -> Vec<NodeId> {
    let tree = &module.tree;
    if let Some(one) = tree.child(function, "parameter") {
        return vec![one];
    }
    let all = tree.child(function, "parameters");
    let all = all.into_iter().flat_map(|all| tree.children(all));
    // `this: Window` is no parameter.
    let is_real = |node: &NodeId| {
        !tree.is(*node, "comment")
            && tree
                .child(*node, "pattern")
                .is_none_or(|p| !tree.is(p, "this"))
    };
    all.filter(is_real).collect()
}

/// How a place came to hold a part of the message.
#[derive(Debug, Clone, Default)]
pub(super) struct From {
    pub(super) path: Path,
    /// The conditions on the way to the call that leads here.
    pub(super) depends_on: Vec<Condition>,
    pub(super) calls: usize,
    /// The calls on the way, the last one at the end. What a function gives back goes there.
    pub(super) by: Vec<At>,
    /// It is what `Order.safeParse(raw)` gives: the message is its `data`.
    pub(super) is_result: bool,
    /// A schema may have put something else in it: what is read of it says nothing of the sender.
    pub(super) is_filled: bool,
    /// How many calls led to the function that a list runs for each of its rows.
    pub(super) rows_at: Option<usize>,
}

/// The part of the message that a name got, and the calls on the way to it.
type Entered = (Path, Vec<At>);

/// What decides whether a place is reached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Condition {
    /// The expression that decides, or `None` for anything else.
    pub(super) on: Option<At>,
    pub(super) way: Way,
}

/// What the expression of a condition has to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Way {
    True,
    False,
    /// Something before it in the same `try` may fail.
    Tried,
    /// The value of a `switch` has to lead to this case.
    Case(At),
    /// The name of the message has to be this one: the key of a table of functions.
    Named(String),
    /// The name of the message isn't in the table that is asked.
    Rest,
    /// Always: `handlers.get("*")(message)`.
    Every,
    /// Something in an `if` with this condition may leave before it.
    Passed,
    NotKnown,
}

impl Condition {
    const OTHER: Condition = Condition {
        on: None,
        way: Way::NotKnown,
    };
    const TRIED: Condition = Condition {
        on: None,
        way: Way::Tried,
    };
}

/// What the event of a plain web socket holds: the text of the message under these keys.
#[derive(Debug, Clone)]
pub(in crate::message_ends) struct Wire {
    pub(in crate::message_ends) text: Vec<String>,
    /// Which value of the handler it is.
    pub(in crate::message_ends) at: usize,
}

/// The value that stands for the event of a web socket.
const EVENT: usize = usize::MAX;

pub(super) struct Look<'c, 'p, 's> {
    pub(super) code: &'c Code<'p, 's>,
    pub(super) found: Taken,
    pub(super) raw: Vec<(Read, Vec<Condition>)>,
    /// The parts that go on whole, each with what decides it.
    pub(super) went: Vec<(Path, Vec<Condition>)>,
    /// The expressions that stand for a part of the message.
    pub(super) parts: HashMap<At, Path>,
    /// The tables of functions that are filled later, by what they are asked with.
    pub(super) asked: HashMap<At, Asked>,
    /// Names that a table is asked for beside those of the messages: `*` of `emit("*", message)`.
    pub(super) fixed: Vec<(At, String)>,
    /// Texts that stand beside the message in a second call of a function that got it already:
    /// `emit("*", message)`. They are no names of messages either.
    pub(super) beside: HashSet<String>,
    /// The calls that hand the message on, and which value of them it is.
    pub(super) handed: Vec<(At, usize)>,
    /// The parts that something else is put into: `Object.assign(order, more)`.
    pub(super) filled: Vec<Path>,
    /// Whose functions count, when a caller gives one.
    pub(super) callers: Callers,
    wire: Option<Wire>,
    /// Every name that holds the message or a part of it.
    names: HashMap<(FileId, Scoped<'s>), Vec<Entered>>,
    left: usize,
}

impl<'c, 'p, 's> Look<'c, 'p, 's> {
    pub(super) fn new(code: &'c Code<'p, 's>) -> Self {
        Look {
            code,
            found: Taken::default(),
            raw: Vec::new(),
            went: Vec::new(),
            parts: HashMap::new(),
            asked: HashMap::new(),
            fixed: Vec::new(),
            handed: Vec::new(),
            filled: Vec::new(),
            beside: HashSet::new(),
            callers: Callers::default(),
            wire: None,
            names: HashMap::new(),
            left: MAX_STEPS,
        }
    }

    pub(super) fn module(&self, file: FileId) -> Option<&'p Module<'s>> {
        self.code.program.module(file)
    }

    /// Which reads depend on the message is only known when all its names are.
    fn done(mut self) -> Taken {
        let raw = std::mem::take(&mut self.raw);
        for (mut read, depends_on) in raw {
            read.when = match depends_on.is_empty() {
                true => When::Always,
                false if depends_on.iter().any(|c| self.is_of_message(c)) => When::ByMessage,
                // An answer is owed in any case.
                false if is_answer(&read) && depends_on.iter().all(|c| c.way == Way::Tried) => {
                    When::Always
                }
                false => When::Sometimes,
            };
            let tests = depends_on.iter().flat_map(|c| self.tests_of(c));
            read.under = tests.collect();
            // A field that may come from there is no more than asked for.
            if self.filled.iter().any(|of| read.path.is_in(of)) {
                read.need = Need::Asked;
            }
            if !self.found.reads.contains(&read) {
                self.found.reads.push(read);
            }
        }
        let filled = std::mem::take(&mut self.filled);
        self.found
            .gives_up
            .retain(|path| !filled.iter().any(|of| path.is_in(of)));
        self.found
    }

    /// The fields that a condition only asks for: `msg.ok`, `!msg.error && msg.ok`.
    fn tests_of(&self, condition: &Condition) -> Vec<(Path, bool)> {
        let mut found = Vec::new();
        let is_true = match condition.way {
            Way::True => true,
            Way::False => false,
            _ => return found,
        };
        if let Some(on) = condition.on {
            self.add_tests(on, is_true, &mut found);
        }
        found
    }

    fn add_tests(&self, at: At, is_true: bool, found: &mut Vec<(Path, bool)>) {
        if let Some(path) = self.parts.get(&at) {
            return found.push((path.clone(), is_true));
        }
        let Some(module) = self.module(at.file) else {
            return;
        };
        let tree = &module.tree;
        let here = |node| At {
            file: at.file,
            node,
        };
        match tree.kind(at.node) {
            "parenthesized_expression" => {
                let inner = tree.children(at.node).find(|n| !tree.is(*n, "comment"));
                inner
                    .into_iter()
                    .for_each(|n| self.add_tests(here(n), is_true, found));
            }
            "unary_expression" if tree.text(at.node).starts_with('!') => {
                if let Some(inner) = tree.child(at.node, "argument") {
                    self.add_tests(here(inner), !is_true, found);
                }
            }
            "binary_expression" => {
                let of = |field: &str| tree.child(at.node, field);
                // All of `a && b` are true, and none of `a || b` when it is false.
                let is_each = match of("operator").map_or("", |o| tree.text(o)) {
                    "&&" => is_true,
                    "||" => !is_true,
                    _ => false,
                };
                let sides = [of("left"), of("right")].into_iter().flatten();
                for side in sides.filter(|_| is_each) {
                    self.add_tests(here(side), is_true, found);
                }
            }
            _ => {}
        }
    }

    pub(super) fn is_of_message(&self, condition: &Condition) -> bool {
        let Some(at) = condition.on else {
            return false;
        };
        let Some(module) = self.module(at.file) else {
            return false;
        };
        let tree = &module.tree;
        tree.subtree(at.node).any(|node| {
            let is_name = matches!(
                tree.kind(node),
                "identifier" | "shorthand_property_identifier"
            );
            let key = is_name.then(|| module.key_of(tree.text(node), node));
            key.flatten()
                .is_some_and(|key| self.names.contains_key(&(at.file, key)))
        })
    }

    pub(super) fn read(
        &mut self,
        at: At,
        from: &From,
        need: Need,
        what: Option<What>,
        around: &[Condition],
    ) {
        if from.is_result {
            return;
        }
        if from.is_filled {
            return self.goes_on(from);
        }
        let read = Read {
            path: from.path.clone(),
            need,
            what,
            when: When::Always,
            under: Vec::new(),
            is_ahead: false,
            place: self.code.place(at),
        };
        let is_in_the_handler = from.calls == 0 && from.by.is_empty() && !from.is_in_rows();
        if need == Need::Asked && is_in_the_handler && !from.path.fields.is_empty() {
            let module = self.module(at.file);
            if module.is_some_and(|module| is_a_way_out(module, at.node)) {
                self.found.gives_up.insert(from.path.clone());
            }
        }
        let depends_on = [from.depends_on.as_slice(), around].concat();
        self.raw.push((read, depends_on));
    }

    pub(super) fn goes_on(&mut self, from: &From) {
        self.went.push((from.path.clone(), from.depends_on.clone()));
        self.found.goes_on.insert(from.path.clone());
    }

    pub(super) fn parameter(&mut self, function: At, parameter: NodeId, from: &From) {
        let Some(module) = self.module(function.file) else {
            return self.goes_on(from);
        };
        let tree = &module.tree;
        let here = |node| At {
            file: function.file,
            node,
        };
        match tree.kind(parameter) {
            "required_parameter" | "optional_parameter" => {
                let is_optional = tree.is(parameter, "optional_parameter")
                    || tree.child(parameter, "value").is_some();
                if is_optional {
                    self.read(here(parameter), from, Need::Asked, None, &[]);
                }
                if let Some(annotation) = tree.child(parameter, "type") {
                    self.typed(function.file, annotation, from, 3);
                }
                if let Some(pattern) = tree.child(parameter, "pattern") {
                    self.pattern(function.file, pattern, from);
                }
            }
            _ => self.pattern(function.file, parameter, from),
        }
    }

    /// `{ id: string; note?: string }`: the type says what may be missing.
    fn typed(&mut self, file: FileId, node: NodeId, from: &From, left: usize) {
        let (Some(module), Some(left)) = (self.module(file), left.checked_sub(1)) else {
            return;
        };
        let tree = &module.tree;
        let here = |node| At { file, node };
        match tree.kind(node) {
            "type_annotation" | "parenthesized_type" => {
                if let Some(inner) = tree.children(node).next() {
                    self.typed(file, inner, from, left + 1);
                }
            }
            // `Order[]`
            "array_type" => {
                if let Some(row) = tree.children(node).next() {
                    self.typed(file, row, &from.a_row(), left + 1);
                }
            }
            // `Order | null`
            "union_type" => {
                let text = tree.text(node);
                if text.contains("null") || text.contains("undefined") {
                    self.read(here(node), from, Need::Asked, None, &[]);
                }
                for part in tree.children(node) {
                    self.typed(file, part, from, left);
                }
            }
            // `Job<Mail>` holds the mail in its `data`, `Array<Order>` an order in each row.
            "generic_type" => {
                let name = tree.child(node, "name").map_or("", |n| tree.text(n));
                let given = tree.child(node, "type_arguments");
                let first = given.and_then(|given| tree.children(given).next());
                if let Some(first) = first.filter(|_| matches!(name, "Array" | "ReadonlyArray")) {
                    self.typed(file, first, &from.a_row(), left + 1);
                }
                if let Some(first) = first.filter(|_| name == "Job") {
                    let inner = From {
                        path: from.path.with("data"),
                        ..from.clone()
                    };
                    self.typed(file, first, &inner, left + 1);
                }
            }
            "type_identifier" => {
                let name = tree.text(node);
                let named = self.code.types_called(file, name);
                for At { file, node } in named {
                    self.typed(file, node, from, left);
                }
            }
            "interface_declaration" => {
                if let Some(body) = tree.child(node, "body") {
                    self.typed(file, body, from, left);
                }
            }
            "type_alias_declaration" => {
                if let Some(value) = tree.child(node, "value") {
                    self.typed(file, value, from, left);
                }
            }
            "object_type" | "interface_body" | "intersection_type" => {
                for member in tree.children(node) {
                    if !tree.is(member, "property_signature") {
                        if tree.is(node, "intersection_type") {
                            self.typed(file, member, from, left);
                        }
                        continue;
                    }
                    let Some(name) = tree.child(member, "name") else {
                        continue;
                    };
                    let inner = From {
                        path: from.path.with(plain_key(tree.text(name))),
                        ..from.clone()
                    };
                    let rest = tree.text(member);
                    let after = rest.strip_prefix("readonly ").unwrap_or(rest);
                    let after = after.strip_prefix(tree.text(name)).unwrap_or(after);
                    if after.trim_start().starts_with('?') {
                        self.read(here(member), &inner, Need::Asked, None, &[]);
                    }
                    if let Some(annotation) = tree.child(member, "type") {
                        self.typed(file, annotation, &inner, left);
                    }
                }
            }
            _ => {}
        }
    }

    /// What a parameter or a declaration binds: a name, or fields taken out at once.
    pub(super) fn pattern(&mut self, file: FileId, node: NodeId, from: &From) {
        let Some(module) = self.module(file) else {
            return self.goes_on(from);
        };
        let tree = &module.tree;
        let here = |node| At { file, node };
        match tree.kind(node) {
            "identifier" | "shorthand_property_identifier_pattern" => {
                let key = module.key_of(tree.text(node), node);
                match key {
                    Some(key) => self.name(file, key, from),
                    None => self.goes_on(from),
                }
            }
            "assignment_pattern" | "object_assignment_pattern" => {
                self.read(here(node), from, Need::Asked, None, &[]);
                if let Some(inner) = tree.child(node, "left") {
                    self.pattern(file, inner, from);
                }
            }
            // `const { success, data } = Order.safeParse(raw)`
            "object_pattern" if from.is_result => {
                let inner = From {
                    is_result: false,
                    ..from.clone()
                };
                for member in tree.children(node) {
                    let (key, value) = match tree.kind(member) {
                        "pair_pattern" => (tree.child(member, "key"), tree.child(member, "value")),
                        _ => (Some(member), Some(member)),
                    };
                    if key.is_some_and(|key| tree.text(key) == "data") {
                        if let Some(value) = value {
                            self.pattern(file, value, &inner);
                        }
                    }
                }
            }
            "object_pattern" => {
                let around = self.conditions(module, here(node));
                self.read(here(node), from, Need::Needed, Some(What::Fields), &around);
                for member in tree.children(node) {
                    let (key, value) = match tree.kind(member) {
                        "pair_pattern" => (tree.child(member, "key"), tree.child(member, "value")),
                        "shorthand_property_identifier_pattern" => (Some(member), Some(member)),
                        "object_assignment_pattern" => (tree.child(member, "left"), Some(member)),
                        "comment" => continue,
                        "rest_pattern" => {
                            self.pattern(file, member, from);
                            continue;
                        }
                        _ => (None, None),
                    };
                    let is_plain = |key: &NodeId| !tree.is(*key, "computed_property_name");
                    let (Some(key), Some(value)) = (key.filter(is_plain), value) else {
                        self.goes_on(from);
                        continue;
                    };
                    let inner = From {
                        path: from.path.with(plain_key(tree.text(key))),
                        ..from.clone()
                    };
                    self.pattern(file, value, &inner);
                }
            }
            // `const { type, ...more } = message`
            "rest_pattern" => {
                if let Some(inner) = tree.children(node).next() {
                    self.pattern(file, inner, from);
                }
            }
            "array_pattern" => {
                let around = self.conditions(module, here(node));
                self.read(here(node), from, Need::Needed, Some(What::List), &around);
            }
            _ => self.goes_on(from),
        }
    }

    fn enter(&mut self, file: FileId, name: Scoped<'s>, from: &From) {
        let known = self.names.entry((file, name)).or_default();
        known.push((from.path.clone(), from.by.clone()));
    }

    /// Whether a function that got the message can be read once more for a second call:
    /// `emit(message.type, message); emit("*", message)`. Only when the other values say nothing
    /// but what a table is asked for, because they are read as those of the first call.
    fn may_run_again(
        &self,
        file: FileId,
        name: Scoped<'s>,
        known: &[Entered],
        from: &From,
    ) -> bool {
        const MOST: usize = 4;
        let Some((call, around)) = from.by.split_last() else {
            return false;
        };
        let is_like_it = |(path, by): &Entered| {
            let last = by.split_last();
            *path == from.path && last.is_some_and(|(last, of)| last != call && of == around)
        };
        if known.len() >= MOST || around.contains(call) || !known.iter().all(is_like_it) {
            return false;
        }
        let Some(module) = self.module(file) else {
            return false;
        };
        let Some(Binding::Param(param)) = module.binding_at(name) else {
            return false;
        };
        let text = |call: At, index: usize| {
            let given = self.code.argument(call, index);
            given.map(|given| self.code.program.text(given))
        };
        let first = known.first().and_then(|(_, by)| by.last());
        let all = parameters(module, param.function).into_iter().enumerate();
        let mut others = all.filter(|(index, _)| {
            *index != param.index
                && first.is_none_or(|first| text(*first, *index) != text(*call, *index))
        });
        others.all(|(_, other)| {
            let tree = &module.tree;
            let other = tree.child(other, "pattern").unwrap_or(other);
            let key = module.key_of(tree.text(other), other);
            tree.is(other, "identifier")
                && key.is_some_and(|key| {
                    let places = module.places_of(key).iter().copied();
                    let mut places = places.filter(|place| !declares(module, *place));
                    places.all(|place| is_a_key(module, place))
                })
        })
    }

    /// Every use of a name that holds the message or a part of it.
    pub(super) fn name(&mut self, file: FileId, name: Scoped<'s>, from: &From) {
        let Some(module) = self.module(file) else {
            return self.goes_on(from);
        };
        let known = self.names.get(&(file, name));
        if known.is_some_and(|known| from.calls > 0 && !self.may_run_again(file, name, known, from))
        {
            if let Some(call) = from.by.last() {
                for given in self.code.arguments(*call) {
                    if self.code.program.kind(given) == "string" {
                        let text = plain_key(self.code.program.text(given));
                        self.beside.insert(text.to_string());
                    }
                }
            }
            return self.goes_on(from);
        }
        self.enter(file, name, from);
        let places = module.places_of(name);
        // `order = JSON.parse(order)`: from here on it holds something else.
        let last = places
            .iter()
            .find(|place| is_given_another(module, **place));
        let last = last.map(|place| module.tree.parent(*place));
        if last.is_some() {
            self.goes_on(from);
        }
        for place in places {
            let is_later =
                last.is_some_and(|last| *place > last && !module.tree.holds(last, *place));
            if is_later || is_given_another(module, *place) {
                continue;
            }
            let Some(left) = self.left.checked_sub(1) else {
                return self.goes_on(from);
            };
            self.left = left;
            if declares(module, *place) {
                continue;
            }
            self.place(At { file, node: *place }, from);
        }
    }

    /// Every use of a name from the place on where it gets a part of the message.
    fn name_from(&mut self, file: FileId, name: Scoped<'s>, set: NodeId, from: &From) {
        let Some(module) = self.module(file) else {
            return self.goes_on(from);
        };
        self.enter(file, name, from);
        let tree = &module.tree;
        let places = module.places_of(name).iter().copied();
        let places = places.filter(|p| *p > set && !tree.holds(set, *p));
        for place in places {
            let Some(left) = self.left.checked_sub(1) else {
                return self.goes_on(from);
            };
            self.left = left;
            if is_given_another(module, place) {
                // From here on it holds something else.
                return self.goes_on(from);
            }
            self.place(At { file, node: place }, from);
        }
    }

    pub(super) fn place(&mut self, at: At, from: &From) {
        let Some(module) = self.module(at.file) else {
            return self.goes_on(from);
        };
        let tree = &module.tree;
        let here = |node| At {
            file: at.file,
            node,
        };
        let outer = from.depends_on.clone();
        let mut from = from.clone();
        from.depends_on.extend(self.conditions(module, at));
        // They are in `from` already.
        let around: Vec<Condition> = Vec::new();
        let mut node = at.node;
        // `order?.total` asks for `order` only.
        loop {
            self.parts.insert(here(node), from.path.clone());
            let up = tree.parent(node);
            if up == node {
                return;
            }
            let is = |field: &str| tree.child(up, field) == Some(node);
            let is_first = tree.children(up).next() == Some(node);
            match tree.kind(up) {
                "parenthesized_expression" | "non_null_expression" | "await_expression" => {}
                "as_expression" | "satisfies_expression" if is_first => {}
                "as_expression" | "satisfies_expression" => return,
                "member_expression" | "subscript_expression" if is("object") => {
                    let need = match tree.child_of_kind(up, "optional_chain") {
                        Some(_) => Need::Asked,
                        None => Need::Needed,
                    };
                    let key = tree.child(up, "property").or_else(|| {
                        let index = tree.child(up, "index")?;
                        tree.is(index, "string").then_some(index)
                    });
                    if key.is_none() && self.is_a_row_of(here(up)) {
                        self.read(here(up), &from, need, None, &around);
                        from = from.a_row();
                        node = up;
                        continue;
                    }
                    let Some(key) = key.map(|key| plain_key(tree.text(key))) else {
                        self.read(here(up), &from, need, None, &around);
                        return self.goes_on(&from);
                    };
                    if from.is_result {
                        if key != "data" {
                            return;
                        }
                        from.is_result = false;
                        node = up;
                        continue;
                    }
                    let outer = tree.parent(up);
                    let is_called = tree.is(outer, "call_expression")
                        && tree.child(outer, "function") == Some(up);
                    // `data.toString()` of a web socket is its text too.
                    if key == "toString" && is_called && self.is_text(&from.path) {
                        node = outer;
                        continue;
                    }
                    if key == "length" || (is_called && method_of(key).is_some()) {
                        let what = method_of(key).flatten();
                        self.read(here(up), &from, need, what, &around);
                        if key == "hasOwnProperty" {
                            self.goes_on(&from);
                        }
                        if !is_called || method_of(key) == Some(Some(What::Text)) {
                            return;
                        }
                        match self.rows_taken(here(outer), key, &from) {
                            After::SameRows => {}
                            After::Row => from.path = from.path.with(EACH),
                            After::Nothing => return,
                        }
                        node = outer;
                        continue;
                    }
                    self.read(here(up), &from, need, Some(What::Fields), &around);
                    from.path = from.path.with(key);
                }
                "call_expression" if is("function") => {
                    let after = tree.text(up).strip_prefix(tree.text(node));
                    let is_asked = after.is_some_and(|a| a.trim_start().starts_with("?."));
                    let need = if is_asked { Need::Asked } else { Need::Needed };
                    let what = Some(What::Function);
                    return self.read(here(node), &from, need, what, &around);
                }
                "arguments" => return self.argument(here(node), here(up), &from, &around),
                "binary_expression" => {
                    let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
                    let other = match is("left") {
                        true => tree.child(up, "right"),
                        false => tree.child(up, "left"),
                    };
                    let other = other.map(|other| module.bare(other));
                    match operator {
                        "||" | "??" | "&&" if is("left") => {
                            self.read(here(node), &from, Need::Asked, None, &around);
                            if operator == "&&" {
                                return;
                            }
                        }
                        // It is what the whole gives.
                        "||" | "??" | "&&" => {}
                        "===" | "!==" | "==" | "!=" => {
                            let is_nothing =
                                other.is_some_and(|o| matches!(tree.text(o), "null" | "undefined"));
                            let need = if is_nothing { Need::Asked } else { Need::Used };
                            return self.read(here(node), &from, need, None, &around);
                        }
                        // `"total" in order`
                        "in" => {
                            let key = other.filter(|o| is("right") && tree.is(*o, "string"));
                            let Some(key) = key else {
                                return self.goes_on(&from);
                            };
                            from.path = from.path.with(plain_key(tree.text(key)));
                            return self.read(here(node), &from, Need::Asked, None, &around);
                        }
                        "instanceof" => {
                            return self.read(here(node), &from, Need::Asked, None, &around);
                        }
                        _ => return self.read(here(node), &from, Need::Used, None, &around),
                    }
                }
                "unary_expression" => {
                    return self.read(here(node), &from, Need::Asked, None, &around);
                }
                "if_statement" | "while_statement" | "do_statement" | "ternary_expression"
                    if is("condition") =>
                {
                    return self.read(here(node), &from, Need::Asked, None, &around);
                }
                "ternary_expression" => {}
                "variable_declarator" if is("value") => {
                    let Some(name) = tree.child(up, "name") else {
                        return self.goes_on(&from);
                    };
                    // Each use of the name has the conditions around it itself.
                    from.depends_on = outer;
                    return self.pattern(at.file, name, &from);
                }
                "assignment_expression" if is("left") => {
                    return self.read(here(node), &from, Need::Set, None, &around);
                }
                // `msg = JSON.parse(msg)`, `let msg; try { msg = JSON.parse(raw); }`
                "assignment_expression" => {
                    self.read(here(node), &from, Need::Used, None, &around);
                    let name = tree.child(up, "left");
                    let name = name.filter(|name| tree.is(*name, "identifier"));
                    let key = name.and_then(|name| module.key_of(tree.text(name), name));
                    let Some(key) = key else {
                        return self.goes_on(&from);
                    };
                    from.depends_on = outer;
                    return self.name_from(at.file, key, up, &from);
                }
                "for_in_statement" if is("right") => {
                    let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
                    if operator != "of" {
                        return self.goes_on(&from);
                    }
                    let what = Some(What::List);
                    self.read(here(node), &from, Need::Needed, what, &around);
                    if let Some(row) = tree.child(up, "left") {
                        let mut of_it = from.a_row();
                        of_it.rows_at = from.rows_at;
                        self.pattern(at.file, row, &of_it);
                    }
                    return;
                }
                "spread_element" => {
                    let outer = tree.kind(tree.parent(up));
                    if outer == "object" {
                        self.read(here(node), &from, Need::Asked, None, &around);
                    } else {
                        let what = Some(What::List);
                        self.read(here(node), &from, Need::Needed, what, &around);
                    }
                    return self.goes_on(&from);
                }
                "expression_statement" => {
                    if !from.path.fields.is_empty() {
                        self.read(here(node), &from, Need::Asked, None, &around);
                    }
                    return;
                }
                "update_expression" | "switch_statement" | "augmented_assignment_expression" => {
                    return self.read(here(node), &from, Need::Used, None, &around);
                }
                "template_substitution" => {
                    return self.read(here(node), &from, Need::Used, None, &around);
                }
                // What a function gives back goes to where it is called.
                "return_statement"
                    if self.wire.is_some() && !from.by.is_empty() && !from.is_in_rows() =>
                {
                    return self.given_back(&from);
                }
                kind if is_function(kind)
                    && is("body")
                    && !from.is_in_rows()
                    && self.wire.is_some()
                    && !from.by.is_empty() =>
                {
                    return self.given_back(&from);
                }
                "return_statement" | "object" | "pair" | "array" | "arrow_function"
                    if from.by.is_empty()
                        && !from.is_in_rows()
                        && self.given_to_callers(here(node), &from) =>
                {
                    return;
                }
                // `useEffect(() => { ... }, [last])`: only when to run it.
                "array" if is_of_a_hook(module, up) => return,
                _ => {
                    self.read(here(node), &from, Need::Used, None, &around);
                    return self.goes_on(&from);
                }
            }
            node = up;
        }
    }

    /// `save(order)`: what the function does with it, when the repository has it.
    fn argument(&mut self, at: At, arguments: At, from: &From, around: &[Condition]) {
        let Some(module) = self.module(at.file) else {
            return self.goes_on(from);
        };
        let tree = &module.tree;
        let call = At {
            file: at.file,
            node: tree.parent(arguments.node),
        };
        let called = tree.child(call.node, "function");
        if self.wire.is_some() && self.wired(call, called, from) {
            return;
        }
        if self.checked_by_a_schema(call, from) {
            return;
        }
        match called.map_or("", |c| tree.text(c)) {
            "JSON.parse" => {
                self.read(at, from, Need::Needed, Some(What::Text), around);
                return self.goes_on(from);
            }
            name if name.starts_with("console.") => return,
            "String" | "Boolean" => return self.read(at, from, Need::Asked, None, around),
            _ => {}
        }
        if self.fills_up(call, at, from) {
            return;
        }
        let index = tree.children(arguments.node).position(|a| a == at.node);
        let before = tree.children(arguments.node).take(index.unwrap_or(0));
        let is_shifted = before.into_iter().any(|a| tree.is(a, "spread_element"));
        self.handed.extend(index.map(|index| (call, index)));
        let function = self.code.callee(call).filter(|_| !is_shifted);
        if let (None, Some(index), Some(called), false) = (function, index, called, is_shifted) {
            let called = At {
                file: at.file,
                node: called,
            };
            let mut inner = from.clone();
            inner.depends_on.extend_from_slice(around);
            if self.onward(call, called, index, &inner) {
                return;
            }
        }
        let next = function.zip(index).and_then(|(function, index)| {
            let module = self.module(function.file)?;
            is_function(module.tree.kind(function.node)).then_some(())?;
            Some((
                function,
                parameters(module, function.node).get(index).copied(),
            ))
        });
        match next {
            Some((function, Some(parameter))) if from.calls < MAX_CALLS => {
                let inner = From {
                    path: from.path.clone(),
                    depends_on: [from.depends_on.as_slice(), around].concat(),
                    calls: from.calls + 1,
                    by: from.by.iter().copied().chain([call]).collect(),
                    is_result: from.is_result,
                    is_filled: from.is_filled,
                    rows_at: from.rows_at,
                };
                self.parameter(function, parameter, &inner);
            }
            // It has no parameter for it.
            Some((_, None)) => {}
            _ => {
                self.read(at, from, Need::Used, None, around);
                self.goes_on(from);
            }
        }
    }

    // ── web sockets ──────────────────────────────────────────────────────────

    /// Follows the message of a web socket: the function gets the event, or the text itself, and
    /// the message is what `JSON.parse` makes of that text. `false` when the code doesn't show
    /// the function.
    pub(super) fn follow_wire(&mut self, handler: At, wire: Wire) -> bool {
        let at = wire.at;
        self.wire = Some(wire);
        self.callers = Callers::All;
        self.follow_one(handler, at, EVENT)
    }

    /// The first value is the message.
    pub(super) fn follow_value(&mut self, handler: At) -> bool {
        self.wire = Some(Wire {
            text: Vec::new(),
            at: 0,
        });
        self.follow_one(handler, 0, 0)
    }

    fn follow_one(&mut self, handler: At, at: usize, value: usize) -> bool {
        let Some(function) = self.code.function(handler) else {
            return false;
        };
        let Some(module) = self.module(function.file) else {
            return false;
        };
        let own = self.code.bound(handler).unwrap_or(0);
        if let Some(first) = parameters(module, function.node).get(own + at) {
            let event = From {
                path: Path::of(value),
                ..From::default()
            };
            self.parameter(function, *first, &event);
        }
        true
    }

    fn is_a_part(&self, at: At) -> bool {
        let bare = self.module(at.file).map(|module| module.bare(at.node));
        bare.is_some_and(|node| self.parts.contains_key(&At { node, ..at }))
    }

    fn is_text(&self, path: &Path) -> bool {
        let wire = self.wire.as_ref();
        path.value == EVENT && wire.is_some_and(|wire| wire.text == path.fields)
    }

    fn given_back(&mut self, from: &From) {
        let mut from = from.clone();
        if let Some(call) = from.by.pop() {
            self.place(call, &from);
        }
    }

    /// Calls that give the message back, or do nothing with it.
    fn wired(&mut self, call: At, called: Option<NodeId>, from: &From) -> bool {
        let Some(module) = self.module(call.file) else {
            return false;
        };
        let tree = &module.tree;
        let name = called.map_or("", |c| tree.text(c));
        let method = name.rsplit('.').next().unwrap_or(name);
        if self.is_text(&from.path) {
            match name {
                "JSON.parse" => {
                    let message = From {
                        path: Path::of(0),
                        ..from.clone()
                    };
                    self.place(call, &message);
                    return true;
                }
                "String" => {
                    self.place(call, from);
                    return true;
                }
                _ => return false,
            }
        }
        if from.path.value == EVENT {
            return false;
        }
        // `logger.warn("unknown message", msg)`
        if is_log(name) {
            return true;
        }
        // `Message.parse(msg)` of a package that checks it.
        if method == "parse" && from.path.fields.is_empty() {
            if !self.checked_by_a_schema(call, from) {
                self.place(call, from);
            }
            return true;
        }
        // `handlers[msg.type](msg)`
        let table = called.map(|c| module.bare(c));
        let table = table.filter(|c| tree.is(*c, "subscript_expression"));
        let table = table.and_then(|c| Some((tree.child(c, "object")?, tree.child(c, "index")?)));
        let Some((object, index)) = table else {
            return false;
        };
        let here = |node| At {
            file: call.file,
            node,
        };
        let entries = self.entries(here(object));
        if entries.is_empty() {
            return false;
        }
        let arguments = self.code.arguments(call);
        for (name, function) in entries {
            let Some(module) = self.module(function.file) else {
                continue;
            };
            let parameters = parameters(module, function.node);
            for (argument, parameter) in arguments.iter().zip(parameters) {
                if self.parts.get(argument) != Some(&from.path) {
                    continue;
                }
                let mut inner = from.clone();
                inner.depends_on.push(Condition {
                    on: Some(here(index)),
                    way: Way::Named(name.clone()),
                });
                inner.calls += 1;
                inner.by.push(call);
                self.parameter(function, parameter, &inner);
            }
        }
        true
    }

    /// `Order.parse(raw)`, `Order.safeParse(raw)` with a schema that is shown: it gives the message
    /// back as it is, or with something else in it.
    fn checked_by_a_schema(&mut self, call: At, from: &From) -> bool {
        // Each of them may put something else in the message.
        const FILLS: &[&str] = &[
            "default(",
            "prefault(",
            "transform(",
            "preprocess(",
            "catch(",
            "coerce",
            "pipe(",
            "overwrite(",
            "codec(",
            "extend(",
            "merge(",
            "...",
        ];
        let Some((schema, method)) = self.code.method(call) else {
            return false;
        };
        let is_result = match method {
            "parse" | "parseAsync" => false,
            "safeParse" | "safeParseAsync" => true,
            _ => return false,
        };
        let Value::Code(made) = self.code.program.value(schema) else {
            return false;
        };
        let text = self
            .module(made.file)
            .map(|module| module.tree.text(made.node));
        let Some(text) = text.filter(|text| text.contains("object(")) else {
            return false;
        };
        // A part of it stands elsewhere: `address: Address`.
        let is_filled = from.is_filled || FILLS.iter().any(|word| text.contains(word));
        let inner = From {
            is_result,
            is_filled,
            ..from.clone()
        };
        if is_filled {
            self.goes_on(from);
        }
        self.place(call, &inner);
        true
    }

    /// The names and the functions of a table that is written out.
    pub(super) fn entries(&self, table: At) -> Vec<(String, At)> {
        let Some(object) = self.code.object(table) else {
            return Vec::new();
        };
        let Some(module) = self.module(object.file) else {
            return Vec::new();
        };
        let tree = &module.tree;
        let here = |node| At {
            file: object.file,
            node,
        };
        let entry = |entry: NodeId| {
            let (key, value) = match tree.kind(entry) {
                "pair" => (tree.child(entry, "key")?, tree.child(entry, "value")?),
                "method_definition" => (tree.child(entry, "name")?, entry),
                "shorthand_property_identifier" => (entry, entry),
                _ => return None,
            };
            let is_plain = !tree.is(key, "computed_property_name");
            let function = self.code.function(here(value))?;
            is_plain.then(|| (plain_key(tree.text(key)).to_string(), function))
        };
        let entries = tree.children(object.node);
        let entries = entries.filter(|e| !tree.is(*e, "comment"));
        entries
            .map(entry)
            .collect::<Option<_>>()
            .unwrap_or_default()
    }

    /// What decides whether the function around `at` gets there.
    fn conditions(&self, module: &Module<'s>, at: At) -> Vec<Condition> {
        let tree = &module.tree;
        let mut found = Vec::new();
        let mut node = at.node;
        loop {
            let up = tree.parent(node);
            if up == node {
                return found;
            }
            let of = |field: &str| tree.child(up, field);
            let here = |node| At {
                file: at.file,
                node,
            };
            let on = |field: &str, way: Way| Condition {
                on: of(field).map(here),
                way,
            };
            match tree.kind(up) {
                "if_statement" | "ternary_expression" | "while_statement"
                    if of("condition") != Some(node) =>
                {
                    let is_no = of("alternative") == Some(node);
                    found.push(on("condition", if is_no { Way::False } else { Way::True }));
                }
                "binary_expression" if of("right") == Some(node) => {
                    let operator = of("operator").map_or("", |o| tree.text(o));
                    let way = match operator {
                        "&&" => Way::True,
                        "||" => Way::False,
                        _ => Way::NotKnown,
                    };
                    if matches!(operator, "&&" | "||" | "??") {
                        found.push(on("left", way));
                    }
                }
                "switch_case" | "switch_default" if of("value") != Some(node) => {
                    let switch = tree.parent(tree.parent(up));
                    found.push(Condition {
                        on: tree.child(switch, "value").map(here),
                        way: Way::Case(here(up)),
                    });
                }
                // `for (const row of rows)`: each row of the message gets there.
                "for_in_statement"
                    if of("right").is_some_and(|list| self.is_a_part(here(list))) => {}
                "catch_clause" | "for_statement" | "for_in_statement"
                    if of("right") != Some(node) =>
                {
                    found.push(Condition::OTHER);
                }
                "try_statement" if of("body") == Some(node) => found.push(Condition::TRIED),
                "try_statement" => found.push(Condition::OTHER),
                kind if is_function(kind) => {
                    let is_run = tree.is(tree.parent(up), "call_expression");
                    // The function itself is the one that gets the message, or one inside it.
                    let outer = tree.parent(up);
                    if outer == up || self.is_followed(module, up) || is_run {
                        return found;
                    }
                    found.push(Condition::OTHER);
                }
                // `if (!order) return;` before it.
                "statement_block" | "program" => {
                    for before in tree.children(up).take_while(|c| *c != node) {
                        if !tree.is(before, "if_statement") {
                            continue;
                        }
                        let mut inside = tree.subtree_without(before, is_function);
                        if inside.any(|n| {
                            matches!(
                                tree.kind(n),
                                "return_statement" | "throw_statement" | "continue_statement"
                            )
                        }) {
                            // Only when it leaves for sure does the rest say something.
                            let yes = tree.child(before, "consequence");
                            let last = yes.map(|yes| match tree.kind(yes) {
                                "statement_block" => tree.children(yes).last().unwrap_or(yes),
                                _ => yes,
                            });
                            let leaves = last.is_some_and(|last| {
                                matches!(
                                    tree.kind(last),
                                    "return_statement" | "throw_statement" | "continue_statement"
                                )
                            }) && tree.child(before, "alternative").is_none();
                            found.push(Condition {
                                on: tree.child(before, "condition").map(here),
                                way: if leaves { Way::False } else { Way::Passed },
                            });
                        }
                    }
                }
                _ => {}
            }
            node = up;
        }
    }

    /// Whether a function is one whose parameters hold the message.
    fn is_followed(&self, module: &Module<'s>, function: NodeId) -> bool {
        self.names.keys().any(|(file, (scope, _))| {
            *scope == function
                && self
                    .module(*file)
                    .is_some_and(|of| std::ptr::eq(of, module))
        })
    }
}

/// `done({ ok: true })`: the call of a value of the message.
fn is_answer(read: &Read) -> bool {
    read.path.fields.is_empty() && read.what == Some(What::Function) && read.need == Need::Needed
}

/// The list of `useEffect(f, [last])`.
fn is_of_a_hook(module: &Module<'_>, list: NodeId) -> bool {
    let tree = &module.tree;
    let arguments = tree.parent(list);
    let called = tree.child(tree.parent(arguments), "function");
    let called = called.map_or("", |called| tree.text(called));
    let name = called.rsplit('.').next().unwrap_or(called);
    tree.is(arguments, "arguments")
        && name.starts_with("use")
        && tree.children(arguments).position(|one| one == list) == Some(1)
}

/// `console.log`, `logger.warn`
pub(super) fn is_log(called: &str) -> bool {
    let method = called.rsplit_once('.').map(|(_, method)| method);
    method.is_some_and(|method| LOGS.contains(&method))
}

/// Whether a name gets another value here.
fn is_given_another(module: &Module<'_>, node: NodeId) -> bool {
    let tree = &module.tree;
    let up = tree.parent(node);
    tree.child(up, "left") == Some(node)
        && matches!(
            tree.kind(up),
            "assignment_expression" | "augmented_assignment_expression"
        )
}

/// Whether a name stands where it is declared.
fn declares(module: &Module<'_>, node: NodeId) -> bool {
    let tree = &module.tree;
    let up = tree.parent(node);
    let is = |field: &str| tree.child(up, field) == Some(node);
    match tree.kind(up) {
        "variable_declarator" => is("name"),
        "required_parameter" | "optional_parameter" => is("pattern"),
        "formal_parameters" | "object_pattern" | "array_pattern" | "rest_pattern" => true,
        "pair_pattern" => is("value"),
        "assignment_pattern" | "object_assignment_pattern" => is("left"),
        kind if is_function(kind) => is("parameter") || is("name"),
        _ => tree.is(node, "shorthand_property_identifier_pattern"),
    }
}

/// What a value has to be for a method. `None` when no kind of value has it.
fn method_of(name: &str) -> Option<Option<What>> {
    let what = match name {
        "map" | "forEach" | "filter" | "reduce" | "push" | "pop" | "shift" | "unshift" | "find"
        | "findIndex" | "some" | "every" | "sort" | "join" | "flat" | "flatMap" | "splice"
        | "reverse" => Some(What::List),
        "toUpperCase" | "toLowerCase" | "trim" | "split" | "startsWith" | "endsWith"
        | "replace" | "replaceAll" | "charAt" | "charCodeAt" | "padStart" | "padEnd"
        | "substring" | "substr" | "match" | "localeCompare" | "repeat" => Some(What::Text),
        "toFixed" | "toPrecision" => Some(What::Number),
        "slice" | "concat" | "includes" | "indexOf" | "lastIndexOf" | "at" => {
            Some(What::TextOrList)
        }
        "toString" | "valueOf" | "toLocaleString" | "length" | "hasOwnProperty" => None,
        _ => return None,
    };
    Some(what)
}

/// `type` of `handlers[type]`, `handlers.get(type)` and `handlers.has(type)`.
fn is_a_key(module: &Module<'_>, place: NodeId) -> bool {
    let tree = &module.tree;
    let up = tree.parent(place);
    if tree.is(up, "arguments") {
        let called = tree.child(tree.parent(up), "function");
        let method = called.and_then(|called| tree.child(called, "property"));
        return method.is_some_and(|m| matches!(tree.text(m), "get" | "has"));
    }
    tree.child(up, "index") == Some(place)
}
