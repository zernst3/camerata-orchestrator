//! Which names a piece of code can run for: the conditions around it, the code before it that
//! leaves, and the places its function is called from.

mod lists;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use super::objects::{constant, members, object};
use super::roles::{Role, Roles};
use super::schema::method;
use crate::client_server::syntax::module::{is_function, Binding, Module};
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::{At, Program};
use crate::tool_ends::kept::{kept, Kept, Within};
use crate::tool_ends::names::{Decides, Names};

/// Conditions and statements put into one another.
const MAX_INNER: usize = 40;
/// Functions that call one another.
const MAX_CALLS: usize = 16;
/// Functions asked for one place, those that are asked again included.
const MAX_ASKED: usize = 400;

pub(super) struct Flow<'a, 'p, 's> {
    pub(super) program: &'a Program<'s>,
    pub(super) roles: &'a Roles<'p, 's>,
    /// The names a table runs a function for.
    tables: RefCell<HashMap<At, Names>>,
    /// The one tool a model gets in a function.
    only: RefCell<HashMap<At, Names>>,
    /// The functions inside others that see a tool call there.
    inner: RefCell<HashMap<At, bool>>,
    /// The functions written as an argument that get a tool call from the code they are given to.
    given: RefCell<HashMap<At, bool>>,
    kept: Kept,
    calls: Cell<usize>,
    /// The functions asked for the place at hand.
    asked: Cell<usize>,
    /// The functions whose names are being looked for, the outermost first.
    open: RefCell<Vec<At>>,
    /// The outermost of them that the question at hand came back to.
    back_to: Cell<usize>,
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
            inner: RefCell::default(),
            given: RefCell::default(),
            kept: Kept::default(),
            calls: Cell::new(0),
            asked: Cell::new(0),
            open: RefCell::default(),
            back_to: Cell::new(usize::MAX),
            is_cut: Cell::new(false),
        }
    }

    /// Say that a table runs `function` for these names.
    pub(super) fn hand(&self, function: At, names: &Names) {
        let known = self.tables.borrow().get(&function).cloned();
        let all = known.as_ref().map_or(names.clone(), |k| k.or(names));
        self.tables.borrow_mut().insert(function, all);
        self.kept.clear();
        self.inner.borrow_mut().clear();
        self.given.borrow_mut().clear();
    }

    /// Say that the code of `function` gives its model no tool but this one.
    pub(super) fn gives_only(&self, function: At, name: &str) {
        let names = Names::only([name.to_string()]);
        self.only.borrow_mut().insert(function, names);
        self.kept.clear();
        self.inner.borrow_mut().clear();
        self.given.borrow_mut().clear();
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
        (is_inline(&module.tree, function.node) && !self.is_given_a_call(function))
            || (module.function_of(up).is_some() && self.is_not_called(module, function))
    }

    /// Whether nothing calls a function, or only the function itself: `list.forEach(add)`.
    fn is_not_called(&self, module: &Module<'s>, function: At) -> bool {
        let (start, end) = module.tree.span(function.node);
        self.roles.callers_of(function).iter().all(|call| {
            call.file == function.file && (start..end).contains(&module.tree.span(call.node).0)
        })
    }

    /// Whether a function that is written as an argument gets a tool call from the code it is given
    /// to, and sees none where it stands: `make_tool(async (input) => ..)`.
    fn is_given_a_call(&self, function: At) -> bool {
        if let Some(known) = self.given.borrow().get(&function) {
            return *known;
        }
        let mut callers = self.roles.callers_of(function).iter();
        let is_given = callers.any(|call| {
            let module = self.program.module(call.file);
            let arguments = module.map(|module| module.arguments(call.node));
            let mut arguments = arguments.into_iter().flatten();
            arguments.any(|node| self.roles.of(At { node, ..*call }).is_some())
        }) && !self.is_inner(function);
        self.given.borrow_mut().insert(function, is_given);
        is_given
    }

    /// Whether a function stands inside another one and uses the tool call that it sees there,
    /// whatever its callers give it.
    pub(super) fn is_inner(&self, function: At) -> bool {
        let Some(module) = self.program.module(function.file) else {
            return false;
        };
        let tree = &module.tree;
        if module.function_of(tree.parent(function.node)).is_none() {
            return false;
        }
        if let Some(known) = self.inner.borrow().get(&function) {
            return *known;
        }
        let mut names = tree.subtree(function.node).filter(|node| {
            matches!(
                tree.kind(*node),
                "identifier" | "shorthand_property_identifier"
            )
        });
        let (start, end) = tree.span(function.node);
        let is_from_around = |node| {
            let key = module.key_of(tree.text(node), node);
            key.is_some_and(|(scope, _)| {
                let (from, to) = tree.span(scope);
                from <= start && end <= to && scope != function.node
            })
        };
        let sees = names
            .any(|node| is_from_around(node) && self.roles.of(At { node, ..function }).is_some());
        self.inner.borrow_mut().insert(function, sees);
        sees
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
        if !self.is_cut.get() && self.back_to.get() == usize::MAX {
            known.borrow_mut().insert(at, Rc::clone(found));
        }
    }

    /// The calls that give a function something of a tool call: `find(args)`, and
    /// `find({ port: args.port })`.
    pub(super) fn calls_with_a_role(&self, function: At) -> Vec<At> {
        let is_inner = self.is_inner(function);
        let calls = self.roles.callers_of(function);
        let gives = |call: &&At| {
            let Some(module) = self.program.module(call.file) else {
                return false;
            };
            let mut arguments = module.arguments(call.node).into_iter();
            is_inner
                || arguments.any(|argument| {
                    let mut parts = module.tree.subtree(argument);
                    parts.any(|node| self.roles.of(At { node, ..**call }).is_some())
                })
        };
        let mut found: Vec<At> = calls.iter().filter(gives).copied().collect();
        found.extend(self.roles.goes_through(function));
        found
    }

    /// Whether a table or a library runs `function` for tools it has by their names.
    pub(super) fn is_run_by_name(&self, function: At) -> bool {
        let tables = self.tables.borrow();
        tables
            .get(&function)
            .is_some_and(|names| names.listed().is_some())
    }

    /// The names a function is called for.
    fn of_function(&self, function: At) -> Rc<Names> {
        if let Some(known) = self.kept.called.borrow().get(&function) {
            return Rc::clone(known);
        }
        // Functions that call each other in a circle bring no new name.
        let back = self.open.borrow().iter().position(|one| *one == function);
        if let Some(back) = back {
            self.back_to.set(self.back_to.get().min(back));
            return Rc::new(Names::none());
        }
        let own = self.calls.get();
        let asked = if own == 0 { 0 } else { self.asked.get() };
        self.asked.set(asked + 1);
        if own >= MAX_CALLS || asked >= MAX_ASKED {
            self.is_cut.set(true);
            return Rc::new(Names::all());
        }
        let is_cut = self.is_cut.replace(false);
        let around = self.back_to.replace(usize::MAX);
        self.calls.set(own + 1);
        self.open.borrow_mut().push(function);
        let mut found = self.tables.borrow().get(&function).cloned();
        let is_inner = self.is_inner(function);
        for call in self.roles.callers_of(function) {
            let gives = is_inner
                || self.program.module(call.file).is_some_and(|m| {
                    let mut arguments = m.arguments(call.node).into_iter();
                    arguments.any(|node| self.roles.of(At { node, ..*call }).is_some())
                });
            // One that calls itself brings no new name.
            if gives && self.owner(*call) != function {
                let names = self.names(*call);
                found = Some(found.map_or_else(|| Names::clone(&names), |found| found.or(&names)));
            }
        }
        for call in self.roles.goes_through(function) {
            let names = self.names(call);
            found = Some(found.map_or_else(|| Names::clone(&names), |found| found.or(&names)));
        }
        self.calls.set(own);
        self.open.borrow_mut().pop();
        let back = self.back_to.get();
        // Only its own circle calls it, so who starts it is not shown.
        let is_own_circle = (own..usize::MAX).contains(&back);
        let says_none = |names: &Names| names.listed().is_some_and(BTreeSet::is_empty);
        let found = found.filter(|names| !(is_own_circle && says_none(names)));
        self.back_to
            .set(if back < own { back.min(around) } else { around });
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

    /// Whether a function gives back what stands at `at`, or a part of it, and is only asked in
    /// conditions: `if (isOwnTool(name)) ..`. What runs is decided there.
    pub(super) fn is_asked_in_conditions(&self, at: At) -> bool {
        let Some(module) = self.program.module(at.file) else {
            return false;
        };
        let tree = &module.tree;
        let here = |node| At { node, ..at };
        let answer = module
            .function_of(at.node)
            .map(here)
            .and_then(|function| Some((function, only_answer(self.program, function)?)));
        let Some((function, answer)) = answer else {
            return false;
        };
        let mut node = at.node;
        while here(node) != answer {
            let up = tree.parent(node);
            if up == node || !combines(tree, up) {
                return false;
            }
            node = up;
        }
        let calls = self.roles.callers_of(function);
        !calls.is_empty() && calls.iter().all(|call| self.is_a_condition(*call))
    }

    fn is_a_condition(&self, at: At) -> bool {
        let Some(module) = self.program.module(at.file) else {
            return false;
        };
        let tree = &module.tree;
        let mut node = at.node;
        loop {
            let up = tree.parent(node);
            match tree.kind(up) {
                "if_statement" | "ternary_expression" if tree.field(node) == "condition" => {
                    return true
                }
                _ if up != node && combines(tree, up) => node = up,
                _ => return false,
            }
        }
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
            "call_expression" => {
                let of_app = self
                    .roles
                    .callee(at)
                    .and_then(|f| only_answer(self.program, f));
                match of_app {
                    Some(answer) => self.decides_in(answer, left),
                    None => self.asks(module, at),
                }
            }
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
                    if let Some(list) = self.made_entries(here(table)) {
                        return Some(Taken { list, whole: true });
                    }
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
}

/// Whether an expression is a yes or no made of the ones inside: `!a`, `a && b`.
fn combines(tree: &Syntax<'_>, node: NodeId) -> bool {
    match tree.kind(node) {
        "parenthesized_expression" | "unary_expression" => true,
        "binary_expression" => tree
            .child(node, "operator")
            .is_some_and(|operator| matches!(tree.text(operator), "&&" | "||")),
        _ => false,
    }
}

/// What a function gives back whenever it comes to its end: `(name) => NAMES.has(name)`.
fn only_answer(program: &Program<'_>, function: At) -> Option<At> {
    let tree = &program.module(function.file)?.tree;
    let here = |node| At { node, ..function };
    let body = tree.child(function.node, "body")?;
    if !tree.is(body, "statement_block") {
        return Some(here(body));
    }
    let last = tree.children(body).last()?;
    let mut returns = tree.subtree_without(body, is_function);
    let is_only = returns.all(|n| n == last || !tree.is(n, "return_statement"));
    let answer = tree.children(last).next();
    answer
        .filter(|_| is_only && tree.is(last, "return_statement"))
        .map(here)
}

/// Whether a function is written as the argument of a call: it runs where it stands.
pub(super) fn is_inline(tree: &Syntax<'_>, function: NodeId) -> bool {
    tree.is(tree.parent(function), "arguments")
}
