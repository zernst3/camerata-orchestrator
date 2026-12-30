//! Whether the code can do without a field it reads, from how it is read and what is asked before.

use super::dicts::bare;
use super::flow::{operator, Flow};
use super::listed::{names, names_of_items};
use super::passed::given;
use super::roles::{operands, Role, Roles};
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::At;
use crate::extract::python_program::{Bound, PythonProgram, Value};
use crate::tool_ends::form::Need;

/// Names followed back to the place a field is read.
pub(super) const MAX_NAMES: usize = 8;
/// The key asked for in `"key" in args`.
pub(super) fn asked_for(
    flow: &Flow<'_, '_, '_>,
    tree: &Syntax<'_>,
    at: At,
) -> Option<(Role, Vec<String>)> {
    if !tree.is(at.node, "comparison_operator")
        || !matches!(operator(tree, at.node).as_str(), "in" | "not in")
    {
        return None;
    }
    let sides = operands(tree, at.node);
    let [key, on] = sides.as_slice() else {
        return None;
    };
    let here = |node| At { node, ..at };
    let role = flow.roles.of(here(*on))?;
    if !matches!(role, Role::Args(_)) {
        return None;
    }
    // A loop over some names asks for each.
    let one = flow.program.text(here(*key)).map(|key| vec![key]);
    let keys = one.or_else(|| of_a_loop(flow.program, here(*key)))?;
    Some((role, keys))
}

/// The keys that callers name for `args.get(key)` and `args[key]` in a function they share: each
/// with the call that names it. `None`: the key is no such parameter, or a caller does not show it.
pub(super) fn named_by_callers(
    program: &PythonProgram<'_>,
    roles: &Roles<'_, '_>,
    at: At,
) -> Option<Vec<(String, At, Need)>> {
    let tree = program.tree(at.file)?;
    let here = |node| At { node, ..at };
    let (on, key, need) = match tree.kind(at.node) {
        "subscript" => {
            let on = tree.child(at.node, "value")?;
            (on, tree.child(at.node, "subscript")?, Need::Needed)
        }
        "call" => {
            let method = tree.child(at.node, "function")?;
            let is_get = tree.text(tree.child(method, "attribute")?) == "get";
            let key = program.arguments(at).first().filter(|_| is_get)?.value;
            (tree.child(method, "object")?, key, Need::Copes)
        }
        _ => return None,
    };
    if !matches!(roles.of(here(on)), Some(Role::Args(_))) {
        return None;
    }
    if let Some(keys) = of_a_loop(program, here(key)) {
        return Some(keys.into_iter().map(|key| (key, at, need)).collect());
    }
    let Value::Param { function, index } = program.value(here(key)) else {
        return None;
    };
    let all = given_by_callers(program, function, index, MAX_CALLS)?;
    let all = all.into_iter().map(|(key, by)| (key, by, need)).collect();
    Some(all).filter(|all: &Vec<_>| !all.is_empty())
}

/// Functions that hand the name on: `maybe(args, "page")` calls `text(args, key)`.
const MAX_CALLS: usize = 3;

/// The texts that callers give parameter `index` of `function`, each with the call that writes it.
/// `None`: one of them is not shown.
fn given_by_callers(
    program: &PythonProgram<'_>,
    function: At,
    index: usize,
    left: usize,
) -> Option<Vec<(String, At)>> {
    let left = left.checked_sub(1)?;
    let default = program.parameters(function).get(index)?.default;
    let default = default.map(|node| At { node, ..function });
    let mut found = Vec::new();
    for call in program.callers(function) {
        let given = given(program, *call, function).into_iter();
        let mut given = given.filter(|(i, _)| *i == index);
        let at = given.next().map(|(_, at)| at).or(default)?;
        if let Some(key) = program.text(at) {
            found.push((key, *call));
            continue;
        }
        if let Some(keys) = of_a_loop(program, at) {
            found.extend(keys.into_iter().map(|key| (key, *call)));
            continue;
        }
        let Value::Param {
            function: around,
            index: outer,
        } = program.value(at)
        else {
            return None;
        };
        // A function that calls itself says nothing new.
        if (around, outer) != (function, index) {
            found.extend(given_by_callers(program, around, outer, left)?);
        }
    }
    Some(found)
}

/// The texts that a loop gives the name at `at` one by one: `for key in ("page", "size")`.
pub(super) fn of_a_loop(program: &PythonProgram<'_>, at: At) -> Option<Vec<String>> {
    let tree = program.tree(at.file)?;
    let here = |node| At { node, ..at };
    let [Bound::Other(target)] = program.bound(at.file, program.name_at(at)?) else {
        return None;
    };
    let up = tree.parent(*target);
    // The first one of `for key, column in TABLE.items()`.
    let is_pair = matches!(tree.kind(up), "pattern_list" | "tuple_pattern")
        && tree.children(up).count() == 2
        && tree.children(up).next() == Some(*target);
    let around = if is_pair { tree.parent(up) } else { up };
    if !matches!(tree.kind(around), "for_statement" | "for_in_clause") {
        return None;
    }
    let over = bare(program, here(tree.child(around, "right")?));
    let found = match is_pair {
        true => names_of_items(program, over),
        false => names(program, over),
    };
    found.filter(|names| !names.is_empty())
}

/// How much the code at `at` needs the field `key` it reads there. `None` when it writes it.
pub(super) fn need(
    program: &PythonProgram<'_>,
    roles: &Roles<'_, '_>,
    at: At,
    key: &str,
    left: usize,
) -> Option<Need> {
    let tree = program.tree(at.file)?;
    let here = |node| At { node, ..at };
    let asked = |need| asked_before(program, at, key).unwrap_or(need);
    match tree.kind(at.node) {
        "subscript" => {
            let up = tree.parent(at.node);
            // `args["size"] + 1` has it on the left as well, and reads it. `del args["size"]` fails
            // without it.
            let is_set = tree.field(at.node) == "left" && tree.is(up, "assignment");
            if is_set {
                return None;
            }
            let on = tree.child(at.node, "value").map(here);
            let is_field = on.is_some_and(|on| roles.of(on).is_some_and(|r| r.is_whole()));
            if !is_field {
                return None;
            }
            Some(asked(Need::Needed))
        }
        "call" => {
            let method = tree.child(at.node, "function")?;
            let fails = match tree.child(method, "attribute").map(|m| tree.text(m)) {
                Some("pop") => program.arguments(at).len() == 1,
                Some("get") => false,
                None if tree.text(method) == "getattr" => program.arguments(at).len() == 2,
                // It has a default with it.
                Some("setdefault") => false,
                // What a function gives back is read inside it.
                _ => return None,
            };
            Some(match fails {
                true => asked(Need::Needed),
                false => Need::Copes,
            })
        }
        "attribute" => {
            // The fields of a checked object are those of its class.
            let on = roles.of(here(tree.child(at.node, "object")?))?;
            matches!(on, Role::Args(_)).then_some(Need::HandedOn)
        }
        // The place the value comes from says it.
        "identifier" => {
            let left = left.checked_sub(1)?;
            let name = program.name_at(at)?;
            let bound = program.bound(at.file, name).iter();
            // `case {"order_id": order_id}` takes only a call that has it.
            if let [Bound::Other(node)] = bound.as_slice() {
                return (*node != at.node).then_some(Need::Needed);
            }
            bound
                .filter_map(|bound| match bound {
                    Bound::Value(node) => {
                        let from = bare(program, here(*node));
                        match roles.of(from) {
                            Some(Role::Field(of, _)) if of == key => {
                                need(program, roles, from, key, left)
                            }
                            _ => None,
                        }
                    }
                    _ => None,
                })
                .max()
        }
        _ => None,
    }
}

/// What the function around `at` says by asking whether the field is there: `"key" in args`, or it
/// catches the `KeyError`. `None` when it does not ask.
fn asked_before(program: &PythonProgram<'_>, at: At, key: &str) -> Option<Need> {
    let tree = program.tree(at.file)?;
    if is_caught(tree, at.node) {
        return Some(Need::Copes);
    }
    let around = program.function_of(at).map_or(tree.root(), |f| f.node);
    let mut found = None;
    for node in tree.subtree(around) {
        let asks = tree.is(node, "comparison_operator")
            && tree
                .children(node)
                .any(|o| tree.field(o) == "operators" && tree.text(o).ends_with("in"));
        let Some(first) = operands(tree, node).first().copied().filter(|_| asks) else {
            continue;
        };
        let first = At { node: first, ..at };
        if program.text(first).as_deref() == Some(key) {
            return Some(Need::Copes);
        }
        if let Some(list) = one_after_another(program, tree, first, key) {
            match asked_in_turn(program, tree, list, at) {
                Some(Need::Copes) => return Some(Need::Copes),
                asked => found = found.max(asked),
            }
        }
    }
    found
}

/// Whether a missing key is caught around a place: `except KeyError`, `suppress(KeyError)`.
fn is_caught(tree: &Syntax<'_>, place: NodeId) -> bool {
    let says = |n: NodeId| tree.text(n).contains("KeyError");
    let mut node = place;
    while node != tree.root() {
        let up = tree.parent(node);
        let catches = match tree.kind(up) {
            "try_statement" if tree.field(node) == "body" => tree.children(up).any(|clause| {
                let mut parts = tree.children(clause).filter(|n| !tree.is(*n, "block"));
                tree.is(clause, "except_clause") && parts.any(says)
            }),
            "with_statement" if tree.field(node) == "body" => tree.children(up).any(|clause| {
                tree.is(clause, "with_clause")
                    && tree.text(clause).contains("suppress")
                    && says(clause)
            }),
            _ => false,
        };
        if catches {
            return true;
        }
        node = up;
    }
    false
}

/// The list that is gone through when `name` stands for each key of a list the code shows, and
/// `key` is among them: `k in args for k in ("order_id", "note")`.
fn one_after_another(
    program: &PythonProgram<'_>,
    tree: &Syntax<'_>,
    name: At,
    key: &str,
) -> Option<NodeId> {
    let here = |node| At { node, ..name };
    let bound = program.bound(name.file, program.name_at(name)?);
    let [Bound::Other(target)] = bound else {
        return None;
    };
    let clause = tree.parent(*target);
    if !matches!(tree.kind(clause), "for_in_clause" | "for_statement") {
        return None;
    }
    let Value::Code(list) = program.value(here(tree.child(clause, "right")?)) else {
        return None;
    };
    let keys = program.tree(list.file)?;
    let is_it = |node| program.text(At { node, ..list }).as_deref() == Some(key);
    let is_list = matches!(keys.kind(list.node), "tuple" | "list" | "set");
    let holds = is_list && keys.children(list.node).any(is_it);
    holds.then(|| match tree.kind(clause) {
        "for_statement" => clause,
        _ => tree.parent(clause),
    })
}

/// What it says of a read at `place` that the code goes through several keys at `list` and asks
/// for each. `None` when it fails without one of them.
fn asked_in_turn(
    program: &PythonProgram<'_>,
    tree: &Syntax<'_>,
    list: NodeId,
    place: At,
) -> Option<Need> {
    let here = |node| At { node, ..place };
    if tree.is(list, "for_statement") {
        // `for key in ("order_id",): if key not in args: raise ...`.
        let raises = tree.subtree(list).any(|n| tree.is(n, "raise_statement"));
        return (!raises).then_some(Need::HandedOn);
    }
    // Where it stands, and where the name it gets is used.
    let mut asked = vec![list];
    let assignment = tree.parent(list);
    if tree.is(assignment, "assignment") {
        let name = tree.child(assignment, "left").map(here);
        if let Some(name) = name.and_then(|name| program.name_at(name)) {
            asked.extend(program.places(place.file, name));
        }
    }
    for site in asked {
        let mut node = site;
        let (mut is_all, mut is_turned) = (false, false);
        while node != tree.root() && !tree.is(node, "block") {
            let up = tree.parent(node);
            match tree.kind(up) {
                "not_operator" => is_turned = !is_turned,
                "call" => is_all |= tree.child(up, "function").map(|f| tree.text(f)) == Some("all"),
                "assert_statement" => return None,
                "if_statement" | "elif_clause" if tree.field(node) == "condition" => {
                    let then = tree.child(up, "consequence");
                    let raises = |block: Option<NodeId>| {
                        let last = block.and_then(|block| tree.children(block).last());
                        last.is_some_and(|n| tree.is(n, "raise_statement"))
                    };
                    let is_there = is_all && !is_turned;
                    let other = tree.child_of_kind(up, "else_clause");
                    let other = other.and_then(|other| tree.child_of_kind(other, "block"));
                    if raises(if is_there { other } else { then }) {
                        return None;
                    }
                    if is_there && then.is_some_and(|then| tree.holds(then, place.node)) {
                        return Some(Need::Copes);
                    }
                }
                _ => {}
            }
            node = up;
        }
    }
    Some(Need::HandedOn)
}
