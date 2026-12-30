//! Code that can run no tool: it only says something, or belongs to the language.

use super::super::dicts::{dict, is_dict, is_log, members, outside, Members};
use super::{Uses, MAX_STEPS};
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::At;
use crate::extract::python_program::{Bound, Value};
use crate::tool_ends::words::{is_answer_type, is_call_type};

/// Functions of the language that run no other code.
const QUIET_BUILTINS: &[&str] = &[
    "abs",
    "all",
    "any",
    "bool",
    "dict",
    "enumerate",
    "float",
    "format",
    "frozenset",
    "hasattr",
    "int",
    "isinstance",
    "iter",
    "len",
    "list",
    "max",
    "min",
    "next",
    "range",
    "repr",
    "reversed",
    "round",
    "set",
    "sorted",
    "str",
    "sum",
    "tuple",
    "type",
    "zip",
];

const QUIET_MODULES: &[&str] = &[
    "copy",
    "datetime",
    "json",
    "logging",
    "time",
    "traceback",
    "warnings",
];

impl<'s> Uses<'_, '_, '_, 's> {
    /// Whether nothing in the code at `at` can run a tool.
    pub(in super::super) fn is_quiet(&self, at: At, left: usize) -> bool {
        self.program().tree(at.file).is_some_and(|tree| {
            tree.subtree(at.node)
                .filter(|n| tree.is(*n, "call"))
                .all(|node| self.is_quiet_call(tree, At { node, ..at }, left))
        })
    }

    /// Whether a call only says something, or belongs to the language and runs nothing.
    pub(super) fn is_quiet_call(&self, tree: &Syntax<'s>, call: At, left: usize) -> bool {
        let program = self.program();
        let callee = program.child(call, "function");
        let text = callee.map_or("", |c| program.source(c));
        if is_log(text)
            || is_raised(tree, call.node)
            || is_dict(program, call)
            || self.flow.roles.of(call).is_some()
            || self.adds_to_a_list(call)
        {
            return true;
        }
        if let Some(name) = outside(program, call) {
            return match name.split_once('.') {
                // A name that no code gives looks like one of the language as well.
                Some(("builtins", name)) => QUIET_BUILTINS.contains(&name),
                Some((module, _)) => QUIET_MODULES.contains(&module),
                None => false,
            };
        }
        // A method of a text: `", ".join(names)`.
        let on = callee.and_then(|c| program.child(c, "object"));
        if on.is_some_and(
            |on| matches!(program.value(on), Value::Code(c) if program.kind(c) == "string"),
        ) {
            return true;
        }
        match (self.flow.roles.callee(call), left.checked_sub(1)) {
            (Some(function), Some(left)) => self.is_quiet(function, left),
            _ => false,
        }
    }

    /// `results.append(..)` on a list the code shows, or an answer to the model put into any.
    pub(super) fn adds_to_a_list(&self, call: At) -> bool {
        let program = self.program();
        let on = program
            .child(call, "function")
            .filter(|c| {
                let method = program.child(*c, "attribute").map(|m| program.source(m));
                matches!(method, Some("append" | "extend"))
            })
            .and_then(|c| program.child(c, "object"));
        let Some(on) = on else {
            return false;
        };
        let is_list = matches!(program.value(on),
            Value::Code(list) if program.kind(list) == "list");
        is_list
            || program.arguments(call).iter().all(|a| {
                let value = At {
                    node: a.value,
                    ..call
                };
                self.is_message_at(value)
            })
    }

    /// The same for a name, which may get more keys after it was made:
    /// `message = {"role": ..}`, `message["output"] = ..`.
    fn is_message_at(&self, at: At) -> bool {
        let program = self.program();
        if let Some(whole) = dict(program, at) {
            return self.is_message(&members(program, whole));
        }
        let name = program.name_at(at);
        let mut made = name
            .into_iter()
            .flat_map(|name| program.bound(at.file, name))
            .filter_map(|bound| match bound {
                Bound::Value(node) => Some(At { node: *node, ..at }),
                _ => None,
            })
            .peekable();
        made.peek().is_some()
            && made.all(|made| {
                program.kind(made) == "dictionary" && self.is_message(&members(program, made))
            })
    }

    /// A dict that tells the model or people something: a message, or the answer to a call.
    pub(super) fn is_message(&self, members: &Members) -> bool {
        let kind = members.get("type").and_then(|t| self.program().text(t));
        // What the model asked for, told to it once more: `{"type": "tool_use", "name": ..}`.
        members.get("role").is_some()
            || kind.is_some_and(|kind| {
                is_answer_type(&kind) || (is_call_type(&kind) && members.get("name").is_some())
            })
    }
}

/// Whether a call makes an error or stands in a `raise`.
pub(super) fn is_raised(tree: &Syntax<'_>, call: NodeId) -> bool {
    let callee = tree.child(call, "function").map_or("", |c| tree.text(c));
    if callee.ends_with("Error") || callee.ends_with("Exception") {
        return true;
    }
    let mut node = call;
    for _ in 0..MAX_STEPS {
        node = tree.parent(node);
        match tree.kind(node) {
            "raise_statement" => return true,
            "argument_list"
            | "keyword_argument"
            | "call"
            | "string"
            | "interpolation"
            | "binary_operator"
            | "parenthesized_expression"
            | "await"
            | "dictionary"
            | "pair" => {}
            _ => return false,
        }
    }
    false
}
