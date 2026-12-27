//! Whether a line changes the names of the fields between the model and the code of a tool.

use std::collections::BTreeSet;

use super::{has_name, is_function, last, words, Files};
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::tool_ends::ask::answer::{Conversion, Field, Line};

/// Calls that only read text and leave the names as they are.
pub(super) const PARSERS: &[&str] = &["JSON.parse", "json.loads", "JSON.stringify", "json.dumps"];

impl Files<'_> {
    /// Whether the line of a conversion calls something whose result goes to the code of the
    /// tool. `described` are the lines of the descriptions, which rename nothing.
    pub(in crate::tool_ends::ask) fn converts(
        &self,
        conversion: &Conversion,
        called: &Line,
        reads: &[Field],
        is_described: impl Fn(&str, u32) -> bool,
    ) -> Result<(), String> {
        let Conversion { from, to, at } = conversion;
        if words(from) != words(to) && !self.names_both(from, to, is_described) {
            return Err(format!("no line gives `{from}` the name `{to}`"));
        }
        let on_the_way = self.on_the_way(called, reads);
        let reaches = self.trees.get(at.file.as_str()).is_some_and(|tree| {
            let goes_on = |call| self.goes_on(tree, call, at, called, reads, &on_the_way);
            calls_on(tree, at.line).any(goes_on)
        });
        match reaches {
            true => Ok(()),
            false => Err(format!(
                "nothing shows that {}:{} converts what the code gets",
                at.file, at.line
            )),
        }
    }

    /// Whether a name is that of a function: written as `const x = (..) => ..` or
    /// `exports.x = ..`, or imported. No tool is looked up under it while the app runs.
    fn is_plain(&self, name: &str) -> bool {
        self.trees.values().any(|tree| {
            tree.subtree(tree.root()).any(|node| match tree.kind(node) {
                "variable_declarator" => {
                    let value = tree.child(node, "value");
                    let held = tree.child(node, "name");
                    value.is_some_and(|value| match is_function(tree, value) {
                        true => held.is_some_and(|n| tree.text(n) == name),
                        // `const { x } = require(..)`.
                        false => {
                            tree.text(value).starts_with("require(")
                                && held.is_some_and(|n| has_name(tree.text(n), name))
                        }
                    })
                }
                "import_specifier" => {
                    let held = tree
                        .child(node, "alias")
                        .or_else(|| tree.child(node, "name"));
                    held.is_some_and(|n| tree.text(n) == name)
                }
                "import_from_statement" => tree
                    .children(node)
                    .skip(1)
                    .any(|n| tree.text(tree.child(n, "alias").unwrap_or(n)) == name),
                "assignment_expression" => {
                    let left = tree.child(node, "left").map(|left| tree.text(left));
                    let value = tree.child(node, "right");
                    left.is_some_and(|left| left.contains('.') && last(left) == name)
                        && value.is_some_and(|value| is_function(tree, value))
                }
                _ => false,
            })
        })
    }

    /// Whether some line gives a field a name of other words.
    fn names_both(&self, from: &str, to: &str, is_described: impl Fn(&str, u32) -> bool) -> bool {
        self.sources.iter().any(|(file, source)| {
            source.lines().zip(1..).any(|(text, line)| {
                has_name(text, from) && has_name(text, to) && !is_described(file, line)
            })
        })
    }

    /// The functions a call has to go through to get to the code of the tool, that code included.
    pub(super) fn on_the_way(&self, called: &Line, reads: &[Field]) -> BTreeSet<&str> {
        let mut found = BTreeSet::new();
        for at in reads.iter().map(|field| &field.at).chain([called]) {
            if let Some(tree) = self.trees.get(at.file.as_str()) {
                let all = tree.subtree(tree.root()).filter(|n| holds(tree, *n, at));
                found.extend(all.filter_map(|n| name_of(tree, n)));
            }
        }
        loop {
            let mut more = BTreeSet::new();
            for tree in self.trees.values() {
                for call in tree.subtree(tree.root()).filter(|n| is_call(tree, *n)) {
                    let is_on = callee(tree, call).is_some_and(|c| found.contains(last(c)));
                    let name = is_on.then(|| function_around(tree, call)).flatten();
                    more.extend(name.and_then(|n| name_of(tree, n)));
                }
            }
            let before = found.len();
            found.extend(more);
            if found.len() == before {
                return found;
            }
        }
    }

    /// Whether what `call` gives goes to the code of the tool, straight or under a name.
    pub(super) fn goes_on(
        &self,
        tree: &Syntax<'_>,
        call: NodeId,
        at: &Line,
        called: &Line,
        reads: &[Field],
        on_the_way: &BTreeSet<&str>,
    ) -> bool {
        if callee(tree, call).is_none_or(|c| PARSERS.contains(&c)) {
            return false;
        }
        let runs = |node: NodeId| {
            let text = callee(tree, node).unwrap_or_default();
            let is_the_called = called.file == at.file
                && self.calls(called).iter().any(|call| {
                    let is_looked_up = call.is_looked_up && !self.is_plain(text);
                    call.callee == text && (is_looked_up || on_the_way.contains(last(text)))
                });
            on_the_way.contains(last(text)) || is_the_called
        };
        // What the tool gave back is converted, not what it got.
        let mut inside = tree.subtree(call).filter(|n| is_call(tree, *n));
        if inside.any(runs) {
            return false;
        }
        let around = |node: NodeId| {
            let up =
                std::iter::successors(Some(node), |n| Some(tree.parent(*n)).filter(|up| up != n));
            up.skip(1)
                .take_while(|n| !is_function(tree, *n) && !is_named_function(tree, *n))
        };
        let is_given = |node: NodeId| around(node).any(|n| is_call(tree, n) && runs(n));
        if is_given(call) {
            return true;
        }
        let reads_here = |line: u32| {
            let mut all = reads.iter().map(|field| &field.at);
            all.any(|r| r.file == at.file && r.line == line)
        };
        let Some(result) = result_of(tree, call) else {
            return false;
        };
        // `const { orderId } = camelize(input)`.
        if !tree.is(result, "identifier") {
            return reads_here(at.line);
        }
        let name = tree.text(result);
        let scope = function_around(tree, call).unwrap_or(tree.root());
        let mut uses = tree.subtree(scope).filter(|n| {
            tree.is(*n, "identifier") && tree.text(*n) == name && tree.line(*n) >= at.line
        });
        uses.any(|n| n != result && (is_given(n) || reads_here(tree.line(n))))
    }
}

/// What holds the result of a call: the name of a variable, or a pattern of names. Code that
/// changes an object key by key (`for (.. of Object.keys(args)) args[..] = ..`) changes `args`.
fn result_of(tree: &Syntax<'_>, call: NodeId) -> Option<NodeId> {
    let mut inner = call;
    loop {
        let up = tree.parent(inner);
        if up == inner || is_function(tree, up) {
            return None;
        }
        match tree.kind(up) {
            "variable_declarator" => return tree.child(up, "name"),
            "assignment" | "assignment_expression" if tree.field(inner) == "right" => {
                return tree.child(up, "left");
            }
            "for_in_statement" | "for_statement" => {
                let body = tree.child(up, "body")?;
                let mut written = tree
                    .subtree(body)
                    .filter(|n| matches!(tree.kind(*n), "assignment" | "assignment_expression"));
                return written.find_map(|n| {
                    let left = tree.child(n, "left")?;
                    let is_key = matches!(tree.kind(left), "subscript" | "subscript_expression");
                    let object = tree.children(left).next()?;
                    (is_key && tree.is(object, "identifier")).then_some(object)
                });
            }
            // Given to another call: what that one gives is not this.
            "arguments" | "argument_list" | "statement_block" | "block" => return None,
            _ => {}
        }
        inner = up;
    }
}

fn is_call(tree: &Syntax<'_>, node: NodeId) -> bool {
    matches!(
        tree.kind(node),
        "call" | "call_expression" | "new_expression"
    )
}

pub(super) fn calls<'a>(tree: &'a Syntax<'_>) -> impl Iterator<Item = NodeId> + 'a {
    let all = tree.subtree(tree.root());
    all.filter(move |n| is_call(tree, *n))
}

fn calls_on<'a>(tree: &'a Syntax<'_>, line: u32) -> impl Iterator<Item = NodeId> + 'a {
    calls(tree).filter(move |n| tree.line(*n) == line)
}

pub(super) fn callee<'s>(tree: &Syntax<'s>, call: NodeId) -> Option<&'s str> {
    let callee = tree
        .child(call, "function")
        .or_else(|| tree.child(call, "constructor"))?;
    Some(tree.text(callee))
}

fn is_named_function(tree: &Syntax<'_>, node: NodeId) -> bool {
    matches!(
        tree.kind(node),
        "function_declaration" | "function_definition"
    )
}

fn holds(tree: &Syntax<'_>, node: NodeId, at: &Line) -> bool {
    (is_function(tree, node) || is_named_function(tree, node))
        && (tree.line(node)..=tree.end_line(node)).contains(&at.line)
}

pub(super) fn function_around(tree: &Syntax<'_>, node: NodeId) -> Option<NodeId> {
    let mut inner = node;
    loop {
        let up = tree.parent(inner);
        if up == inner {
            return None;
        }
        if is_function(tree, up) || is_named_function(tree, up) {
            return Some(up);
        }
        inner = up;
    }
}

/// The name a function is called by.
pub(super) fn name_of<'s>(tree: &Syntax<'s>, function: NodeId) -> Option<&'s str> {
    let up = tree.parent(function);
    let name = tree.child(function, "name").or_else(|| {
        let is_value = tree.field(function) == "value";
        let name = tree.child(up, "name").or_else(|| tree.child(up, "key"));
        name.filter(|_| is_value)
    })?;
    Some(tree.text(name))
}
