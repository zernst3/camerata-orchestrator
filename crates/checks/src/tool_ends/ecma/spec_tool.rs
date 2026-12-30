//! A function of the repository that makes a tool from what it is given:
//! `make({ name: "search", description: "..", parameters }, run)`.

use super::objects::{code_of, constant, members, object};
use super::own::{of_object, OwnTool, SCHEMAS};
use super::schema::fields_shown;
use crate::client_server::syntax::{At, Program, Value};

/// The tool that the call at `call` makes, and the objects that describe it there.
pub(super) fn of_call<'s>(program: &Program<'s>, call: At) -> Option<(OwnTool<'s>, Vec<At>)> {
    let module = program.module(call.file)?;
    if !module.tree.is(call.node, "call_expression") {
        return None;
    }
    let arguments = module.arguments(call.node).into_iter();
    let arguments: Vec<At> = arguments.map(|node| At { node, ..call }).collect();
    let specs = arguments.iter().filter_map(|at| object(program, *at));
    let specs: Vec<At> = specs.collect();
    let maker = program.callee(call).filter(|_| !arguments.is_empty())?;
    let returns = program.returns(maker);
    let [made] = returns.as_slice() else {
        return None;
    };
    let made = object(program, *made)?;
    // One that is written out whole is read where it stands.
    if specs.iter().any(|spec| of_object(program, *spec).is_some()) {
        return None;
    }
    let parts = members(program, made);
    // What the call gives for a parameter of the maker, or what the maker writes itself.
    let given = |at: At| match program.value(at) {
        Value::Param(file, param)
            if (At {
                file,
                node: param.function,
            }) == maker =>
        {
            let mut at = *arguments.get(param.index)?;
            for key in &param.path {
                at = members(program, object(program, at)?).get(key)?;
            }
            Some(at)
        }
        _ => Some(at),
    };
    let under = |key: &str| parts.get(key).and_then(given);
    under("description")?;
    let name = under("name").filter(|at| constant(program, *at).is_some())?;
    // A name of the maker's own is the name of one tool, and is read there.
    if parts.get("name") == Some(name) {
        return None;
    }
    let fields = SCHEMAS.iter().filter_map(|key| under(key));
    let fields = fields
        .into_iter()
        .find_map(|at| fields_shown(program, at))?;
    let (key, code) = code_of(program, &parts)?;
    let code = given(code)?;
    // `execute: (args) => run(args)` of the maker is the same for every tool it makes.
    let is_its_own = |at: At| {
        !(at.file == made.file && {
            let tree = &module.tree;
            let (start, end) = tree.span(maker.node);
            let (from, to) = tree.span(at.node);
            call.file == made.file && start <= from && to <= end
        })
    };
    is_its_own(code).then_some((
        OwnTool {
            name,
            fields,
            code: (key, code),
        },
        specs,
    ))
}
