//! Code that gives up when a field is missing or of another kind: `if (!args.body) throw ..`.

use super::collected::said_for_all;
use super::fits::dressed;
use super::missing::leaves;
use super::needs::has_default;
use super::roles::parameter_name;
use crate::client_server::syntax::module::{is_function, Binding, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Program};
use crate::tool_ends::form::{Insists, ValueKind};
use crate::tool_ends::words::says_refused;

/// Functions the value is followed into: `text(args.body, "body")`.
const MAX_FUNCTIONS: usize = 2;

/// What the code insists on, and what decides whether it is asked: the `if`, or the call of the
/// function that asks.
type Found = (Insists, At);

/// What the code insists on for the value that stands at `at`.
pub(super) fn insists(program: &Program<'_>, at: At) -> Option<Found> {
    if is_filled(program, at) {
        return None;
    }
    look(program, at, MAX_FUNCTIONS)
}

/// Whether something else stands in when there is no value: `const body = args.body ?? "none"`,
/// `const { body = "none" } = args`.
pub(super) fn is_filled(program: &Program<'_>, at: At) -> bool {
    let Some(module) = program.module(at.file) else {
        return false;
    };
    let tree = &module.tree;
    let name = tree.text(at.node);
    let key = module.key_of(name, at.node);
    match key.and_then(|key| module.binding_at(key)) {
        Some(Binding::Taken { from, .. }) => has_default(program, at.file, *from, name),
        Some(Binding::Param(param)) => param.default.is_some(),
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

/// What the code insists on where `"tag" in args` or `args.hasOwnProperty("tag")` stands at `at`.
pub(super) fn insists_on_key(program: &Program<'_>, at: At) -> Option<Found> {
    let insists = Insists {
        kind: None,
        missing: true,
        no: false,
        at_times: false,
    };
    climb(program, at, insists, false, "")
}

fn look(program: &Program<'_>, at: At, left: usize) -> Option<Found> {
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let here = |node| At { node, ..at };
    let node = dressed(module, at.node);
    let value = tree.text(at.node);
    let of_kind = |kind| Insists {
        kind: Some(kind),
        missing: true,
        no: false,
        at_times: false,
    };
    let up = tree.parent(node);
    if tree.is(up, "arguments") {
        let call = here(tree.parent(up));
        let callee = tree.child(call.node, "function").map(|c| tree.text(c));
        let kind = match callee {
            Some("Array.isArray") => ValueKind::List,
            // `isFinite("5")` turns a text into a number first, these do not.
            Some("Number.isFinite" | "Number.isInteger" | "Number.isSafeInteger") => {
                ValueKind::Number
            }
            _ => {
                let index = tree.children(up).position(|a| a == node)?;
                let left = left.checked_sub(1)?;
                let insists = by_parameter(program, program.callee(call)?, index, left)?;
                return Some((insists, call));
            }
        };
        return climb(program, call, of_kind(kind), false, value);
    }
    if tree.is(up, "unary_expression") && tree.text(up).starts_with("typeof") {
        let asks = tree.parent(up);
        let other = tree
            .child(asks, "right")
            .filter(|_| tree.child(asks, "left") == Some(up));
        let kind = match other.map(|o| tree.text(o).trim_matches(['"', '\'']))? {
            "string" => ValueKind::Text,
            "number" => ValueKind::Number,
            "boolean" => ValueKind::YesOrNo,
            "object" => ValueKind::Object(None),
            _ => return None,
        };
        let truth = match tree.text(tree.child(asks, "operator")?) {
            "!==" | "!=" => true,
            "===" | "==" => false,
            _ => return None,
        };
        return climb(program, here(asks), of_kind(kind), truth, value);
    }
    let insists = Insists {
        kind: None,
        missing: true,
        no: true,
        at_times: false,
    };
    climb(program, here(node), insists, false, value)
}

/// The statement that gives up by the condition at `at`. `truth`: whether that holds for a value
/// that `insists` does not allow. `value`: how the value is written.
fn climb(
    program: &Program<'_>,
    at: At,
    mut insists: Insists,
    mut truth: bool,
    value: &str,
) -> Option<Found> {
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let mut node = at.node;
    loop {
        let up = tree.parent(node);
        let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
        match tree.kind(up) {
            "parenthesized_expression" => {}
            "unary_expression" if operator == "!" => truth = !truth,
            "binary_expression" => match operator {
                "||" if truth => {}
                "&&" if !truth => {}
                // `x !== undefined && typeof x !== "string"`: one of another kind, but not none.
                "&&" | "||" if insists.kind.is_some() => {
                    let field = if tree.field(node) == "left" {
                        "right"
                    } else {
                        "left"
                    };
                    if !says_there(module, tree.child(up, field)?, value, truth) {
                        return None;
                    }
                    insists.missing = false;
                }
                "===" | "==" if insists.kind.is_none() && is_nothing(module, up) => {
                    truth = true;
                    insists.no = false;
                }
                "!==" | "!=" if insists.kind.is_none() && is_nothing(module, up) => {
                    truth = false;
                    insists.no = false;
                }
                _ => return None,
            },
            "if_statement" if tree.field(node) == "condition" => {
                let field = if truth { "consequence" } else { "alternative" };
                let then = tree.child(up, field)?;
                let gives_up = refuses(module, then) && !is_mended_later(module, up);
                return gives_up.then_some((insists, At { node: up, ..at }));
            }
            // `REQUIRED.filter((key) => !args[key])`: what is said of the whole list.
            "arrow_function" | "return_statement" => {
                let said = said_for_all(module, node, truth);
                return said.into_iter().find_map(|(node, truth)| {
                    climb(program, At { node, ..at }, insists.clone(), truth, value)
                });
            }
            _ => return None,
        }
        node = up;
    }
}

/// Whether the condition at `node` says no more than that there is a value: `x`,
/// `x !== undefined`, `"tag" in args`. For `is_there` false, that there is none.
fn says_there(module: &Module<'_>, node: NodeId, value: &str, is_there: bool) -> bool {
    let tree = &module.tree;
    let node = module.bare(node);
    if tree.text(node) == value {
        return is_there;
    }
    let operator = tree.child(node, "operator").map_or("", |o| tree.text(o));
    let part = |field| tree.child(node, field).map(|part| module.bare(part));
    match (operator, part("left"), part("right")) {
        ("!", ..) => {
            let of = part("argument");
            of.is_some_and(|of| says_there(module, of, value, !is_there))
        }
        ("&&", Some(left), Some(right)) if is_there => [left, right]
            .into_iter()
            .all(|part| says_there(module, part, value, true)),
        ("||", Some(left), Some(right)) if !is_there => [left, right]
            .into_iter()
            .all(|part| says_there(module, part, value, false)),
        ("in", Some(key), Some(_)) => {
            let key = tree.text(key).trim_matches(['"', '\'']);
            let last = value.rsplit(['.', '[']).next().unwrap_or_default();
            is_there && last.trim_matches(['"', '\'', ']']) == key
        }
        ("!==" | "!=" | "===" | "==", Some(left), Some(right)) => {
            let is_of_it = match tree.text(right) {
                "undefined" | "null" => tree.text(left) == value,
                "\"undefined\"" | "'undefined'" => {
                    tree.text(left).strip_prefix("typeof ") == Some(value)
                }
                _ => false,
            };
            is_of_it && operator.starts_with('!') == is_there
        }
        _ => false,
    }
}

/// Whether an error thrown in the statement at `node` is caught in the same function, and the code
/// goes on after that.
pub(super) fn is_mended_later(module: &Module<'_>, node: NodeId) -> bool {
    let tree = &module.tree;
    let mut node = node;
    loop {
        let up = tree.parent(node);
        if up == node || is_function(tree.kind(up)) {
            return false;
        }
        if tree.is(up, "try_statement") && tree.field(node) == "body" {
            let handler = tree.child(up, "handler");
            let then = handler.and_then(|handler| tree.child(handler, "body"));
            if let Some(then) = then {
                return !leaves(module, then);
            }
        }
        node = up;
    }
}

/// Whether one side of a comparison is `undefined` or `null`. No value is no empty text.
fn is_nothing(module: &Module<'_>, comparison: NodeId) -> bool {
    let tree = &module.tree;
    let right = tree.child(comparison, "right").map_or("", |r| tree.text(r));
    matches!(right, "undefined" | "null")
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
fn by_parameter(program: &Program<'_>, function: At, index: usize, left: usize) -> Option<Insists> {
    let module = program.module(function.file)?;
    let tree = &module.tree;
    let (written, name) = parameter_name(module, function.node, index)?;
    if tree.child(written, "value").is_some() || !tree.is(name, "identifier") {
        return None;
    }
    let mut places = module.places_of((function.node, tree.text(name))).iter();
    let body = tree.child(function.node, "body")?;
    places.find_map(|node| {
        let (mut insists, place) = look(
            program,
            At {
                node: *node,
                ..function
            },
            left,
        )?;
        insists.missing &= !leaves_without(module, place.node, tree.text(name));
        is_of_its_own(module, place.node, body).then_some(insists)
    })
}

/// `if (value === undefined) return null;` before the statement at `place`: without a value the
/// function is done there and refuses nothing.
fn leaves_without(module: &Module<'_>, place: NodeId, value: &str) -> bool {
    let tree = &module.tree;
    let before = tree.children(tree.parent(place));
    let mut before = before.take_while(|node| *node != place);
    before.any(|node| {
        let part = |field| {
            tree.child(node, field)
                .filter(|_| tree.is(node, "if_statement"))
        };
        part("condition").is_some_and(|asked| holds_without(module, asked, value))
            && part("consequence")
                .is_some_and(|then| leaves(module, then) && !refuses(module, then))
    })
}

/// Whether the condition at `node` holds where `value` is missing.
fn holds_without(module: &Module<'_>, node: NodeId, value: &str) -> bool {
    let tree = &module.tree;
    let node = module.bare(node);
    if says_there(module, node, value, false) {
        return true;
    }
    let sides = ["left", "right"].map(|field| tree.child(node, field));
    tree.child(node, "operator").map(|o| tree.text(o)) == Some("||")
        && sides
            .into_iter()
            .flatten()
            .any(|side| holds_without(module, side, value))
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
