//! Which names a piece of code can run for: the conditions around it, the code before it that
//! leaves, and the places its function is called from.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use super::objects::{constant, members, object};
use super::roles::{Role, Roles};
use super::schema::method;
use crate::client_server::syntax::module::{is_function, Binding, Module};
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::{At, Program, Value};
use crate::tool_ends::kept::{kept, Kept, Within};
use crate::tool_ends::names::{Decides, Names};

/// Conditions and statements put into one another.
const MAX_INNER: usize = 40;
/// Functions that call one another.
const MAX_CALLS: usize = 6;
/// Lists put into one another.
const MAX_LISTS: usize = 8;

pub(super) struct Flow<'a, 'p, 's> {
    pub(super) program: &'a Program<'s>,
    pub(super) roles: &'a Roles<'p, 's>,
    /// The names a table runs a function for.
    tables: RefCell<HashMap<At, Names>>,
    /// The one tool a model gets in a function.
    only: RefCell<HashMap<At, Names>>,
    kept: Kept,
    calls: Cell<usize>,
    /// Whether the question at hand went through more functions than are followed.
    is_cut: Cell<bool>,
}

/// What a lookup by the name can give.
pub(super) struct Taken {
    pub(super) list: Vec<(String, At)>,
    /// Whether that is all.
    pub(super) whole: bool,
}

impl<'a, 'p, 's> Flow<'a, 'p, 's> {
    pub(super) fn new(program: &'a Program<'s>, roles: &'a Roles<'p, 's>) -> Self {
        Flow {
            program,
            roles,
            tables: RefCell::default(),
            only: RefCell::default(),
            kept: Kept::default(),
            calls: Cell::new(0),
            is_cut: Cell::new(false),
        }
    }

    /// Say that a table runs `function` for these names.
    pub(super) fn hand(&self, function: At, names: &Names) {
        let known = self.tables.borrow().get(&function).cloned();
        let all = known.as_ref().map_or(names.clone(), |k| k.or(names));
        self.tables.borrow_mut().insert(function, all);
        self.kept.clear();
    }

    /// Say that the code of `function` gives its model no tool but this one.
    pub(super) fn gives_only(&self, function: At, name: &str) {
        let names = Names::only([name.to_string()]);
        self.only.borrow_mut().insert(function, names);
        self.kept.clear();
    }

    /// The function a place belongs to, or the root of its file.
    pub(super) fn owner(&self, at: At) -> At {
        let here = |node| At { node, ..at };
        let Some(module) = self.program.module(at.file) else {
            return at;
        };
        let mut function = module.function_of(at.node);
        while let Some(node) = function {
            if !self.runs_where_it_stands(module, here(node)) {
                return here(node);
            }
            function = module.function_of(module.tree.parent(node));
        }
        here(module.tree.root())
    }

    /// Whether the code of a function counts as code of the one around it: it is written as an
    /// argument, or no call is known that runs it. A table or a library that runs it makes it a
    /// function of its own.
    fn runs_where_it_stands(&self, module: &Module<'s>, function: At) -> bool {
        if self.tables.borrow().contains_key(&function) {
            return false;
        }
        let up = module.tree.parent(function.node);
        is_inline(&module.tree, function.node)
            || (module.function_of(up).is_some() && self.roles.callers_of(function).is_empty())
    }

    /// The names the code at `at` can run for.
    pub(super) fn names(&self, at: At) -> Rc<Names> {
        if let Some(known) = self.kept.names.borrow().get(&at) {
            return Rc::clone(known);
        }
        let is_cut = self.is_cut.replace(false);
        let within = self.within(at);
        let owner = self.owner(at);
        let mut found = within.names.and(&self.of_function(owner));
        if let Some(only) = self.only.borrow().get(&owner) {
            found = found.and(only);
        }
        let found = Rc::new(found);
        self.keep(&self.kept.names, at, &found);
        self.is_cut.set(self.is_cut.get() || is_cut);
        found
    }

    /// Keep what was found, unless the functions around went too deep to say all.
    fn keep(&self, known: &RefCell<HashMap<At, Rc<Names>>>, at: At, found: &Rc<Names>) {
        if !self.is_cut.get() {
            known.borrow_mut().insert(at, Rc::clone(found));
        }
    }

    /// The names a function is called for.
    fn of_function(&self, function: At) -> Rc<Names> {
        if let Some(known) = self.kept.called.borrow().get(&function) {
            return Rc::clone(known);
        }
        if self.calls.get() >= MAX_CALLS {
            self.is_cut.set(true);
            return Rc::new(Names::all());
        }
        let is_cut = self.is_cut.replace(false);
        self.calls.set(self.calls.get() + 1);
        let mut found = self.tables.borrow().get(&function).cloned();
        for call in self.roles.callers_of(function) {
            let gives = self.program.module(call.file).is_some_and(|m| {
                let mut arguments = m.arguments(call.node).into_iter();
                arguments.any(|node| self.roles.of(At { node, ..*call }).is_some())
            });
            // One that calls itself brings no new name.
            if gives && self.owner(*call) != function {
                let names = self.names(*call);
                found = Some(found.map_or_else(|| Names::clone(&names), |found| found.or(&names)));
            }
        }
        self.calls.set(self.calls.get() - 1);
        let found = Rc::new(found.unwrap_or_else(Names::all));
        // The outermost question is as good as it gets.
        if self.calls.get() == 0 {
            self.is_cut.set(false);
        }
        self.keep(&self.kept.called, function, &found);
        self.is_cut.set(self.is_cut.get() || is_cut);
        found
    }

    /// The names that get to `at` inside its function, and what lies around that one. Every place
    /// takes over what is known of the one around it, so each condition is read once.
    pub(super) fn within(&self, at: At) -> Rc<Within> {
        let Some(module) = self.program.module(at.file) else {
            return Rc::new(Within::all());
        };
        let tree = &module.tree;
        let here = |node| At { node, ..at };
        let mut inner = Vec::new();
        let mut node = at.node;
        let known = |node| self.kept.around.borrow().get(&here(node)).cloned();
        let mut found = loop {
            if let Some(known) = known(node) {
                break known;
            }
            let up = tree.parent(node);
            if up == node
                || (is_function(tree.kind(node)) && !self.runs_where_it_stands(module, here(node)))
            {
                break kept(&self.kept.around, here(node), Within::all);
            }
            inner.push(node);
            node = up;
        };
        while let Some(node) = inner.pop() {
            if let Some(own) = self.narrowed(module, here(node)) {
                found = Rc::new(own.inside(&found));
            }
            let mut around = self.kept.around.borrow_mut();
            around.insert(here(node), Rc::clone(&found));
        }
        found
    }

    /// What stands directly around `at` says about the names that get there.
    fn narrowed(&self, module: &Module<'s>, at: At) -> Option<Within> {
        let tree = &module.tree;
        let here = |node| At { node, ..at };
        let node = at.node;
        let up = tree.parent(node);
        let (field, span) = (tree.field(node), tree.span(node));
        let decides = |field| {
            let condition = tree.child(up, field).map(here);
            condition.map(|condition| self.decides(condition))
        };
        let own = match tree.kind(up) {
            "if_statement" | "ternary_expression" => match field {
                "consequence" => decides("condition").map(|d| Within::only(d.holds, span)),
                "alternative" => decides("condition").map(|d| Within::only(d.fails, span)),
                _ => None,
            },
            "binary_expression" if field == "right" => {
                match tree.child(up, "operator").map_or("", |o| tree.text(o)) {
                    "&&" => decides("left").map(|d| Within::only(d.holds, span)),
                    "||" => decides("left").map(|d| Within::only(d.fails, span)),
                    _ => None,
                }
            }
            "switch_case" | "switch_default" if field == "body" => {
                let switch = tree.parent(tree.parent(up));
                let cases = self.cases(module, here(switch));
                let own = cases.iter().find(|(case, _)| *case == up);
                own.map(|(_, names)| Within::only(names.clone(), tree.span(up)))
            }
            _ => None,
        };
        let is_block = matches!(
            tree.kind(up),
            "statement_block" | "program" | "switch_case" | "switch_default"
        );
        if !is_block {
            return own;
        }
        let before = kept(&self.kept.before, here(up), || {
            self.before(module, here(up))
        });
        match (own, before.get(&node)) {
            (Some(own), Some(before)) => Some(own.inside(before)),
            (own, before) => own.or_else(|| before.map(|before| Within::clone(before))),
        }
    }

    /// The names that the statements of a block let through to each one after them.
    fn before(&self, module: &Module<'s>, block: At) -> HashMap<NodeId, Rc<Within>> {
        let tree = &module.tree;
        let end = tree.span(block.node).1;
        let mut found = HashMap::new();
        let mut so_far: Option<Rc<Within>> = None;
        for node in tree.children(block.node) {
            if let Some(so_far) = &so_far {
                found.insert(node, Rc::clone(so_far));
            }
            if !matches!(
                tree.kind(node),
                "if_statement" | "switch_statement" | "try_statement"
            ) {
                continue;
            }
            let names = self.past(module, At { node, ..block }, MAX_INNER);
            if *names != Names::all() {
                let own = Within::only((*names).clone(), (tree.span(node).1, end));
                so_far = Some(Rc::new(match &so_far {
                    Some(so_far) => so_far.inside(&own),
                    None => own,
                }));
            }
        }
        found
    }

    /// Each case of a `switch` on the name, with the names that get there.
    fn cases(&self, module: &Module<'s>, switch: At) -> Rc<Vec<(NodeId, Names)>> {
        kept(&self.kept.cases, switch, || self.read_cases(module, switch))
    }

    fn read_cases(&self, module: &Module<'s>, switch: At) -> Vec<(NodeId, Names)> {
        let tree = &module.tree;
        let here = |node| At { node, ..switch };
        let subject = tree.child(switch.node, "value").map(here);
        let is_name = subject.is_some_and(|s| self.is_name(s));
        let is_true = subject.is_some_and(|s| tree.text(module.bare(s.node)) == "true");
        let Some(body) = tree.child(switch.node, "body") else {
            return Vec::new();
        };
        let mut left = Names::all();
        let mut own: Vec<(NodeId, Option<Names>)> = Vec::new();
        for case in tree.children(body) {
            let label = tree.child(case, "value").map(here);
            let decides = label.map(|label| {
                if is_true {
                    return self.decides(label);
                }
                let name = constant(self.program, label).filter(|_| is_name);
                name.map_or_else(Decides::nothing, |name| Decides::is_one_of([name]))
            });
            if let Some(decides) = &decides {
                left = left.and(&decides.fails);
            }
            own.push((case, decides.map(|d| d.holds)));
        }
        let mut falls = Names::none();
        own.into_iter()
            .map(|(case, names)| {
                let names = names.unwrap_or_else(|| left.clone()).or(&falls);
                falls = names.and(&self.past_all(module, here(case), true, MAX_INNER));
                (case, names)
            })
            .collect()
    }

    /// The names that get past all statements in `around`. `breaks`: a `break` leaves them.
    fn past_all(&self, module: &Module<'s>, around: At, breaks: bool, left: usize) -> Names {
        let tree = &module.tree;
        let mut names = Names::all();
        for node in tree.children(around.node) {
            if tree.is(around.node, "switch_case") && tree.field(node) != "body" {
                continue;
            }
            if tree.is(node, "break_statement") && !breaks {
                return names;
            }
            names = names.and(&self.past(module, At { node, ..around }, left));
        }
        names
    }

    /// The names for which the code goes on after the statement at `at`.
    fn past(&self, module: &Module<'s>, at: At, left: usize) -> Rc<Names> {
        let Some(left) = left.checked_sub(1) else {
            return Rc::new(Names::all());
        };
        kept(&self.kept.past, at, || self.read_past(module, at, left))
    }

    fn read_past(&self, module: &Module<'s>, at: At, left: usize) -> Names {
        let tree = &module.tree;
        let here = |node| At { node, ..at };
        let child = |field| tree.child(at.node, field).map(here);
        match tree.kind(at.node) {
            "return_statement" | "throw_statement" | "continue_statement" | "break_statement" => {
                Names::none()
            }
            "statement_block" | "else_clause" => self.past_all(module, at, true, left),
            "if_statement" => {
                let decides = child("condition").map_or_else(Decides::nothing, |c| self.decides(c));
                let after = |field, names: Names| match child(field) {
                    Some(then) => names.and(&self.past(module, then, left)),
                    None => names,
                };
                after("consequence", decides.holds).or(&after("alternative", decides.fails))
            }
            "try_statement" => {
                let past = |at| (*self.past(module, at, left)).clone();
                let body = child("body").map_or_else(Names::all, past);
                let handler = child("handler").and_then(|h| tree.child(h.node, "body"));
                let handler = handler.map(|h| past(here(h)));
                handler.map_or(body.clone(), |handler| body.or(&handler))
            }
            "switch_statement" => {
                let cases = self.cases(module, at);
                let has_default = cases.iter().any(|(c, _)| tree.is(*c, "switch_default"));
                let all = cases.iter().fold(Names::none(), |all, (_, n)| all.or(n));
                let mut after = if has_default {
                    Names::none()
                } else {
                    all.not()
                };
                for (index, (case, names)) in cases.iter().enumerate() {
                    let is_last = index + 1 == cases.len();
                    let breaks = tree
                        .subtree_without(*case, |k| {
                            is_function(k)
                                || k.ends_with("for_statement")
                                || k == "while_statement"
                                || k == "for_in_statement"
                                || k == "switch_statement"
                        })
                        .any(|n| tree.is(n, "break_statement"));
                    if breaks {
                        after = after.or(names);
                    } else if is_last {
                        let falls = self.past_all(module, here(*case), true, left);
                        after = after.or(&names.and(&falls));
                    }
                }
                after
            }
            _ => Names::all(),
        }
    }

    pub(super) fn is_name(&self, at: At) -> bool {
        self.roles.of(at) == Some(Role::Name)
    }

    /// What the condition at `at` says about the name.
    pub(super) fn decides(&self, at: At) -> Decides {
        self.decides_in(at, MAX_INNER)
    }

    fn decides_in(&self, at: At, left: usize) -> Decides {
        let (Some(module), Some(left)) = (self.program.module(at.file), left.checked_sub(1)) else {
            return Decides::nothing();
        };
        let tree = &module.tree;
        let here = |node| At { node, ..at };
        let node = module.bare(at.node);
        let at = here(node);
        let child = |field| tree.child(node, field).map(here);
        if let Some(keys) = self.taken_from(at) {
            return Decides::is_one_of(keys);
        }
        match tree.kind(node) {
            "unary_expression" => {
                let is_not = tree.child(node, "operator").map(|o| tree.text(o)) == Some("!");
                match child("argument").filter(|_| is_not) {
                    Some(inner) => self.decides_in(inner, left).turned(),
                    None => Decides::nothing(),
                }
            }
            "binary_expression" => {
                let (Some(one), Some(other)) = (child("left"), child("right")) else {
                    return Decides::nothing();
                };
                let operator = tree.child(node, "operator").map_or("", |o| tree.text(o));
                match operator {
                    "&&" => self
                        .decides_in(one, left)
                        .and(&self.decides_in(other, left)),
                    "||" => self.decides_in(one, left).or(&self.decides_in(other, left)),
                    "in" if self.is_name(one) => self.keys(other),
                    "===" | "==" | "!==" | "!=" => {
                        let same = self.compared(one, other);
                        if operator.starts_with('!') {
                            same.turned()
                        } else {
                            same
                        }
                    }
                    _ => Decides::nothing(),
                }
            }
            "call_expression" => self.asks(module, at),
            "identifier" => {
                let name = module.key_of(tree.text(node), node);
                match name.and_then(|name| module.binding_at(name)) {
                    Some(Binding::Value(value)) if module.holds_one_value(node) => {
                        self.decides_in(here(*value), left)
                    }
                    _ => Decides::nothing(),
                }
            }
            _ => Decides::nothing(),
        }
    }

    /// `one === other`.
    fn compared(&self, one: At, other: At) -> Decides {
        for (one, other) in [(one, other), (other, one)] {
            if self.is_name(one) {
                let name = constant(self.program, other);
                return name.map_or_else(Decides::nothing, |name| Decides::is_one_of([name]));
            }
            // `handlers[name] === undefined`.
            if matches!(self.program.text(other), "undefined" | "null") {
                if let Some(keys) = self.taken_from(one) {
                    return Decides::is_one_of(keys).turned();
                }
            }
        }
        Decides::nothing()
    }

    /// The keys of the object an expression stands for, all of them shown.
    fn keys(&self, at: At) -> Decides {
        let found = object(self.program, at).map(|object| members(self.program, object));
        match found.filter(|found| found.whole) {
            Some(found) => Decides::is_one_of(found.list.iter().map(|(k, _)| (*k).to_string())),
            None => Decides::nothing(),
        }
    }

    /// `NAMES.includes(name)`, `NAMES.has(name)`, `table.hasOwnProperty(name)` and
    /// `Object.hasOwn(table, name)`.
    fn asks(&self, module: &Module<'s>, call: At) -> Decides {
        let tree = &module.tree;
        let here = |node| At { node, ..call };
        let arguments = module.arguments(call.node);
        let callee = tree.child(call.node, "function").map(|c| module.bare(c));
        let Some(callee) = callee.filter(|c| tree.is(*c, "member_expression")) else {
            return Decides::nothing();
        };
        let (Some(on), Some(method)) =
            (tree.child(callee, "object"), tree.child(callee, "property"))
        else {
            return Decides::nothing();
        };
        let is_name = |i: usize| arguments.get(i).is_some_and(|a| self.is_name(here(*a)));
        match tree.text(method) {
            "hasOwn" if tree.text(on) == "Object" && is_name(1) => self.keys(here(arguments[0])),
            "hasOwnProperty" if is_name(0) => self.keys(here(on)),
            "includes" | "has" if is_name(0) => {
                let names = self.texts(here(on)).or_else(|| {
                    let entries = self.map_entries(here(on))?;
                    Some(entries.into_iter().map(|(name, _)| name).collect())
                });
                names.map_or_else(Decides::nothing, Decides::is_one_of)
            }
            _ => Decides::nothing(),
        }
    }

    /// The texts of `["a", "b"]` or `new Set(["a", "b"])`, when all are shown and nothing is
    /// added.
    fn texts(&self, at: At) -> Option<Vec<String>> {
        let Value::Code(mut list) = self.program.value(at) else {
            return None;
        };
        let module = self.program.module(list.file)?;
        let tree = &module.tree;
        if self.is_filled(module, list) {
            return None;
        }
        if tree.is(list.node, "new_expression") {
            let is_set = tree.child(list.node, "constructor").map(|c| tree.text(c)) == Some("Set");
            let first = module.arguments(list.node).first().copied()?;
            list.node = is_set.then_some(first)?;
        }
        if tree.is(list.node, "call_expression") {
            return self.texts_by(module, list);
        }
        let named = self.items_by(list, &[], MAX_LISTS)?;
        Some(named.into_iter().map(|(name, _)| name).collect())
    }

    /// `tools.map((tool) => tool.name)`.
    fn texts_by(&self, module: &Module<'s>, made: At) -> Option<Vec<String>> {
        let tree = &module.tree;
        let callee = tree.child(made.node, "function")?;
        let list = tree.child(callee, "object")?;
        let callback = module.arguments(made.node).first().copied()?;
        let (item, path) = path_of(tree, module.bare(tree.child(callback, "body")?))?;
        let is_map = tree.child(callee, "property").map(|p| tree.text(p)) == Some("map");
        if !is_map || !takes(tree, callback, tree.text(item)) {
            return None;
        }
        let named = self.items_by(At { node: list, ..made }, &path, MAX_LISTS)?;
        Some(named.into_iter().map(|(name, _)| name).collect())
    }

    /// Whether code of the same file puts something into the list or the map made at `made`.
    fn is_filled(&self, module: &Module<'s>, made: At) -> bool {
        ["set", "add", "push", "unshift", "splice"]
            .iter()
            .any(|method| {
                module.members_called(method).iter().any(|m| {
                    let on = module.tree.child(*m, "object");
                    on.is_some_and(|node| {
                        let value = self.program.value(At { node, ..made });
                        matches!(value, Value::Code(on) if on == made)
                    })
                })
            })
    }

    /// The names under which something stands in a table that is shown in full.
    fn taken_from(&self, at: At) -> Option<Vec<String>> {
        let taken = self.taken(at)?.filter(|taken| taken.whole)?;
        Some(taken.list.into_iter().map(|(name, _)| name).collect())
    }

    /// What `table[name]`, `map.get(name)` or `list.find((x) => x.name === name)` can give, each
    /// with its name. `None`: it is none of these. `Some(None)`: what it holds is not shown.
    pub(super) fn taken(&self, at: At) -> Option<Option<Taken>> {
        let module = self.program.module(at.file)?;
        let tree = &module.tree;
        let here = |node| At { node, ..at };
        match tree.kind(at.node) {
            "subscript_expression" => {
                let index = tree.child(at.node, "index")?;
                let table = tree.child(at.node, "object")?;
                self.is_name(here(index)).then(|| {
                    let table = object(self.program, here(table))?;
                    let found = members(self.program, table);
                    let list = found.list.iter().map(|(k, at)| ((*k).to_string(), *at));
                    Some(Taken {
                        list: list.collect(),
                        whole: found.whole,
                    })
                })
            }
            "call_expression" => {
                let callee = module.bare(tree.child(at.node, "function")?);
                let method = tree.text(tree.child(callee, "property")?);
                let first = module.arguments(at.node).first().copied()?;
                let on = here(tree.child(callee, "object")?);
                let list = match method {
                    "get" if self.is_name(here(first)) => self.map_entries(on),
                    "find" | "some" => self.found_in(module, on, here(first))?,
                    _ => return None,
                };
                Some(list.map(|list| Taken { list, whole: true }))
            }
            _ => None,
        }
    }

    /// The items of a list with their names, for a callback `(x) => x.name === name`. `None` when
    /// the callback asks for something else.
    fn found_in(
        &self,
        module: &Module<'s>,
        list: At,
        callback: At,
    ) -> Option<Option<Vec<(String, At)>>> {
        let tree = &module.tree;
        let body = module.bare(tree.child(callback.node, "body")?);
        let operator = tree.child(body, "operator").map(|o| tree.text(o))?;
        let sides = (tree.child(body, "left")?, tree.child(body, "right")?);
        let other = match sides {
            (one, other) if self.is_name(At { node: one, ..list }) => other,
            (other, one) if self.is_name(At { node: one, ..list }) => other,
            _ => return None,
        };
        let (root, path) = path_of(tree, other)?;
        let text = tree.text(root);
        if !matches!(operator, "===" | "==") || !takes(tree, callback.node, text) {
            return None;
        }
        Some(self.items_by(list, &path, MAX_LISTS))
    }

    /// The items of a list, each with the text it has under `path`. A list put into another one
    /// counts with its own items.
    fn items_by(&self, list: At, path: &[&str], left: usize) -> Option<Vec<(String, At)>> {
        let left = left.checked_sub(1)?;
        let Value::Code(list) = self.program.value(list) else {
            return None;
        };
        let module = self.program.module(list.file)?;
        let mut found = Vec::new();
        // `one.concat(other)`.
        if let Some((on, "concat")) = method(self.program, list) {
            found.extend(self.items_by(on, path, left)?);
            for node in module.arguments(list.node) {
                found.extend(self.items_by(At { node, ..list }, path, left)?);
            }
            return Some(found);
        }
        if !module.tree.is(list.node, "array") || self.is_filled(module, list) {
            return None;
        }
        for node in module.tree.children(list.node) {
            let item = At { node, ..list };
            if module.tree.is(node, "spread_element") {
                let node = module.tree.children(node).next()?;
                found.extend(self.items_by(At { node, ..list }, path, left)?);
                continue;
            }
            let mut at = item;
            for key in path {
                at = members(self.program, object(self.program, at)?).get(key)?;
            }
            found.push((constant(self.program, at)?, item));
        }
        Some(found)
    }

    /// The entries of `new Map([["name", function], ...])` that nothing is added to.
    fn map_entries(&self, map: At) -> Option<Vec<(String, At)>> {
        let Value::Code(made) = self.program.value(map) else {
            return None;
        };
        let module = self.program.module(made.file)?;
        let tree = &module.tree;
        let here = |node| At { node, ..made };
        let is_map = tree.is(made.node, "new_expression")
            && tree.child(made.node, "constructor").map(|c| tree.text(c)) == Some("Map");
        if !is_map || self.is_filled(module, made) {
            return None;
        }
        let first = module.arguments(made.node).first().copied()?;
        if !tree.is(first, "array") {
            return None;
        }
        tree.children(first)
            .map(|pair| {
                let mut parts = tree.children(pair);
                let (key, value) = (parts.next()?, parts.next()?);
                let key = constant(self.program, here(key)).filter(|_| tree.is(pair, "array"))?;
                Some((key, here(value)))
            })
            .collect()
    }
}

/// Whether a callback has a parameter of this name.
fn takes(tree: &Syntax<'_>, callback: NodeId, name: &str) -> bool {
    let one = tree.child(callback, "parameter");
    let list = tree.child(callback, "parameters").into_iter();
    let mut all = list.flat_map(|list| tree.children(list)).chain(one);
    all.any(|p| tree.text(tree.child(p, "pattern").unwrap_or(p)) == name)
}

/// The name in front of `tool.function.name`, and the keys after it.
fn path_of<'s>(tree: &Syntax<'s>, at: NodeId) -> Option<(NodeId, Vec<&'s str>)> {
    let mut path = Vec::new();
    let mut node = at;
    while tree.is(node, "member_expression") {
        path.push(tree.text(tree.child(node, "property")?));
        node = tree.child(node, "object")?;
    }
    path.reverse();
    (!path.is_empty()).then_some((node, path))
}

/// Whether a function is written as the argument of a call: it runs where it stands.
pub(super) fn is_inline(tree: &Syntax<'_>, function: NodeId) -> bool {
    tree.is(tree.parent(function), "arguments")
}
