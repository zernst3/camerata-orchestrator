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
    /// Each with whether every row has it then.
    pub(super) names: Vec<(String, bool)>,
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
    if leaves_before(module, &ones[..shared], &ones[shared..], again) {
        return Before::Never;
    }
    let is_first = tree.span(one).0 < tree.span(at).0 && shared > 0 && other > 0;
    if !is_first {
        return match again || in_another || later {
            true => Before::Perhaps,
            false => Before::Never,
        };
    }
    match is_plain(module, &ones[1..shared.max(1)]) {
        true => Before::Always,
        false => Before::Perhaps,
    }
}

/// Whether nothing in these nodes decides whether the first one runs.
fn is_plain(module: &Module<'_>, nodes: &[NodeId]) -> bool {
    let tree = &module.tree;
    nodes.iter().all(|node| {
        // `{ const { note, ...rest } = row; row = rest; }`
        let is_a_block = tree.is(*node, "statement_block")
            && matches!(tree.kind(tree.parent(*node)), "statement_block" | "program");
        if is_a_block {
            return true;
        }
        matches!(
            module.tree.kind(*node),
            "expression_statement"
                | "lexical_declaration"
                | "variable_declaration"
                | "variable_declarator"
                | "assignment_expression"
                | "augmented_assignment_expression"
                | "parenthesized_expression"
        )
    })
}

/// Whether the code at the first of `inside` always leaves before it reaches what stands behind the
/// blocks around it: `if (x) { row.note = note; return row; }`. `around` holds both places.
fn leaves_before(module: &Module<'_>, inside: &[NodeId], around: &[NodeId], again: bool) -> bool {
    let tree = &module.tree;
    let is_loop = |kind: &str| {
        matches!(
            kind,
            "for_statement" | "for_in_statement" | "while_statement" | "do_statement"
        )
    };
    let has_a_finally = around
        .first()
        .is_some_and(|node| tree.is(*node, "try_statement"));
    for (at, node) in inside.iter().enumerate() {
        let kind = tree.kind(*node);
        if is_function(kind) || kind == "try_statement" || has_a_finally {
            return false;
        }
        if kind != "statement_block" {
            continue;
        }
        let Some(last) = tree.children(*node).last() else {
            continue;
        };
        let behind = &inside[at + 1..];
        let leaves = match tree.kind(last) {
            "return_statement" => true,
            "throw_statement" => !behind.iter().any(|n| tree.is(*n, "try_statement")),
            "continue_statement" => !again && !behind.iter().any(|node| is_loop(tree.kind(*node))),
            "break_statement" => {
                let mut stops = behind.iter().map(|node| tree.kind(*node));
                !again && !stops.any(|kind| is_loop(kind) || kind == "switch_statement")
            }
            _ => false,
        };
        if leaves {
            return true;
        }
    }
    false
}

/// Whether a statement gives the name a value whatever happens, or leaves: an assignment, an `if`
/// with both its sides.
fn gives(module: &Module<'_>, statement: NodeId, given: &[NodeId], deep: usize) -> bool {
    let tree = &module.tree;
    let Some(deep) = deep.checked_sub(1) else {
        return false;
    };
    match tree.kind(statement) {
        "expression_statement" => {
            let first = tree.children(statement).next();
            first.is_some_and(|first| given.contains(&first))
        }
        "statement_block" | "else_clause" => {
            let mut all = tree.children(statement);
            all.any(|one| gives(module, one, given, deep))
        }
        "if_statement" => {
            let sides = ["consequence", "alternative"].map(|side| tree.child(statement, side));
            let mut sides = sides.into_iter();
            sides.all(|side| side.is_some_and(|side| gives(module, side, given, deep)))
        }
        "return_statement" | "throw_statement" => true,
        // `try { row = { id }; } catch { return; }`
        "try_statement" => {
            let gives_it = |part: &str| {
                let part = tree.child(statement, part);
                part.is_some_and(|part| gives(module, part, given, deep))
            };
            let after = tree
                .child(statement, "handler")
                .and_then(|h| tree.child(h, "body"));
            let caught = after.is_none_or(|body| gives(module, body, given, deep));
            gives_it("finalizer") || (gives_it("body") && caught)
        }
        // Each case gives it, and one of them always runs.
        "switch_statement" => {
            let Some(body) = tree.child(statement, "body") else {
                return false;
            };
            let has_default = tree
                .children(body)
                .any(|one| tree.is(one, "switch_default"));
            let gives_it = |case: NodeId| {
                let mut all = tree.children(case);
                // `case "a":` alone runs on into the next one.
                tree.children(case).count() < 2 && !tree.is(case, "switch_default")
                    || all.any(|one| gives(module, one, given, deep))
            };
            has_default && tree.children(body).all(gives_it)
        }
        _ => false,
    }
}

/// The values that a name may have at one place, when the code gives it a new one somewhere.
#[derive(Debug, Default)]
pub(super) struct Values {
    /// Empty when nothing shows them.
    pub(super) all: Vec<NodeId>,
    /// The place of the last value that replaces every one before it.
    since: Option<NodeId>,
    /// Whether nothing beside the values themselves decides which of them gets there.
    pub(super) is_each: bool,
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
    let is_given = |place: &&NodeId| tree.is(tree.parent(**place), "assignment_expression");
    let given: Vec<NodeId> = places
        .iter()
        .filter(is_given)
        .map(|p| tree.parent(*p))
        .collect();
    // An `if` with a value in each of its sides.
    let choice = given.iter().filter_map(|one| {
        let mut at = *one;
        let mut last = None;
        let is_choice =
            |kind: &str| matches!(kind, "if_statement" | "switch_statement" | "try_statement");
        while tree.parent(at) != at {
            at = tree.parent(at);
            if is_function(tree.kind(at)) || tree.holds(at, name) {
                break;
            }
            if is_choice(tree.kind(at)) && gives(module, at, &given, DEEPEST) {
                last = Some(at);
            }
        }
        last.filter(|at| has_run(module, *at, name, Some(declared)) == Before::Always)
    });
    let choice = choice.max_by_key(|at| tree.span(*at).0);
    if let Some(choice) = choice {
        found.all.clear();
        found.since = Some(choice);
        last = tree.span(choice).0;
    }
    // Each side of an `if` gives a form of its own, and the query stands behind it unconditionally.
    let is_an_if = choice.is_some_and(|choice| tree.is(choice, "if_statement"));
    found.is_each = is_an_if
        && !may_leave(module, declared, name)
        && !stands_in_a_condition(module, name, declared);
    for place in places {
        // `({ note, ...row } = row)`
        if is_in_a_pattern(module, *place) {
            found.all.clear();
            return Some(found);
        }
        let up = tree.parent(*place);
        if tree.field(*place) != "left" {
            continue;
        }
        match tree.kind(up) {
            "assignment_expression" => {
                let Some(value) = tree.child(up, "right") else {
                    continue;
                };
                if tree.span(up).1 <= last {
                    continue;
                }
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

/// How deep one `else if` stands in another.
const DEEPEST: usize = 50;

/// Whether other queries of the file get the same row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Shared {
    #[default]
    No,
    /// `isNew ? shops.insert(row) : shops.update(row)`
    WithTheSameTable,
    WithAnotherTable,
}

/// Which other queries get the row that a query gets by the name at `name`.
pub(super) fn shared(module: &Module<'_>, name: NodeId) -> Shared {
    let tree = &module.tree;
    // `from("shops")` of the query whose row the name is.
    let table_of = |place: NodeId| {
        let mut at = place;
        for _ in 0..DEEPEST {
            let up = tree.parent(at);
            let is_inside = matches!(
                tree.kind(up),
                "array"
                    | "object"
                    | "spread_element"
                    | "parenthesized_expression"
                    | "as_expression"
            );
            if tree.is(up, "arguments") {
                let function = tree.child(tree.parent(up), "function")?;
                let method = tree.text(tree.child(function, "property")?);
                let text = tree.text(function);
                let from = text.find("from(").map(|at| &text[at..]);
                let table = from.and_then(|text| text.split(')').next());
                return matches!(method, "insert" | "update" | "upsert").then_some(table);
            }
            if !is_inside {
                return None;
            }
            at = up;
        }
        None
    };
    let (uses, _) = module.uses_of(tree.text(name), name, MAX_USES);
    let others: Vec<Option<&str>> = uses.into_iter().filter_map(table_of).collect();
    match table_of(name) {
        _ if others.is_empty() => Shared::No,
        Some(own) if others.iter().all(|other| *other == own) => Shared::WithTheSameTable,
        _ => Shared::WithAnotherTable,
    }
}

/// Whether the name gets its value out of an object or a list: `({ note, ...row } = row)`.
fn is_in_a_pattern(module: &Module<'_>, place: NodeId) -> bool {
    let tree = &module.tree;
    let mut at = place;
    loop {
        let up = tree.parent(at);
        let is_pattern = matches!(
            tree.kind(up),
            "object_pattern" | "array_pattern" | "rest_pattern" | "pair_pattern"
        );
        if !is_pattern {
            return at != place && tree.is(up, "assignment_expression") && tree.field(at) == "left";
        }
        at = up;
    }
}

/// Whether a condition decides that `one` runs after `first`.
fn stands_in_a_condition(module: &Module<'_>, one: NodeId, first: NodeId) -> bool {
    let tree = &module.tree;
    let mut at = one;
    while tree.parent(at) != at && !tree.holds(tree.parent(at), first) {
        at = tree.parent(at);
        let kind = tree.kind(at);
        let decides = matches!(
            kind,
            "if_statement"
                | "ternary_expression"
                | "binary_expression"
                | "switch_statement"
                | "catch_clause"
                | "while_statement"
                | "for_statement"
                | "for_in_statement"
        );
        if decides || is_function(kind) {
            return true;
        }
    }
    false
}

/// Whether the code may leave between two places of one block: `if (!row) return;`.
fn may_leave(module: &Module<'_>, first: NodeId, last: NodeId) -> bool {
    let tree = &module.tree;
    let mut block = first;
    while tree.parent(block) != block && !tree.holds(block, last) {
        block = tree.parent(block);
    }
    let (from, to) = (tree.span(first).1, tree.span(last).0);
    let between = tree
        .children(block)
        .filter(|one| tree.span(*one).0 >= from && tree.span(*one).1 <= to);
    let mut ifs = between.filter(|one| tree.is(*one, "if_statement"));
    ifs.any(|one| {
        let mut inside = tree.subtree(one);
        inside.any(|n| matches!(tree.kind(n), "return_statement" | "throw_statement"))
    })
}

/// What the code did with the row or the list behind the name at `name`. `None` when something else
/// may have changed what is in it. `until`: where the query gets it, when that is behind `name`.
pub(super) fn of_name(
    module: &Module<'_>,
    name: NodeId,
    values: Option<&Values>,
    until: Option<NodeId>,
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
        !is_old
    });
    let uses: Vec<NodeId> = uses.collect();
    let mut found = Changes::default();
    let when = |one: NodeId| {
        let before = has_run(module, one, name, declared);
        let Some(until) = until.filter(|_| before != Before::Always) else {
            return before;
        };
        // It goes on changing in the list that holds it.
        match has_run(module, one, until, declared) {
            Before::Never => before,
            Before::Always => Before::Always,
            Before::Perhaps => match is_beside(module, one, name) {
                true => Before::Always,
                false => Before::Perhaps,
            },
        }
    };
    changed(module, &uses, &mut found, 0, &when)?;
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
    let when = |one: NodeId| has_run(module, one, member, None);
    changed(module, &own, &mut found, 0, &when)?;
    all.then_some(found)
}

/// Whether the code at `one` runs after `first`, whatever happens.
fn is_beside(module: &Module<'_>, one: NodeId, first: NodeId) -> bool {
    let tree = &module.tree;
    if tree.span(one).0 < tree.span(first).1 {
        return false;
    }
    let mut on_the_way = Vec::new();
    let mut at = tree.parent(one);
    while tree.parent(at) != at && !tree.holds(at, first) {
        on_the_way.push(at);
        at = tree.parent(at);
    }
    is_plain(module, &on_the_way)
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
    let when = |_: NodeId| Before::Perhaps;
    each(module, function, &mut found, 0, &when).is_some() && found.names.is_empty()
}

/// How many lists in lists and callbacks are looked through.
const MAX_DEEP: usize = 3;

/// When the code at a place runs, seen from the query.
type When<'a> = &'a dyn Fn(NodeId) -> Before;

/// `uses` are places of one value.
fn changed(
    module: &Module<'_>,
    uses: &[NodeId],
    found: &mut Changes,
    deep: usize,
    when: When<'_>,
) -> Option<()> {
    let tree = &module.tree;
    if deep > MAX_DEEP {
        return None;
    }
    for one in uses {
        let one = *one;
        let parent = tree.parent(one);
        if when(one) == Before::Never {
            continue;
        }
        match tree.kind(parent) {
            // `const same = row`
            "variable_declarator" if tree.field(one) == "value" => {
                let name = tree.child(parent, "name")?;
                if tree.is(name, "identifier") {
                    let (uses, all) = module.uses_of(tree.text(name), name, MAX_USES);
                    changed(module, &uses, found, deep + 1, when)?;
                    all.then_some(())?;
                }
            }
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
                    each(module, callback?, found, deep, when)?;
                    continue;
                }
                let changes_a_list = matches!(
                    key,
                    "push" | "unshift" | "splice" | "fill" | "pop" | "shift"
                );
                if changes_a_list || is_taken_away(module, parent) {
                    return None;
                }
                // `row.kind = kind`, `row.kind ??= kind`
                let is_given = matches!(
                    tree.kind(around),
                    "assignment_expression" | "augmented_assignment_expression"
                );
                if is_given && tree.field(parent) == "left" {
                    let is_sure = when(around) == Before::Always;
                    found.names.push((key.to_string(), is_sure));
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
                    let inside = |one: NodeId| within(module, one, parent, when(parent));
                    changed(module, &uses, found, deep + 1, &inside)?;
                    all.then_some(())?;
                }
            }
            // `rows[0].note = note`
            "subscript_expression"
                if tree.field(one) == "object"
                    && tree.is(tree.parent(parent), "member_expression") =>
            {
                let one_of_them = |one: NodeId| match when(one) {
                    Before::Never => Before::Never,
                    _ => Before::Perhaps,
                };
                changed(module, &[parent], found, deep + 1, &one_of_them)?;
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
fn each(
    module: &Module<'_>,
    function: NodeId,
    found: &mut Changes,
    deep: usize,
    when: When<'_>,
) -> Option<()> {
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
    // The call that gets the function decides whether it runs.
    let call = tree.parent(tree.parent(function));
    let inside = |one: NodeId| within(module, one, function, when(call));
    changed(module, &uses, found, deep + 1, &inside)?;
    all.then_some(())
}

/// When the code at `one` runs in a loop or a function on each row that runs `then`.
fn within(module: &Module<'_>, one: NodeId, around: NodeId, then: Before) -> Before {
    let tree = &module.tree;
    if then != Before::Always {
        return then;
    }
    let mut at = tree.parent(one);
    while at != around && tree.parent(at) != at {
        let is_body = tree.is(at, "statement_block") && tree.parent(at) == around;
        let may_leave = is_body && {
            let mut all = tree.children(at).take_while(|n| !tree.holds(*n, one));
            all.any(|n| tree.is(n, "if_statement"))
        };
        if may_leave || !(is_body || is_plain(module, &[at])) {
            return Before::Perhaps;
        }
        at = tree.parent(at);
    }
    Before::Always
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
