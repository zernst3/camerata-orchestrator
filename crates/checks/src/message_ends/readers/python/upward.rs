//! What stands around a node of Python. The library finds the parent of a node by going down from
//! the root each time, so in a long expression each step would take as long as the whole. This
//! is worked out once for the file, on the way down.

use std::collections::{HashMap, HashSet};

use tree_sitter::Node;

pub(super) const COMPREHENSIONS: &[&str] = &[
    "list_comprehension",
    "set_comprehension",
    "dictionary_comprehension",
    "generator_expression",
];

#[derive(Default)]
pub(super) struct Upward<'t> {
    /// By the number of a node, which no other one of its tree has.
    up: HashMap<usize, Node<'t>>,
    scopes: HashMap<usize, Node<'t>>,
    in_imports: HashSet<usize>,
}

impl<'t> Upward<'t> {
    pub(super) fn of(root: Node<'t>) -> Self {
        let mut found = Upward::default();
        let mut open = vec![root];
        while let Some(node) = open.pop() {
            let scope = found.scopes.get(&node.id()).copied();
            let is_import = matches!(node.kind(), "import_statement" | "import_from_statement")
                || found.in_imports.contains(&node.id());
            // What stands in the head of a function or a class, like a default, belongs to the
            // part around that.
            let is_of_body = |child| match node.kind() {
                "function_definition" | "class_definition" | "lambda" => {
                    node.child_by_field_name("body") == Some(child)
                }
                kind => COMPREHENSIONS.contains(&kind),
            };
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                found.up.insert(child.id(), node);
                let scope = if is_of_body(child) { Some(node) } else { scope };
                found.scopes.extend(scope.map(|scope| (child.id(), scope)));
                if is_import {
                    found.in_imports.insert(child.id());
                }
                open.push(child);
            }
        }
        found
    }

    pub(super) fn up(&self, node: Node<'t>) -> Option<Node<'t>> {
        crate::ends_stop::look();
        #[cfg(test)]
        crate::ends_shared::steps::add(1);
        self.up.get(&node.id()).copied()
    }

    /// The innermost part around a node that has names of its own.
    pub(super) fn scope(&self, node: Node<'t>) -> Option<Node<'t>> {
        self.scopes.get(&node.id()).copied()
    }

    pub(super) fn is_in_import(&self, node: Node<'t>) -> bool {
        self.in_imports.contains(&node.id())
    }

    /// The innermost node around `node`, or itself, that has one of these kinds.
    pub(super) fn above(&self, node: Node<'t>, kinds: &[&str]) -> Option<Node<'t>> {
        let mut at = Some(node);
        while let Some(node) = at {
            if kinds.contains(&node.kind()) {
                return Some(node);
            }
            at = self.up(node);
        }
        None
    }
}
