//! Which names a piece of code can run for: the conditions around it, the code before it that
//! leaves, and the places its function is called from.

mod lists;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use super::dicts::{bare, dict, made_texts, members, outside};
use super::roles::{is_call_pattern, operands, Role, Roles};
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::At;
use crate::extract::python_program::{is_function, Bound, PythonProgram, Star, Value};
use crate::tool_ends::kept::{kept, Kept, Within};
use crate::tool_ends::names::{Decides, Names};

/// Conditions and statements put into one another.
const MAX_INNER: usize = 40;
/// Functions that call one another.
const MAX_CALLS: usize = 16;
/// Functions asked for one place, those that are asked again included.
const MAX_ASKED: usize = 400;

pub(super) struct Flow<'a, 'p, 's> {
    pub(super) program: &'a PythonProgram<'s>,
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
    /// What `table.get(name, other)` gives for every other name.
    pub(super) other: Option<At>,
}

impl<'a, 'p, 's> Flow<'a, 'p, 's> {
    pub(super) fn new(program: &'a PythonProgram<'s>, roles: &'a Roles<'p, 's>) -> Self {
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
        if self.tables.borrow().contains_key(&function) {
            return false;
        }
        self.program
            .tree(function.file)
            .is_some_and(|tree| is_inline(tree, function.node) && !self.is_given_a_call(function))
            || (self.program.function_of(function).is_some()
                && self.program.class_of_method(function).is_none()
                && self.is_not_called(function))
    }

    /// Whether nothing calls a function, or only the function itself.
    fn is_not_called(&self, function: At) -> bool {
        let Some(tree) = self.program.tree(function.file) else {
            return false;
        };
        let (start, end) = tree.span(function.node);
        self.roles.callers(function).iter().all(|call| {
            call.file == function.file && (start..end).contains(&tree.span(call.node).0)
        })
    }

    /// Whether a function that is written as an argument gets a tool call from the code it is given
    /// to, and sees none where it stands: `make_tool(lambda given: ..)`.
    fn is_given_a_call(&self, function: At) -> bool {
        if let Some(known) = self.given.borrow().get(&function) {
            return *known;
        }
        let mut callers = self.roles.callers(function).iter();
        let is_given = callers.any(|call| {
            let arguments = self.program.arguments(*call);
            let mut arguments = arguments.iter();
            arguments.any(|a| {
                self.roles
                    .of(At {
                        node: a.value,
                        ..*call
                    })
                    .is_some()
            })
        }) && !self.is_inner(function);
        self.given.borrow_mut().insert(function, is_given);
        is_given
    }

    /// Whether a function stands inside another one and uses the tool call that it sees there,
    /// whatever its callers give it.
    pub(super) fn is_inner(&self, function: At) -> bool {
        let is_inner = self.program.function_of(function).is_some()
            && self.program.class_of_method(function).is_none();
        let Some(tree) = self.program.tree(function.file).filter(|_| is_inner) else {
            return false;
        };
        if let Some(known) = self.inner.borrow().get(&function) {
            return *known;
        }
        let mut names = tree
            .subtree(function.node)
            .filter(|node| tree.is(*node, "identifier"));
        let (start, end) = tree.span(function.node);
        let sees = names.any(|node| {
            let at = At { node, ..function };
            let is_from_around = self.program.name_at(at).is_some_and(|(scope, _)| {
                let (from, to) = tree.span(scope);
                from <= start && end <= to && scope != function.node
            });
            is_from_around && self.roles.of(at).is_some()
        });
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
    /// `find({"port": args["port"]})`.
    pub(super) fn calls_with_a_role(&self, function: At) -> Vec<At> {
        let is_inner = self.is_inner(function);
        let calls = self.roles.callers(function);
        let gives = |call: &&At| {
            let Some(tree) = self.program.tree(call.file) else {
                return false;
            };
            let mut arguments = self.program.arguments(**call).into_iter();
            is_inner
                || arguments.any(|argument| {
                    let mut parts = tree.subtree(argument.value);
                    parts.any(|node| self.roles.of(At { node, ..**call }).is_some())
                })
        };
        calls.iter().filter(gives).copied().collect()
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
        for call in self.roles.callers(function) {
            let gives = is_inner
                || self.program.arguments(*call).iter().any(|a| {
                    let value = At {
                        node: a.value,
                        ..*call
                    };
                    self.roles.of(value).is_some()
                });
            // One that calls itself brings no new name.
            if gives && self.owner(*call) != function {
                let names = self.names(*call);
                found = Some(found.map_or_else(|| Names::clone(&names), |found| found.or(&names)));
            }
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
        let Some(tree) = self.program.tree(at.file) else {
            return Rc::new(Within::all());
        };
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
                || (is_function(tree.kind(node)) && !self.runs_where_it_stands(here(node)))
            {
                break kept(&self.kept.around, here(node), Within::all);
            }
            inner.push(node);
            node = up;
        };
        while let Some(node) = inner.pop() {
            if let Some(own) = self.narrowed(tree, here(node)) {
                found = Rc::new(own.inside(&found));
            }
            let mut around = self.kept.around.borrow_mut();
            around.insert(here(node), Rc::clone(&found));
        }
        found
    }

    /// What stands directly around `at` says about the names that get there.
    fn narrowed(&self, tree: &Syntax<'s>, at: At) -> Option<Within> {
        let here = |node| At { node, ..at };
        let node = at.node;
        let up = tree.parent(node);
        let (field, span) = (tree.field(node), tree.span(node));
        let decides = |field| {
            let condition = tree.child(up, field).map(here);
            condition.map(|condition| self.decides(condition))
        };
        let own_of = |cases: &[(NodeId, Names)], node: NodeId| {
            let own = cases.iter().find(|(case, _)| *case == node);
            own.map(|(_, names)| Within::only(names.clone(), span))
        };
        match tree.kind(up) {
            "if_statement" | "elif_clause" if field == "consequence" => {
                decides("condition").map(|d| Within::only(d.holds, span))
            }
            "if_statement" if matches!(tree.kind(node), "elif_clause" | "else_clause") => {
                let branches = &self.kept.cases;
                let branches = kept(branches, here(up), || self.branches(tree, here(up)));
                own_of(&branches, node)
            }
            "conditional_expression" => {
                let parts: Vec<NodeId> = tree.children(up).collect();
                let [then, condition, other] = parts.as_slice() else {
                    return None;
                };
                let names = match node {
                    _ if node == *then => self.decides(here(*condition)).holds,
                    _ if node == *other => self.decides(here(*condition)).fails,
                    _ => return None,
                };
                Some(Within::only(names, span))
            }
            "boolean_operator" if field == "right" => {
                let is_and = tree.child(up, "operator").map(|o| tree.text(o)) == Some("and");
                decides("left").map(|d| Within::only(if is_and { d.holds } else { d.fails }, span))
            }
            "case_clause" if field == "consequence" => {
                let mut around = tree.parent(up);
                if !tree.is(around, "match_statement") {
                    around = tree.parent(around);
                }
                own_of(&self.cases(tree, here(around)), up)
            }
            "block" | "module" => {
                let before = kept(&self.kept.before, here(up), || self.before(tree, here(up)));
                before.get(&node).map(|before| Within::clone(before))
            }
            _ => None,
        }
    }

    /// The names that get to each `elif` and `else` of an `if`.
    fn branches(&self, tree: &Syntax<'s>, statement: At) -> Vec<(NodeId, Names)> {
        let here = |node| At { node, ..statement };
        let fails = |clause| {
            let condition = tree.child(clause, "condition").map(here);
            condition.map_or_else(Names::all, |condition| self.decides(condition).fails)
        };
        let mut left = fails(statement.node);
        let mut found = Vec::new();
        for clause in tree.children(statement.node) {
            match tree.kind(clause) {
                "elif_clause" => {
                    let after = left.and(&fails(clause));
                    found.push((clause, std::mem::replace(&mut left, after)));
                }
                "else_clause" => found.push((clause, left.clone())),
                _ => {}
            }
        }
        found
    }

    /// The names that the statements of a block let through to each one after them.
    fn before(&self, tree: &Syntax<'s>, block: At) -> HashMap<NodeId, Rc<Within>> {
        let end = tree.span(block.node).1;
        let mut found = HashMap::new();
        let mut so_far: Option<Rc<Within>> = None;
        for node in tree.children(block.node) {
            if let Some(so_far) = &so_far {
                found.insert(node, Rc::clone(so_far));
            }
            let names = self.past(tree, At { node, ..block }, MAX_INNER);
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

    /// Each case of a `match` with the names that get there.
    fn cases(&self, tree: &Syntax<'s>, statement: At) -> Rc<Vec<(NodeId, Names)>> {
        kept(&self.kept.cases, statement, || {
            self.read_cases(tree, statement)
        })
    }

    fn read_cases(&self, tree: &Syntax<'s>, statement: At) -> Vec<(NodeId, Names)> {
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
    fn past(&self, tree: &Syntax<'s>, at: At, left: usize) -> Rc<Names> {
        let Some(left) = left.checked_sub(1) else {
            return Rc::new(Names::all());
        };
        kept(&self.kept.past, at, || self.read_past(tree, at, left))
    }

    fn read_past(&self, tree: &Syntax<'s>, at: At, left: usize) -> Names {
        let here = |node| At { node, ..at };
        let child = |field| tree.child(at.node, field);
        let all_of = |node: NodeId| {
            let mut names = Names::all();
            for inner in tree.children(node) {
                names = names.and(&self.past(tree, here(inner), left));
            }
            names
        };
        match tree.kind(at.node) {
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
                for (case, names) in self.cases(tree, at).iter() {
                    let code = tree.child(*case, "consequence");
                    after = after.or(&names.and(&code.map_or_else(Names::all, all_of)));
                    let takes_all = tree
                        .child_of_kind(*case, "case_pattern")
                        .is_some_and(|p| tree.text(p) == "_")
                        && tree.child_of_kind(*case, "if_clause").is_none();
                    left = if takes_all {
                        Names::none()
                    } else {
                        left.and(&self.pattern(tree, here(*case), role.as_ref()).fails)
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
        }
    }

    pub(super) fn is_name(&self, at: At) -> bool {
        self.roles.of(at) == Some(Role::Name)
    }

    /// Whether a function gives back what stands at `at`, or a part of it, and is only asked in
    /// conditions: `if (isOwnTool(name)) ..`. What runs is decided there.
    pub(super) fn is_asked_in_conditions(&self, at: At) -> bool {
        let Some(tree) = self.program.tree(at.file) else {
            return false;
        };
        let here = |node| At { node, ..at };
        let answer = self
            .program
            .function_of(at)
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
        let calls = self.roles.callers(function);
        !calls.is_empty() && calls.iter().all(|call| self.is_a_condition(*call))
    }

    fn is_a_condition(&self, at: At) -> bool {
        let Some(tree) = self.program.tree(at.file) else {
            return false;
        };
        let mut node = at.node;
        loop {
            let up = tree.parent(node);
            match tree.kind(up) {
                "if_statement" | "elif_clause" if tree.field(node) == "condition" => return true,
                "conditional_expression" => return tree.children(up).nth(1) == Some(node),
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
            "call" => {
                let answer = self
                    .roles
                    .callee(at)
                    .and_then(|f| only_answer(self.program, f));
                answer.map_or_else(Decides::nothing, |answer| self.decides_in(answer, left))
            }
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
            "in" | "not in" if self.is_name(one) => match self.texts(other) {
                Some(texts) => Decides::is_one_of(texts),
                None => self.made_texts(other).map_or_else(Decides::nothing, may_be),
            },
            "==" | "!=" | "is" | "is not" => {
                let sides = [(one, other), (other, one)];
                let known = sides.into_iter().find_map(|(name, other)| {
                    if self.is_name(name) {
                        let text = self.program.text(other);
                        let known = text.map(|text| Decides::is_one_of([text]));
                        return known.or_else(|| made_texts(self.program, other).map(may_be));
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

    /// The texts of a list of which some come out of a function, [`made_texts`].
    pub(super) fn made_texts(&self, at: At) -> Option<Vec<String>> {
        let program = self.program;
        let Value::Code(list) = program.value(at) else {
            return None;
        };
        let tree = program.tree(list.file)?;
        if !matches!(tree.kind(list.node), "list" | "tuple" | "set") {
            return None;
        }
        let texts = tree.children(list.node).map(|node| {
            let at = At { node, ..list };
            let text = program.text(at).map(|text| vec![text]);
            text.or_else(|| made_texts(program, at))
        });
        Some(texts.collect::<Option<Vec<_>>>()?.concat())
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
            if let Some(list) = self.made_entries(table) {
                return Some(Taken {
                    list,
                    whole: true,
                    other,
                });
            }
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
                match self.name_in_tuple(tree, index) {
                    Some(position) => Some(self.by_tuple(table, position, None)),
                    None => self.is_name(index).then(|| of_table(table, None)),
                }
            }
            "call" => {
                let arguments = program.arguments(at);
                let first = here(arguments.first().filter(|a| a.star == Star::None)?.value);
                let other = arguments.get(1).map(|a| here(a.value));
                let other = other.filter(|o| program.source(*o) != "None");
                let of_language = outside(program, at);
                if matches!(
                    of_language.as_deref(),
                    Some("builtins.next" | "builtins.any")
                ) {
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
                if program.source(method) != "get" {
                    return None;
                }
                match self.name_in_tuple(tree, first) {
                    Some(position) => Some(self.by_tuple(on, position, other)),
                    None => self.is_name(first).then(|| of_table(on, other)),
                }
            }
            _ => None,
        }
    }

    /// Where the name stands in `(name, shape)`.
    fn name_in_tuple(&self, tree: &Syntax<'s>, at: At) -> Option<usize> {
        let is_tuple = tree.is(at.node, "tuple");
        let mut parts = tree.children(at.node).filter(|_| is_tuple);
        parts.position(|node| self.is_name(At { node, ..at }))
    }

    /// What a table holds under keys such as `("patch", Shape.TEXT)`. What else is in the key
    /// decides as well, so nothing may be there for a name that has an entry.
    fn by_tuple(&self, table: At, position: usize, other: Option<At>) -> Option<Taken> {
        let table = dict(self.program, table)?;
        let tree = self.program.tree(table.file)?;
        let here = |node| At { node, ..table };
        let entries = tree.children(table.node).map(|entry| {
            let key = tree.child(entry, "key").filter(|k| tree.is(*k, "tuple"))?;
            let name = tree.children(key).nth(position)?;
            let name = self.program.text(here(name))?;
            Some((name, here(tree.child(entry, "value")?)))
        });
        Some(Taken {
            list: entries.collect::<Option<_>>()?,
            whole: false,
            other,
        })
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

/// Whether an expression is a yes or no made of the ones inside: `not a`, `a and b`.
fn combines(tree: &Syntax<'_>, node: NodeId) -> bool {
    matches!(
        tree.kind(node),
        "parenthesized_expression" | "not_operator" | "boolean_operator"
    )
}

/// What a function gives back whenever it comes to its end: `return name in NAMES`.
fn only_answer(program: &PythonProgram<'_>, function: At) -> Option<At> {
    let tree = program.tree(function.file)?;
    let here = |node| At { node, ..function };
    let body = tree.child(function.node, "body")?;
    if tree.is(function.node, "lambda") {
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
    let up = tree.parent(function);
    matches!(tree.kind(up), "argument_list")
        || (tree.is(up, "keyword_argument") && tree.is(tree.parent(up), "argument_list"))
}

/// The name is one of `texts`, and nobody sees which.
fn may_be(texts: Vec<String>) -> Decides {
    Decides {
        fails: Names::all(),
        ..Decides::is_one_of(texts)
    }
}
