//! Decorators of the repository that give a function just what its caller gives.

use super::dicts::{bare, function, is_log};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::At;
use crate::extract::python_program::{PythonProgram, Star, Value};

/// Functions into which `kwargs` is followed.
const MAX_STEPS: usize = 4;

/// What reads a dict and leaves it as it is, with nothing asked for that must be there.
const ONLY_READS: &[&str] = &["get", "items", "keys", "values", "copy"];

/// Functions of Python that make something new of a dict.
const MAKES_NEW: &[&str] = &[
    "builtins.bool",
    "builtins.dict",
    "builtins.len",
    "builtins.list",
    "builtins.repr",
    "builtins.sorted",
    "builtins.str",
    "builtins.tuple",
    "copy.copy",
    "copy.deepcopy",
    "json.dumps",
];

/// Whether `decorator` is a function of the repository that gives back others which call the
/// decorated function with their own `*args, **kwargs` and change nothing in them. Also one that
/// is made by a call: `@retry(times=3)`.
pub(super) fn only_passes_on(program: &PythonProgram<'_>, decorator: At) -> bool {
    let is_made = program.kind(decorator) == "call";
    let decorates = match is_made {
        true => program
            .callee(decorator)
            .and_then(|maker| only_function(program, maker)),
        false => match program.value(decorator) {
            Value::Code(code) if program.kind(code) == "function_definition" => Some(code),
            _ => None,
        },
    };
    decorates.is_some_and(|decorates| {
        let given_back = program.returns(decorates).into_iter();
        let given_back: Vec<At> = given_back.flat_map(|one| either(program, one)).collect();
        !given_back.is_empty()
            && given_back.into_iter().all(|one| {
                // `return func`, when there is nothing to do.
                let is_itself = matches!(program.value(one), Value::Param { function, index }
                    if function == decorates && index == 0);
                let inner = function(program, one).filter(|inner| *inner != decorates);
                is_itself
                    || inner.is_some_and(|inner| passes_on(program, decorates, inner, decorator))
            })
    })
}

/// Both sides of `plain if ready else waiting`.
fn either(program: &PythonProgram<'_>, at: At) -> Vec<At> {
    let at = bare(program, at);
    let tree = program.tree(at.file);
    match tree.filter(|tree| tree.is(at.node, "conditional_expression")) {
        Some(tree) => {
            let sides = tree.children(at.node).enumerate().filter(|(i, _)| *i != 1);
            sides.map(|(_, node)| At { node, ..at }).collect()
        }
        None => vec![at],
    }
}

/// The code a tool holds itself: `handler=save`, and `handler=logged(save)` or `handler=made()`
/// with a function of the repository that gives back another one.
pub(super) fn code_beside(program: &PythonProgram<'_>, at: At) -> Option<At> {
    if let Some(function) = function(program, at) {
        return Some(function);
    }
    let Value::Code(call) = program.value(at) else {
        return None;
    };
    let maker = program
        .callee(call)
        .filter(|_| program.kind(call) == "call")?;
    let made = only_function(program, maker)?;
    let first = program.arguments(call).into_iter().next();
    let given = first.and_then(|first| {
        function(
            program,
            At {
                node: first.value,
                ..call
            },
        )
    });
    Some(
        given
            .filter(|_| passes_on(program, maker, made, call))
            .unwrap_or(made),
    )
}

/// The function that `maker` gives back at each of its ends, when it is the same one.
fn only_function(program: &PythonProgram<'_>, maker: At) -> Option<At> {
    let mut returns = program.returns(maker).into_iter();
    let first = function(program, returns.next()?)?;
    let is_only = returns.all(|other| function(program, other) == Some(first));
    (is_only && first != maker).then_some(first)
}

/// Whether `inner` calls what `decorates` gets with all it gets itself, each time, and only looks
/// at it besides. `by` is the decorator, as it is written above the function.
fn passes_on(program: &PythonProgram<'_>, decorates: At, inner: At, by: At) -> bool {
    let decorated = program.parameters(decorates);
    let [decorated] = decorated.as_slice() else {
        return false;
    };
    let decorated = decorated.name;
    let parameters = program.parameters(inner);
    if !parameters.iter().map(|p| p.star).eq([Star::One, Star::Two]) {
        return false;
    }
    let mut calls = 0;
    // Each place that names the function gives it all, or says something about it.
    let is_run_with_all = program
        .places(inner.file, (decorates.node, decorated))
        .filter(|node| {
            program.function_of(At {
                node: *node,
                ..inner
            }) != Some(decorates)
        })
        .all(|node| match runs(program, At { node, ..inner }) {
            Some(call) => {
                let names = [decorated, parameters[0].name, parameters[1].name];
                let is_it = gives_all(program, call, names);
                calls += usize::from(is_it);
                is_it
            }
            None => true,
        });
    is_run_with_all
        && calls >= 1
        && parameters
            .iter()
            .all(|p| is_left_alone(program, inner, (p.name, p.node), by, MAX_STEPS))
}

/// The call that runs the function named at `at`: `func(..)` and `to_thread(func, ..)`.
fn runs(program: &PythonProgram<'_>, at: At) -> Option<At> {
    let tree = program.tree(at.file)?;
    let up = tree.parent(at.node);
    let call = match tree.kind(up) {
        "call" => up,
        // `iscoroutinefunction(func)` gives nothing on.
        "argument_list" if tree.children(up).any(|n| is_splat(tree.kind(n))) => tree.parent(up),
        _ => return None,
    };
    Some(At { node: call, ..at })
}

fn is_splat(kind: &str) -> bool {
    matches!(kind, "list_splat" | "dictionary_splat")
}

/// Whether `call` is `func(*args, **kwargs)`, or `to_thread(func, *args, **kwargs)` with a function
/// of a package. `names` are the three.
fn gives_all(program: &PythonProgram<'_>, call: At, names: [&str; 3]) -> bool {
    let arguments = program.arguments(call);
    let [before @ .., one, two] = arguments.as_slice() else {
        return false;
    };
    let written = |node| program.source(At { node, ..call });
    let is_run = match before.last() {
        None => program.child(call, "function").map(|f| program.source(f)) == Some(names[0]),
        // Whatever stands after the function would be given with the rest.
        Some(last) => written(last.value) == names[0] && program.callee(call).is_none(),
    };
    is_run
        && (one.star, two.star) == (Star::One, Star::Two)
        && written(one.value) == names[1]
        && written(two.value) == names[2]
}

/// Whether the function `at` changes nothing in the list or the dict it gets as `parameter`, and
/// asks for nothing in it that must be there.
fn is_left_alone(
    program: &PythonProgram<'_>,
    at: At,
    parameter: (&str, NodeId),
    by: At,
    left: usize,
) -> bool {
    let (Some(tree), Some(left)) = (program.tree(at.file), left.checked_sub(1)) else {
        return false;
    };
    let mut places = program
        .places(at.file, (at.node, parameter.0))
        .filter(|node| *node != parameter.1);
    places.all(|node| {
        let up = tree.parent(node);
        match tree.kind(up) {
            // A copy goes on.
            "list_splat" | "dictionary_splat" => true,
            "not_operator" | "comparison_operator" => true,
            "if_statement" => tree.field(node) == "condition",
            "for_statement" | "for_in_clause" => tree.field(node) == "right",
            // `args[0] if args else None`.
            "conditional_expression" => tree.children(up).nth(1) == Some(node),
            "subscript" => {
                let is_set = matches!(tree.kind(tree.parent(up)), "del_statement")
                    || tree.field(up) == "left";
                let value = program.child(At { node: up, ..at }, "subscript");
                let is_place = value.is_some_and(|key| program.kind(key) == "integer");
                tree.field(node) == "value" && !is_set && (is_place || is_asked_first(tree, up))
            }
            "attribute" => {
                let name = tree.child(up, "attribute").map(|name| tree.text(name));
                tree.field(node) == "object" && name.is_some_and(|name| ONLY_READS.contains(&name))
            }
            "argument_list" | "keyword_argument" => {
                let list = match tree.kind(up) {
                    "keyword_argument" => tree.parent(up),
                    _ => up,
                };
                let call = At {
                    node: tree.parent(list),
                    ..at
                };
                gets_and_leaves(program, call, At { node, ..at }, by, left)
            }
            _ => false,
        }
    })
}

/// Whether `kwargs[key]` stands where `key in kwargs` holds.
fn is_asked_first(tree: &crate::client_server::syntax::tree::Syntax<'_>, read: NodeId) -> bool {
    let value = tree.child(read, "value").map(|v| tree.text(v));
    let key = tree.child(read, "subscript").map(|k| tree.text(k));
    let (Some(value), Some(key)) = (value, key) else {
        return false;
    };
    let asked = format!("{key} in {value}");
    let mut at = read;
    while at != tree.root() {
        let up = tree.parent(at);
        let condition = match tree.kind(up) {
            "if_statement" if tree.field(at) == "consequence" => tree.child(up, "condition"),
            "boolean_operator" if tree.field(at) == "right" => tree.child(up, "left"),
            "conditional_expression" => tree.children(up).nth(1).filter(|c| *c != at),
            _ => None,
        };
        let mut parts = condition.map(|c| tree.text(c)).into_iter();
        if parts.any(|c| !c.contains(" or ") && c.split(" and ").any(|c| c.trim() == asked)) {
            return true;
        }
        at = up;
    }
    false
}

/// Whether what `call` calls gets `given` and leaves it as it is.
fn gets_and_leaves(program: &PythonProgram<'_>, call: At, given: At, by: At, left: usize) -> bool {
    if program.kind(call) != "call" {
        return false;
    }
    let Some(callee) = program.child(call, "function") else {
        return false;
    };
    if let Some(function) = program.callee(call) {
        let gets = program.given(call, function);
        let index = gets.iter().find(|(_, at)| *at == given).map(|(i, _)| *i);
        let parameters = program.parameters(function);
        let parameter = index.and_then(|index| parameters.get(index));
        return parameter.is_some_and(|p| {
            let has_code = function.file != call.file || function.node != call.node;
            has_code && is_left_alone(program, function, (p.name, p.node), by, left)
        });
    }
    let name = match program.value(callee) {
        Value::Outside(name) => name,
        // `params(kwargs)` with `@seen("look", params=picked)`.
        Value::Param {
            function: maker,
            index,
        } if program.callee(by) == Some(maker) => {
            let mut handed = program.given(by, maker).into_iter();
            return match handed.find(|(to, _)| *to == index) {
                Some((_, at)) => function(program, at).is_some_and(|function| {
                    let parameters = program.parameters(function);
                    matches!(parameters.as_slice(), [p]
                        if is_left_alone(program, function, (p.name, p.node), by, left))
                }),
                // It has its default, `None`, and is not called.
                None => program.parameters(maker).get(index).is_some_and(|p| {
                    p.default
                        .is_some_and(|node| program.source(At { node, ..maker }) == "None")
                }),
            };
        }
        _ => String::new(),
    };
    MAKES_NEW.contains(&name.as_str()) || is_log(program.source(bare(program, callee)))
}
