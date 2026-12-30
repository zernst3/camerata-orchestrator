//! Code that goes through all arguments and takes those whose names a list or a table has:
//! `for key, value in args.items(): if key in COLUMNS: ..`. It reads the fields of the list and no
//! other.

use std::collections::BTreeSet;

use super::dicts::{bare, dict, members, outside};
use super::flow::operator;
use super::roles::operands;
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::At;
use crate::extract::python_program::{PythonProgram, Value};

/// Expressions and statements between a name and the loop it belongs to.
const MAX_UP: usize = 40;
/// Conditions inside one another.
const MAX_INNER: usize = 8;

/// The names in a list, a set, a table or `TABLE.keys()`, when all of them are written out.
pub(super) fn names(program: &PythonProgram<'_>, list: At) -> Option<Vec<String>> {
    if let Some(table) = dict(program, list) {
        let all = members(program, table);
        let names = all.list.into_iter().map(|(key, _)| key);
        return all.whole.then(|| names.collect());
    }
    let Value::Code(list) = program.value(bare(program, list)) else {
        return None;
    };
    let here = |node| At { node, ..list };
    let tree = program.tree(list.file)?;
    match tree.kind(list.node) {
        "list" | "tuple" | "set" => {
            let items = tree.children(list.node);
            items.map(|node| program.text(here(node))).collect()
        }
        "call" => {
            let given = program.arguments(list);
            let made = outside(program, list);
            if let (Some("builtins.set" | "builtins.frozenset" | "builtins.tuple"), [one]) =
                (made.as_deref(), given.as_slice())
            {
                return names(program, here(one.value));
            }
            table_of(tree, list.node, "keys").and_then(|table| names(program, here(table)))
        }
        _ => None,
    }
}

/// The keys of the table that `for key, column in TABLE.items()` goes through.
pub(super) fn names_of_items(program: &PythonProgram<'_>, call: At) -> Option<Vec<String>> {
    let table = table_of(program.tree(call.file)?, call.node, "items")?;
    names(
        program,
        At {
            node: table,
            ..call
        },
    )
}

/// `x` in `x.items()`.
fn table_of(tree: &Syntax<'_>, call: NodeId, method: &str) -> Option<NodeId> {
    let callee = tree.child(call, "function")?;
    let is_it = tree.child(callee, "attribute").map(|name| tree.text(name)) == Some(method);
    tree.child(callee, "object").filter(|_| is_it)
}

/// The names that the code picks from the dict at `whole`, when it goes through all of it there and
/// does nothing with the others.
pub(super) fn listed(program: &PythonProgram<'_>, whole: At) -> Option<BTreeSet<String>> {
    let tree = program.tree(whole.file)?;
    let mut over = whole.node;
    let mut is_items = false;
    let up = tree.parent(over);
    if tree.is(up, "attribute") {
        let method = tree.child(up, "attribute").map(|name| tree.text(name))?;
        let call = tree.parent(up);
        if !matches!(method, "items" | "keys") || !tree.is(call, "call") {
            return None;
        }
        is_items = method == "items";
        over = call;
    }
    // `list(args.items())`
    let given = tree.parent(over);
    if tree.is(given, "argument_list") {
        let call = tree.parent(given);
        let callee = tree.child(call, "function").map(|callee| tree.text(callee));
        over = matches!(callee, Some("list" | "sorted" | "tuple")).then_some(call)?;
    }
    let each = tree.parent(over);
    let is_loop = matches!(tree.kind(each), "for_statement" | "for_in_clause");
    let target = tree
        .child(each, "left")
        .filter(|_| is_loop && tree.field(over) == "right")?;
    let names: Vec<&str> = match is_items {
        true => tree.children(target).map(|node| tree.text(node)).collect(),
        false => vec![tree.text(target)],
    };
    if names.len() != 1 + usize::from(is_items) {
        return None;
    }
    let is_clause = tree.is(each, "for_in_clause");
    let body = match is_clause {
        true => tree.parent(each),
        false => tree.child(each, "body")?,
    };
    let each = Loop {
        program,
        tree,
        whole,
        key: names.first()?,
        body,
    };
    if is_clause
        && is_read_by_name(
            program,
            At {
                node: body,
                ..whole
            },
        )
    {
        return None;
    }
    if is_clause {
        let conditions = tree.children(body).filter(|n| tree.is(*n, "if_clause"));
        let mut asked = conditions.filter_map(|clause| tree.children(clause).next());
        return asked.find_map(|condition| {
            let guard = each.guard(condition, MAX_INNER)?;
            guard.holds.then_some(guard.names)
        });
    }
    let mut found = BTreeSet::new();
    for node in tree.subtree(body) {
        let is_part = matches!(tree.field(node), "attribute" | "name");
        if tree.is(node, "identifier") && !is_part && names.contains(&tree.text(node)) {
            found.extend(each.asked_at(node)?);
        }
    }
    (!found.is_empty()).then_some(found)
}

/// Whether what is made at `made` gets a name whose fields the code reads one by one. They say more
/// than the list does.
fn is_read_by_name(program: &PythonProgram<'_>, made: At) -> bool {
    let Some(tree) = program.tree(made.file) else {
        return false;
    };
    let mut node = made.node;
    for _ in 0..MAX_UP {
        let up = tree.parent(node);
        if tree.is(up, "assignment") {
            let left = tree.child(up, "left").map(|node| At { node, ..made });
            let name = left.and_then(|left| program.name_at(left));
            return name.is_some_and(|name| {
                program.places(made.file, name).any(|place| {
                    let on = tree.parent(place);
                    let method = tree.child(on, "attribute").map(|name| tree.text(name));
                    (tree.is(on, "subscript") && tree.field(place) == "value")
                        || matches!(method, Some("get" | "pop"))
                })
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
    program: &'a PythonProgram<'s>,
    tree: &'a Syntax<'s>,
    whole: At,
    key: &'s str,
    body: NodeId,
}

/// A condition that says whether a list has the key.
struct Guard {
    names: BTreeSet<String>,
    /// Whether the list has it when the condition holds.
    holds: bool,
}

impl Loop<'_, '_> {
    fn here(&self, node: NodeId) -> At {
        At { node, ..self.whole }
    }

    /// The names of the list that decides whether the code gets to `place`.
    fn asked_at(&self, place: NodeId) -> Option<BTreeSet<String>> {
        let tree = self.tree;
        let mut node = place;
        for _ in 0..MAX_UP {
            // It asks the list itself.
            if let Some(names) = self.asks(node) {
                return Some(names);
            }
            let up = tree.parent(node);
            let holds = match (tree.kind(up), tree.field(node)) {
                ("if_statement" | "elif_clause", "consequence") => Some(true),
                _ => None,
            };
            let condition = tree.child(up, "condition").filter(|_| holds.is_some());
            let guard = condition.and_then(|condition| self.guard(condition, MAX_INNER));
            if let Some(guard) = guard.filter(|guard| guard.holds) {
                return Some(guard.names);
            }
            // `else:` and `elif` come after the condition did not hold.
            if tree.is(up, "if_statement")
                && matches!(tree.kind(node), "elif_clause" | "else_clause")
            {
                let condition = tree.child(up, "condition");
                let guard = condition.and_then(|condition| self.guard(condition, MAX_INNER));
                if let Some(guard) = guard.filter(|guard| !guard.holds) {
                    return Some(guard.names);
                }
            }
            if tree.is(up, "conditional_expression") {
                let parts: Vec<NodeId> = tree.children(up).collect();
                let guard = parts.get(1).and_then(|asked| self.guard(*asked, MAX_INNER));
                let index = parts.iter().position(|part| *part == node);
                if let Some(guard) = guard.filter(|g| index == Some(if g.holds { 0 } else { 2 })) {
                    return Some(guard.names);
                }
            }
            if tree.is(up, "boolean_operator") && tree.field(node) == "right" {
                let is_and = tree.child(up, "operator").map(|o| tree.text(o)) == Some("and");
                let left = tree.child(up, "left");
                let guard = left.and_then(|left| self.guard(left, MAX_INNER));
                if let Some(guard) = guard.filter(|guard| guard.holds == is_and) {
                    return Some(guard.names);
                }
            }
            if tree.is(up, "block") {
                let mut before = tree.children(up).take_while(|n| *n != node);
                let names = before.find_map(|line| self.left_before(line));
                if names.is_some() {
                    return names;
                }
            }
            if node == self.body || up == node {
                return None;
            }
            node = up;
        }
        None
    }

    /// `if key not in COLUMNS: continue`
    fn left_before(&self, line: NodeId) -> Option<BTreeSet<String>> {
        let tree = self.tree;
        if !tree.is(line, "if_statement") {
            return None;
        }
        let last = tree.children(tree.child(line, "consequence")?).last()?;
        let leaves = tree.is(last, "continue_statement");
        let guard = self.guard(tree.child(line, "condition").filter(|_| leaves)?, MAX_INNER)?;
        (!guard.holds).then_some(guard.names)
    }

    /// The names of the list or the table that is asked for the key at `node`, for an answer that
    /// says whether it is there.
    fn asks(&self, node: NodeId) -> Option<BTreeSet<String>> {
        let tree = self.tree;
        let is_key = |node: NodeId| tree.text(node) == self.key;
        let list = match tree.kind(node) {
            "subscript" => {
                let is_it = tree.child(node, "subscript").is_some_and(is_key);
                tree.child(node, "value").filter(|_| is_it)?
            }
            "comparison_operator" => {
                let is_in = matches!(operator(tree, node).as_str(), "in" | "not in");
                let sides = operands(tree, node);
                let [key, list] = sides.as_slice() else {
                    return None;
                };
                Some(*list).filter(|_| is_in && is_key(*key))?
            }
            "call" => {
                let given = self.program.arguments(self.here(node));
                let is_it = given.len() == 1 && is_key(given.first()?.value);
                table_of(tree, node, "get").filter(|_| is_it)?
            }
            _ => return None,
        };
        let names = names(self.program, self.here(list))?;
        Some(names.into_iter().collect())
    }

    fn guard(&self, condition: NodeId, left: usize) -> Option<Guard> {
        let left = left.checked_sub(1)?;
        let tree = self.tree;
        let node = bare(self.program, self.here(condition)).node;
        if let Some(names) = self.asks(node) {
            let is_not = tree.is(node, "comparison_operator") && operator(tree, node) == "not in";
            return Some(Guard {
                names,
                holds: !is_not,
            });
        }
        let turned = |guard: Guard| Guard {
            holds: !guard.holds,
            ..guard
        };
        match tree.kind(node) {
            "not_operator" => self.guard(tree.child(node, "argument")?, left).map(turned),
            "boolean_operator" => {
                // Both have to hold for `and`, so one that asks the list is enough.
                let is_and = tree.text(tree.child(node, "operator")?) == "and";
                let sides = [tree.child(node, "left")?, tree.child(node, "right")?];
                let mut guards = sides.into_iter().filter_map(|side| self.guard(side, left));
                guards.find(|guard| guard.holds == is_and)
            }
            "comparison_operator" => {
                let sides = operands(tree, node);
                let [asked, none] = sides.as_slice() else {
                    return None;
                };
                let guard = self
                    .guard(*asked, left)
                    .filter(|_| tree.text(*none) == "None")?;
                match operator(tree, node).as_str() {
                    "is not" | "!=" => Some(guard),
                    "is" | "==" => Some(turned(guard)),
                    _ => None,
                }
            }
            // `column = COLUMNS.get(key)`
            "identifier" => {
                let Value::Code(made) = self.program.value(self.here(node)) else {
                    return None;
                };
                let names = (made.file == self.whole.file).then(|| self.asks(made.node))??;
                Some(Guard { names, holds: true })
            }
            "named_expression" => self.guard(tree.child(node, "value")?, left),
            _ => None,
        }
    }
}
