//! What the code reads inside the value of a field: `args.rows.map((row) => row.name)`.

use super::fits::dressed;
use super::needs::need;
use super::objects::constant;
use super::roles::parameter_name;
use crate::client_server::syntax::module::{Binding, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Program};
use crate::tool_ends::form::Need;

/// Names and calls between the field and what is read inside it.
const MAX_STEPS: usize = 6;

/// Methods of a list that give each item to a function first.
const GO_THROUGH: &[&str] = &[
    "forEach",
    "map",
    "filter",
    "some",
    "every",
    "find",
    "findIndex",
    "flatMap",
];
/// Those of them, and others, that give back a list of the same items.
const SAME_ITEMS: &[&str] = &[
    "filter",
    "slice",
    "sort",
    "toSorted",
    "reverse",
    "toReversed",
];

/// One name that is read inside the value.
pub(super) struct Inner {
    pub(super) name: String,
    pub(super) of_items: bool,
    pub(super) need: Need,
    pub(super) at: At,
}

/// What is read inside the value that stands at `at`.
pub(super) fn read_inside<'s>(program: &Program<'s>, module: &Module<'s>, at: At) -> Vec<Inner> {
    let mut look = Look {
        program,
        module,
        at,
        found: Vec::new(),
    };
    match module.tree.kind(at.node) {
        // `{ rows: { name } }`.
        "object_pattern" => look.target(at.node, false, MAX_STEPS),
        _ => look.value(at.node, false, MAX_STEPS),
    }
    let mut found = look.found;
    // Code that writes a name there gives it itself.
    let tree = &module.tree;
    let is_set = |name: &str| {
        tree.subtree(tree.root()).any(|node| {
            tree.is(node, "assignment_expression")
                && tree
                    .child(node, "left")
                    .and_then(|left| tree.child(left, "property"))
                    .is_some_and(|p| tree.text(p) == name)
        })
    };
    if !found.is_empty() {
        found.retain(|one| !is_set(&one.name));
    }
    found
}

struct Look<'a, 'p, 's> {
    program: &'a Program<'s>,
    module: &'p Module<'s>,
    at: At,
    found: Vec<Inner>,
}

impl Look<'_, '_, '_> {
    fn here(&self, node: NodeId) -> At {
        At { node, ..self.at }
    }

    fn read(&mut self, name: &str, of_items: bool, need: Option<Need>, node: NodeId) {
        if let Some(need) = need {
            self.found.push(Inner {
                name: name.to_string(),
                of_items,
                need,
                at: self.here(node),
            });
        }
    }

    /// The value at `node`, or one item of it.
    fn value(&mut self, node: NodeId, is_item: bool, left: usize) {
        let Some(left) = left.checked_sub(1) else {
            return;
        };
        let tree = &self.module.tree;
        let node = dressed(self.module, node);
        let up = tree.parent(node);
        let field = tree.field(node);
        match tree.kind(up) {
            "member_expression" if field == "object" => {
                let name = tree.child(up, "property").map_or("", |p| tree.text(p));
                if tree.field(up) == "function" {
                    if !is_item {
                        self.method(tree.parent(up), name, left);
                    }
                } else if name != "length" {
                    self.read(name, is_item, need(self.program, self.here(up), name), up);
                }
            }
            "subscript_expression" if field == "object" => {
                let Some(index) = tree.child(up, "index") else {
                    return;
                };
                match constant(self.program, self.here(index)) {
                    Some(name) if name.parse::<usize>().is_err() => {
                        self.read(&name, is_item, need(self.program, self.here(up), &name), up);
                    }
                    _ if tree.is(index, "number") && !is_item => self.value(up, true, left),
                    _ => {}
                }
            }
            "variable_declarator" if field == "value" => {
                if let Some(name) = tree.child(up, "name") {
                    // The name of the field's own value has a role of its own.
                    if is_item || !tree.is(name, "identifier") {
                        self.target(name, is_item, left);
                    }
                }
            }
            "for_in_statement" if field == "right" && !is_item => {
                let is_of = tree.child(up, "operator").map(|o| tree.text(o)) == Some("of");
                if let Some(name) = tree.child(up, "left").filter(|_| is_of) {
                    self.target(name, true, left);
                }
            }
            _ => {}
        }
    }

    fn method(&mut self, call: NodeId, name: &str, left: usize) {
        let given = self.module.arguments(call);
        if GO_THROUGH.contains(&name) {
            let function = given.first().map(|node| self.module.bare(*node));
            let item = function.and_then(|function| parameter_name(self.module, function, 0));
            if let Some((_, item)) = item {
                self.target(item, true, left);
            }
        }
        match name {
            _ if SAME_ITEMS.contains(&name) => self.value(call, false, left),
            "find" | "at" => self.value(call, true, left),
            _ => {}
        }
    }

    /// The name or the pattern that gets the value, or one item of it.
    fn target(&mut self, name: NodeId, is_item: bool, left: usize) {
        let tree = &self.module.tree;
        if tree.is(name, "identifier") {
            for place in self.places(name) {
                self.value(place, is_item, left);
            }
            return;
        }
        if !tree.is(name, "object_pattern") {
            return;
        }
        let parts: Vec<NodeId> = tree.children(name).collect();
        for part in parts {
            let (key, bound) = match tree.kind(part) {
                "shorthand_property_identifier_pattern" => (part, Some(part)),
                "pair_pattern" => {
                    let Some(key) = tree.child(part, "key") else {
                        continue;
                    };
                    (key, tree.child(part, "value"))
                }
                // It has a value for when there is none.
                "object_assignment_pattern" => {
                    if let Some(key) = tree.child(part, "left") {
                        self.read(tree.text(key), is_item, Some(Need::Copes), key);
                    }
                    continue;
                }
                _ => continue,
            };
            let key = plain_key(tree.text(key));
            let need = match bound.map(|bound| (bound, tree.kind(bound))) {
                Some((bound, "identifier" | "shorthand_property_identifier_pattern")) => {
                    self.need_of_name(bound, key)
                }
                Some((_, "assignment_pattern")) => Need::Copes,
                _ => Need::Needed,
            };
            self.read(key, is_item, Some(need), part);
        }
    }

    fn places(&self, name: NodeId) -> Vec<NodeId> {
        let tree = &self.module.tree;
        let key = self.module.key_of(tree.text(name), name).or_else(|| {
            // The name of a parameter stands outside the scope its function opens.
            let mut around = name;
            while !matches!(tree.kind(around), "arrow_function" | "function_expression") {
                let up = tree.parent(around);
                if up == around {
                    return None;
                }
                around = up;
            }
            Some((around, tree.text(name)))
        });
        let Some(key) = key else {
            return Vec::new();
        };
        if let Some(Binding::Declared(_)) = self.module.binding_at(key) {
            return Vec::new();
        }
        let all = self.module.places_of(key).iter().copied();
        all.filter(|node| *node != name).collect()
    }

    /// Code that asks for it once can do without it.
    fn need_of_name(&self, name: NodeId, key: &str) -> Need {
        let places = self.places(name);
        let needs = places
            .iter()
            .filter_map(|node| need(self.program, self.here(*node), key));
        let all = needs.reduce(|one, other| match (one, other) {
            (Need::Copes, _) | (_, Need::Copes) => Need::Copes,
            (one, other) => one.max(other),
        });
        all.unwrap_or(Need::Copes)
    }
}
