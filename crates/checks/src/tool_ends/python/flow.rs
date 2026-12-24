//! Which names a piece of code can run for: the conditions around it, the code before it that
//! leaves, and the places its function is called from.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use super::dicts::{bare, dict, members, outside};
use super::roles::{is_call_pattern, operands, Role, Roles};
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::At;
use crate::extract::python_program::{is_function, Bound, PythonProgram, Star, Value};
use crate::tool_ends::names::{Decides, Names};

/// Conditions and statements put into one another.
const MAX_INNER: usize = 40;
/// Functions that call one another.
const MAX_CALLS: usize = 6;

pub(super) struct Flow<'a, 'p, 's> {
    pub(super) program: &'a PythonProgram<'s>,
    pub(super) roles: &'a Roles<'p, 's>,
    /// The names a table runs a function for.
    tables: RefCell<HashMap<At, Names>>,
    /// The names that get past a statement.
    past: RefCell<HashMap<At, Names>>,
    known: RefCell<HashMap<At, Names>>,
    calls: Cell<usize>,
}

/// The names of a place, and the piece of code they are the rest for.
pub(super) struct Within {
    pub(super) names: Names,
    /// Where the innermost code starts and ends that runs once other names were asked for.
    pub(super) rest: Option<(usize, usize)>,
}

/// What a lookup by the name can give.
pub(super) struct Taken {
    pub(super) list: Vec<(String, At)>,
    /// Whether that is all.
    pub(super) whole: bool,
    /// What `table.get(name, other)` gives for every other name.
    pub(super) other: Option<At>,
}

impl<'a, 'p, 's> Flow<'a, 'p, 's> {
    pub(super) fn new(program: &'a PythonProgram<'s>, roles: &'a Roles<'p, 's>) -> Self {
        Flow {
            program,
            roles,
            tables: RefCell::default(),
            past: RefCell::default(),
            known: RefCell::default(),
            calls: Cell::new(0),
        }
    }

    /// Say that a table runs `function` for these names.
    pub(super) fn hand(&self, function: At, names: &Names) {
        let known = self.tables.borrow().get(&function).cloned();
        let all = known.as_ref().map_or(names.clone(), |k| k.or(names));
        if known.as_ref() != Some(&all) {
            self.tables.borrow_mut().insert(function, all);
            self.known.borrow_mut().clear();
        }
        self.past.borrow_mut().clear();
    }

    /// The function a place belongs to, or the root of its file.
    pub(super) fn owner(&self, at: At) -> At {
        let mut function = self.program.function_of(at);
        while let Some(found) = function {
            if !self.runs_where_it_stands(found) {
                return found;
            }
            function = self.program.function_of(found);
        }
        let root = self.program.tree(at.file).map_or(at.node, Syntax::root);
        At { node: root, ..at }
    }

    /// Whether the code of a function counts as code of the one around it: it is written as an
    /// argument, or no call and no table is known that runs it.
    fn runs_where_it_stands(&self, function: At) -> bool {
        self.program
            .tree(function.file)
            .is_some_and(|tree| is_inline(tree, function.node))
            || (self.program.function_of(function).is_some()
                && self.program.class_of_method(function).is_none()
                && self.program.callers(function).is_empty()
                && !self.tables.borrow().contains_key(&function))
    }

    /// The names the code at `at` can run for.
    pub(super) fn names(&self, at: At) -> Names {
        let within = self.within(at).names;
        within.and(&self.of_function(self.owner(at)))
    }

    /// The names a function is called for.
    fn of_function(&self, function: At) -> Names {
        if let Some(known) = self.known.borrow().get(&function) {
            return known.clone();
        }
        if self.calls.get() >= MAX_CALLS {
            return Names::all();
        }
        self.calls.set(self.calls.get() + 1);
        let mut found = self.tables.borrow().get(&function).cloned();
        for call in self.program.callers(function) {
            let gives = self.program.arguments(*call).iter().any(|a| {
                let value = At {
                    node: a.value,
                    ..*call
                };
                self.roles.of(value).is_some()
            });
            // One that calls itself brings no new name.
            if gives && self.owner(*call) != function {
                let names = self.names(*call);
                found = Some(found.map_or(names.clone(), |found| found.or(&names)));
            }
        }
        self.calls.set(self.calls.get() - 1);
        let found = found.unwrap_or_else(Names::all);
        if self.calls.get() == 0 {
            self.known.borrow_mut().insert(function, found.clone());
        }
        found
    }

    /// The names that get to `at` inside its function, and what lies around that one.
    pub(super) fn within(&self, at: At) -> Within {
        let mut found = Within {
            names: Names::all(),
            rest: None,
        };
        let Some(tree) = self.program.tree(at.file) else {
            return found;
        };
        let here = |node| At { node, ..at };
        let mut node = at.node;
        loop {
            let up = tree.parent(node);
            if up == node
                || (is_function(tree.kind(node)) && !self.runs_where_it_stands(here(node)))
            {
                return found;
            }
            let field = tree.field(node);
            let span = tree.span(node);
            let mut narrow = |names: Names, span: (usize, usize)| {
                if names.is_rest() && found.rest.is_none() {
                    found.rest = Some(span);
                }
                found.names = found.names.and(&names);
            };
            match tree.kind(up) {
                "if_statement" | "elif_clause" if field == "consequence" => {
                    if let Some(condition) = tree.child(up, "condition") {
                        narrow(self.decides(here(condition)).holds, span);
                    }
                }
                "if_statement" if matches!(tree.kind(node), "elif_clause" | "else_clause") => {
                    let mut fails = Names::all();
                    let before = tree.children(up).take_while(|n| *n != node);
                    for clause in before.filter(|n| tree.is(*n, "elif_clause")).chain([up]) {
                        if let Some(condition) = tree.child(clause, "condition") {
                            fails = fails.and(&self.decides(here(condition)).fails);
                        }
                    }
                    narrow(fails, span);
                }
                "conditional_expression" => {
                    let parts: Vec<NodeId> = tree.children(up).collect();
                    if let [then, condition, other] = parts.as_slice() {
                        let decides = self.decides(here(*condition));
                        if node == *then {
                            narrow(decides.holds, span);
                        } else if node == *other {
                            narrow(decides.fails, span);
                        }
                    }
                }
                "boolean_operator" if field == "right" => {
                    let is_and = tree.child(up, "operator").map(|o| tree.text(o)) == Some("and");
                    if let Some(left) = tree.child(up, "left") {
                        let left = self.decides(here(left));
                        narrow(if is_and { left.holds } else { left.fails }, span);
                    }
                }
                "case_clause" if field == "consequence" => {
                    let mut around = tree.parent(up);
                    if !tree.is(around, "match_statement") {
                        around = tree.parent(around);
                    }
                    let cases = self.cases(tree, here(around));
                    if let Some((_, names)) = cases.into_iter().find(|(case, _)| *case == up) {
                        narrow(names, span);
                    }
                }
                "block" | "module" => {
                    let end = tree.span(up).1;
                    for before in tree.children(up).take_while(|n| *n != node) {
                        let names = self.past(tree, here(before), MAX_INNER);
                        if names != Names::all() {
                            narrow(names, (tree.span(before).1, end));
                        }
                    }
                }
                _ => {}
            }
            node = up;
        }
    }

    /// Each case of a `match` with the names that get there.
    pub(super) fn cases(&self, tree: &Syntax<'s>, statement: At) -> Vec<(NodeId, Names)> {
        let here = |node| At { node, ..statement };
        let subject = tree.child(statement.node, "subject").map(here);
        let role = subject.and_then(|s| self.roles.of(s));
        let Some(body) = tree.child(statement.node, "body") else {
            return Vec::new();
        };
        let mut left = Names::all();
        let cases = tree.children(body).filter(|c| tree.is(*c, "case_clause"));
        cases
            .map(|case| {
                let decides = self.pattern(tree, here(case), role.as_ref());
                let names = left.and(&decides.holds);
                left = left.and(&decides.fails);
                (case, names)
            })
            .collect()
    }

    /// The constant names a `case` asks for.
    pub(super) fn labels(&self, tree: &Syntax<'s>, case: At, role: Option<&Role>) -> Vec<String> {
        let code = tree.child(case.node, "consequence");
        let patterns = tree.children(case.node).take_while(|n| Some(*n) != code);
        let is_name = role == Some(&Role::Name);
        patterns
            .filter(|n| !tree.is(*n, "if_clause"))
            .flat_map(|n| tree.subtree(n))
            .filter(|n| matches!(tree.kind(*n), "string" | "dotted_name"))
            .filter(|n| is_name || self.is_name_of_pattern(tree, *n))
            .filter_map(|node| self.program.text(At { node, ..case }))
            .collect()
    }

    /// `case ToolUseBlock(name="get_order"):` and `case {"type": "tool_use", "name": "get_order"}:`.
    fn is_name_of_pattern(&self, tree: &Syntax<'s>, node: NodeId) -> bool {
        let mut inner = node;
        let mut up = tree.parent(inner);
        while matches!(tree.kind(up), "case_pattern" | "union_pattern") {
            inner = up;
            up = tree.parent(up);
        }
        match tree.kind(up) {
            "keyword_pattern" => {
                tree.children(up).next().map(|k| tree.text(k)) == Some("name")
                    && is_call_pattern(tree, tree.parent(tree.parent(up)))
            }
            "dict_pattern" => {
                let parts: Vec<NodeId> = tree.children(up).collect();
                let index = parts.iter().position(|n| *n == inner);
                let key = index.and_then(|i| parts.get(i.checked_sub(1)?));
                key.is_some_and(|k| tree.text(*k).trim_matches(['"', '\'']) == "name")
            }
            _ => false,
        }
    }

    fn pattern(&self, tree: &Syntax<'s>, case: At, role: Option<&Role>) -> Decides {
        if !matches!(role, Some(Role::Name | Role::Call)) {
            return Decides::nothing();
        }
        let labels = self.labels(tree, case, role);
        let code = tree.child(case.node, "consequence");
        let patterns = tree.children(case.node).take_while(|n| Some(*n) != code);
        let patterns: Vec<NodeId> = patterns.collect();
        let has_guard = patterns.iter().any(|n| tree.is(*n, "if_clause"));
        // Every alternative of `"a" | "b"` must be known.
        let is_plain = patterns.iter().flat_map(|n| tree.subtree(*n)).all(|n| {
            !matches!(tree.kind(n), "string" | "dotted_name")
                || role == Some(&Role::Call)
                || self.program.text(At { node: n, ..case }).is_some()
        });
        if labels.is_empty() || !is_plain {
            return Decides::nothing();
        }
        let mut decides = Decides::is_one_of(labels);
        // A block may fail for another part of the pattern.
        if has_guard || role == Some(&Role::Call) {
            decides.fails = Names::all();
        }
        decides
    }

    /// The names for which the code goes on after the statement at `at`.
    fn past(&self, tree: &Syntax<'s>, at: At, left: usize) -> Names {
        let Some(left) = left.checked_sub(1) else {
            return Names::all();
        };
        if let Some(known) = self.past.borrow().get(&at) {
            return known.clone();
        }
        let here = |node| At { node, ..at };
        let child = |field| tree.child(at.node, field);
        let all_of = |node: NodeId| {
            let mut names = Names::all();
            for inner in tree.children(node) {
                names = names.and(&self.past(tree, here(inner), left));
            }
            names
        };
        let found = match tree.kind(at.node) {
            "return_statement" | "raise_statement" | "continue_statement" | "break_statement" => {
                Names::none()
            }
            "block" => all_of(at.node),
            "with_statement" => child("body").map_or_else(Names::all, all_of),
            "assert_statement" => {
                let condition = tree.children(at.node).next();
                condition.map_or_else(Names::all, |c| self.decides(here(c)).holds)
            }
            "if_statement" => {
                let mut fails = Names::all();
                let mut after = Names::none();
                let clauses = tree
                    .children(at.node)
                    .filter(|n| tree.is(*n, "elif_clause"));
                for clause in [at.node].into_iter().chain(clauses) {
                    let condition = tree.child(clause, "condition");
                    let decides =
                        condition.map_or_else(Decides::nothing, |c| self.decides(here(c)));
                    let then = tree.child(clause, "consequence");
                    let then = then.map_or_else(Names::all, all_of);
                    after = after.or(&fails.and(&decides.holds).and(&then));
                    fails = fails.and(&decides.fails);
                }
                let other = tree.children(at.node).find(|n| tree.is(*n, "else_clause"));
                let other = other.and_then(|other| tree.child(other, "body"));
                after.or(&fails.and(&other.map_or_else(Names::all, all_of)))
            }
            "match_statement" => {
                let role = child("subject").and_then(|s| self.roles.of(here(s)));
                let mut left = Names::all();
                let mut after = Names::none();
                for (case, names) in self.cases(tree, at) {
                    let code = tree.child(case, "consequence");
                    after = after.or(&names.and(&code.map_or_else(Names::all, all_of)));
                    let takes_all = tree
                        .child_of_kind(case, "case_pattern")
                        .is_some_and(|p| tree.text(p) == "_")
                        && tree.child_of_kind(case, "if_clause").is_none();
                    left = if takes_all {
                        Names::none()
                    } else {
                        left.and(&self.pattern(tree, here(case), role.as_ref()).fails)
                    };
                }
                after.or(&left)
            }
            "try_statement" => {
                let mut after = child("body").map_or_else(Names::all, all_of);
                let clauses = tree.children(at.node);
                for clause in clauses.filter(|n| tree.is(*n, "except_clause")) {
                    let code = tree.child_of_kind(clause, "block");
                    after = after.or(&code.map_or_else(Names::all, all_of));
                }
                after
            }
            _ => Names::all(),
        };
        self.past.borrow_mut().insert(at, found.clone());
        found
    }

    pub(super) fn is_name(&self, at: At) -> bool {
        self.roles.of(at) == Some(Role::Name)
    }

    /// What the condition at `at` says about the name.
    pub(super) fn decides(&self, at: At) -> Decides {
        self.decides_in(at, MAX_INNER)
    }

    fn decides_in(&self, at: At, left: usize) -> Decides {
        let at = bare(self.program, at);
        let (Some(tree), Some(left)) = (self.program.tree(at.file), left.checked_sub(1)) else {
            return Decides::nothing();
        };
        let here = |node| At { node, ..at };
        let child = |field| tree.child(at.node, field).map(here);
        if let Some(keys) = self.taken_from(at) {
            return Decides::is_one_of(keys);
        }
        match tree.kind(at.node) {
            "not_operator" => match child("argument") {
                Some(inner) => self.decides_in(inner, left).turned(),
                None => Decides::nothing(),
            },
            "boolean_operator" => match (child("left"), child("right")) {
                (Some(one), Some(other)) => {
                    let (one, other) = (self.decides_in(one, left), self.decides_in(other, left));
                    if tree.child(at.node, "operator").map(|o| tree.text(o)) == Some("and") {
                        one.and(&other)
                    } else {
                        one.or(&other)
                    }
                }
                _ => Decides::nothing(),
            },
            "comparison_operator" => self.compared(tree, at),
            "identifier" => {
                let name = self.program.name_at(at);
                match name.map(|name| self.program.bound(at.file, name)) {
                    Some([Bound::Value(value)]) => self.decides_in(here(*value), left),
                    _ => Decides::nothing(),
                }
            }
            _ => Decides::nothing(),
        }
    }

    fn compared(&self, tree: &Syntax<'s>, at: At) -> Decides {
        let here = |node| At { node, ..at };
        let sides = operands(tree, at.node);
        let [one, other] = sides.as_slice() else {
            return Decides::nothing();
        };
        let (one, other) = (here(*one), here(*other));
        let operator = operator(tree, at.node);
        let same = match operator.as_str() {
            "in" | "not in" if self.is_name(one) => self
                .texts(other)
                .map_or_else(Decides::nothing, Decides::is_one_of),
            "==" | "!=" | "is" | "is not" => {
                let sides = [(one, other), (other, one)];
                let known = sides.into_iter().find_map(|(name, other)| {
                    if self.is_name(name) {
                        return Some(Decides::is_one_of([self.program.text(other)?]));
                    }
                    // `HANDLERS.get(name) is None`.
                    (self.program.source(other) == "None")
                        .then(|| self.taken_from(name))?
                        .map(|keys| Decides::is_one_of(keys).turned())
                });
                known.unwrap_or_else(Decides::nothing)
            }
            _ => return Decides::nothing(),
        };
        if matches!(operator.as_str(), "!=" | "not in" | "is not") {
            same.turned()
        } else {
            same
        }
    }

    /// The texts in a list, a tuple, a set or the keys of a dict, when all are shown.
    pub(super) fn texts(&self, at: At) -> Option<Vec<String>> {
        let program = self.program;
        if let Some(table) = dict(program, at) {
            let found = members(program, table);
            let keys = found.list.into_iter().map(|(key, _)| key);
            return found.whole.then(|| keys.collect());
        }
        let Value::Code(list) = program.value(at) else {
            return None;
        };
        if !program.changes(list).is_empty() {
            return None;
        }
        let tree = program.tree(list.file)?;
        match tree.kind(list.node) {
            "list" | "tuple" | "set" => tree
                .children(list.node)
                .map(|node| program.text(At { node, ..list }))
                .collect(),
            "call" => {
                let arguments = program.arguments(list);
                let is_keys = program
                    .child(list, "function")
                    .and_then(|f| {
                        Some((program.child(f, "object")?, program.child(f, "attribute")?))
                    })
                    .filter(|(_, method)| program.source(*method) == "keys");
                if let Some((on, _)) = is_keys {
                    return self.texts(on);
                }
                let makes = matches!(
                    outside(program, list)?.as_str(),
                    "builtins.set" | "builtins.frozenset" | "builtins.tuple" | "builtins.list"
                );
                let first = arguments.first().filter(|_| makes)?;
                self.texts(At {
                    node: first.value,
                    ..list
                })
            }
            _ => None,
        }
    }

    /// The names under which something stands in a table that is shown in full.
    fn taken_from(&self, at: At) -> Option<Vec<String>> {
        let taken = self.taken(at)?;
        let taken = taken.filter(|taken| taken.whole && taken.other.is_none())?;
        Some(taken.list.into_iter().map(|(name, _)| name).collect())
    }

    /// What `TABLE[name]`, `TABLE.get(name)` or `next(t for t in LIST if t["name"] == name)` can
    /// give, each with its name. `None`: it is none of these. `Some(None)`: what it holds is not
    /// shown.
    pub(super) fn taken(&self, at: At) -> Option<Option<Taken>> {
        let program = self.program;
        let tree = program.tree(at.file)?;
        let here = |node| At { node, ..at };
        let of_table = |table: At, other: Option<At>| {
            let found = members(program, dict(program, table)?);
            Some(Taken {
                list: found.list,
                whole: found.whole,
                other,
            })
        };
        match tree.kind(at.node) {
            "subscript" => {
                let index = tree.child(at.node, "subscript").map(here)?;
                let table = tree.child(at.node, "value").map(here)?;
                self.is_name(index).then(|| of_table(table, None))
            }
            "call" => {
                let arguments = program.arguments(at);
                let first = here(arguments.first().filter(|a| a.star == Star::None)?.value);
                let other = arguments.get(1).map(|a| here(a.value));
                let other = other.filter(|o| program.source(*o) != "None");
                if outside(program, at).as_deref() == Some("builtins.next") {
                    let list = self.found_in(tree, first)?;
                    return Some(list.map(|list| Taken {
                        list,
                        whole: true,
                        other,
                    }));
                }
                let callee = tree.child(at.node, "function").map(here)?;
                let method = program.child(callee, "attribute")?;
                let on = program.child(callee, "object")?;
                (program.source(method) == "get" && self.is_name(first))
                    .then(|| of_table(on, other))
            }
            _ => None,
        }
    }

    /// The items of the list in `(t for t in LIST if t["name"] == name)`.
    fn found_in(&self, tree: &Syntax<'s>, generator: At) -> Option<Option<Vec<(String, At)>>> {
        let program = self.program;
        let here = |node| At { node, ..generator };
        if !tree.is(generator.node, "generator_expression") {
            return None;
        }
        let body = tree.child(generator.node, "body")?;
        let each = tree.child_of_kind(generator.node, "for_in_clause")?;
        let asks = tree.child_of_kind(generator.node, "if_clause")?;
        let asks = tree.children(asks).next()?;
        let item = tree.text(tree.child(each, "left")?);
        let sides = operands(tree, asks);
        let [one, other] = sides.as_slice() else {
            return None;
        };
        let other = if self.is_name(here(*one)) { other } else { one };
        let is_asked = operator(tree, asks) == "=="
            && (self.is_name(here(*one)) || sides.iter().any(|s| self.is_name(here(*s))));
        if !is_asked || tree.text(body) != item {
            return None;
        }
        let on = tree
            .child(*other, "value")
            .or_else(|| tree.child(*other, "object"))?;
        let key = match tree.kind(*other) {
            "subscript" => program.text(here(tree.child(*other, "subscript")?))?,
            _ => tree.text(tree.child(*other, "attribute")?).to_string(),
        };
        if tree.text(on) != item {
            return None;
        }
        Some(self.items_by(here(tree.child(each, "right")?), &key))
    }

    fn items_by(&self, list: At, key: &str) -> Option<Vec<(String, At)>> {
        let program = self.program;
        let Value::Code(list) = program.value(list) else {
            return None;
        };
        let tree = program.tree(list.file)?;
        if !matches!(tree.kind(list.node), "list" | "tuple") || !program.changes(list).is_empty() {
            return None;
        }
        let items = tree.children(list.node);
        items
            .map(|node| {
                let item = At { node, ..list };
                let name = match dict(program, item) {
                    Some(dict) => program.text(members(program, dict).get(key)?)?,
                    None => match program.attribute(item, key) {
                        Value::Code(name) => program.text(name)?,
                        _ => return None,
                    },
                };
                Some((name, item))
            })
            .collect()
    }
}

/// The operator of a comparison with one: `==`, `not in`.
pub(super) fn operator(tree: &Syntax<'_>, comparison: NodeId) -> String {
    let words = tree
        .children(comparison)
        .filter(|n| tree.field(*n) == "operators")
        .flat_map(|n| tree.text(n).split_whitespace());
    let words: Vec<&str> = words.collect();
    if words.is_empty() {
        let operator = tree.child(comparison, "operators");
        return operator.map_or(String::new(), |o| tree.text(o).to_string());
    }
    words.join(" ")
}

/// Whether a function is written as the argument of a call: it runs where it stands.
pub(super) fn is_inline(tree: &Syntax<'_>, function: NodeId) -> bool {
    let up = tree.parent(function);
    matches!(tree.kind(up), "argument_list")
        || (tree.is(up, "keyword_argument") && tree.is(tree.parent(up), "argument_list"))
}
