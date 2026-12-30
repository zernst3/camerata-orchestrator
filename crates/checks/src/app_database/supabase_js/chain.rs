//! The calls that follow each other on one query: `.select(...).eq(...).order(...)`, also when
//! the query stands in a name, goes into a helper of the repository or is given back by a function
//! and gets more of them there.
//!
//! Where it goes on to a place that is not followed, more columns may be asked for, and the chain
//! says so ([`Chain::open`]).

use std::collections::BTreeSet;

use camerata_api_types::app_database::Does;

use super::callers::{given, Callers};
use super::query;
use crate::client_server::limits::MAX_USES;
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Program, Value};

/// One call on a query, with its arguments.
#[derive(Debug, Clone)]
pub(super) struct Link<'s> {
    pub(super) method: &'s str,
    pub(super) arguments: Vec<At>,
    /// It stands apart from the start of the query, so a condition may decide whether it runs.
    pub(super) is_later: bool,
    /// Set when a condition in a helper that serves several queries decides whether it runs, with
    /// the words that say so.
    pub(super) under: Option<String>,
    /// The functions of the app that the query came through, each with the call that brought it.
    pub(super) through: Vec<(At, At)>,
}

/// What an argument of a call on the query is.
pub(super) enum Argument {
    /// It stands here.
    At(At),
    /// The call that the query came through leaves it out.
    LeftOut,
}

impl Chain<'_> {
    /// What the query does that starts with `start`: `from` or `rpc`.
    pub(super) fn does(&self, start: &str) -> Vec<Does> {
        if start != "from" {
            return vec![Does::Call];
        }
        let known = self.links.iter().filter_map(|link| {
            Some(match link.method {
                "insert" => Does::Insert,
                "update" => Does::Update,
                "upsert" => Does::Upsert,
                "delete" => Does::Delete,
                _ => return None,
            })
        });
        let known: BTreeSet<Does> = known.collect();
        let reads = self.links.iter().any(|link| link.method == "select");
        match known.is_empty() && reads {
            true => vec![Does::Read],
            false => known.into_iter().collect(),
        }
    }
}

impl Link<'_> {
    /// The argument at `at`: a parameter of a helper is what the call gives that the query came
    /// through.
    pub(super) fn argument(&self, program: &Program<'_>, at: At) -> Argument {
        // `const by = options.by ?? "id"`
        let whole = match program.value(at) {
            Value::Code(value) => value,
            _ => at,
        };
        if let Some(module) = program.module(whole.file) {
            let tree = &module.tree;
            let node = module.bare(whole.node);
            let operator = tree.child(node, "operator").map(|o| tree.text(o));
            if tree.is(node, "binary_expression") && matches!(operator, Some("??" | "||")) {
                let side = |name| {
                    Some(At {
                        node: tree.child(node, name)?,
                        ..whole
                    })
                };
                let left = side("left").map(|left| self.argument(program, left));
                return match (left, side("right")) {
                    (Some(Argument::LeftOut), Some(right)) => Argument::At(right),
                    // A text that the call gives stands before the other one.
                    (Some(Argument::At(given)), Some(_)) if program.kind(given) == "string" => {
                        Argument::At(given)
                    }
                    _ => Argument::At(at),
                };
            }
        }
        let mut at = at;
        for _ in 0..=self.through.len() {
            let Value::Param(file, param) = program.value(at) else {
                break;
            };
            let function = At {
                file,
                node: param.function,
            };
            let Some((_, call)) = self.through.iter().find(|(own, _)| *own == function) else {
                break;
            };
            let default = param.default.map(|node| At { file, node });
            let given = program.module(call.file).and_then(|module| {
                let node = *module.arguments(call.node).get(param.index)?;
                Some(At { node, ..*call })
            });
            let given = match (given, param.path.as_slice()) {
                (Some(whole), [_, ..]) => {
                    let keys = param.path.iter();
                    match keys.fold(program.value(whole), |v, key| program.member_of(v, key)) {
                        Value::Code(inside) => Some(inside),
                        Value::Absent => None,
                        _ => break,
                    }
                }
                (given, _) => given,
            };
            match given.or(default) {
                Some(next) if next != at => at = next,
                Some(_) => break,
                None => return Argument::LeftOut,
            }
        }
        Argument::At(at)
    }

    /// Whether it may name a column: every call but the ones that count or wait.
    pub(super) fn may_name_a_column(&self) -> bool {
        self.names_columns() || matches!(self.method, "insert" | "update" | "upsert")
    }

    /// Whether it says which columns the answer has or which ones decide what is in it.
    pub(super) fn names_columns(&self) -> bool {
        let has_text = !self.arguments.is_empty();
        has_text
            && (query::takes_a_column(self.method)
                || matches!(self.method, "select" | "order" | "or" | "match"))
    }
}

#[derive(Debug, Default)]
pub(super) struct Chain<'s> {
    pub(super) links: Vec<Link<'s>>,
    /// The last line of the calls that follow the start at once.
    pub(super) last: u32,
    /// Why more calls may follow that are not in `links`.
    pub(super) open: BTreeSet<String>,
    /// It is one of several queries that the same later calls are made on.
    pub(super) is_one_of_several: bool,
    /// Where the query starts.
    start: Option<At>,
}

impl<'s> Chain<'s> {
    /// Whether the function that holds the argument at `at` holds the start of the query too. In a
    /// helper that gets the query, a parameter also stands for the queries of other tables.
    pub(super) fn starts_beside(&self, program: &Program<'s>, at: At) -> bool {
        let Some((start, module)) = self.start.zip(program.module(at.file)) else {
            return false;
        };
        let own = module.function_of(at.node);
        start.file == at.file && own.is_none_or(|own| module.tree.holds(own, start.node))
    }
}

mod reasons {
    pub(super) const GIVEN_TWICE: &str =
        "the name it stands in is given another query too, so what is added to it later is not \
         followed";
    pub(super) const KEPT: &str =
        "it is kept in a field or a list, and what is added to it later is not followed";
}

/// How many places one query is followed to.
const MOST_PLACES: usize = 200;

/// A function of the repository that gets the query.
struct Helper {
    function: At,
    /// The call that hands it over, with the helper that stands in.
    call: At,
    outer: Option<usize>,
}

struct Follow<'p, 's> {
    program: &'p Program<'s>,
    found: Chain<'s>,
    /// Where the query stands and still has to be followed from, with the helper it stands in.
    ahead: Vec<(At, Option<usize>)>,
    helpers: Vec<Helper>,
    seen: BTreeSet<At>,
    /// The one call of the function around the start that counts.
    only: Option<At>,
    /// The start as it is written, without its client: `from("orders")`.
    asks: String,
}

/// Every call on the query that starts with the call `start`.
pub(super) fn chain<'s>(program: &Program<'s>, start: At) -> Chain<'s> {
    follow(program, start, None)
}

/// The same for a query that a function gives back to `caller`: what its other callers add to it
/// belongs to other queries.
pub(super) fn from_one<'s>(program: &Program<'s>, start: At, caller: At) -> Chain<'s> {
    follow(program, start, Some(caller))
}

/// Whether the function gives back the query that starts with the call `start`, at once.
pub(super) fn is_given_back(program: &Program<'_>, start: At, function: At) -> bool {
    let Some(module) = program.module(start.file) else {
        return false;
    };
    let tree = &module.tree;
    program.returns(function).into_iter().any(|one| {
        let mut at = module.bare(one.node);
        while one.file == start.file && at != start.node {
            let inner = match tree.kind(at) {
                "call_expression" => tree.child(at, "function"),
                "member_expression" => tree.child(at, "object"),
                _ => None,
            };
            let Some(inner) = inner else { return false };
            at = module.bare(inner);
        }
        one.file == start.file
    })
}

fn follow<'s>(program: &Program<'s>, start: At, only: Option<At>) -> Chain<'s> {
    let mut follow = Follow {
        program,
        found: Chain {
            start: Some(start),
            ..Chain::default()
        },
        ahead: vec![(start, None)],
        helpers: Vec::new(),
        seen: BTreeSet::from([start]),
        only,
        asks: String::new(),
    };
    if let Some(module) = program.module(start.file) {
        follow.found.last = module.tree.end_line(start.node);
        let text = |field| {
            let node = module.tree.child(start.node, field)?;
            let node = module.tree.child(node, "property").unwrap_or(node);
            Some(module.tree.text(node))
        };
        follow.asks = ["function", "arguments"]
            .map(|f| text(f).unwrap_or_default())
            .concat();
    }
    while let Some((from, helper)) = follow.ahead.pop() {
        if follow.seen.len() > MOST_PLACES {
            follow.found.open.insert(format!(
                "it goes on to more than {MOST_PLACES} places, and that is the most that is followed"
            ));
            break;
        }
        if let Some(module) = program.module(from.file) {
            follow.from(module, from, helper, from == start);
        }
    }
    follow.found
}

impl<'s> Follow<'_, 's> {
    /// Follow the query up from one place.
    fn from(&mut self, module: &Module<'s>, from: At, helper: Option<usize>, is_start: bool) {
        let tree = &module.tree;
        let mut at = from.node;
        loop {
            let parent = tree.parent(at);
            let field = tree.field(at);
            if parent == at {
                return;
            }
            match tree.kind(parent) {
                "parenthesized_expression"
                | "as_expression"
                | "satisfies_expression"
                | "non_null_expression" => at = parent,
                // `const query = all ? orders.select("*") : orders.select("id")`
                "ternary_expression" if field != "condition" => {
                    let other = match field {
                        "consequence" => "alternative",
                        _ => "consequence",
                    };
                    self.beside(module, from, tree.child(parent, other));
                    at = parent;
                }
                "binary_expression" => {
                    // `query && query.eq(...)` and `query === null` give back something else.
                    let operator = tree.child(parent, "operator").map(|o| tree.text(o));
                    let gives_it = match operator {
                        Some("||" | "??") => true,
                        Some("&&") => field == "right",
                        _ => false,
                    };
                    if !gives_it {
                        return;
                    }
                    if field == "left" {
                        self.beside(module, from, tree.child(parent, "right"));
                    }
                    at = parent;
                }
                "member_expression" if field == "object" => {
                    let call = tree.parent(parent);
                    let is_called =
                        tree.is(call, "call_expression") && tree.field(parent) == "function";
                    let Some(method) = tree.child(parent, "property").filter(|_| is_called) else {
                        return;
                    };
                    // From here on it is an answer, and no query any more.
                    if matches!(tree.text(method), "then" | "catch" | "finally") {
                        return;
                    }
                    let arguments = module.arguments(call).into_iter();
                    let mut link = Link {
                        method: tree.text(method),
                        arguments: arguments
                            .map(|node| At {
                                file: from.file,
                                node,
                            })
                            .collect(),
                        is_later: !is_start,
                        under: None,
                        through: self.through(helper),
                    };
                    // A helper may do it for the queries of other tables only.
                    let depends = helper.is_some_and(|one| {
                        let function = self.helpers[one].function;
                        is_after_a_branch(module, function.node, call)
                            && !has_one_caller(self.program, function)
                    });
                    if depends && link.may_name_a_column() {
                        let path = self.program.path(from.file);
                        let line = tree.line(method);
                        link.under = Some(format!(
                            "a condition in {path} decides whether line {line} adds to it"
                        ));
                    }
                    self.found.links.push(link);
                    if is_start {
                        self.found.last = tree.end_line(call);
                    }
                    at = call;
                }
                "variable_declarator" if field == "value" => {
                    return self.under_name(module, from, helper, tree.child(parent, "name"));
                }
                "assignment_expression" | "augmented_assignment_expression" if field == "right" => {
                    let name = tree.child(parent, "left");
                    // `query = query.eq(...)`: the name was followed from its first query.
                    if name.is_none_or(|name| starts_with(module, at, name)) {
                        return;
                    }
                    return self.under_name(module, from, helper, name);
                }
                "arguments" => {
                    let index = tree.children(parent).position(|one| one == at);
                    let call = tree.parent(parent);
                    return self.handed_over(module, from, helper, call, index.unwrap_or_default());
                }
                "array" | "pair" | "object" => {
                    if !is_waited_for(module, parent) {
                        self.found.open.insert(reasons::KEPT.to_string());
                    }
                    return;
                }
                "return_statement" => {
                    if let Some(function) = module.function_of(parent) {
                        self.given_back(module, from, helper, function);
                    }
                    return;
                }
                "arrow_function" if field == "body" => {
                    return self.given_back(module, from, helper, parent);
                }
                _ => return,
            }
        }
    }

    /// The other side of a condition holds another query, unless it is nothing or asks the same
    /// table.
    fn beside(&mut self, module: &Module<'s>, from: At, other: Option<NodeId>) {
        let Some(other) = other else {
            return;
        };
        // `Promise.resolve({ data: [] })` stands there in the place of an answer.
        let is_nothing = matches!(
            module.tree.kind(module.bare(other)),
            "null" | "undefined" | "false"
        ) || module.tree.text(other).starts_with("Promise.resolve(");
        let is_the_same =
            starts_with(module, other, from.node) || module.tree.text(other).contains(&self.asks);
        self.found.is_one_of_several |= !is_nothing && !is_the_same;
    }

    fn go_on(&mut self, helper: Option<usize>, places: impl IntoIterator<Item = At>) {
        for place in places {
            if self.seen.insert(place) {
                self.ahead.push((place, helper));
            }
        }
    }

    fn under_name(
        &mut self,
        module: &Module<'s>,
        from: At,
        helper: Option<usize>,
        name: Option<NodeId>,
    ) {
        let Some(name) = name else {
            return;
        };
        let is_name = module.tree.is(name, "identifier");
        if !is_name && !module.tree.is(name, "member_expression") {
            return;
        }
        match is_name.then(|| uses(module, name)) {
            None => {
                self.found.open.insert(reasons::KEPT.to_string());
            }
            Some(None) => {
                self.found.open.insert(reasons::GIVEN_TWICE.to_string());
            }
            Some(Some(places)) => {
                let here = |node| At {
                    file: from.file,
                    node,
                };
                self.go_on(helper, places.into_iter().map(here));
            }
        }
    }

    /// The query is an argument of `call`.
    fn handed_over(
        &mut self,
        module: &Module<'s>,
        from: At,
        helper: Option<usize>,
        call: NodeId,
        index: usize,
    ) {
        if is_waited_for(module, module.tree.child(call, "arguments").unwrap_or(call)) {
            return;
        }
        let call = At {
            file: from.file,
            node: call,
        };
        if let Some(function) = self.program.callee(call) {
            let own = self.program.module(function.file);
            let places = own.and_then(|own| {
                let name = parameter(own, function.node, index)?;
                uses(own, name)
            });
            if let Some(places) = places {
                let there = |node| At {
                    file: function.file,
                    node,
                };
                let inside = self.helper(function, call, helper);
                return self.go_on(inside, places.into_iter().map(there));
            }
        }
        if let Some(inside) = self.given_functions(module, call, index) {
            for (function, places) in inside {
                let inside = self.helper(function, call, helper);
                self.go_on(inside, places);
            }
            return;
        }
        let function = module.tree.child(call.node, "function");
        let written = function.map_or("a constructor", |f| module.tree.text(f));
        let first = written.lines().next().unwrap_or_default();
        self.found.open.insert(format!(
            "it is handed to `{first}`, and what that adds to it is not followed"
        ));
    }

    fn through(&self, helper: Option<usize>) -> Vec<(At, At)> {
        let mut found = Vec::new();
        let mut next = helper;
        while let Some(one) = next.map(|one| &self.helpers[one]) {
            found.push((one.function, one.call));
            next = one.outer;
        }
        let around = self.found.start.zip(self.only).and_then(|(start, call)| {
            let node = self.program.module(start.file)?.function_of(start.node)?;
            Some((At { node, ..start }, call))
        });
        found.extend(around);
        found
    }

    /// The functions that callers put into a parameter, which then gets the query, `scope(query)`,
    /// each with the places where it uses the query. `None` when one of them is not shown.
    fn given_functions(
        &self,
        module: &Module<'s>,
        call: At,
        index: usize,
    ) -> Option<Vec<(At, Vec<At>)>> {
        let node = module.tree.child(call.node, "function")?;
        let Value::Param(file, param) = self.program.value(At { node, ..call }) else {
            return None;
        };
        let function = At {
            file,
            node: param.function,
        };
        let callers = Callers::by_name(self.program, function);
        let default = param.default.map(|node| At { file, node });
        let given = given(self.program, file, &param);
        let all_are_shown = default.is_some() || given.len() == callers.known.len();
        if !all_are_shown || !callers.not_followed.is_empty() {
            return None;
        }
        let mut known: BTreeSet<At> = given.into_iter().chain(default).collect();
        let mut found = Vec::new();
        for function in std::mem::take(&mut known) {
            let Value::Code(function) = self.program.value(function) else {
                return None;
            };
            let own = self.program.module(function.file)?;
            // A function that takes nothing adds nothing.
            let Some(name) = parameter(own, function.node, index) else {
                return None;
            };
            let places = uses(own, name)?.into_iter();
            let there = places.map(|node| At { node, ..function });
            found.push((function, there.collect()));
        }
        (!found.is_empty()).then_some(found)
    }

    fn helper(&mut self, function: At, call: At, outer: Option<usize>) -> Option<usize> {
        self.helpers.push(Helper {
            function,
            call,
            outer,
        });
        Some(self.helpers.len() - 1)
    }

    /// `function` gives the query back: what its callers add to it.
    fn given_back(
        &mut self,
        module: &Module<'s>,
        from: At,
        helper: Option<usize>,
        function: NodeId,
    ) {
        let tree = &module.tree;
        // Nothing can be added to a query that was waited for.
        let head = tree.text(function).split('(').next().unwrap_or_default();
        if head.split_whitespace().any(|word| word == "async") {
            return;
        }
        let here = |node| At {
            file: from.file,
            node,
        };
        // A helper gives it back to the call that handed it over, and to no other one.
        let own = helper.map(|one| &self.helpers[one]);
        if let Some(own) = own.filter(|own| own.function == here(function)) {
            let (call, outer) = (own.call, own.outer);
            return self.go_on(outer, [call]);
        }
        let list = tree.parent(function);
        if tree.is(list, "arguments") {
            // `paged((from, to) => orders.select("id").range(from, to))`
            let index = tree.children(list).position(|one| one == function);
            let call = here(tree.parent(list));
            let Some(taker) = self.program.callee(call) else {
                return;
            };
            let Some(module) = self.program.module(taker.file) else {
                return;
            };
            let name = parameter(module, taker.node, index.unwrap_or_default());
            let places = name.and_then(|name| uses(module, name)).unwrap_or_default();
            let calls = places.into_iter().filter_map(|place| {
                let call = module.tree.parent(place);
                let is_called = module.tree.is(call, "call_expression")
                    && module.tree.field(place) == "function";
                is_called.then_some(At {
                    file: taker.file,
                    node: call,
                })
            });
            let calls: Vec<At> = calls.collect();
            let inside = self.helper(taker, call, helper);
            return self.go_on(inside, calls);
        }
        let mut callers = Callers::of(self.program, here(function));
        if let Some(only) = self.only.filter(|only| callers.known.contains(only)) {
            callers.known = vec![only];
            callers.not_followed.clear();
        }
        let asks_more = callers.not_followed.iter().filter_map(|call| {
            let module = self.program.module(call.file)?;
            let next = module.tree.parent(call.node);
            let method = module.tree.text(module.tree.child(next, "property")?);
            let adds = query::takes_a_column(method) || matches!(method, "select" | "order" | "or");
            adds.then(|| (self.program.path(call.file), module.tree.line(call.node)))
        });
        let calls: BTreeSet<(&str, _)> = asks_more.collect();
        if let Some((path, line)) = calls.first() {
            let first = format!("in {path} line {line}");
            let calls = match calls.len() - 1 {
                0 => format!("the call {first}"),
                more => format!("the call {first} and {more} more"),
            };
            self.found.open.insert(format!(
                "a function gives it back, and {calls} may add to it"
            ));
        }
        self.go_on(helper, callers.known);
    }
}

/// Whether one call alone runs the function, so that what it does is meant for this query.
fn has_one_caller(program: &Program<'_>, function: At) -> bool {
    let callers = Callers::of(program, function);
    callers.known.len() == 1 && callers.not_followed.is_empty()
}

/// Whether a condition in the function may keep the call from running: one around it, or one before
/// it that may leave the function.
fn is_after_a_branch(module: &Module<'_>, function: NodeId, call: NodeId) -> bool {
    let tree = &module.tree;
    let (_, end) = tree.span(call);
    let mut inside = tree.subtree(function);
    inside.any(|node| {
        let is_branch = match tree.kind(node) {
            "if_statement" | "ternary_expression" | "switch_statement" => true,
            "binary_expression" => {
                let operator = tree.child(node, "operator").map(|o| tree.text(o));
                matches!(operator, Some("&&" | "||" | "??"))
            }
            _ => false,
        };
        let (start, after) = tree.span(node);
        let may_leave = || tree.subtree(node).any(|n| tree.is(n, "return_statement"));
        is_branch && start < end && (end <= after || may_leave())
    })
}

/// Whether what stands in this list is only waited for: `Promise.all([...])`, `use(query)`.
fn is_waited_for(module: &Module<'_>, list: NodeId) -> bool {
    let tree = &module.tree;
    let mut at = list;
    if tree.is(at, "array") {
        at = tree.parent(at);
    }
    let call = tree.parent(at);
    let function = tree.child(call, "function");
    let written = function.map_or("", |f| tree.text(f));
    tree.is(at, "arguments")
        && (written.starts_with("Promise.") || matches!(written, "use" | "React.use" | "expect"))
}

/// The name of a parameter, when it is a plain one.
fn parameter(module: &Module<'_>, function: NodeId, index: usize) -> Option<NodeId> {
    let tree = &module.tree;
    if let Some(only) = tree.child(function, "parameter") {
        return (index == 0).then_some(only);
    }
    let one = tree
        .children(tree.child(function, "parameters")?)
        .nth(index)?;
    let name = tree.child(one, "pattern").unwrap_or(one);
    tree.is(name, "identifier").then_some(name)
}

/// Every place the query is used under this name. `None` when the name also stands for another one.
fn uses(module: &Module<'_>, at: NodeId) -> Option<Vec<NodeId>> {
    let tree = &module.tree;
    let (uses, all) = module.uses_of(tree.text(at), at, MAX_USES);
    let is_own = |target: &NodeId| -> bool {
        let parent = tree.parent(*target);
        let is_given = tree.is(parent, "assignment_expression") && tree.field(*target) == "left";
        // `query = query.eq(...)`
        !is_given
            || tree
                .child(parent, "right")
                .is_some_and(|r| starts_with(module, r, at))
    };
    // The one place that gives the name its first query.
    let given = tree.is(tree.parent(at), "assignment_expression");
    let mut others = uses.iter().filter(|u| Some(**u) != given.then_some(at));
    (all && others.all(is_own)).then_some(uses)
}

/// Whether the calls in `value` start on the name at `name`.
fn starts_with(module: &Module<'_>, value: NodeId, name: NodeId) -> bool {
    let tree = &module.tree;
    let mut at = module.bare(value);
    if tree.is(at, "ternary_expression") {
        // `query = all ? query.eq(...) : query.is(...)`
        let sides = ["consequence", "alternative"].map(|side| tree.child(at, side));
        let starts = |side: Option<NodeId>| side.is_some_and(|s| starts_with(module, s, name));
        return sides.into_iter().all(starts);
    }
    let is_it = |at: NodeId| tree.is(at, "identifier") && tree.text(at) == tree.text(name);
    loop {
        let inner = match tree.kind(at) {
            "call_expression" => {
                let function = tree.child(at, "function");
                // `query = withFilters(query, filters)`: a helper gives the same query back. In
                // `db.from("lines").in("id", query)` it is only a value.
                let is_helper = function.is_some_and(|f| !tree.text(f).contains('('));
                let mut given = module.arguments(at).into_iter();
                if is_helper && given.any(|one| starts_with(module, one, name)) {
                    return true;
                }
                function
            }
            "member_expression" => tree.child(at, "object"),
            _ => None,
        };
        match inner {
            Some(inner) => at = module.bare(inner),
            None => return is_it(at),
        }
    }
}
