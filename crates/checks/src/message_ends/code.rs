//! What every reader asks of the code: which text a name is, also through constants and helper
//! functions, who made a value, and every place a value goes.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use super::form::{End, Gap, OtherEnd, Road, Side};
use super::pattern::{Pattern, Piece};
use super::reach::Elsewhere;
use crate::client_server::app::flow::{self, Act, Reach, Start};
use crate::client_server::app::request::member_call;
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::syntax::module::{is_function, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Program, Value};
use crate::client_server::text::{given, Given, ParamRef, Piece as TextPiece, Reader, Text};
use crate::client_server::Place;
use crate::model_calls::normalize_specifier;

/// Helper functions followed from a call of the library to the code that writes the name.
const MAX_HELPERS: usize = 3;
/// Names found for one place. Past them it counts as built at run time.
const MAX_NAMES: usize = 200;
/// Steps one walk may take. Past them the value counts as handed to code that isn't followed.
const MAX_STEPS: usize = 50_000;
/// Functions and lists followed for what is sent.
const MAX_DEPTH: usize = 6;

/// A name as the code writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Written {
    pub(super) pattern: Pattern,
    /// The call of a helper function that gives the name, when it is not written in place.
    pub(super) by: Option<By>,
}

/// A call of a helper function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct By {
    pub(super) call: At,
    /// Whether the code shows that this call, and each one on the way, runs that very helper.
    /// `bus.on(name)` may run any method `on` when nothing shows what `bus` is.
    pub(super) sure: bool,
}

/// The helper that gives an object and the one that gives a name in it, the name's first.
pub(super) fn both(name: Option<By>, object: Option<By>) -> Option<By> {
    match (name, object) {
        (Some(name), Some(object)) => Some(By {
            call: name.call,
            sure: name.sure && object.sure,
        }),
        (name, object) => name.or(object),
    }
}

impl Written {
    pub(super) fn open() -> Self {
        Written {
            pattern: Pattern::open(),
            by: None,
        }
    }
}

/// Who made a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Maker<'s> {
    /// A package: its name and what of it was called.
    Package(String, Vec<&'s str>),
    /// The code shows it, and it is no package.
    Other,
    /// It is imported from a file or a package of our own that this repository doesn't hold.
    Hidden,
    NotShown,
}

impl Maker<'_> {
    /// Whether the code leaves open what the value is.
    pub(super) fn is_open(&self) -> bool {
        matches!(self, Maker::Hidden | Maker::NotShown)
    }
}

/// One thing that is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Item {
    /// An object, and the call of a helper function that gives it.
    Object(At, Option<By>),
    /// Any other expression that the code shows.
    Code(At, Option<By>),
    NotShown,
}

/// The calls of a function, and whether those are all.
struct Callers {
    calls: Vec<By>,
    complete: bool,
}

/// One repository.
pub(super) struct Code<'p, 's> {
    pub(super) program: &'p Program<'s>,
    pub(super) repo: &'p str,
    /// The names of the packages that the inspected repositories make themselves.
    own: &'p HashSet<String>,
    elsewhere: Elsewhere<'p>,
    callers: RefCell<HashMap<At, Rc<Callers>>>,
    /// Every call by the function of the repository it runs. Built on first use.
    calls_of: OnceCell<HashMap<At, Vec<At>>>,
}

impl<'p, 's> Code<'p, 's> {
    pub(super) fn new(
        program: &'p Program<'s>,
        repo: &'p str,
        own: &'p HashSet<String>,
        elsewhere: Elsewhere<'p>,
    ) -> Self {
        Code {
            program,
            repo,
            own,
            elsewhere,
            callers: RefCell::default(),
            calls_of: OnceCell::new(),
        }
    }

    // ── places ───────────────────────────────────────────────────────────────

    /// The lines of a call, from the method on: `.on(...)` of a long chain stands on its own
    /// line.
    pub(super) fn place(&self, at: At) -> Place {
        let mut place = Place::of(self.program, at);
        let method = called(self.program, at)
            .and_then(|c| self.program.module(c.file)?.tree.child(c.node, "property"));
        if let (Some(method), Some(module)) = (method, self.program.module(at.file)) {
            place.line = module.tree.line(method);
        }
        place
    }

    pub(super) fn end(
        &self,
        side: Side,
        road: Road,
        channel: &Pattern,
        name: &Written,
        at: At,
    ) -> End {
        End {
            side,
            road,
            channel: channel.clone(),
            name: name.pattern.clone(),
            other_end: OtherEnd::InTheCode,
            handler: None,
            proven: name.by.is_none_or(|by| by.sure),
            repo: self.repo.to_string(),
            place: self.place(name.by.map_or(at, |by| by.call)),
        }
    }

    /// Something that may hold any name of the road.
    pub(super) fn gap(&self, side: Option<Side>, road: Road, at: At, why: &str) -> Gap {
        Gap {
            repo: self.repo.to_string(),
            place: self.place(at),
            why: why.to_string(),
            side,
            road: Some(road.name),
            channel: Pattern::any(),
            name: Pattern::any(),
        }
    }

    /// What code that isn't read may do with a connection, a client or a channel it can name.
    pub(super) fn gap_elsewhere(&self, side: Option<Side>, road: Road, value: At) -> Option<Gap> {
        let mention = self.elsewhere.reaches(self.program, value)?;
        let why = "code that is not read may use this connection";
        Some(Gap {
            repo: mention.repo,
            place: mention.place,
            ..self.gap(side, road, value, why)
        })
    }

    // ── calls ────────────────────────────────────────────────────────────────

    /// Every call and every `new`.
    pub(super) fn calls(&self) -> impl Iterator<Item = At> + use<'_, 'p, 's> {
        self.program.files().flat_map(|(file, module)| {
            let calls = module.calls.iter();
            calls.map(move |node| At { file, node: *node })
        })
    }

    /// The object and the method of a call `object.method(...)`.
    pub(super) fn method(&self, call: At) -> Option<(At, &'s str)> {
        member_call(self.program, call)
    }

    pub(super) fn arguments(&self, call: At) -> Vec<At> {
        let Some(module) = self.program.module(call.file) else {
            return Vec::new();
        };
        let nodes = module.arguments(call.node).into_iter();
        nodes
            .map(|node| At {
                file: call.file,
                node,
            })
            .collect()
    }

    /// The argument at `index`, or `None` when it isn't given or a spread stands before it.
    pub(super) fn argument(&self, call: At, index: usize) -> Option<At> {
        let arguments = self.arguments(call);
        let is_spread = |at: &At| self.program.kind(*at) == "spread_element";
        let found = arguments.get(index).copied()?;
        (!arguments[..=index].iter().any(is_spread)).then_some(found)
    }

    /// The function an expression stands for, with `x.bind(this)` read as `x`.
    pub(super) fn function(&self, at: At) -> Option<At> {
        let Value::Code(found) = self.program.value(at) else {
            return None;
        };
        if is_function(self.program.kind(found)) {
            return Some(found);
        }
        match self.method(found) {
            Some((of, "bind")) => match self.program.value(of) {
                Value::Code(f) if is_function(self.program.kind(f)) => Some(f),
                _ => None,
            },
            _ => None,
        }
    }

    /// Whether any file loads a package whose name `wanted` takes.
    pub(super) fn uses_package(&self, wanted: impl Fn(&str) -> bool) -> bool {
        self.program
            .files()
            .flat_map(|(_, module)| module.specifiers())
            .any(|s| wanted(&normalize_specifier(s)))
    }

    /// Whether an import leads to code of our own that this repository doesn't hold.
    pub(super) fn has_hidden_imports(&self) -> bool {
        self.program
            .files()
            .flat_map(|(_, module)| module.specifiers())
            .any(|s| self.is_hidden(s))
    }

    /// A package of another inspected repository, a file that is missing (generated, or not
    /// given), or a short name for a folder that no setting explains.
    fn is_hidden(&self, package: &str) -> bool {
        const SHORT: &[&str] = &[".", "/", "~", "#", "$", "@/"];
        let is_own = |own: &String| {
            let rest = package.strip_prefix(own.as_str());
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        SHORT.iter().any(|start| package.starts_with(start)) || self.own.iter().any(is_own)
    }

    /// Where a message goes: the function, wherever it is written.
    pub(super) fn handler(&self, at: At) -> Option<String> {
        let function = self.function(at)?;
        let module = self.program.module(function.file)?;
        let (start, _) = module.tree.span(function.node);
        Some(format!("{}:{start}", self.program.path(function.file)))
    }

    /// The package a call calls, and what of it. A name that no file declares is of no package.
    pub(super) fn called_from(&self, call: At) -> Option<(String, Vec<&'s str>)> {
        let module = self.program.module(call.file)?;
        let node = called_node(module, call.node)?;
        match self.program.value(At {
            file: call.file,
            node,
        }) {
            Value::Outside(outside) => Some((normalize_specifier(outside.specifier), outside.path)),
            Value::Global(path) => Some((String::new(), path)),
            _ => None,
        }
    }

    // ── who made it ──────────────────────────────────────────────────────────

    /// Who made the value of an expression. What React keeps (a context, a state, a reference)
    /// is not shown. What something of a package gives (`mail.emails`, `pusher.channel(name)`)
    /// is of that package too.
    pub(super) fn maker(&self, at: At) -> Maker<'s> {
        let mut at = at;
        for _ in 0..MAX_FOLLOW {
            let value = self.program.value(at);
            let maker = self.maker_of(&value, MAX_HELPERS);
            if maker != Maker::NotShown {
                return maker;
            }
            if let Value::Code(made) = value {
                at = made;
            }
            let Some(module) = self.program.module(at.file) else {
                break;
            };
            let mut node = module.bare(at.node);
            if module.tree.is(node, "call_expression") {
                node = module.tree.child(node, "function").unwrap_or(node);
            }
            let Some(object) = module.tree.child(node, "object") else {
                break;
            };
            at = At {
                file: at.file,
                node: object,
            };
            // Something else may hold what a package made: a list, a map, a context.
            if self.maker_of(&self.program.value(at), MAX_HELPERS) == Maker::Other {
                break;
            }
        }
        Maker::NotShown
    }

    fn maker_of(&self, value: &Value<'s>, left: usize) -> Maker<'s> {
        match value {
            Value::Outside(outside) => {
                let package = normalize_specifier(outside.specifier);
                if matches!(package.as_str(), "react" | "preact" | "preact/hooks") {
                    return Maker::NotShown;
                }
                if self.is_hidden(outside.specifier) {
                    return Maker::Hidden;
                }
                Maker::Package(package, outside.path.clone())
            }
            Value::Code(at) => match self.program.kind(*at) {
                "call_expression" | "new_expression" => self.maker_of_call(*at, left),
                "identifier" | "member_expression" | "subscript_expression" => Maker::NotShown,
                _ => Maker::Other,
            },
            Value::Global(path) => match path.as_slice() {
                ["window" | "globalThis" | "global" | "self", _, ..] => Maker::NotShown,
                _ => Maker::Other,
            },
            Value::Instance(_) | Value::Module(_) => Maker::Other,
            Value::Param(..) | Value::Absent | Value::Unknown => Maker::NotShown,
        }
    }

    fn maker_of_call(&self, call: At, left: usize) -> Maker<'s> {
        let program = self.program;
        let Some(module) = program.module(call.file) else {
            return Maker::NotShown;
        };
        let Some(called) = called_node(module, call.node) else {
            return Maker::NotShown;
        };
        let called = program.value(At {
            file: call.file,
            node: called,
        });
        let Some(left) = left.checked_sub(1) else {
            return Maker::NotShown;
        };
        match called {
            Value::Code(f) if is_function(program.kind(f)) => {
                let returns = program.returns(f);
                let mut makers = returns
                    .iter()
                    .map(|at| self.maker_of(&program.value(*at), left));
                let Some(first) = makers.next() else {
                    return Maker::NotShown;
                };
                if makers.all(|m| m == first) {
                    first
                } else {
                    Maker::NotShown
                }
            }
            value => self.maker_of(&value, left),
        }
    }

    // ── where it goes ────────────────────────────────────────────────────────

    /// Every use of a value that the code shows to be this very value: the keys that lead from it
    /// to what is used, and what is done there. Also what a function gives back is followed to
    /// the calls of that function.
    pub(super) fn uses(&self, start: Start<'s>) -> Vec<(Vec<&'s str>, Act)> {
        let mut found = Vec::new();
        let mut open = vec![start];
        let mut functions: HashSet<At> = HashSet::new();
        while let Some(start) = open.pop() {
            let reach = Reach {
                everywhere: false,
                copies: true,
                steps: MAX_STEPS,
            };
            let walked = flow::uses(self.program, &[start], reach);
            found.extend(walked.uses.into_iter().map(|u| (u.path, u.act)));
            for (at, path) in walked.places {
                let function = self.given_back_by(at).filter(|_| path.is_empty());
                let Some(function) = function.filter(|f| functions.insert(*f)) else {
                    continue;
                };
                open.extend(self.calls_of(function).iter().map(|c| Start::Made(*c)));
            }
        }
        // Walks follow maps, whose order differs from run to run.
        found.sort_by_key(|(path, act)| {
            let at = match act {
                Act::Called(at) | Act::Leaves(Some(at)) | Act::Written(Some(at)) => Some(*at),
                Act::Replaced(at) => Some(*at),
                Act::Leaves(None) | Act::Written(None) | Act::Copied => None,
            };
            (at, path.clone())
        });
        found.dedup();
        found
    }

    /// The function whose result the expression is.
    fn given_back_by(&self, at: At) -> Option<At> {
        let module = self.program.module(at.file)?;
        let tree = &module.tree;
        let up = tree.parent(at.node);
        let here = |node: NodeId| At {
            file: at.file,
            node,
        };
        match tree.kind(up) {
            "return_statement" => module.function_of(up).map(here),
            "arrow_function" if tree.child(up, "body") == Some(at.node) => Some(here(up)),
            _ => None,
        }
    }

    fn calls_of(&self, function: At) -> &[At] {
        let calls = self.calls_of.get_or_init(|| {
            let mut calls: HashMap<At, Vec<At>> = HashMap::new();
            for call in self.calls() {
                if let Some(function) = self.program.callee(call) {
                    calls.entry(function).or_default().push(call);
                }
            }
            calls
        });
        calls.get(&function).map_or(&[], Vec::as_slice)
    }

    /// The function of the repository that a call runs, also when React keeps it:
    /// `const send = useCallback(f, [])`.
    fn runs(&self, call: At) -> Option<At> {
        if let Some(function) = self.program.callee(call) {
            return Some(function);
        }
        let Value::Code(kept) = self.program.value(called(self.program, call)?) else {
            return None;
        };
        match self.called_from(kept)? {
            (package, path)
                if package == "react" && matches!(path.last(), Some(&"useCallback")) =>
            {
                self.function(self.argument(kept, 0)?)
            }
            _ => None,
        }
    }

    /// Every call of a function, also of a method and of one that is handed on.
    fn callers(&self, function: At) -> Rc<Callers> {
        if let Some(known) = self.callers.borrow().get(&function) {
            return Rc::clone(known);
        }
        let reach = Reach {
            everywhere: true,
            copies: false,
            steps: MAX_STEPS,
        };
        let walked = flow::uses(self.program, &[Start::Made(function)], reach);
        let mut calls: Vec<(At, bool)> = Vec::new();
        let mut complete = true;
        for used in walked.uses {
            match used.act {
                Act::Called(call) if used.path.is_empty() => {
                    // A method is found by its name, which others may have too.
                    let runs = self.runs(call);
                    let runs_another = match runs {
                        Some(other) => other != function,
                        None => {
                            called(self.program, call).is_some_and(|c| !self.maker(c).is_open())
                        }
                    };
                    if !runs_another {
                        calls.push((call, runs.is_some()));
                    }
                }
                Act::Leaves(_) => complete = false,
                _ => {}
            }
        }
        calls.sort();
        calls.dedup();
        let found = Rc::new(Callers {
            // Nobody calls it: the framework does, or code that isn't here.
            complete: complete
                && !calls.is_empty()
                && self.elsewhere.reaches(self.program, function).is_none(),
            calls: calls
                .into_iter()
                .map(|(call, sure)| By { call, sure })
                .collect(),
        });
        self.callers
            .borrow_mut()
            .insert(function, Rc::clone(&found));
        found
    }

    // ── names ────────────────────────────────────────────────────────────────

    /// Every name an expression may be. A part that a helper function gets from its callers is
    /// filled in from each of them.
    pub(super) fn names(&self, at: At) -> Vec<Written> {
        self.filled(Reader::new(self.program).read(at))
    }

    /// The names of the member `key` of an object, or `None` when the object has no such key.
    pub(super) fn names_of_member(&self, object: At, key: &'s str) -> Option<Vec<Written>> {
        match self.program.member_of(Value::Code(object), key) {
            Value::Absent => None,
            value => Some(self.names_of(&value)),
        }
    }

    pub(super) fn names_of(&self, value: &Value<'s>) -> Vec<Written> {
        match value {
            Value::Code(at) => self.names(*at),
            Value::Param(file, param) => {
                let param = ParamRef::new(*file, param);
                self.filled(vec![vec![TextPiece::Param(param)]])
            }
            _ => vec![Written::open()],
        }
    }

    fn filled(&self, texts: Vec<Text<'s>>) -> Vec<Written> {
        let mut found = Vec::new();
        let left = Cell::new(MAX_NAMES);
        self.fill(texts, None, MAX_HELPERS, &left, &mut found);
        if left.get() == 0 {
            return vec![Written::open()];
        }
        let mut names: Vec<Written> = Vec::new();
        for one in found {
            if !names.contains(&one) {
                names.push(one);
            }
        }
        if names.is_empty() {
            names.push(Written::open());
        }
        names
    }

    fn fill(
        &self,
        texts: Vec<Text<'s>>,
        by: Option<By>,
        helpers: usize,
        left: &Cell<usize>,
        found: &mut Vec<Written>,
    ) {
        for text in texts {
            if left.get() == 0 {
                return;
            }
            left.set(left.get() - 1);
            if text == [TextPiece::Nothing] {
                continue;
            }
            let param = text.iter().find_map(|piece| match piece {
                TextPiece::Param(param) => Some(param.function),
                _ => None,
            });
            let shown = |found: &mut Vec<Written>| {
                found.push(Written {
                    pattern: shown(&text),
                    by,
                });
            };
            let (Some(function), Some(helpers)) = (param, helpers.checked_sub(1)) else {
                shown(found);
                continue;
            };
            if let Some(items) = self.items_given_to(function) {
                for item in items {
                    let one = [text.clone()];
                    let texts = Reader::new(self.program).filled(&one, function, &[item]);
                    self.fill(texts, by, helpers, left, found);
                }
                continue;
            }
            let callers = self.callers(function);
            if !callers.complete {
                shown(found);
            }
            for call in &callers.calls {
                let one = [text.clone()];
                let arguments = self.arguments(call.call);
                let texts = Reader::new(self.program).filled(&one, function, &arguments);
                self.fill(texts, Some(through(*call, by)), helpers, left, found);
            }
        }
    }

    /// The items of the list a function goes over: `["a", "b"].forEach((name) => ...)`.
    fn items_given_to(&self, function: At) -> Option<Vec<At>> {
        let module = self.program.module(function.file)?;
        let arguments = module.tree.parent(function.node);
        let call = At {
            file: function.file,
            node: module.tree.parent(arguments),
        };
        if !module.tree.is(arguments, "arguments") {
            return None;
        }
        let (list, "forEach" | "map" | "flatMap") = self.method(call)? else {
            return None;
        };
        let Value::Code(list) = self.program.value(list) else {
            return None;
        };
        self.items(list)
    }

    /// The items of a list that is written out.
    pub(super) fn items(&self, list: At) -> Option<Vec<At>> {
        let module = self.program.module(list.file)?;
        if !module.tree.is(list.node, "array") {
            return None;
        }
        let items: Vec<NodeId> = module.tree.children(list.node).collect();
        let is_plain = |n: &NodeId| !module.tree.is(*n, "spread_element");
        let here = |node| At {
            file: list.file,
            node,
        };
        items
            .iter()
            .all(is_plain)
            .then(|| items.into_iter().map(here).collect())
    }

    // ── what is sent ─────────────────────────────────────────────────────────

    /// The objects an expression may stand for, or the items of a list of them.
    pub(super) fn sent(&self, at: At) -> Vec<Item> {
        let mut found = Vec::new();
        self.sent_in(at, None, MAX_DEPTH, &mut found);
        found
    }

    fn sent_in(&self, at: At, by: Option<By>, left: usize, found: &mut Vec<Item>) {
        let program = self.program;
        let (Some(left), true) = (left.checked_sub(1), found.len() < MAX_NAMES) else {
            return found.push(Item::NotShown);
        };
        let target = match program.value(at) {
            Value::Code(target) => target,
            Value::Param(file, param) => {
                return self.sent_by_callers(&ParamRef::new(file, &param), by, left, found);
            }
            _ => return found.push(Item::NotShown),
        };
        let Some(module) = program.module(target.file) else {
            return found.push(Item::NotShown);
        };
        let tree = &module.tree;
        let here = |node| At {
            file: target.file,
            node,
        };
        match tree.kind(target.node) {
            "object" => found.push(Item::Object(target, by)),
            "array" => {
                for item in tree.children(target.node) {
                    let inner = if tree.is(item, "spread_element") {
                        tree.children(item).next().unwrap_or(item)
                    } else {
                        item
                    };
                    self.sent_in(here(inner), by, left, found);
                }
                self.added_to(at, by, left, found);
            }
            "ternary_expression" => {
                for side in ["consequence", "alternative"] {
                    if let Some(side) = tree.child(target.node, side) {
                        self.sent_in(here(side), by, left, found);
                    }
                }
            }
            "call_expression" => {
                let made = match self.method(target) {
                    Some((_, "map" | "flatMap")) => {
                        self.argument(target, 0).and_then(|a| self.function(a))
                    }
                    _ => program.callee(target),
                };
                match made {
                    Some(function) => {
                        let returns = program.returns(function);
                        if returns.is_empty() {
                            found.push(Item::NotShown);
                        }
                        for back in returns {
                            self.sent_in(back, by, left, found);
                        }
                    }
                    None => found.push(Item::Code(target, by)),
                }
            }
            _ => found.push(Item::Code(target, by)),
        }
    }

    /// `list.push(item)` for a list that is made empty first.
    fn added_to(&self, list: At, by: Option<By>, left: usize, found: &mut Vec<Item>) {
        let Some(module) = self.program.module(list.file) else {
            return;
        };
        let name = module.bare(list.node);
        if !module.tree.is(name, "identifier") {
            return;
        }
        let (uses, all) = module.uses_of(module.tree.text(name), name, MAX_NAMES);
        if !all {
            found.push(Item::NotShown);
        }
        for node in uses {
            let member = module.tree.parent(node);
            let call = At {
                file: list.file,
                node: module.tree.parent(member),
            };
            let Some((_, "push" | "unshift")) = self.method(call) else {
                continue;
            };
            for argument in self.arguments(call) {
                if self.program.kind(argument) == "spread_element" {
                    found.push(Item::NotShown);
                } else {
                    self.sent_in(argument, by, left, found);
                }
            }
        }
    }

    fn sent_by_callers(
        &self,
        param: &ParamRef<'s>,
        by: Option<By>,
        left: usize,
        found: &mut Vec<Item>,
    ) {
        let callers = self.callers(param.function);
        if !callers.complete {
            found.push(Item::NotShown);
        }
        for call in &callers.calls {
            let by = Some(through(*call, by));
            match given(self.program, param, &self.arguments(call.call)) {
                Given::Code(at) => self.sent_in(at, by, left, found),
                Given::Param(param) if left > 0 => {
                    self.sent_by_callers(&param, by, left - 1, found);
                }
                Given::Nothing => {}
                Given::Param(_) | Given::Unknown => found.push(Item::NotShown),
            }
        }
    }
}

/// A caller of the helper that `inner` calls in turn.
fn through(caller: By, inner: Option<By>) -> By {
    By {
        call: caller.call,
        sure: caller.sure && inner.is_none_or(|by| by.sure),
    }
}

/// What a call calls, or the class of a `new`.
fn called_node(module: &Module<'_>, call: NodeId) -> Option<NodeId> {
    let tree = &module.tree;
    tree.child(call, "function")
        .or_else(|| tree.child(call, "constructor"))
}

/// The expression a call calls.
fn called(program: &Program<'_>, call: At) -> Option<At> {
    let node = program
        .module(call.file)?
        .tree
        .child(call.node, "function")?;
    Some(At {
        file: call.file,
        node,
    })
}

fn shown(text: &Text<'_>) -> Pattern {
    Pattern::new(text.iter().map(|piece| match piece {
        TextPiece::Text(text) => Piece::Text(text.clone()),
        _ => Piece::Open,
    }))
}
