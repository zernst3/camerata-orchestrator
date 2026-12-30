//! What the code does when a class refuses the arguments: whether that ends the call of the tool,
//! or the code goes on with them another way.

use super::flow::Flow;
use super::missing::leaves;
use super::roles::Role;
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::At;
use crate::extract::python_program::is_function;

/// Functions followed out of the one with the check.
const MAX_CALLERS: usize = 3;

pub(super) struct Refused<'f, 'a, 'p, 's> {
    pub(super) flow: &'f Flow<'a, 'p, 's>,
    /// The tool in question. Code for another one does not go on with this one.
    pub(super) tool: &'f str,
}

impl<'s> Refused<'_, '_, '_, 's> {
    /// Whether the code goes on with the arguments once `Click(**args)` at `at` has raised.
    pub(super) fn goes_on(&self, at: At) -> bool {
        self.error_goes_on(at, MAX_CALLERS)
    }

    fn error_goes_on(&self, at: At, left: usize) -> bool {
        let Some(tree) = self.flow.program.tree(at.file) else {
            return true;
        };
        let here = |node| At { node, ..at };
        let mut node = at.node;
        loop {
            let up = tree.parent(node);
            if up == node {
                return false;
            }
            match tree.kind(up) {
                "try_statement" if tree.field(node) == "body" => {
                    let clauses = tree.children(up).filter(|n| tree.is(*n, "except_clause"));
                    let mut clauses = clauses.peekable();
                    if clauses.peek().is_some() {
                        let mut ways = clauses.filter_map(|clause| tree.children(clause).last());
                        return ways.any(|then| self.way_goes_on(tree, here(up), Some(then), left));
                    }
                }
                // `with suppress(ValidationError):`.
                "with_statement" => {
                    let head = tree.children(up).next().map_or("", |head| tree.text(head));
                    if head.contains("suppress(") {
                        return true;
                    }
                }
                kind if is_function(kind) => {
                    let callers = self.flow.roles.callers(here(up)).iter();
                    let mut callers = callers.filter(|call| self.is_for_it(**call));
                    return callers.any(|call| {
                        let left = left.checked_sub(1);
                        left.is_none_or(|left| self.error_goes_on(*call, left))
                    });
                }
                _ => {}
            }
            node = up;
        }
    }

    /// Whether the code after a call that is a line of its own uses the arguments.
    fn goes_on_after(&self, call: At, left: usize) -> bool {
        let Some(tree) = self.flow.program.tree(call.file) else {
            return false;
        };
        let mut line = tree.parent(call.node);
        if tree.is(line, "await") {
            line = tree.parent(line);
        }
        let is_line = tree.is(line, "expression_statement");
        let left = left
            .checked_sub(1)
            .filter(|_| is_line && self.is_for_it(call));
        let line = At { node: line, ..call };
        left.is_some_and(|left| self.way_goes_on(tree, line, None, left))
    }

    fn is_for_it(&self, at: At) -> bool {
        self.flow.names(at).has(self.tool)
    }

    /// Whether the way at `then`, taken by the statement at `at`, or what comes after that uses the
    /// arguments. A function that only looks, and gives nothing back, leaves that to its callers.
    fn way_goes_on(&self, tree: &Syntax<'s>, at: At, then: Option<NodeId>, left: usize) -> bool {
        let here = |node| At { node, ..at };
        if then.is_some_and(|then| self.uses_arguments(tree, here(then))) {
            return true;
        }
        let gives_nothing = then.is_some_and(|then| {
            let last = tree.children(then).last().unwrap_or(then);
            tree.is(last, "return_statement") && tree.children(last).next().is_none()
        });
        if !gives_nothing && then.is_some_and(|then| leaves(tree, then)) {
            return false;
        }
        let mut node = at.node;
        loop {
            let up = tree.parent(node);
            if up == node {
                return false;
            }
            if is_function(tree.kind(up)) {
                let mut callers = self.flow.roles.callers(here(up)).iter();
                return callers.any(|call| self.goes_on_after(*call, left));
            }
            if gives_nothing {
                node = up;
                continue;
            }
            if matches!(tree.kind(up), "block" | "module") {
                let mut after = tree.children(up).skip_while(|n| *n != node).skip(1);
                if after.any(|n| self.uses_arguments(tree, here(n))) {
                    return true;
                }
            }
            node = up;
        }
    }

    /// Whether the code at `at` does something with the arguments of this tool, beside telling
    /// people about them.
    fn uses_arguments(&self, tree: &Syntax<'s>, at: At) -> bool {
        tree.subtree(at.node).any(|node| {
            let one = At { node, ..at };
            let is_part = matches!(
                self.flow.roles.of(one),
                Some(Role::Raw | Role::Args(_) | Role::Checked(..) | Role::Field(..))
            );
            is_part && self.is_for_it(one) && !is_only_said(tree, node, at.node)
        })
    }
}

/// Whether what stands at `node` only goes into a text, a log or an error.
fn is_only_said(tree: &Syntax<'_>, node: NodeId, within: NodeId) -> bool {
    let mut node = node;
    while node != within {
        node = tree.parent(node);
        match tree.kind(node) {
            "interpolation" | "raise_statement" => return true,
            "call" => {
                let callee = tree.child(node, "function").map_or("", |f| tree.text(f));
                let (on, last) = callee.rsplit_once('.').unwrap_or(("", callee));
                let is_log = !on.is_empty()
                    && matches!(
                        last,
                        "info" | "debug" | "warning" | "error" | "exception" | "critical" | "log"
                    );
                if is_log || matches!(callee, "print" | "str" | "repr" | "json.dumps") {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}
