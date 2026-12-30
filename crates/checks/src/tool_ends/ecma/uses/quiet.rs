//! Code that can run no tool: it only says something, or belongs to the language.

use super::super::needs::is_log;
use super::super::objects::{constant, members, object, Members};
use super::{Uses, MAX_STEPS};
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Value};
use crate::tool_ends::words::{is_answer_type, is_call_type};

impl<'s> Uses<'_, '_, '_, 's> {
    /// Whether nothing in the code at `at` can run a tool.
    pub(in super::super) fn is_quiet(&self, at: At, left: usize) -> bool {
        self.program().module(at.file).is_some_and(|module| {
            module
                .tree
                .subtree(at.node)
                .filter(|n| module.tree.is(*n, "call_expression"))
                .all(|node| self.is_quiet_call(module, At { node, ..at }, left))
        })
    }

    /// Whether a call only says something, or belongs to the language and runs nothing.
    pub(super) fn is_quiet_call(&self, module: &Module<'s>, call: At, left: usize) -> bool {
        let tree = &module.tree;
        let here = |node| At { node, ..call };
        let Some(callee) = tree.child(call.node, "function").map(|c| module.bare(c)) else {
            return false;
        };
        let text = tree.text(callee);
        if is_log(text) || is_thrown(module, call.node) || self.flow.roles.of(call).is_some() {
            return true;
        }
        if let Value::Global(path) = self.program().value(here(callee)) {
            let of_language = [
                "JSON", "String", "Number", "Boolean", "Object", "Array", "Date", "Math", "Promise",
            ];
            if path
                .first()
                .is_some_and(|first| of_language.contains(first))
            {
                return true;
            }
        }
        if self.adds_to_a_list(module, call) {
            return true;
        }
        let left = left.checked_sub(1);
        match (self.flow.roles.callee(call), left) {
            (Some(function), Some(left)) => self.is_quiet(function, left),
            _ => false,
        }
    }

    /// `results.push(...)` on a list the code shows, or an answer to the model put into any.
    pub(super) fn adds_to_a_list(&self, module: &Module<'s>, call: At) -> bool {
        let tree = &module.tree;
        let here = |node| At { node, ..call };
        let callee = tree.child(call.node, "function").map(|c| module.bare(c));
        let on = callee
            .filter(|c| tree.child(*c, "property").map(|p| tree.text(p)) == Some("push"))
            .and_then(|c| tree.child(c, "object"));
        let Some(on) = on else {
            return false;
        };
        let is_list = matches!(self.program().value(here(on)),
            Value::Code(list) if self.program().kind(list) == "array");
        is_list
            || module.arguments(call.node).iter().all(|a| {
                object(self.program(), here(*a))
                    .is_some_and(|object| self.is_message(&members(self.program(), object)))
            })
    }

    /// An object that tells the model or people something: a message, or the answer to a call.
    pub(super) fn is_message(&self, members: &Members<'s>) -> bool {
        let kind = members
            .get("type")
            .and_then(|t| constant(self.program(), t));
        // What the model asked for, told to it once more: `{ type: "tool_use", name, input }`.
        members.get("role").is_some()
            // The answer of a tool of an MCP server.
            || (members.get("content").is_some() && members.get("structuredContent").is_some())
            || kind.is_some_and(|kind| {
                is_answer_type(&kind) || (is_call_type(&kind) && members.get("name").is_some())
            })
    }
}

/// Whether a call or a `new` makes an error or stands in a `throw`.
pub(in crate::tool_ends::ecma) fn is_thrown(module: &Module<'_>, call: NodeId) -> bool {
    let tree = &module.tree;
    let callee = tree
        .child(call, "constructor")
        .or_else(|| tree.child(call, "function"));
    if callee.is_some_and(|c| tree.text(c).ends_with("Error")) {
        return true;
    }
    let mut node = call;
    for _ in 0..MAX_STEPS {
        node = tree.parent(node);
        match tree.kind(node) {
            "throw_statement" => return true,
            "arguments"
            | "new_expression"
            | "call_expression"
            | "template_string"
            | "template_substitution"
            | "binary_expression"
            | "parenthesized_expression"
            | "await_expression"
            | "object"
            | "pair" => {}
            _ => return false,
        }
    }
    false
}
