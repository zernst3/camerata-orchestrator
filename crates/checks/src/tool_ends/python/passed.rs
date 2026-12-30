//! Functions that are handed over with their arguments, to run in a thread or later:
//! `asyncio.to_thread(run, call)`, `pool.submit(run, name, **args)`, `partial(run, args)`.

use crate::client_server::syntax::At;
use crate::extract::python_program::{PythonProgram, Star, Value};

/// Where the function stands among the arguments of `call`, when the callee takes one with what it
/// is to be given.
fn position(program: &PythonProgram<'_>, call: At) -> Option<usize> {
    let callee = program.child(call, "function")?;
    let name = program.source(callee).rsplit('.').next()?;
    match name {
        "to_thread" | "submit" | "partial" | "add_task" | "start_soon" | "run_sync"
        | "run_in_threadpool" | "call_soon" => Some(0),
        // The first one says where to run it.
        "run_in_executor" => Some(1),
        _ => None,
    }
}

/// The function that `call` hands over.
pub(super) fn function_in(program: &PythonProgram<'_>, call: At) -> Option<At> {
    let index = position(program, call)?;
    let arguments = program.arguments(call);
    let function = arguments.get(index)?;
    let before = &arguments[..=index];
    let is_shown = before
        .iter()
        .all(|a| a.star == Star::None && a.name.is_none());
    is_shown.then_some(At {
        node: function.value,
        ..call
    })
}

/// What a call gives each parameter of the function it runs, also when it only hands it over.
pub(super) fn given(program: &PythonProgram<'_>, call: At, function: At) -> Vec<(usize, At)> {
    let Some(index) = own_position(program, call) else {
        return program.given(call, function);
    };
    let parameters = program.parameters(function);
    let takes = parameters.iter().take_while(|p| p.star == Star::None);
    let takes = takes.count();
    let mut next = first_given(program, call, function);
    let mut found = Vec::new();
    for argument in program.arguments(call).into_iter().skip(index + 1) {
        let index = match (argument.star, argument.name) {
            (Star::None, Some(name)) => parameters
                .iter()
                .position(|p| p.name == name && p.star == Star::None),
            (Star::None, None) => {
                next += 1;
                Some(next - 1).filter(|i| *i < takes)
            }
            // What follows `*list` can be any of them.
            (Star::One, _) => break,
            _ => None,
        };
        let node = argument.value;
        found.extend(index.map(|index| (index, At { node, ..call })));
    }
    found
}

/// The first parameter of `function` that the arguments of `call` fill.
pub(super) fn first_given(program: &PythonProgram<'_>, call: At, function: At) -> usize {
    let handed = own_position(program, call).and_then(|_| function_in(program, call));
    let Some(handed) = handed else {
        return program.first_given(call, function);
    };
    let on = program.child(handed, "object");
    let on_class = on.is_some_and(|on| {
        matches!(program.value(on), Value::Code(code) if program.kind(code) == "class_definition")
    });
    let decorators = program.decorators(function);
    let has = |name| decorators.iter().any(|d| program.source(*d) == name);
    let is_method = program.class_of_method(function).is_some() && !has("staticmethod");
    usize::from(is_method && on.is_some() && (!on_class || has("classmethod")))
}

/// The place of the function, unless the call runs code of the repository itself.
fn own_position(program: &PythonProgram<'_>, call: At) -> Option<usize> {
    position(program, call).filter(|_| program.callee(call).is_none())
}
