//! Where the code gives tools to a model, which files belong together, and what is named as not
//! read: tools of a library this reader does not take, and a list the code does not show.

use std::collections::BTreeSet;

use super::described::Tables;
use super::dicts::{dict, members};
use super::makers;
use super::protocol::Handlers;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::At;
use crate::extract::python_program::{Argument, PythonProgram, Star, Value};
use crate::tool_ends::form::{NotRead, ToolEnds};
use crate::tool_ends::reasons::{tools_of, TOOLS_NOT_SHOWN};
use crate::tool_ends::words::{asks_no_model, is_sdk, not_read, package};

/// Calls inside one another that are looked through for the list they work on.
const MAX_INNER: usize = 6;

/// The arguments that hold the tools: `toolConfig` is the one of Bedrock's `converse`.
/// <https://docs.aws.amazon.com/bedrock/latest/APIReference/API_runtime_Converse.html>, read on
/// 2026-12-24.
const TOOL_ARGUMENTS: &[&str] = &["tools", "toolConfig"];

pub(super) fn read(
    program: &PythonProgram<'_>,
    tables: &Tables,
    handlers: &Handlers,
    ends: &mut ToolEnds,
) {
    let mut named = BTreeSet::new();
    let mut unread = Vec::new();
    for (file, _) in program.files() {
        for (at, name, from) in program.imports(file) {
            if let Some(from) = from {
                let link = (
                    program.path(file).to_string(),
                    program.path(from).to_string(),
                );
                ends.links.insert(link);
            } else if let Some(library) = not_read(&name).filter(|_| !makers::reads(&name)) {
                if named.insert(library.to_string()) {
                    unread.push((at, tools_of(library)));
                }
            }
        }
    }
    for call in program.all("call") {
        given(program, call, &mut named, &mut unread, ends);
    }
    // A server of the protocol answers with its list of tools, or runs them, in code that is not
    // shown.
    let servers = handlers.servers.iter();
    ends.asks
        .extend(servers.map(|file| program.path(*file).to_string()));
    let hidden = handlers.hidden.iter();
    unread.extend(hidden.map(|at| (*at, tools_of("mcp"))));
    let lists = handlers.answers(program).into_iter();
    let lists = lists.filter(|list| !is_shown(program, *list, MAX_INNER, ends));
    unread.extend(lists.map(|at| (at, TOOLS_NOT_SHOWN.to_string())));
    // `tools=registry.definitions()`, beside the function that takes in each of them.
    let is_table = |at: At| match program.value(at) {
        Value::Code(made) => program
            .callee(made)
            .is_some_and(|function| tables.files.contains(&function.file)),
        _ => false,
    };
    unread.retain(|(at, reason)| reason != TOOLS_NOT_SHOWN || !is_table(*at));
    ends.unread
        .extend(unread.into_iter().map(|(at, reason)| NotRead {
            place: program.place(at),
            reason,
            hides_code: false,
        }));
}

/// A call that is given `tools`.
fn given(
    program: &PythonProgram<'_>,
    call: At,
    named: &mut BTreeSet<String>,
    unread: &mut Vec<(At, String)>,
    ends: &mut ToolEnds,
) {
    let here = |node| At { node, ..call };
    let arguments = program.arguments(call);
    let tools = arguments.iter().find_map(|argument| {
        let value = here(argument.value);
        match argument.name {
            Some(name) if TOOL_ARGUMENTS.contains(&name) => Some(value),
            // `create(**options)` and `post(url, json={..})`.
            _ if argument.star == Star::Two || argument.name == Some("json") => {
                let options = members(program, dict(program, value)?);
                TOOL_ARGUMENTS.iter().find_map(|key| options.get(key))
            }
            _ => None,
        }
    });
    let (Some(tools), Some(callee)) = (tools, program.child(call, "function")) else {
        return;
    };
    let handed = handed_over(program, callee, &arguments);
    let callee = handed.unwrap_or(callee);
    let is_body = arguments.iter().any(|a| a.name == Some("json"));
    let library = library_of(program, callee, MAX_INNER).filter(|_| !is_body);
    if library
        .as_deref()
        .is_some_and(|l| l == "builtins" || asks_no_model(l))
    {
        return;
    }
    // A function of the repository, which says itself where it gives them on.
    if handed.is_some_and(|f| matches!(program.value(f), Value::Code(_))) && library.is_none() {
        return;
    }
    // `cast(Any, client).chat(..)` says nothing about whose client it is.
    let library = library.filter(|l| l != "typing");
    if let Some(library) = library.filter(|l| !is_sdk(l) && l != "agents") {
        if named.insert(library.clone()) {
            unread.push((call, tools_of(&library)));
        }
        return;
    }
    // A function of the repository gives them on, and says so where it does.
    if program.callee(call).is_some() {
        return;
    }
    ends.asks.insert(program.path(call.file).to_string());
    if !is_shown(program, tools, MAX_INNER, ends) {
        unread.push((tools, TOOLS_NOT_SHOWN.to_string()));
    }
}

/// The function in `partial(client.create, tools=tools)` and `to_thread(client.create, tools=tools)`.
fn handed_over(program: &PythonProgram<'_>, callee: At, arguments: &[Argument<'_>]) -> Option<At> {
    let Value::Outside(name) = program.value(callee) else {
        return None;
    };
    let node = arguments
        .first()
        .filter(|first| first.name.is_none())?
        .value;
    matches!(name.as_str(), "functools.partial" | "asyncio.to_thread")
        .then_some(At { node, ..callee })
}

/// The package behind what is called: `client.chat.create` where `client` is `OpenAI()`.
fn library_of(program: &PythonProgram<'_>, callee: At, left: usize) -> Option<String> {
    let left = left.checked_sub(1)?;
    match program.value(callee) {
        Value::Outside(name) => Some(
            not_read(&name)
                .filter(|_| !makers::reads(&name))
                .unwrap_or_else(|| package(&name, 0))
                .to_string(),
        ),
        Value::Code(code) if code != callee => {
            let inner = program
                .child(code, "function")
                .or(program.child(code, "object"))?;
            library_of(program, inner, left)
        }
        Value::Code(code) => library_of(program, program.child(code, "function")?, left),
        _ => library_of(program, program.child(callee, "object")?, left),
    }
}

/// Whether the code shows the list of tools that stands for `tools`: one it writes out, with no
/// part left open, or something made of tools that are described.
fn is_shown(program: &PythonProgram<'_>, tools: At, left: usize, ends: &ToolEnds) -> bool {
    let Some(left) = left.checked_sub(1) else {
        return false;
    };
    match program.value(tools) {
        Value::Code(code) => {
            let Some(tree) = program.tree(code.file) else {
                return false;
            };
            let here = |node| At { node, ..code };
            match tree.kind(code.node) {
                "none" => true,
                "list" | "tuple" => tree.children(code.node).all(|node| {
                    let part = tree
                        .children(node)
                        .next()
                        .filter(|_| tree.is(node, "list_splat"));
                    match part {
                        Some(from) => is_shown(program, here(from), left, ends),
                        None => is_a_tool(program, here(node), ends),
                    }
                }),
                "binary_operator" => ["left", "right"].iter().all(|side| {
                    tree.child(code.node, side)
                        .is_some_and(|part| is_shown(program, here(part), left, ends))
                }),
                _ => holds_tools(program, code, left, ends),
            }
        }
        // The lists the callers write are read where they stand.
        Value::Param { .. } => true,
        _ => program.source(tools) == "None",
    }
}

/// Whether one entry of a list is a tool that is described, or named as not read.
fn is_a_tool(program: &PythonProgram<'_>, entry: At, ends: &ToolEnds) -> bool {
    match program.value(entry) {
        Value::Code(code) => {
            let place = program.place(code);
            ends.described.iter().any(|tool| tool.place == place)
                || ends.unread.iter().any(|one| one.place == place)
                || holds_tools(program, code, MAX_INNER, ends)
        }
        Value::Param { .. } => true,
        _ => false,
    }
}

/// Whether a described tool stands in the code an expression is made of.
fn holds_tools(program: &PythonProgram<'_>, at: At, left: usize, ends: &ToolEnds) -> bool {
    let (Some(left), Some(tree)) = (left.checked_sub(1), program.tree(at.file)) else {
        return false;
    };
    let place = program.place(at);
    let is_inside = ends.described.iter().any(|tool| {
        tool.place.file == place.file
            && place.line <= tool.place.line
            && tool.place.end_line <= place.end_line
    });
    if is_inside {
        return true;
    }
    let mut parts: Vec<NodeId> = Vec::new();
    match tree.kind(at.node) {
        // `tools=specs()`, a function of the repository.
        "call" if gives_lists(program, at, left, ends) => return true,
        "call" => {
            let callee = tree.child(at.node, "function");
            parts.extend(callee.and_then(|c| tree.child(c, "object")));
            // `Search()` of a class that is a tool.
            parts.extend(callee.filter(|c| tree.is(*c, "identifier")));
            parts.extend(program.arguments(at).iter().map(|a| a.value));
        }
        "list" => return is_shown(program, at, left, ends),
        "conditional_expression" | "boolean_operator" | "binary_operator" => {
            parts.extend(tree.children(at.node));
        }
        "list_comprehension" | "generator_expression" => {
            let loops = tree
                .children(at.node)
                .filter(|n| tree.is(*n, "for_in_clause"));
            parts.extend(loops.filter_map(|each| tree.child(each, "right")));
        }
        _ => {}
    }
    parts.into_iter().any(|node| {
        matches!(program.value(At { node, ..at }), Value::Code(code)
            if (code != at) && holds_tools(program, code, left, ends))
    })
}

/// Whether every list that a function of the repository gives back is shown.
fn gives_lists(program: &PythonProgram<'_>, call: At, left: usize, ends: &ToolEnds) -> bool {
    let returns = program.callee(call).map(|f| program.returns(f));
    returns.is_some_and(|returns| {
        !returns.is_empty() && returns.iter().all(|at| is_shown(program, *at, left, ends))
    })
}
