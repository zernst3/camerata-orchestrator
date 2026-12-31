//! Code that gives up when a field is missing or of another kind:
//! `if not args.get("body"): raise ..`.

use super::collected::said_for_all;
use super::dicts::bare;
use super::flow::operator;
use super::missing::leaves;
use super::roles::operands;
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::At;
use crate::extract::python_program::{is_function, Bound, PythonProgram};
use crate::tool_ends::form::{Insists, ValueKind};
use crate::tool_ends::words::says_refused;

/// Functions the value is followed into: `text(args.get("body"), "body")`.
const MAX_FUNCTIONS: usize = 2;

/// What the code insists on, and what decides whether it is asked: the `if`, or the call of the
/// function that asks.
type Found = (Insists, At);

/// What the code insists on for the value that stands at `at`.
pub(super) fn insists(program: &PythonProgram<'_>, at: At) -> Option<Found> {
    if is_filled(program, at) {
        return None;
    }
    look(program, at, MAX_FUNCTIONS)
}

/// Whether something else stands in when there is no value: `args.get("body", "none")`,
/// `args.get("body") or "none"`, by itself or under the name that is read here.
pub(super) fn is_filled(program: &PythonProgram<'_>, at: At) -> bool {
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

/// What the code insists on where `"tag" in args` or `"tag" not in args` stands at `at`.
pub(super) fn insists_on_key(program: &PythonProgram<'_>, at: At) -> Option<Found> {
    let is_not = operator(program.tree(at.file)?, at.node) == "not in";
    let insists = Insists {
        kind: None,
        missing: true,
        no: false,
        at_times: false,
    };
    climb(program, at, insists, is_not, "")
}

fn look(program: &PythonProgram<'_>, at: At, left: usize) -> Option<Found> {
    let tree = program.tree(at.file)?;
    let here = |node| At { node, ..at };
    let value = tree.text(at.node);
    let up = tree.parent(at.node);
    if matches!(tree.kind(up), "argument_list" | "keyword_argument") {
        let call = here(match tree.is(up, "keyword_argument") {
            true => tree.parent(tree.parent(up)),
            false => tree.parent(up),
        });
        if tree.child(call.node, "function").map(|f| tree.text(f)) != Some("isinstance") {
            let left = left.checked_sub(1)?;
            let function = program.callee(call)?;
            let given = program.given(call, function).into_iter();
            let mut given = given.filter(|(_, one)| one.node == at.node);
            let insists = by_parameter(program, function, given.next()?.0, left)?;
            return Some((insists, call));
        }
        let asked = program.arguments(call).get(1).map(|a| tree.text(a.value))?;
        let kind = match asked {
            "str" => ValueKind::Text,
            "int" | "float" | "(int, float)" => ValueKind::Number,
            "bool" => ValueKind::YesOrNo,
            "list" => ValueKind::List,
            "dict" => ValueKind::Object(None),
            _ => return None,
        };
        let insists = Insists {
            kind: Some(kind),
            missing: true,
            no: false,
            at_times: false,
        };
        return climb(program, call, insists, false, value);
    }
    let insists = Insists {
        kind: None,
        missing: true,
        no: true,
        at_times: false,
    };
    climb(program, at, insists, false, value)
}

/// The statement that gives up by the condition at `at`. `truth`: whether that holds for a value
/// that `insists` does not allow. `value`: how the value is written.
fn climb(
    program: &PythonProgram<'_>,
    at: At,
    mut insists: Insists,
    mut truth: bool,
    value: &str,
) -> Option<Found> {
    let tree = program.tree(at.file)?;
    let mut node = at.node;
    loop {
        let up = tree.parent(node);
        match tree.kind(up) {
            "parenthesized_expression" => {}
            "not_operator" => truth = !truth,
            "boolean_operator" => match tree.child(up, "operator").map(|o| tree.text(o)) {
                Some("or") if truth => {}
                Some("and") if !truth => {}
                // `x is not None and not isinstance(x, str)`: one of another kind, but not none.
                Some(_) if insists.kind.is_some() => {
                    let field = if tree.field(node) == "left" {
                        "right"
                    } else {
                        "left"
                    };
                    if !says_there(tree, tree.child(up, field)?, value, truth) {
                        return None;
                    }
                    insists.missing = false;
                }
                _ => return None,
            },
            "comparison_operator" if insists.kind.is_none() => {
                let sides = operands(tree, up);
                let last = sides.last().map_or("", |side| tree.text(*side));
                let is_nothing = match last {
                    "None" => true,
                    // `args.get("body")` without a value is no empty text.
                    "\"\"" | "''" => stands_empty(program, At { node, ..at }),
                    _ => false,
                };
                insists.no = false;
                truth = match operator(tree, up).as_str() {
                    "is" | "==" if is_nothing => true,
                    "is not" | "!=" if is_nothing => false,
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
                let gives_up = refuses(tree, then?) && !is_mended_later(tree, up);
                return gives_up.then_some((insists, At { node: up, ..at }));
            }
            // `assert args.get("tag")`.
            "assert_statement" => {
                let is_asked = tree.children(up).next() == Some(node);
                let gives_up = is_asked && !truth && !is_mended_later(tree, up);
                return gives_up.then_some((insists, At { node: up, ..at }));
            }
            // `[key for key in REQUIRED if key not in args]`: what is said of the whole list.
            "if_clause" | "list_comprehension" | "generator_expression" => {
                let said = said_for_all(program, At { node, ..at }, truth);
                return said.into_iter().find_map(|(node, truth)| {
                    climb(program, At { node, ..at }, insists.clone(), truth, value)
                });
            }
            _ => return None,
        }
        node = up;
    }
}

/// What the code insists on where all names are asked at once by the condition at `at`. `truth`:
/// whether that holds when one is missing.
pub(super) fn insists_on_all(program: &PythonProgram<'_>, at: At, truth: bool) -> Option<Found> {
    let insists = Insists {
        kind: None,
        missing: true,
        no: false,
        at_times: false,
    };
    climb(program, at, insists, truth, "")
}

/// Whether an empty text stands in when there is no value: `args.get("body", "")`,
/// `args.get("body") or ""`, by itself or under the name that is read here.
fn stands_empty(program: &PythonProgram<'_>, at: At) -> bool {
    let mut from = at;
    if let Some(name) = program.name_at(at) {
        if let [Bound::Value(node)] = program.bound(at.file, name) {
            from = At { node: *node, ..at };
        }
    }
    let text = program.source(bare(program, from));
    ["\"\"", "''", "\"\")", "'')"]
        .iter()
        .any(|end| text.ends_with(end))
}

/// Whether the condition at `node` says no more than that there is a value: `x`, `x is not None`,
/// `"tag" in args`. For `is_there` false, that there is none.
fn says_there(tree: &Syntax<'_>, node: NodeId, value: &str, is_there: bool) -> bool {
    if tree.text(node) == value {
        return is_there;
    }
    match tree.kind(node) {
        "parenthesized_expression" => {
            let mut inner = tree.children(node);
            inner.any(|inner| says_there(tree, inner, value, is_there))
        }
        "not_operator" => {
            let of = tree.child(node, "argument");
            of.is_some_and(|of| says_there(tree, of, value, !is_there))
        }
        "boolean_operator" => {
            let is_and = tree.child(node, "operator").map(|o| tree.text(o)) == Some("and");
            let mut parts = operands(tree, node).into_iter();
            is_and == is_there && parts.all(|part| says_there(tree, part, value, is_there))
        }
        "comparison_operator" => {
            let sides = operands(tree, node);
            let [left, right] = sides.as_slice() else {
                return false;
            };
            let (left, right) = (tree.text(*left), tree.text(*right));
            match operator(tree, node).as_str() {
                "is not" | "!=" => is_there && left == value && right == "None",
                "is" | "==" => !is_there && left == value && right == "None",
                // `"tag" in args and not isinstance(args["tag"], str)`.
                word @ ("in" | "not in") => {
                    let key = value.strip_prefix(right).unwrap_or_default();
                    (word == "in") == is_there
                        && [format!("[{left}]"), format!(".get({left})")].contains(&key.to_string())
                }
                _ => false,
            }
        }
        _ => false,
    }
}

/// Whether an error raised in the statement at `node` is caught in the same function, and the code
/// goes on after that.
pub(super) fn is_mended_later(tree: &Syntax<'_>, node: NodeId) -> bool {
    let mut node = node;
    loop {
        let up = tree.parent(node);
        if up == node || is_function(tree.kind(up)) {
            return false;
        }
        if tree.is(up, "try_statement") && tree.field(node) == "body" {
            let clauses = tree.children(up).filter(|n| tree.is(*n, "except_clause"));
            let mut ways = clauses.filter_map(|clause| tree.children(clause).last());
            return ways.any(|then| !leaves(tree, then));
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
) -> Option<Insists> {
    let tree = program.tree(function.file)?;
    let parameters = program.parameters(function);
    let parameter = parameters.get(index).filter(|p| p.default.is_none())?;
    let body = tree.child(function.node, "body")?;
    let mut places = program.places(function.file, (function.node, parameter.name));
    places.find_map(|node| {
        let (insists, place) = look(program, At { node, ..function }, left)?;
        is_of_its_own(tree, place.node, body).then_some(insists)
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
