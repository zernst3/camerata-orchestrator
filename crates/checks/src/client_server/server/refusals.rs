//! Whether a handler may refuse a request because of a field that is not in its list.
//!
//! Every condition that decides over a refusal is looked at. When it names a field of the request
//! that the list does not hold, or the request as a whole, the list is not all of it. What a
//! function that is called refuses by itself is not followed.

use std::cell::Cell;
use std::collections::{BTreeSet, HashMap, HashSet};

use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::syntax::plain_key;
use crate::client_server::syntax::tree::{NodeId, Syntax};

/// A parameter of the handler that holds a part of the request.
pub(super) struct Given<'a> {
    /// Where its names are written: `d` or `{ name, note }`.
    pub(super) pattern: NodeId,
    pub(super) listed: Listed<'a>,
}

/// What of a parameter is in the list of needed fields.
pub(super) enum Listed<'a> {
    /// The parameter is one field, and it is there.
    Whole,
    /// The parameter holds several fields, and these are there.
    Names(&'a BTreeSet<String>),
    Nothing,
}

/// The nodes looked at for one function.
const MAX_LOOKED_AT: usize = 200_000;

/// A part of the request that a name stands for: the parameter and the field of it, `None` for
/// all of it.
type Part<'s> = (usize, Option<&'s str>);

/// The parts one name may stand for. With more of them it counts as anything.
const MAX_PARTS: usize = 32;

struct Reading<'t, 's> {
    tree: &'t Syntax<'s>,
    names: HashMap<&'s str, BTreeSet<Part<'s>>>,
    /// The nodes that may still be looked at.
    left: Cell<usize>,
    /// There is too much to follow.
    lost: bool,
}

/// Whether the function refuses a request for something that is not listed. `is_refusal` says
/// which nodes refuse.
pub(super) fn may_ask_for_more(
    tree: &Syntax<'_>,
    function: NodeId,
    given: &[Given<'_>],
    is_refusal: impl Fn(NodeId) -> bool,
) -> bool {
    if given.is_empty() {
        return false;
    }
    let mut read = Reading {
        tree,
        names: HashMap::new(),
        left: Cell::new(MAX_LOOKED_AT),
        lost: false,
    };
    let conditions = read.conditions(function, is_refusal);
    if conditions.is_empty() {
        return read.left.get() == 0;
    }
    for (index, one) in given.iter().enumerate() {
        read.bind(one.pattern, &BTreeSet::from([(index, None)]));
    }
    read.follow(function);
    if read.lost {
        return true;
    }
    let asks = conditions.into_iter().any(|condition| {
        read.parts(condition)
            .iter()
            .any(|(index, field)| match given[*index].listed {
                Listed::Whole => false,
                Listed::Names(names) => field.is_none_or(|f| !names.contains(f)),
                Listed::Nothing => true,
            })
    });
    asks || read.left.get() == 0
}

fn is_function(kind: &str) -> bool {
    matches!(
        kind,
        "function_definition"
            | "lambda"
            | "arrow_function"
            | "function_expression"
            | "function_declaration"
            | "method_definition"
    )
}

impl<'s> Reading<'_, 's> {
    /// The expressions that decide whether the function refuses. A way out before the refusal
    /// decides as well: `if (d.note) return ok; throw ...`.
    fn conditions(&self, function: NodeId, is_refusal: impl Fn(NodeId) -> bool) -> Vec<NodeId> {
        let tree = self.tree;
        let mut ends: Vec<NodeId> = tree.subtree(function).filter(|n| is_refusal(*n)).collect();
        if ends.is_empty() {
            return Vec::new();
        }
        ends.extend(tree.subtree(function).filter(|n| {
            matches!(
                tree.kind(*n),
                "return_statement" | "break_statement" | "continue_statement"
            )
        }));
        let mut seen = HashSet::new();
        ends.into_iter()
            .flat_map(|end| self.deciding(function, end, &mut seen))
            .collect()
    }

    /// The expressions that decide whether the code at `end` runs. What is in `seen` was looked at
    /// for another place already.
    fn deciding(&self, function: NodeId, end: NodeId, seen: &mut HashSet<NodeId>) -> Vec<NodeId> {
        let tree = self.tree;
        let mut found = Vec::new();
        let mut at = end;
        while at != function && self.look() && seen.insert(at) {
            match tree.kind(at) {
                "if_statement" | "elif_clause" | "while_statement" | "do_statement"
                | "ternary_expression" => {
                    found.extend(tree.child(at, "condition"));
                    // An `else` is reached when no `elif` before it holds.
                    let others = tree.children(at).filter(|n| tree.is(*n, "elif_clause"));
                    for other in others.take_while(|_| self.look()) {
                        found.extend(tree.child(other, "condition"));
                    }
                }
                "switch_statement" => found.extend(tree.child(at, "value")),
                "match_statement" => found.extend(tree.child(at, "subject")),
                "for_statement" | "for_in_statement" => found.extend(tree.child(at, "right")),
                "binary_expression" => found.extend(tree.child(at, "left")),
                "assert_statement" => found.push(at),
                "conditional_expression" | "boolean_operator" => found.push(at),
                // What stands in the `try` decides whether this part runs.
                "catch_clause" | "except_clause" => {
                    found.extend(tree.child(tree.parent(at), "body"));
                }
                _ => {}
            }
            at = tree.parent(at);
        }
        found
    }

    /// What decides over a change of a name decides over the name: `if (!d.note) errors.push(...)`.
    /// The name and the condition.
    fn changes(&self, function: NodeId) -> Vec<(NodeId, NodeId)> {
        let tree = self.tree;
        let mut found = Vec::new();
        // Many changes of one name below one condition say the same.
        let mut known: HashSet<(&str, NodeId)> = HashSet::new();
        for node in tree.subtree(function) {
            let target = match tree.kind(node) {
                "assignment"
                | "assignment_expression"
                | "augmented_assignment"
                | "augmented_assignment_expression" => tree.child(node, "left"),
                // `count++`.
                "update_expression" => tree.child(node, "argument"),
                "call" | "call_expression" => tree
                    .child(node, "function")
                    .and_then(|f| tree.child(f, "object")),
                _ => None,
            };
            let Some(target) = target else {
                continue;
            };
            let conditions = self.deciding(function, node, &mut HashSet::new());
            let new = conditions
                .into_iter()
                .filter(|c| known.insert((tree.text(target), *c)));
            found.extend(new.map(|condition| (target, condition)));
        }
        found
    }

    /// Hand the parts on to the names that are given them, until nothing changes.
    fn follow(&mut self, function: NodeId) {
        let tree = self.tree;
        let mut moves: Vec<(NodeId, NodeId)> = tree
            .subtree(function)
            .filter(|n| *n != function)
            .flat_map(|node| self.moves(node))
            .collect();
        moves.extend(self.changes(function));
        for _ in 0..MAX_FOLLOW {
            let mut changed = false;
            for (to, from) in &moves {
                if self.left.get() == 0 {
                    break;
                }
                let parts = self.parts(*from);
                changed |= self.bind(*to, &parts);
            }
            if !changed || self.lost || self.left.get() == 0 {
                return;
            }
        }
        self.lost = true;
    }

    /// Where `node` puts a value under a name: the name and the value.
    fn moves(&self, node: NodeId) -> Vec<(NodeId, NodeId)> {
        let tree = self.tree;
        let pair = |to, from| tree.child(node, to).zip(tree.child(node, from));
        match tree.kind(node) {
            "variable_declarator" | "named_expression" => {
                pair("name", "value").into_iter().collect()
            }
            "assignment"
            | "assignment_expression"
            | "augmented_assignment"
            | "augmented_assignment_expression"
            | "for_statement"
            | "for_in_statement"
            | "for_in_clause" => pair("left", "right").into_iter().collect(),
            // `d.tags.forEach((tag) => ...)`: the function gets parts of what it is called on.
            "arrow_function" | "function_expression" => {
                let call = tree.parent(tree.parent(node));
                let on = tree
                    .is(call, "call_expression")
                    .then(|| tree.child(call, "function"))
                    .flatten();
                let list = tree
                    .child(node, "parameters")
                    .or_else(|| tree.child(node, "parameter"));
                list.zip(on).into_iter().collect()
            }
            _ => Vec::new(),
        }
    }

    /// The parts of the request an expression names.
    fn parts(&self, node: NodeId) -> BTreeSet<Part<'s>> {
        let tree = self.tree;
        let mut found = BTreeSet::new();
        for name in tree.subtree_without(node, is_function) {
            if !self.look() {
                return found;
            }
            if !self.is_name(name) {
                continue;
            }
            for (index, field) in self.names.get(tree.text(name)).into_iter().flatten() {
                found.insert((*index, field.or_else(|| self.key_after(name))));
            }
        }
        found
    }

    /// Count one node. False when there are no more to look at.
    fn look(&self) -> bool {
        let left = self.left.get().saturating_sub(1);
        self.left.set(left);
        left > 0
    }

    fn is_name(&self, node: NodeId) -> bool {
        let tree = self.tree;
        match tree.kind(node) {
            "identifier" => {
                let is_key = tree.field(node) == "attribute"
                    || tree.field(node) == "name" && tree.is(tree.parent(node), "keyword_argument");
                !is_key
            }
            "shorthand_property_identifier" | "shorthand_property_identifier_pattern" => true,
            _ => false,
        }
    }

    /// `note` of `d.note` and of `d["note"]`.
    fn key_after(&self, name: NodeId) -> Option<&'s str> {
        let tree = self.tree;
        let up = tree.parent(name);
        let is_holder = matches!(tree.field(name), "object" | "value");
        let key = match tree.kind(up) {
            _ if !is_holder => return None,
            "member_expression" => tree.child(up, "property"),
            "attribute" => tree.child(up, "attribute"),
            "subscript_expression" => tree.child(up, "index"),
            "subscript" => tree.child(up, "subscript"),
            _ => None,
        }?;
        matches!(
            tree.kind(key),
            "property_identifier" | "identifier" | "string"
        )
        .then(|| (tree.kind(key), plain_key(tree.text(key))))
        // `d[key]` with a name in it is any field.
        .filter(|(kind, _)| *kind != "identifier" || tree.is(up, "attribute"))
        .map(|(_, key)| key)
    }

    /// Every name in `pattern` stands for `parts` too. Whether that is new.
    fn bind(&mut self, pattern: NodeId, parts: &BTreeSet<Part<'s>>) -> bool {
        if parts.is_empty() {
            return false;
        }
        let tree = self.tree;
        let mut changed = false;
        for name in tree.subtree(pattern) {
            // The type and the default of a parameter are no names it binds.
            if !self.is_name(name) || self.is_beside(pattern, name) {
                continue;
            }
            let taken = self.key_taken(pattern, name);
            let known = self.names.entry(tree.text(name)).or_default();
            for (index, field) in parts {
                changed |= known.insert((*index, field.or(taken)));
            }
            self.lost |= known.len() > MAX_PARTS;
        }
        changed
    }

    fn is_beside(&self, pattern: NodeId, name: NodeId) -> bool {
        let tree = self.tree;
        let mut at = name;
        while at != pattern && self.look() {
            let is_pattern = matches!(
                tree.kind(tree.parent(at)),
                "typed_parameter"
                    | "default_parameter"
                    | "typed_default_parameter"
                    | "required_parameter"
                    | "optional_parameter"
                    | "assignment_pattern"
                    | "object_assignment_pattern"
            );
            if is_pattern && matches!(tree.field(at), "type" | "value" | "right") {
                return true;
            }
            at = tree.parent(at);
        }
        false
    }

    /// The field `{ note: text }` takes for `text`: the outermost key around it.
    fn key_taken(&self, pattern: NodeId, name: NodeId) -> Option<&'s str> {
        let tree = self.tree;
        let mut key = tree
            .is(name, "shorthand_property_identifier_pattern")
            .then(|| tree.text(name));
        let mut at = name;
        while at != pattern && self.look() {
            at = tree.parent(at);
            if tree.is(at, "pair_pattern") {
                key = tree.child(at, "key").map(|k| plain_key(tree.text(k)));
            }
        }
        key
    }
}
