//! Decorators of the repository that give a function just what its caller gives.

use super::dicts::function;
use crate::client_server::syntax::At;
use crate::extract::python_program::{PythonProgram, Star, Value};

/// Whether `decorator` is a function of the repository that gives back another one which calls the
/// decorated function with its own `*args, **kwargs` and does nothing else with them. Also one that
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
        only_function(program, decorates).is_some_and(|inner| passes_on(program, decorates, inner))
    })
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
            .filter(|_| passes_on(program, maker, made))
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

/// Whether `inner` calls what `decorates` gets with all it gets itself, each time.
fn passes_on(program: &PythonProgram<'_>, decorates: At, inner: At) -> bool {
    let decorated = program.parameters(decorates);
    let [decorated] = decorated.as_slice() else {
        return false;
    };
    let parameters = program.parameters(inner);
    let is_open = parameters.iter().map(|p| p.star).eq([Star::One, Star::Two]);
    let mut calls = 0;
    is_open
        && parameters.iter().all(|parameter| {
            let mut places = program
                .places(inner.file, (inner.node, parameter.name))
                .filter(|node| *node != parameter.node);
            places.all(|node| {
                let call = call_that_gets(program, At { node, ..inner });
                let is_it = call.is_some_and(|call| gives_all(program, call, decorated.name));
                calls += usize::from(is_it);
                is_it
            })
        })
        && calls >= 2
}

/// The call that gets the name at `at` as `*name` or `**name`.
fn call_that_gets(program: &PythonProgram<'_>, at: At) -> Option<At> {
    let tree = program.tree(at.file)?;
    let splat = tree.parent(at.node);
    if !matches!(tree.kind(splat), "list_splat" | "dictionary_splat") {
        return None;
    }
    let list = tree.parent(splat);
    let call = tree.parent(list);
    (tree.is(list, "argument_list") && tree.is(call, "call")).then_some(At { node: call, ..at })
}

/// Whether `call` is `name(*args, **kwargs)`.
fn gives_all(program: &PythonProgram<'_>, call: At, name: &str) -> bool {
    let callee = program.child(call, "function");
    let stars = program.arguments(call).into_iter().map(|a| a.star);
    callee.is_some_and(|callee| program.source(callee) == name) && stars.eq([Star::One, Star::Two])
}
