//! Code that goes through all arguments and takes those whose names a list or a table has:
//! `for (const [key, value] of Object.entries(args)) if (key in COLUMNS) ..`. It reads the fields of
//! the list and no other.

use std::collections::BTreeSet;

use super::objects::{constant, members, object};
use super::roles::parameter_name;
use crate::client_server::syntax::module::{Binding, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Program, Value};

/// Expressions and statements between a name and the loop it belongs to.
const MAX_UP: usize = 40;
/// Conditions inside one another.
const MAX_INNER: usize = 8;

/// The names in a list, a set or `Object.keys(TABLE)`, when all of them are written out.
pub(super) fn names(program: &Program<'_>, list: At) -> Option<Vec<String>> {
    let Value::Code(list) = program.value(list) else {
        return None;
    };
    let module = program.module(list.file)?;
    let tree = &module.tree;
    let here = |node| At { node, ..list };
    match tree.kind(list.node) {
        "array" => {
            let items = tree.children(list.node);
            items.map(|node| constant(program, here(node))).collect()
        }
        "new_expression" => {
            let is_set = tree.text(tree.child(list.node, "constructor")?) == "Set";
            let given = module.arguments(list.node);
            names(program, here(*given.first().filter(|_| is_set)?))
        }
        "call_expression" => {
            let (table, of) = all_of(module, list.node)?;
            (of == "keys").then(|| keys(program, here(table)))?
        }
        _ => None,
    }
}

/// The keys of the table `for (const [key, column] of Object.entries(TABLE))` goes through.
pub(super) fn names_of_entries(program: &Program<'_>, call: At) -> Option<Vec<String>> {
    let (table, of) = all_of(program.module(call.file)?, call.node)?;
    (of == "entries").then(|| {
        keys(
            program,
            At {
                node: table,
                ..call
            },
        )
    })?
}

pub(super) fn keys(program: &Program<'_>, table: At) -> Option<Vec<String>> {
    let all = members(program, object(program, table)?);
    let names = all.list.iter().map(|(key, _)| (*key).to_string());
    all.whole.then(|| names.collect())
}

/// `x` and `"entries"` in `Object.entries(x)`.
fn all_of<'s>(module: &Module<'s>, call: NodeId) -> Option<(NodeId, &'s str)> {
    let tree = &module.tree;
    let callee = tree.child(call, "function")?;
    let of = tree.text(callee).strip_prefix("Object.")?;
    let given = module.arguments(call);
    let [one] = given.as_slice() else {
        return None;
    };
    matches!(of, "entries" | "keys").then_some((module.bare(*one), of))
}

/// The names in `trimmed(args, ["name", "label"])`, which say what the function takes of the object
/// at `whole`. One that leaves them out takes the others.
pub(super) fn beside(program: &Program<'_>, whole: At) -> Vec<String> {
    let found = || {
        let module = program.module(whole.file)?;
        let tree = &module.tree;
        let arguments = tree.parent(whole.node);
        let call = Some(tree.parent(arguments)).filter(|_| tree.is(arguments, "arguments"))?;
        let callee = tree.text(tree.child(call, "function")?).to_lowercase();
        let leaves_out = ["omit", "without", "exclude", "remove", "strip"];
        // `trimAndRemoveSpaces` leaves no name out.
        let name = callee.rsplit('.').next()?;
        let takes = !leaves_out.iter().any(|word| name.starts_with(word));
        let function = program.callee(At {
            node: call,
            ..whole
        });
        let others = module.arguments(call).into_iter().enumerate();
        let mut others = others.filter(|(index, _)| {
            takes && !function.is_some_and(|function| are_values(program, function, *index))
        });
        others.find_map(|(_, node)| {
            let is_list = node != whole.node && tree.is(module.bare(node), "array");
            is_list.then(|| names(program, At { node, ..whole }))?
        })
    };
    found().unwrap_or_default()
}

/// Whether the function only asks whether a value stands in the list it gets as parameter `index`:
/// `const mode = text(args, key); if (!allowed.includes(mode)) throw ..`. Those are no names.
fn are_values(program: &Program<'_>, function: At, index: usize) -> bool {
    let found = || {
        let module = program.module(function.file)?;
        let tree = &module.tree;
        let (_, name) = parameter_name(module, function.node, index)?;
        let name = Some(name).filter(|name| tree.is(*name, "identifier"))?;
        let mut places = module.places_of((function.node, tree.text(name))).iter();
        let is_of_values = |place: &NodeId| {
            let member = tree.parent(*place);
            let call = tree.parent(member);
            let method = tree.child(member, "property").map(|p| tree.text(p));
            match method.filter(|_| tree.field(member) == "function") {
                Some("join") => true,
                Some("includes" | "has") => module
                    .arguments(call)
                    .first()
                    .is_some_and(|asked| is_a_value(module, *asked)),
                _ => false,
            }
        };
        Some(places.all(|place| *place == name || is_of_values(place)))
    };
    found().unwrap_or(false)
}

/// `mode` and `mode.toUpperCase()` for `const mode = ..`. A key of a loop or of a callback is none.
fn is_a_value(module: &Module<'_>, node: NodeId) -> bool {
    let tree = &module.tree;
    let mut node = module.bare(node);
    while tree.is(node, "call_expression") {
        let callee = tree.child(node, "function");
        match callee.and_then(|callee| tree.child(callee, "object")) {
            Some(on) => node = module.bare(on),
            None => return true,
        }
    }
    let key = module.key_of(tree.text(node), node);
    let binding = key.and_then(|key| module.binding_at(key));
    matches!(binding, Some(Binding::Value(_))) || tree.is(node, "subscript_expression")
}

/// The names that the code picks from the object at `whole`, when it goes through all of it there
/// and does nothing with the others.
pub(super) fn listed(program: &Program<'_>, whole: At) -> Option<BTreeSet<String>> {
    let module = program.module(whole.file)?;
    let tree = &module.tree;
    let mut node = whole.node;
    while matches!(
        tree.kind(tree.parent(node)),
        "as_expression" | "parenthesized_expression" | "non_null_expression"
    ) {
        node = tree.parent(node);
    }
    let mut up = tree.parent(node);
    if tree.is(up, "for_in_statement") && tree.field(node) == "right" {
        let is_in = tree.child(up, "operator").map(|o| tree.text(o)) == Some("in");
        let key = tree.child(up, "left").filter(|_| is_in)?;
        return Loop::new(
            program,
            module,
            whole,
            [Some(key), None],
            tree.child(up, "body")?,
        )
        .picked();
    }
    let call = tree.parent(up);
    let of = all_of(module, call).filter(|_| tree.is(up, "arguments"))?.1;
    up = tree.parent(call);
    let names = |pattern: NodeId| {
        if of == "keys" {
            return tree
                .is(pattern, "identifier")
                .then_some([Some(pattern), None]);
        }
        let mut parts = tree.children(pattern);
        let is_pair = tree.is(pattern, "array_pattern")
            && !tree.text(pattern)[1..].trim_start().starts_with(',');
        is_pair.then(|| [parts.next(), parts.next()])
    };
    if tree.is(up, "for_in_statement") && tree.field(call) == "right" {
        let names = names(tree.child(up, "left")?)?;
        return Loop::new(program, module, whole, names, tree.child(up, "body")?).picked();
    }
    // `Object.entries(args).filter(([key]) => NAMES.includes(key))`
    let method = tree.child(up, "property").map(|name| tree.text(name))?;
    let given = module.arguments(tree.parent(up));
    let function = *given.first().filter(|_| tree.field(up) == "function")?;
    let names = names(parameter_name(module, function, 0)?.1)?;
    let body = tree.child(function, "body")?;
    let each = Loop::new(program, module, whole, names, body);
    match method {
        "forEach" => each.picked(),
        "filter" if !is_read_by_name(module, tree.parent(up)) => {
            let guard = each.guard(body, MAX_INNER).filter(|guard| guard.holds)?;
            Some(guard.names)
        }
        _ => None,
    }
}

/// Whether what comes of `call` gets a name whose fields the code reads one by one. They say more
/// than the list does.
fn is_read_by_name(module: &Module<'_>, call: NodeId) -> bool {
    let tree = &module.tree;
    let mut node = call;
    for _ in 0..MAX_UP {
        let up = tree.parent(node);
        if tree.is(up, "variable_declarator") {
            let name = tree.child(up, "name").filter(|n| tree.is(*n, "identifier"));
            let key = name.and_then(|name| module.key_of(tree.text(name), name));
            let places = key.map_or(&[][..], |key| module.places_of(key));
            // A pattern takes its fields apart.
            return name.is_none()
                || places.iter().any(|place| {
                    let on = tree.parent(*place);
                    tree.field(*place) == "object"
                        && matches!(tree.kind(on), "member_expression" | "subscript_expression")
                });
        }
        if up == node || tree.kind(up).ends_with("statement") {
            return false;
        }
        node = up;
    }
    false
}

struct Loop<'a, 's> {
    program: &'a Program<'s>,
    module: &'a Module<'s>,
    whole: At,
    key: &'s str,
    /// The names of the key and of the value.
    names: [Option<NodeId>; 2],
    body: NodeId,
}

/// A condition that says whether a list has the key.
struct Guard {
    names: BTreeSet<String>,
    /// Whether the list has it when the condition holds.
    holds: bool,
}

impl<'a, 's> Loop<'a, 's> {
    fn new(
        program: &'a Program<'s>,
        module: &'a Module<'s>,
        whole: At,
        names: [Option<NodeId>; 2],
        body: NodeId,
    ) -> Self {
        Loop {
            key: names[0].map_or("", |name| module.tree.text(name)),
            program,
            module,
            whole,
            names,
            body,
        }
    }

    /// The names of the lists that every use of the key and the value is asked for in.
    fn picked(&self) -> Option<BTreeSet<String>> {
        let tree = &self.module.tree;
        let mut found = BTreeSet::new();
        for name in self.names.iter().flatten() {
            let key = self.module.key_of(tree.text(*name), *name)?;
            for place in self.module.places_of(key) {
                if *place == *name || !self.is_inside(*place) {
                    continue;
                }
                found.extend(self.asked_at(*place)?);
            }
        }
        (!found.is_empty()).then_some(found)
    }

    fn is_inside(&self, place: NodeId) -> bool {
        let mut node = place;
        while node != self.body {
            let up = self.module.tree.parent(node);
            if up == node {
                return false;
            }
            node = up;
        }
        true
    }

    /// The names of the list that decides whether the code gets to `place`.
    fn asked_at(&self, place: NodeId) -> Option<BTreeSet<String>> {
        let tree = &self.module.tree;
        let mut node = place;
        for _ in 0..MAX_UP {
            // It asks the list itself.
            if let Some(names) = self.asks(node) {
                return Some(names);
            }
            if node == self.body {
                return None;
            }
            let up = tree.parent(node);
            let holds = match (tree.kind(up), tree.field(node)) {
                ("if_statement" | "ternary_expression", "consequence") => Some(true),
                ("if_statement" | "ternary_expression", "alternative") => Some(false),
                _ => None,
            };
            let condition = holds.and_then(|_| tree.child(up, "condition"));
            let guard = condition.and_then(|condition| self.guard(condition, MAX_INNER));
            if let Some(guard) = guard.filter(|guard| Some(guard.holds) == holds) {
                return Some(guard.names);
            }
            let operator = tree.child(up, "operator").map(|o| tree.text(o));
            if tree.is(up, "binary_expression") && tree.field(node) == "right" {
                let left = tree.child(up, "left");
                let guard = left.and_then(|left| self.guard(left, MAX_INNER));
                let holds = operator == Some("&&");
                let is_way = holds || operator == Some("||");
                if let Some(guard) = guard.filter(|guard| is_way && guard.holds == holds) {
                    return Some(guard.names);
                }
            }
            // `if (condition(key)) ..`: the condition itself may ask for more than the list.
            if tree.is(up, "statement_block") {
                let mut before = tree.children(up).take_while(|n| *n != node);
                let names = before.find_map(|line| self.left_before(line));
                if names.is_some() {
                    return names;
                }
            }
            node = up;
        }
        None
    }

    /// `if (!(key in COLUMNS)) continue;`
    fn left_before(&self, line: NodeId) -> Option<BTreeSet<String>> {
        let tree = &self.module.tree;
        if !tree.is(line, "if_statement") {
            return None;
        }
        let mut then = tree.child(line, "consequence")?;
        if tree.is(then, "statement_block") {
            then = tree.children(then).last()?;
        }
        let leaves = matches!(tree.kind(then), "continue_statement" | "return_statement");
        let guard = self.guard(tree.child(line, "condition").filter(|_| leaves)?, MAX_INNER)?;
        (!guard.holds).then_some(guard.names)
    }

    /// The names of the list or the table that is asked for the key at `node`.
    fn asks(&self, node: NodeId) -> Option<BTreeSet<String>> {
        let tree = &self.module.tree;
        let here = |node| At { node, ..self.whole };
        let is_key = |node: NodeId| tree.text(self.module.bare(node)) == self.key;
        let names = match tree.kind(node) {
            "subscript_expression" => {
                let table = tree.child(node, "object")?;
                let is_it = tree.child(node, "index").is_some_and(is_key);
                keys(self.program, here(table)).filter(|_| is_it)
            }
            "binary_expression" => {
                let is_in = tree.text(tree.child(node, "operator")?) == "in";
                let is_it = is_in && tree.child(node, "left").is_some_and(is_key);
                let table = tree.child(node, "right").filter(|_| is_it)?;
                keys(self.program, here(table))
            }
            "call_expression" => {
                let callee = self.module.bare(tree.child(node, "function")?);
                let given = self.module.arguments(node);
                if tree.text(callee) == "Object.hasOwn" {
                    let [table, key] = given.as_slice() else {
                        return None;
                    };
                    return keys(self.program, here(*table))
                        .filter(|_| is_key(*key))
                        .map(|names| names.into_iter().collect());
                }
                let method = tree.text(tree.child(callee, "property")?);
                let is_it = matches!(method, "includes" | "has")
                    && given.first().is_some_and(|k| is_key(*k));
                let list = tree.child(callee, "object").filter(|_| is_it)?;
                self::names(self.program, here(list))
            }
            _ => None,
        };
        names.map(|names| names.into_iter().collect())
    }

    fn guard(&self, condition: NodeId, left: usize) -> Option<Guard> {
        let left = left.checked_sub(1)?;
        let tree = &self.module.tree;
        let node = self.module.bare(condition);
        if let Some(names) = self.asks(node) {
            return Some(Guard { names, holds: true });
        }
        let turned = |guard: Guard| Guard {
            holds: !guard.holds,
            ..guard
        };
        match tree.kind(node) {
            "unary_expression" if tree.text(tree.child(node, "operator")?) == "!" => {
                self.guard(tree.child(node, "argument")?, left).map(turned)
            }
            "binary_expression" => {
                let sides = [tree.child(node, "left")?, tree.child(node, "right")?];
                let is_none = |node| matches!(tree.text(node), "undefined" | "null");
                match tree.text(tree.child(node, "operator")?) {
                    // Both have to hold, so one that asks the list is enough.
                    "&&" => sides
                        .into_iter()
                        .find_map(|side| self.guard(side, left).filter(|guard| guard.holds)),
                    "||" => sides
                        .into_iter()
                        .find_map(|side| self.guard(side, left).filter(|guard| !guard.holds)),
                    "!==" | "!=" if is_none(sides[1]) => self.guard(sides[0], left),
                    "===" | "==" if is_none(sides[1]) => self.guard(sides[0], left).map(turned),
                    _ => None,
                }
            }
            // `const column = COLUMNS[key]`
            "identifier" => {
                let Value::Code(made) = self.program.value(At { node, ..self.whole }) else {
                    return None;
                };
                let is_near = made.file == self.whole.file && self.is_inside(made.node);
                let names = is_near.then(|| self.asks(made.node))??;
                Some(Guard { names, holds: true })
            }
            _ => None,
        }
    }
}
