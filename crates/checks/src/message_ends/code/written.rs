//! What happens to an object between the place that makes it and the one that sends it:
//! `data.type = type`, `delete data.nick`.

use super::*;
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;

/// When a change of a message runs, seen from the place that sends it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::message_ends) enum Runs {
    Always,
    Maybe,
    /// Never before it.
    After,
}

/// One change of a key of an object.
#[derive(Debug, Clone)]
pub(in crate::message_ends) struct Change {
    /// `None` when nobody knows which key it is.
    pub(in crate::message_ends) key: Option<String>,
    /// What it gets. `None` when it is taken out.
    pub(in crate::message_ends) value: Option<At>,
    pub(in crate::message_ends) when: Runs,
    /// `data.type ||= "paid"`: only when there was none.
    pub(in crate::message_ends) is_filled: bool,
    /// The name of the object in it, and the key behind it.
    place: [At; 2],
}

impl Code<'_, '_> {
    /// These names hold a message that was read, and so does each place that changes it.
    pub(in crate::message_ends) fn mark_used(&self, used: &[At]) {
        for name in used {
            let changes = self.changes_of(*name).into_iter();
            let places = changes.flat_map(|change| change.place).chain([*name]);
            self.read.borrow_mut().extend(places);
        }
    }

    /// The changes of the object that the name at `used` holds, in the order of the code. Only what
    /// is done by that name.
    pub(in crate::message_ends) fn changes_of(&self, used: At) -> Vec<Change> {
        let Some(module) = self.program.module(used.file) else {
            return Vec::new();
        };
        let tree = &module.tree;
        let node = module.bare(used.node);
        let name = tree.is(node, "identifier").then(|| tree.text(node));
        let Some(name) = name.and_then(|name| module.key_of(name, node)) else {
            return Vec::new();
        };
        let here = |node| At { node, ..used };
        let places = module.places_of(name);
        let mut found = Vec::new();
        for place in places.iter().copied().filter(|place| *place != node) {
            let up = tree.parent(place);
            let over = tree.parent(up);
            let sign = tree.child(over, "operator").map_or("", |o| tree.text(o));
            let is_filled = matches!(sign, "??=" | "||=");
            let mut add = |key: Option<String>, value: Option<At>| {
                found.push(Change {
                    key,
                    value,
                    when: runs(module, places, place, node),
                    is_filled,
                    place: [here(place), here(up)],
                });
            };
            match tree.kind(up) {
                "member_expression" | "subscript_expression"
                    if tree.child(up, "object") == Some(place) =>
                {
                    let key = match tree.child(up, "property") {
                        Some(key) => Some(tree.text(key).to_string()),
                        None => {
                            let key = tree.child(up, "index");
                            let key = key.filter(|key| tree.is(*key, "string"));
                            key.map(|key| plain_key(tree.text(key)).to_string())
                        }
                    };
                    let sets = ["assignment_expression", "augmented_assignment_expression"];
                    let is_set =
                        sets.contains(&tree.kind(over)) && tree.child(over, "left") == Some(up);
                    let is_gone =
                        tree.is(over, "unary_expression") && tree.text(over).starts_with("delete");
                    // `data.type += ".done"`: no part of the line is the value.
                    let is_changed = tree.is(over, "augmented_assignment_expression")
                        && !is_filled
                        && sign != "&&=";
                    let value = if is_changed {
                        Some(over)
                    } else {
                        tree.child(over, "right")
                    };
                    if let Some(value) = value.filter(|_| is_set) {
                        let is_nothing = tree.text(value) == "undefined";
                        add(key, (!is_nothing).then(|| here(value)));
                    } else if is_gone {
                        add(key, None);
                    }
                }
                // `Object.assign(data, { type: "paid" })`
                "arguments"
                    if tree
                        .child(over, "function")
                        .is_some_and(|f| tree.text(f) == "Object.assign") =>
                {
                    let given = module.arguments(over);
                    if given.first() != Some(&place) {
                        continue;
                    }
                    for object in given.iter().skip(1).filter(|o| tree.is(**o, "object")) {
                        for pair in tree.children(*object) {
                            let key = tree.child(pair, "key");
                            if let Some((key, value)) = key.zip(tree.child(pair, "value")) {
                                add(
                                    Some(plain_key(tree.text(key)).to_string()),
                                    Some(here(value)),
                                );
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        found
    }
}

fn holds(module: &Module<'_>, around: NodeId, inner: NodeId) -> bool {
    let (around, inner) = (module.tree.span(around), module.tree.span(inner));
    around.0 <= inner.0 && inner.1 <= around.1
}

/// When the change at `place` runs, seen from `used`, that sends the object or hands it on. Both
/// are places of one name.
fn runs(module: &Module<'_>, places: &[NodeId], place: NodeId, used: NodeId) -> Runs {
    let tree = &module.tree;
    if module.function_of(place) != module.function_of(used) {
        return Runs::Maybe;
    }
    let never = match comes_back(module, places, place, used) {
        true => Runs::Maybe,
        false => Runs::After,
    };
    if tree.span(place).0 > tree.span(used).0 {
        return match is_gone_there(module, used) {
            true => never,
            false => Runs::Maybe,
        };
    }
    // Up to the block that holds both.
    let mut found = Runs::Always;
    let mut node = place;
    loop {
        let up = tree.parent(node);
        if up == node {
            return found;
        }
        if holds(module, up, used) {
            // `if (late) ... else ...` runs only one of them.
            let is_apart = tree.is(up, "if_statement") && tree.child(up, "condition") != Some(node);
            return if is_apart { never } else { found };
        }
        let is_a_part = match tree.kind(up) {
            "if_statement" | "for_statement" | "for_in_statement" | "while_statement"
            | "do_statement" | "try_statement" | "switch_case" | "switch_default"
            | "ternary_expression" => true,
            // `late && delete data.nick`
            "binary_expression" => tree.child(up, "right") == Some(node),
            _ => false,
        };
        if is_a_part {
            found = Runs::Maybe;
        }
        if matches!(
            tree.kind(up),
            "statement_block" | "switch_case" | "switch_default"
        ) {
            let mut after = tree.children(up).skip_while(|one| *one != node);
            if after.any(|one| {
                matches!(
                    tree.kind(one),
                    "return_statement"
                        | "throw_statement"
                        | "continue_statement"
                        | "break_statement"
                )
            }) {
                return never;
            }
        }
        node = up;
    }
}

/// Whether a loop runs both again with the same object.
fn comes_back(module: &Module<'_>, places: &[NodeId], place: NodeId, used: NodeId) -> bool {
    let tree = &module.tree;
    let mut around = place;
    loop {
        let up = tree.parent(around);
        if up == around
            || !holds(module, up, used)
                && crate::client_server::syntax::module::is_function(tree.kind(up))
        {
            return false;
        }
        around = up;
        let is_loop = matches!(
            tree.kind(up),
            "for_statement" | "for_in_statement" | "while_statement" | "do_statement"
        );
        if is_loop && holds(module, up, used) {
            let is_made_here = places.iter().any(|made| {
                let of = tree.parent(*made);
                holds(module, up, *made)
                    && (tree.child(of, "name") == Some(*made)
                        || tree.child(of, "left") == Some(*made))
            });
            if !is_made_here {
                return true;
            }
        }
    }
}

/// Whether the object is sent there, or handed to what sends it. `last = data` keeps it, and so
/// does `waiting.push(data)`, so a change after that still counts.
fn is_gone_there(module: &Module<'_>, used: NodeId) -> bool {
    let tree = &module.tree;
    let mut node = used;
    loop {
        let up = tree.parent(node);
        match tree.kind(up) {
            "expression_statement" | "return_statement" => return true,
            "call_expression" => {
                let called = tree.child(up, "function").map_or("", |f| tree.text(f));
                if called == "JSON.stringify" {
                    return true;
                }
                let method = called.rsplit('.').next().unwrap_or(called);
                const KEEPS: &[&str] = &[
                    "push",
                    "unshift",
                    "add",
                    "set",
                    "setTimeout",
                    "setInterval",
                    "queueMicrotask",
                    "then",
                    "enqueue",
                    "concat",
                ];
                if KEEPS.contains(&method) {
                    return false;
                }
            }
            "arguments"
            | "object"
            | "pair"
            | "array"
            | "await_expression"
            | "parenthesized_expression"
            | "spread_element"
            | "ternary_expression"
            | "binary_expression" => {}
            _ => return false,
        }
        if up == node {
            return false;
        }
        node = up;
    }
}
