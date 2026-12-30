//! What the code does with a row between the place that makes it and the query that gets it: new
//! names (`row.note = note`), a new value (`row = { id }`), rows put into a list.
//!
//! Only what may have happened before the query counts. A value that is always replaced before, one
//! in the other branch of an `if` and a name that is given afterwards are not in the row.

use crate::client_server::limits::MAX_USES;
use crate::client_server::syntax::module::{is_function, Binding, Module};
use crate::client_server::syntax::tree::NodeId;

/// The names and the rows that something got after it was made.
#[derive(Debug, Default)]
pub(super) struct Changes {
    pub(super) names: Vec<String>,
    /// The rows that the code puts into a list: `rows.push({ id })`.
    pub(super) rows: Vec<NodeId>,
}

/// How two places of a file follow each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Before {
    Always,
    Perhaps,
    Never,
}

/// Whether the code at `one` has run when the code at `at` runs. `made`: where the name of both is
/// declared.
fn has_run(module: &Module<'_>, one: NodeId, at: NodeId, made: Option<NodeId>) -> Before {
    let tree = &module.tree;
    let around = |of: NodeId| {
        let mut all = vec![of];
        while let Some(up) = all.last().map(|last| tree.parent(*last)) {
            if all.last() == Some(&up) {
                break;
            }
            all.push(up);
        }
        all
    };
    let (ones, ats) = (around(one), around(at));
    let Some(shared) = ones.iter().position(|node| ats.contains(node)) else {
        return Before::Perhaps;
    };
    let Some(other) = ats.iter().position(|node| *node == ones[shared]) else {
        return Before::Perhaps;
    };
    let holds_the_name = |node: NodeId| made.is_some_and(|made| tree.holds(node, made));
    let again = ones[shared..].iter().any(|node| {
        let is_loop = matches!(
            tree.kind(*node),
            "for_statement" | "for_in_statement" | "while_statement" | "do_statement"
        );
        is_loop && !holds_the_name(*node)
    });
    let in_another = ones[..shared]
        .iter()
        .any(|node| is_function(tree.kind(*node)));
    let later = ats[..other]
        .iter()
        .any(|node| is_function(tree.kind(*node)));
    if shared > 0 && other > 0 && !again {
        let sides = [ones[shared - 1], ats[other - 1]].map(|node| tree.field(node));
        // The `else` of a condition that `at` stands in, and the case of another value.
        let apart = match tree.kind(ones[shared]) {
            "if_statement" | "ternary_expression" => {
                sides.contains(&"consequence") && sides.contains(&"alternative")
            }
            _ => false,
        };
        if apart {
            return Before::Never;
        }
    }
    let is_first = tree.span(one).0 < tree.span(at).0 && shared > 0 && other > 0;
    if !is_first {
        return match again || in_another || later {
            true => Before::Perhaps,
            false => Before::Never,
        };
    }
    // Between the two nothing decides whether `one` runs.
    let is_sure = ones[1..shared.max(1)].iter().all(|node| {
        matches!(
            tree.kind(*node),
            "expression_statement"
                | "lexical_declaration"
                | "variable_declaration"
                | "variable_declarator"
                | "assignment_expression"
                | "parenthesized_expression"
        )
    });
    match is_sure {
        true => Before::Always,
        false => Before::Perhaps,
    }
}

/// The values that a name may have at one place, when the code gives it a new one somewhere.
#[derive(Debug, Default)]
pub(super) struct Values {
    /// Empty when nothing shows them.
    pub(super) all: Vec<NodeId>,
    /// The place of the last value that replaces every one before it.
    since: Option<NodeId>,
}

/// `let row = {}; if (isNew) row = { id };`. `None` for a name that has one value.
pub(super) fn values(module: &Module<'_>, name: NodeId) -> Option<Values> {
    let tree = &module.tree;
    let key = module.key_of(tree.text(name), name)?;
    if !matches!(module.binding(key.1, name), Some(Binding::Other)) {
        return None;
    }
    let places = module.places_of(key);
    let declared = places.iter().copied().find(|place| {
        tree.field(*place) == "name" && tree.is(tree.parent(*place), "variable_declarator")
    })?;
    let mut found = Values::default();
    if let Some(value) = tree.child(tree.parent(declared), "value") {
        found.all.push(value);
    }
    let mut last = 0;
    for place in places {
        let up = tree.parent(*place);
        if tree.field(*place) != "left" {
            continue;
        }
        match tree.kind(up) {
            "assignment_expression" => {
                let Some(value) = tree.child(up, "right") else {
                    continue;
                };
                // The new value is read before the name has it.
                let is_in_it = tree.holds(up, name);
                match has_run(module, up, name, Some(declared)) {
                    Before::Never => {}
                    Before::Always if !is_in_it && tree.span(up).0 >= last => {
                        found.all = vec![value];
                        found.since = Some(up);
                        last = tree.span(up).0;
                    }
                    _ => found.all.push(value),
                }
            }
            "augmented_assignment_expression" => {
                found.all.clear();
                return Some(found);
            }
            _ => {}
        }
    }
    Some(found)
}

/// What the code did with the row or the list behind the name at `name`. `None` when something else
/// may have changed what is in it.
pub(super) fn of_name(
    module: &Module<'_>,
    name: NodeId,
    values: Option<&Values>,
) -> Option<Changes> {
    let tree = &module.tree;
    let (uses, all) = module.uses_of(tree.text(name), name, MAX_USES);
    let declared = uses.iter().copied().find(|place| {
        tree.field(*place) == "name" && tree.is(tree.parent(*place), "variable_declarator")
    });
    let since = values.and_then(|values| values.since);
    let uses = uses.into_iter().filter(|one| {
        let is_old = since.is_some_and(|since| {
            tree.span(*one).0 < tree.span(since).1
                && has_run(module, since, *one, declared) == Before::Never
        });
        !is_old && has_run(module, *one, name, declared) != Before::Never
    });
    let uses: Vec<NodeId> = uses.collect();
    let mut found = Changes::default();
    changed(module, &uses, &mut found, 0)?;
    all.then_some(found)
}

/// `insert(result.row)`: what the code did with `result.row` before.
pub(super) fn of_field(module: &Module<'_>, member: NodeId) -> Option<Changes> {
    let tree = &module.tree;
    let object = tree.child(member, "object")?;
    let mut found = Changes::default();
    if !tree.is(object, "identifier") {
        return Some(found);
    }
    let key = tree.text(tree.child(member, "property")?);
    let (uses, all) = module.uses_of(tree.text(object), object, MAX_USES);
    let mut own = Vec::new();
    for one in uses {
        let up = tree.parent(one);
        let is_it = tree.is(up, "member_expression")
            && tree.field(one) == "object"
            && tree
                .child(up, "property")
                .is_some_and(|p| tree.text(p) == key);
        if is_it && up != member && has_run(module, up, member, None) != Before::Never {
            // `result.row = other`
            if tree.is(tree.parent(up), "assignment_expression") && tree.field(up) == "left" {
                return None;
            }
            own.push(up);
        }
    }
    changed(module, &own, &mut found, 0)?;
    all.then_some(found)
}

/// Whether the code puts something into the list behind a name, or takes something out of it.
pub(super) fn of_a_list(module: &Module<'_>, name: NodeId) -> bool {
    let tree = &module.tree;
    let (uses, all) = module.uses_of(tree.text(name), name, MAX_USES);
    let is_change = |one: NodeId| {
        let parent = tree.parent(one);
        let around = tree.parent(parent);
        let is_set = tree.is(around, "assignment_expression") && tree.field(parent) == "left";
        match tree.kind(parent) {
            "member_expression" if tree.field(one) == "object" => {
                let key = tree.child(parent, "property").map(|p| tree.text(p));
                let changes = ["push", "unshift", "pop", "shift", "splice", "fill"];
                is_set || key.is_some_and(|key| changes.contains(&key))
            }
            "subscript_expression" => is_set && tree.field(one) == "object",
            _ => false,
        }
    };
    !all || uses.into_iter().any(is_change) || is_given_anew(module, name)
}

/// Whether the code gives the name another value after its declaration.
pub(super) fn is_given_anew(module: &Module<'_>, name: NodeId) -> bool {
    let tree = &module.tree;
    let (uses, _) = module.uses_of(tree.text(name), name, MAX_USES);
    uses.into_iter().any(|one| {
        let kind = tree.kind(tree.parent(one));
        tree.field(one) == "left"
            && matches!(
                kind,
                "assignment_expression" | "augmented_assignment_expression"
            )
    })
}

/// Whether a function that gets each row of a list leaves it as it is.
pub(super) fn leaves_each(module: &Module<'_>, function: NodeId) -> bool {
    let mut found = Changes::default();
    each(module, function, &mut found, 0).is_some() && found.names.is_empty()
}

/// How many lists in lists and callbacks are looked through.
const MAX_DEEP: usize = 3;

/// `uses` are places of one value.
fn changed(module: &Module<'_>, uses: &[NodeId], found: &mut Changes, deep: usize) -> Option<()> {
    let tree = &module.tree;
    if deep > MAX_DEEP {
        return None;
    }
    for one in uses {
        let one = *one;
        let parent = tree.parent(one);
        match tree.kind(parent) {
            "member_expression" if tree.field(one) == "object" => {
                let key = tree.text(tree.child(parent, "property")?);
                let around = tree.parent(parent);
                let is_called = tree.is(around, "call_expression");
                if matches!(key, "push" | "unshift") && is_called {
                    found.rows.extend(module.arguments(around));
                    continue;
                }
                if is_called && matches!(key, "forEach" | "filter" | "map" | "some" | "every") {
                    let callback = module.arguments(around).into_iter().next();
                    each(module, callback?, found, deep)?;
                    continue;
                }
                let changes_a_list = matches!(
                    key,
                    "push" | "unshift" | "splice" | "fill" | "pop" | "shift"
                );
                if changes_a_list || is_taken_away(module, parent) {
                    return None;
                }
                if tree.is(around, "assignment_expression") && tree.field(parent) == "left" {
                    found.names.push(key.to_string());
                }
            }
            // The query itself, or code that gets the object and is not read here.
            "arguments" => {
                let call = tree.parent(parent);
                let function = tree.child(call, "function")?;
                let method = tree.child(function, "property").map(|p| tree.text(p));
                let only_reads = [
                    "Object.keys",
                    "Object.entries",
                    "Object.values",
                    "JSON.stringify",
                ];
                let written = tree.text(function);
                if only_reads.contains(&written) || written.starts_with("console.") {
                    continue;
                }
                let is_query = matches!(
                    method,
                    Some("insert" | "update" | "upsert" | "match" | "rpc")
                );
                if !is_query {
                    return None;
                }
            }
            // `for (const row of rows) row.note = note`
            "for_in_statement" if tree.field(one) == "right" => {
                let item = tree.child(parent, "left")?;
                if tree.is(item, "identifier") {
                    let (uses, all) = module.uses_of(tree.text(item), item, MAX_USES);
                    changed(module, &uses, found, deep + 1)?;
                    all.then_some(())?;
                }
            }
            // `rows[0].note = note`
            "subscript_expression"
                if tree.field(one) == "object"
                    && tree.is(tree.parent(parent), "member_expression") =>
            {
                changed(module, &[parent], found, deep + 1)?;
            }
            // `row[key]` is only read, and `row[key] = null` changes a name that it has.
            "subscript_expression"
                if tree.field(one) == "object" && keeps_its_names(module, parent, one) => {}
            "subscript_expression" | "augmented_assignment_expression" => return None,
            _ => {}
        }
    }
    Some(())
}

/// `delete row.note`
fn is_taken_away(module: &Module<'_>, member: NodeId) -> bool {
    let tree = &module.tree;
    let around = tree.parent(member);
    tree.is(around, "unary_expression") && tree.text(around).starts_with("delete")
}

/// What a callback does with each row that it gets first.
fn each(module: &Module<'_>, function: NodeId, found: &mut Changes, deep: usize) -> Option<()> {
    let tree = &module.tree;
    if !is_function(tree.kind(function)) {
        // `rows.filter(Boolean)`, `rows.forEach(clean)`
        return matches!(tree.text(function), "Boolean").then_some(());
    }
    let single = tree.child(function, "parameter");
    let list = || tree.children(tree.child(function, "parameters")?).next();
    let Some(first) = single.or_else(list) else {
        return Some(());
    };
    let name = tree.child(first, "pattern").unwrap_or(first);
    if !tree.is(name, "identifier") {
        return Some(());
    }
    let (uses, all) = module.uses_of(tree.text(name), name, MAX_USES);
    changed(module, &uses, found, deep + 1)?;
    all.then_some(())
}

/// Whether `row[key]` gives the row no name that it does not have: it is read, or the key is one of
/// its own, `Object.keys(row).forEach((key) => { row[key] = null; })`.
fn keeps_its_names(module: &Module<'_>, place: NodeId, row: NodeId) -> bool {
    let tree = &module.tree;
    let around = tree.parent(place);
    let is_written = match tree.kind(around) {
        "assignment_expression" => tree.field(place) == "left",
        "augmented_assignment_expression" | "update_expression" | "unary_expression" => true,
        _ => false,
    };
    if !is_written {
        return true;
    }
    if !tree.is(around, "assignment_expression") {
        return false;
    }
    let Some(index) = tree.child(place, "index").map(|index| module.bare(index)) else {
        return false;
    };
    let (key, row) = (tree.text(index), tree.text(row));
    let mut at = around;
    while tree.parent(at) != at {
        at = tree.parent(at);
        let head = match tree.kind(at) {
            "call_expression" => format!("Object.keys({row}).forEach(({key}"),
            "for_in_statement" => {
                let sides = ["left", "right"].map(|side| tree.child(at, side));
                let [Some(left), Some(right)] = sides.map(|s| s.map(|s| tree.text(s))) else {
                    continue;
                };
                let is_own = right == row || right == format!("Object.keys({row})");
                if left == key && is_own {
                    return true;
                }
                continue;
            }
            _ => continue,
        };
        let is_it = |text: &str| {
            let next = text.strip_prefix(head.as_str());
            next.is_some_and(|n| n.starts_with([')', ':', ',']))
        };
        if is_it(tree.text(at)) || is_it(&tree.text(at).replacen("forEach(", "forEach((", 1)) {
            return true;
        }
    }
    false
}
