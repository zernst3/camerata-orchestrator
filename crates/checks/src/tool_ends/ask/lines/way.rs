//! A call that may change the names of the fields between the model and the code of a tool, where
//! an answer says that nothing does.

use super::converted::{callee, calls, function_around, name_of, PARSERS};
use super::joins::parameter;
use super::{is_function, key_of, last, Files};
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::tool_ends::ask::answer::{Field, Line};

/// How far the arguments are followed back through names and functions.
const MAX_HOPS: usize = 4;

/// What the arguments of a tool call are called by the services.
const ARGUMENTS: &[&str] = &["input", "arguments", "args"];

impl<'s> Files<'s> {
    /// A call that gets all arguments the model gave, and whose result goes to the code of the
    /// tool: what it calls, and its line.
    pub(in crate::tool_ends::ask) fn may_change(
        &self,
        called: &Line,
        reads: &[Field],
    ) -> Option<(&'s str, Line)> {
        let on_the_way = self.on_the_way(called, reads);
        let mut found = Vec::new();
        for (file, tree) in &self.trees {
            for call in calls(tree) {
                let at = Line {
                    file: (*file).to_string(),
                    line: tree.line(call),
                };
                if self.gets_arguments(tree, call, reads, file)
                    && self.goes_on(tree, call, &at, called, reads, &on_the_way)
                {
                    found.extend(callee(tree, call).map(|callee| (callee, at)));
                }
            }
        }
        found
            .into_iter()
            .min_by(|(_, one), (_, other)| (&one.file, one.line).cmp(&(&other.file, other.line)))
    }

    fn gets_arguments(&self, tree: &Syntax<'_>, call: NodeId, reads: &[Field], file: &str) -> bool {
        let given = tree.child(call, "arguments");
        given.is_some_and(|given| {
            let mut all = tree.children(given);
            all.any(|node| self.is_arguments(tree, node, reads, file, MAX_HOPS))
        })
    }

    /// Whether an expression is all that the model gave, and not one field of it.
    fn is_arguments(
        &self,
        tree: &Syntax<'_>,
        node: NodeId,
        reads: &[Field],
        file: &str,
        hops: usize,
    ) -> bool {
        let is_it = |node| self.is_arguments(tree, node, reads, file, hops);
        match tree.kind(node) {
            // `input as Input`, `await input`, `...input`, `**input`, `input or "{}"`.
            "as_expression"
            | "satisfies_expression"
            | "non_null_expression"
            | "parenthesized_expression"
            | "await_expression"
            | "await"
            | "spread_element"
            | "dictionary_splat"
            | "binary_expression"
            | "boolean_operator" => tree.children(node).next().is_some_and(is_it),
            "object" => tree
                .children(node)
                .any(|n| tree.is(n, "spread_element") && is_it(n)),
            "member_expression" | "attribute" | "subscript" | "subscript_expression" => {
                key_of(tree, node).is_some_and(|key| ARGUMENTS.contains(&key))
            }
            // `JSON.parse(input)`.
            "call" | "call_expression" => {
                callee(tree, node).is_some_and(|c| PARSERS.contains(&c))
                    && self.gets_arguments(tree, node, reads, file)
            }
            "identifier" if hops > 0 => self.holds_arguments(tree, node, reads, file, hops - 1),
            _ => false,
        }
    }

    /// Whether the name at `node` holds the arguments: written before, or got by its function.
    fn holds_arguments(
        &self,
        tree: &Syntax<'_>,
        node: NodeId,
        reads: &[Field],
        file: &str,
        hops: usize,
    ) -> bool {
        let name = tree.text(node);
        let mut inner = node;
        loop {
            let around = function_around(tree, inner);
            let place = around.and_then(|function| parameter(tree, function, name));
            if let Some((function, place)) = around.zip(place) {
                return self.is_given_arguments(tree, function, place, reads, file, hops);
            }
            let scope = around.unwrap_or(tree.root());
            let mut written = tree.subtree(scope).filter_map(|n| {
                let (left, right) = match tree.kind(n) {
                    "variable_declarator" => ("name", "value"),
                    "assignment" | "assignment_expression" => ("left", "right"),
                    _ => return None,
                };
                let is_before = tree.line(n) <= tree.line(node);
                Some((tree.child(n, left)?, tree.child(n, right)?)).filter(|_| is_before)
            });
            let is_it = written.any(|(left, right)| match tree.kind(left) {
                "identifier" => {
                    let is_same = tree.text(left) == name;
                    is_same && self.is_arguments(tree, right, reads, file, hops)
                }
                // `const { name, input: args } = block`.
                "object_pattern" => tree.children(left).any(|n| {
                    let held = tree.child(n, "value").unwrap_or(n);
                    let key = tree.child(n, "key").unwrap_or(n);
                    tree.text(held) == name && ARGUMENTS.contains(&tree.text(key))
                }),
                _ => false,
            });
            if is_it {
                return true;
            }
            match around {
                Some(function) => inner = function,
                None => return false,
            }
        }
    }

    /// Whether a function gets the arguments as its parameter at `place`. The code of a tool gets
    /// them first, however it is called.
    fn is_given_arguments(
        &self,
        tree: &Syntax<'_>,
        function: NodeId,
        place: usize,
        reads: &[Field],
        file: &str,
        hops: usize,
    ) -> bool {
        let is_method = parameter(tree, function, "self") == Some(0);
        let place = place.saturating_sub(usize::from(is_method));
        let lines = tree.line(function)..=tree.end_line(function);
        let holds_read = |r: &Field| r.at.file == file && lines.contains(&r.at.line);
        let Some(name) = name_of(tree, function) else {
            return place == 0 && is_function(tree, function) && reads.iter().any(holds_read);
        };
        let mut is_called = false;
        for (file, tree) in &self.trees {
            for call in calls(tree) {
                if callee(tree, call).map(last) != Some(name) {
                    continue;
                }
                is_called = true;
                let given = tree.child(call, "arguments");
                let given = given.and_then(|given| tree.children(given).nth(place));
                if given.is_some_and(|n| self.is_arguments(tree, n, reads, file, hops)) {
                    return true;
                }
            }
        }
        !is_called && place == 0 && reads.iter().any(holds_read)
    }
}
