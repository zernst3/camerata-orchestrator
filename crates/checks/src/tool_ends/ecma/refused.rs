//! What the code does when its own check refuses the arguments: whether that ends the call of the
//! tool, or the code goes on with them another way.

use super::flow::Flow;
use super::missing::leaves;
use super::needs::is_log;
use super::roles::Role;
use super::uses::quiet::is_thrown;
use crate::client_server::syntax::module::{is_function, Module, Scoped};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::At;

/// Functions followed out of the one with the check.
const MAX_CALLERS: usize = 3;

pub(super) struct Refused<'f, 'a, 'p, 's> {
    pub(super) flow: &'f Flow<'a, 'p, 's>,
    /// The tool in question. Code for another one does not go on with this one.
    pub(super) tool: &'f str,
}

impl<'s> Refused<'_, '_, '_, 's> {
    /// Whether the code goes on with the arguments once `schema.parse(args)` or
    /// `schema.safeParse(args)` has refused them, or does not show that it ends.
    pub(super) fn goes_on(&self, schema: At) -> bool {
        let Some(module) = self.flow.program.module(schema.file) else {
            return true;
        };
        let tree = &module.tree;
        let member = tree.parent(schema.node);
        let call = At {
            node: tree.parent(member),
            ..schema
        };
        let method = tree.child(member, "property").map_or("", |m| tree.text(m));
        if method.starts_with("safe") {
            self.result_goes_on(module, call, MAX_CALLERS)
        } else {
            self.error_goes_on(module, call, MAX_CALLERS)
        }
    }

    /// The code at `at` throws: whether somebody catches that and goes on.
    fn error_goes_on(&self, module: &Module<'s>, at: At, left: usize) -> bool {
        let tree = &module.tree;
        let here = |node| At { node, ..at };
        let mut node = at.node;
        loop {
            let up = tree.parent(node);
            if up == node {
                return false;
            }
            match tree.kind(up) {
                "try_statement" if tree.field(node) == "body" => {
                    if let Some(handler) = tree.child(up, "handler") {
                        let then = tree.child(handler, "body");
                        return self.way_goes_on(module, here(up), then, left);
                    }
                }
                // `run(args).catch(() => other(args))`.
                "member_expression" => {
                    let is_catch =
                        tree.child(up, "property").map(|p| tree.text(p)) == Some("catch");
                    let call = tree.parent(up);
                    if is_catch && tree.is(call, "call_expression") {
                        let mut then = module.arguments(call).into_iter();
                        return then.any(|then| self.uses_arguments(module, here(then)));
                    }
                }
                kind if is_function(kind) => {
                    let callers = self.flow.roles.callers_of(here(up)).iter();
                    let mut callers = callers.filter(|call| self.is_for_it(**call));
                    let is_handed_over = tree.is(tree.parent(up), "arguments");
                    let is_caught = callers.any(|call| self.from(*call, left, Self::error_goes_on));
                    if is_caught || !is_handed_over {
                        return is_caught;
                    }
                }
                _ => {}
            }
            node = up;
        }
    }

    /// The value at `at` says whether the check went well: whether the code goes on when it did
    /// not.
    fn result_goes_on(&self, module: &Module<'s>, at: At, left: usize) -> bool {
        let tree = &module.tree;
        let here = |node| At { node, ..at };
        let mut node = at.node;
        loop {
            let up = tree.parent(node);
            match tree.kind(up) {
                "parenthesized_expression"
                | "await_expression"
                | "as_expression"
                | "non_null_expression" => node = up,
                "member_expression" => {
                    return self.way_after(module, here(up), left) != Some(false)
                }
                "variable_declarator" => {
                    let Some(name) = tree.child(up, "name") else {
                        return true;
                    };
                    let asked = self.questions(module, name);
                    let mut ways = asked
                        .into_iter()
                        .map(|node| self.way_after(module, here(node), left));
                    // One place where it ends is enough.
                    return !ways.any(|way| way == Some(false));
                }
                "return_statement" | "arrow_function" => {
                    let Some(function) = module.function_of(node) else {
                        return true;
                    };
                    let callers = self.flow.roles.callers_of(here(function)).iter();
                    let mut callers = callers.filter(|call| self.is_for_it(**call)).peekable();
                    return callers.peek().is_none()
                        || callers.any(|call| self.from(*call, left, Self::result_goes_on));
                }
                _ => return true,
            }
        }
    }

    fn from(&self, call: At, left: usize, ask: fn(&Self, &Module<'s>, At, usize) -> bool) -> bool {
        let (Some(left), Some(module)) = (left.checked_sub(1), self.flow.program.module(call.file))
        else {
            return true;
        };
        ask(self, module, call, left)
    }

    /// Whether the code after a call that is a line of its own uses the arguments.
    fn goes_on_after(&self, call: At, left: usize) -> bool {
        let Some(module) = self.flow.program.module(call.file) else {
            return false;
        };
        let tree = &module.tree;
        let mut line = tree.parent(call.node);
        if tree.is(line, "await_expression") {
            line = tree.parent(line);
        }
        let is_line = tree.is(line, "expression_statement");
        let left = left
            .checked_sub(1)
            .filter(|_| is_line && self.is_for_it(call));
        let line = At { node: line, ..call };
        left.is_some_and(|left| self.way_goes_on(module, line, None, left))
    }

    fn is_for_it(&self, at: At) -> bool {
        self.flow.names(at).has(self.tool)
    }

    /// Where the code reads `result.success`, `result.error`, or the name it gave one of them.
    fn questions(&self, module: &Module<'s>, name: NodeId) -> Vec<NodeId> {
        let tree = &module.tree;
        let places = |node: NodeId| -> Vec<NodeId> {
            let key: Option<Scoped<'s>> = module.key_of(tree.text(node), node);
            let places = key.map_or(&[][..], |key| module.places_of(key)).iter();
            places.copied().filter(|place| *place != node).collect()
        };
        if tree.is(name, "identifier") {
            let members = places(name).into_iter().map(|place| tree.parent(place));
            return members
                .filter(|member| tree.is(*member, "member_expression"))
                .collect();
        }
        let parts = tree
            .children(name)
            .filter_map(|part| match tree.kind(part) {
                "shorthand_property_identifier_pattern" => Some(part),
                "pair_pattern" => tree.child(part, "value"),
                _ => None,
            });
        parts.flat_map(places).collect()
    }

    /// Whether the code goes on where the answer at `at` says that the check refused. `None`:
    /// nothing is decided there.
    fn way_after(&self, module: &Module<'s>, at: At, left: usize) -> Option<bool> {
        let tree = &module.tree;
        let here = |node| At { node, ..at };
        // What the condition is when the check refused.
        let mut truth = match self.asked(module, at.node)? {
            "success" => false,
            "error" => true,
            _ => return None,
        };
        let mut node = at.node;
        loop {
            let up = tree.parent(node);
            let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
            match tree.kind(up) {
                "parenthesized_expression" => {}
                "unary_expression" if operator == "!" => truth = !truth,
                "binary_expression" => match operator {
                    // The rest of the condition cannot turn it round.
                    "||" if truth => {}
                    "&&" if !truth => {}
                    "===" | "==" | "!==" | "!=" => {
                        let other = tree.child(up, "right").map_or("", |r| tree.text(r));
                        let is_no = matches!(other, "false" | "undefined" | "null");
                        if !is_no && other != "true" {
                            return None;
                        }
                        truth = truth != (is_no != operator.starts_with('!'));
                    }
                    _ => return None,
                },
                "if_statement" | "ternary_expression" if tree.field(node) == "condition" => {
                    let field = if truth { "consequence" } else { "alternative" };
                    let then = tree.child(up, field);
                    let is_answer = tree.is(up, "ternary_expression")
                        && tree.is(tree.parent(up), "return_statement");
                    if is_answer {
                        return then.map(|then| self.uses_arguments(module, here(then)));
                    }
                    return Some(self.way_goes_on(module, here(up), then, left));
                }
                _ => return None,
            }
            node = up;
        }
    }

    /// Which part of the result stands at `node`: `result.success`, or a name for it.
    fn asked(&self, module: &Module<'s>, node: NodeId) -> Option<&'s str> {
        let tree = &module.tree;
        if let Some(part) = tree.child(node, "property") {
            return Some(tree.text(part));
        }
        let name = tree.text(node);
        let known = ["success", "error"].into_iter().find(|part| *part == name);
        // `const { success: ok } = schema.safeParse(args)`.
        known.or_else(|| {
            let key = module.key_of(name, node)?;
            let declared = module
                .places_of(key)
                .iter()
                .map(|place| tree.parent(*place));
            let pair = declared
                .into_iter()
                .find(|up| tree.is(*up, "pair_pattern"))?;
            Some(tree.text(tree.child(pair, "key")?))
        })
    }

    /// Whether the way at `then`, taken by the statement at `at`, or what comes after that uses the
    /// arguments. A function that only looks, and gives nothing back, leaves that to its callers.
    fn way_goes_on(&self, module: &Module<'s>, at: At, then: Option<NodeId>, left: usize) -> bool {
        let tree = &module.tree;
        let here = |node| At { node, ..at };
        let then = then.map(|then| match tree.is(then, "else_clause") {
            true => tree.children(then).next().unwrap_or(then),
            false => then,
        });
        if then.is_some_and(|then| self.uses_arguments(module, here(then))) {
            return true;
        }
        let gives_nothing = then.is_some_and(|then| {
            let last = tree.children(then).last().unwrap_or(then);
            tree.is(last, "return_statement") && tree.children(last).next().is_none()
        });
        if !gives_nothing && then.is_some_and(|then| leaves(module, then)) {
            return false;
        }
        let mut node = at.node;
        loop {
            let up = tree.parent(node);
            if up == node {
                return false;
            }
            if is_function(tree.kind(up)) {
                let mut callers = self.flow.roles.callers_of(here(up)).iter();
                return callers.any(|call| self.goes_on_after(*call, left));
            }
            if gives_nothing {
                node = up;
                continue;
            }
            if matches!(tree.kind(up), "statement_block" | "program" | "switch_case") {
                let mut after = tree.children(up).skip_while(|n| *n != node).skip(1);
                if after.any(|n| self.uses_arguments(module, here(n))) {
                    return true;
                }
            }
            node = up;
        }
    }

    /// Whether the code at `at` does something with the arguments of this tool, beside telling
    /// people about them.
    fn uses_arguments(&self, module: &Module<'s>, at: At) -> bool {
        let tree = &module.tree;
        tree.subtree(at.node).any(|node| {
            let one = At { node, ..at };
            let is_part = matches!(
                self.flow.roles.of(one),
                Some(
                    Role::Raw | Role::Args(_) | Role::Checked(..) | Role::Sifted | Role::Field(..)
                )
            );
            is_part && self.is_for_it(one) && !self.is_only_said(module, node, at.node)
        })
    }

    /// Whether what stands at `node` only goes into a text, a log or an error.
    fn is_only_said(&self, module: &Module<'s>, node: NodeId, within: NodeId) -> bool {
        let tree = &module.tree;
        let mut node = node;
        while node != within {
            node = tree.parent(node);
            match tree.kind(node) {
                "template_string" | "throw_statement" => return true,
                "call_expression" | "new_expression" => {
                    let callee = tree
                        .child(node, "function")
                        .or_else(|| tree.child(node, "constructor"));
                    let callee = callee.map_or("", |callee| tree.text(callee));
                    if is_log(callee) || callee == "JSON.stringify" || is_thrown(module, node) {
                        return true;
                    }
                }
                _ => {}
            }
        }
        false
    }
}
