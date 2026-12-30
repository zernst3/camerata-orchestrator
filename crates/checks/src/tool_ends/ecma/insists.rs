//! Code that gives up when a field is missing or of another kind: `if (!args.body) throw ..`.

use super::fits::dressed;
use super::missing::leaves;
use super::needs::has_default;
use super::roles::parameter_name;
use crate::client_server::syntax::module::{Binding, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Program};
use crate::tool_ends::form::ValueKind;
use crate::tool_ends::words::says_refused;

/// Functions the value is followed into: `text(args.body, "body")`.
const MAX_FUNCTIONS: usize = 2;

/// What the code insists on.
pub(super) struct Insists {
    /// The only kind it goes on with. `None`: any.
    pub(super) kind: Option<ValueKind>,
    /// What decides whether it is asked: the `if`, or the call of the function that asks.
    pub(super) place: At,
}

/// What the code insists on for the value that stands at `at`.
pub(super) fn insists(program: &Program<'_>, at: At) -> Option<Insists> {
    if is_filled(program, at) {
        return None;
    }
    look(program, at, MAX_FUNCTIONS)
}

/// Whether something else stands in when there is no value: `const body = args.body ?? "none"`,
/// `const { body = "none" } = args`.
fn is_filled(program: &Program<'_>, at: At) -> bool {
    let Some(module) = program.module(at.file) else {
        return false;
    };
    let tree = &module.tree;
    let name = tree.text(at.node);
    let key = module.key_of(name, at.node);
    match key.and_then(|key| module.binding_at(key)) {
        Some(Binding::Taken { from, .. }) => has_default(program, at.file, *from, name),
        Some(Binding::Value(value)) => {
            let mut value = module.bare(*value);
            // `args.body ?? known.body ?? null`: one of them is enough.
            while let Some("??" | "||") = tree.child(value, "operator").map(|o| tree.text(o)) {
                let other = tree.child(value, "right").map_or("", |r| tree.text(r));
                if !matches!(other, "undefined" | "null" | "\"\"" | "''" | "[]" | "{}") {
                    return true;
                }
                let Some(left) = tree.child(value, "left") else {
                    break;
                };
                value = module.bare(left);
            }
            false
        }
        _ => false,
    }
}

fn look(program: &Program<'_>, at: At, left: usize) -> Option<Insists> {
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let here = |node| At { node, ..at };
    let mut node = dressed(module, at.node);
    let mut kind = None;
    // Whether the condition so far holds when the value is missing.
    let mut truth = false;
    let up = tree.parent(node);
    if tree.is(up, "arguments") {
        let call = here(tree.parent(up));
        let callee = tree.child(call.node, "function").map(|c| tree.text(c));
        if callee == Some("Array.isArray") {
            kind = Some(ValueKind::List);
            node = call.node;
        } else {
            let index = tree.children(up).position(|a| a == node)?;
            let left = left.checked_sub(1)?;
            let kind = by_parameter(program, program.callee(call)?, index, left)?;
            return Some(Insists { kind, place: call });
        }
    } else if tree.is(up, "unary_expression") && tree.text(up).starts_with("typeof") {
        let asks = tree.parent(up);
        let other = tree
            .child(asks, "right")
            .filter(|_| tree.child(asks, "left") == Some(up));
        kind = Some(
            match other.map(|o| tree.text(o).trim_matches(['"', '\'']))? {
                "string" => ValueKind::Text,
                "number" => ValueKind::Number,
                "boolean" => ValueKind::YesOrNo,
                "object" => ValueKind::Object(None),
                _ => return None,
            },
        );
        truth = match tree.text(tree.child(asks, "operator")?) {
            "!==" | "!=" => true,
            "===" | "==" => false,
            _ => return None,
        };
        node = asks;
    }
    loop {
        let up = tree.parent(node);
        let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
        match tree.kind(up) {
            "parenthesized_expression" => {}
            "unary_expression" if operator == "!" => truth = !truth,
            "binary_expression" => match operator {
                "||" if truth => {}
                "&&" if !truth => {}
                "===" | "==" if is_nothing(module, up) => truth = true,
                "!==" | "!=" if is_nothing(module, up) => truth = false,
                _ => return None,
            },
            "if_statement" if tree.field(node) == "condition" => {
                let field = if truth { "consequence" } else { "alternative" };
                let then = tree.child(up, field)?;
                let gives_up = refuses(module, then);
                return gives_up.then_some(Insists {
                    kind,
                    place: here(up),
                });
            }
            _ => return None,
        }
        node = up;
    }
}

/// Whether one side of a comparison is `undefined`, `null` or an empty text.
fn is_nothing(module: &Module<'_>, comparison: NodeId) -> bool {
    let tree = &module.tree;
    let right = tree.child(comparison, "right").map_or("", |r| tree.text(r));
    matches!(right, "undefined" | "null" | "\"\"" | "''")
}

/// Whether a branch throws, or answers that the call was refused.
pub(super) fn refuses(module: &Module<'_>, then: NodeId) -> bool {
    let tree = &module.tree;
    let then = match tree.is(then, "else_clause") {
        true => tree.children(then).next().unwrap_or(then),
        false => then,
    };
    let last = match tree.is(then, "statement_block") {
        true => tree.children(then).last(),
        false => Some(then),
    };
    last.is_some_and(|last| {
        leaves(module, then)
            && (tree.is(last, "throw_statement")
                || (tree.is(last, "return_statement") && says_refused(tree.text(last))))
    })
}

/// What the function insists on for its parameter `index`, on every way through it.
fn by_parameter(
    program: &Program<'_>,
    function: At,
    index: usize,
    left: usize,
) -> Option<Option<ValueKind>> {
    let module = program.module(function.file)?;
    let tree = &module.tree;
    let (written, name) = parameter_name(module, function.node, index)?;
    if tree.child(written, "value").is_some() || !tree.is(name, "identifier") {
        return None;
    }
    let mut places = module.places_of((function.node, tree.text(name))).iter();
    let body = tree.child(function.node, "body")?;
    places.find_map(|node| {
        let found = look(
            program,
            At {
                node: *node,
                ..function
            },
            left,
        )?;
        is_of_its_own(module, found.place.node, body).then_some(found.kind)
    })
}

/// Whether the statement `node` stands in is one of `body` itself, in no branch and no loop.
fn is_of_its_own(module: &Module<'_>, node: NodeId, body: NodeId) -> bool {
    let tree = &module.tree;
    let mut node = node;
    loop {
        let up = tree.parent(node);
        if up == body || node == body {
            return true;
        }
        let is_plain = matches!(
            tree.kind(up),
            "expression_statement"
                | "lexical_declaration"
                | "variable_declarator"
                | "return_statement"
                | "call_expression"
                | "arguments"
                | "member_expression"
                | "await_expression"
                | "parenthesized_expression"
                | "as_expression"
        );
        if up == node || !is_plain {
            return false;
        }
        node = up;
    }
}
