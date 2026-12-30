//! Code that gives up when a field is missing or of another kind:
//! `if not args.get("body"): raise ..`.

use super::dicts::bare;
use super::flow::operator;
use super::roles::operands;
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::At;
use crate::extract::python_program::{Bound, PythonProgram};
use crate::tool_ends::form::ValueKind;
use crate::tool_ends::words::says_refused;

/// Functions the value is followed into: `text(args.get("body"), "body")`.
const MAX_FUNCTIONS: usize = 2;

/// What the code insists on.
pub(super) struct Insists {
    /// The only kind it goes on with. `None`: any.
    pub(super) kind: Option<ValueKind>,
    /// What decides whether it is asked: the `if`, or the call of the function that asks.
    pub(super) place: At,
}

/// What the code insists on for the value that stands at `at`.
pub(super) fn insists(program: &PythonProgram<'_>, at: At) -> Option<Insists> {
    if is_filled(program, at) {
        return None;
    }
    look(program, at, MAX_FUNCTIONS)
}

/// Whether something else stands in when there is no value: `args.get("body", "none")`,
/// `args.get("body") or "none"`, by itself or under the name that is read here.
fn is_filled(program: &PythonProgram<'_>, at: At) -> bool {
    let mut from = at;
    if let Some(name) = program.name_at(at) {
        if let [Bound::Value(node)] = program.bound(at.file, name) {
            from = At { node: *node, ..at };
        }
    }
    let from = bare(program, from);
    let is_nothing = |at: At| matches!(program.source(at), "None" | "\"\"" | "''" | "[]" | "{}");
    match program.kind(from) {
        "boolean_operator" => {
            let is_or = program.child(from, "operator").map(|o| program.source(o)) == Some("or");
            let other = program.child(from, "right");
            let first = program.child(from, "left");
            // `args.get("body") or known.body or ""`: one of them is enough.
            is_or
                && (other.is_some_and(|other| !is_nothing(other))
                    || first.is_some_and(|first| is_filled(program, first)))
        }
        "call" => {
            let method = program.child(from, "function");
            let is_get = method.is_some_and(|m| program.source(m).ends_with(".get"));
            let given = program.arguments(from).get(1).map(|a| a.value);
            is_get && given.is_some_and(|node| !is_nothing(At { node, ..from }))
        }
        _ => false,
    }
}

fn look(program: &PythonProgram<'_>, at: At, left: usize) -> Option<Insists> {
    let tree = program.tree(at.file)?;
    let here = |node| At { node, ..at };
    let mut node = at.node;
    let mut kind = None;
    // Whether the condition so far holds when the value is missing.
    let mut truth = false;
    let up = tree.parent(node);
    if matches!(tree.kind(up), "argument_list" | "keyword_argument") {
        let call = here(match tree.is(up, "keyword_argument") {
            true => tree.parent(tree.parent(up)),
            false => tree.parent(up),
        });
        if tree.child(call.node, "function").map(|f| tree.text(f)) == Some("isinstance") {
            let asked = program.arguments(call).get(1).map(|a| tree.text(a.value))?;
            kind = Some(match asked {
                "str" => ValueKind::Text,
                "int" | "float" | "(int, float)" => ValueKind::Number,
                "bool" => ValueKind::YesOrNo,
                "list" => ValueKind::List,
                "dict" => ValueKind::Object(None),
                _ => return None,
            });
            node = call.node;
        } else {
            let left = left.checked_sub(1)?;
            let function = program.callee(call)?;
            let given = program.given(call, function).into_iter();
            let mut given = given.filter(|(_, one)| one.node == node);
            let kind = by_parameter(program, function, given.next()?.0, left)?;
            return Some(Insists { kind, place: call });
        }
    }
    loop {
        let up = tree.parent(node);
        match tree.kind(up) {
            "parenthesized_expression" => {}
            "not_operator" => truth = !truth,
            "boolean_operator" => match tree.child(up, "operator").map(|o| tree.text(o)) {
                Some("or") if truth => {}
                Some("and") if !truth => {}
                _ => return None,
            },
            "comparison_operator" => {
                let sides = operands(tree, up);
                let nothing = sides.last().is_some_and(|side| {
                    tree.is(*side, "none") || matches!(tree.text(*side), "\"\"" | "''")
                });
                truth = match operator(tree, up).as_str() {
                    "is" | "==" if nothing => true,
                    "is not" | "!=" if nothing => false,
                    _ => return None,
                };
            }
            "if_statement" if tree.field(node) == "condition" => {
                let then = match truth {
                    true => tree.child(up, "consequence"),
                    false => tree
                        .child_of_kind(up, "else_clause")
                        .filter(|_| tree.child_of_kind(up, "elif_clause").is_none())
                        .and_then(|other| tree.child_of_kind(other, "block")),
                };
                return refuses(tree, then?).then_some(Insists {
                    kind,
                    place: here(up),
                });
            }
            _ => return None,
        }
        node = up;
    }
}

/// Whether a branch raises, or answers that the call was refused.
pub(super) fn refuses(tree: &Syntax<'_>, then: NodeId) -> bool {
    tree.children(then).last().is_some_and(|last| {
        tree.is(last, "raise_statement")
            || (tree.is(last, "return_statement") && says_refused(tree.text(last)))
    })
}

/// What the function insists on for its parameter `index`, on every way through it.
fn by_parameter(
    program: &PythonProgram<'_>,
    function: At,
    index: usize,
    left: usize,
) -> Option<Option<ValueKind>> {
    let tree = program.tree(function.file)?;
    let parameters = program.parameters(function);
    let parameter = parameters.get(index).filter(|p| p.default.is_none())?;
    let body = tree.child(function.node, "body")?;
    let mut places = program.places(function.file, (function.node, parameter.name));
    places.find_map(|node| {
        let found = look(program, At { node, ..function }, left)?;
        is_of_its_own(tree, found.place.node, body).then_some(found.kind)
    })
}

/// Whether the statement `node` stands in is one of `body` itself, in no branch and no loop.
fn is_of_its_own(tree: &Syntax<'_>, node: NodeId, body: NodeId) -> bool {
    let mut node = node;
    loop {
        let up = tree.parent(node);
        if up == body {
            return true;
        }
        let is_plain = matches!(
            tree.kind(up),
            "expression_statement"
                | "assignment"
                | "return_statement"
                | "call"
                | "argument_list"
                | "keyword_argument"
                | "attribute"
                | "await"
                | "parenthesized_expression"
        );
        if up == node || !is_plain {
            return false;
        }
        node = up;
    }
}
