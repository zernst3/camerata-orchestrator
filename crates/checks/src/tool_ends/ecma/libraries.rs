//! Where the code gives tools to a model, which files belong together, and what is named as not
//! read: tools of a library this reader does not take, and a list the code does not show.

use std::collections::BTreeSet;

use super::makers;
use super::needs::is_log;
use super::objects::{constant, members, object};
use super::protocol::Handlers;
use super::sets::Sets;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Program, Value};
use crate::client_server::Place;
use crate::tool_ends::form::{Loose, NotRead, ToolEnds, Unsure};
use crate::tool_ends::names::Names;
use crate::tool_ends::reasons::{
    tools_of, CODE_NOT_SHOWN, RUNS_NOT_SHOWN, TOOLS_NOT_SHOWN, TOOL_NOT_SHOWN,
};
use crate::tool_ends::words::{
    asks_no_model, gives_by_name, is_of_a_question, is_sdk, may_hold_tools, not_read, package,
};

/// Calls inside one another that are looked through for the list they work on.
pub(super) const MAX_INNER: usize = 6;

pub(super) fn read(
    program: &Program<'_>,
    sets: &Sets<'_, '_>,
    handlers: &Handlers,
    ends: &mut ToolEnds,
) {
    let mut named = BTreeSet::new();
    let mut unread = Vec::new();
    // A server answers with its list of tools in code that is not shown.
    let mut hidden: Vec<At> = handlers.hidden.clone();
    let lists = handlers.lists.iter();
    hidden.extend(lists.filter(|list| !is_shown(program, **list, ends)));
    unread.extend(
        hidden
            .into_iter()
            .map(|at| (at, TOOLS_NOT_SHOWN.to_string())),
    );
    // A server gives a model its tools.
    let servers = handlers.servers.iter();
    ends.asks
        .extend(servers.map(|file| program.path(*file).to_string()));
    for at in &handlers.hidden_calls {
        unread.push((*at, RUNS_NOT_SHOWN.to_string()));
        ends.loose.push(Loose {
            unsure: Unsure {
                place: Place::of(program, *at),
                reason: CODE_NOT_SHOWN.to_string(),
            },
            names: Names::all(),
            passed_on: false,
        });
    }
    for (file, module) in program.files() {
        let path = program.path(file);
        for specifier in module.specifiers() {
            if let Some(other) = program.import(file, specifier) {
                let link = (path.to_string(), program.path(other).to_string());
                ends.links.insert(link);
            }
        }
        let tree = &module.tree;
        let imports = tree.children(tree.root()).filter_map(|node| {
            let source = tree.child(node, "source")?;
            Some((node, plain_key(tree.text(source))))
        });
        let required = module
            .calls
            .iter()
            .filter_map(|call| Some((*call, module.required(*call)?)));
        for (node, specifier) in imports.chain(required) {
            if program.import(file, specifier).is_some() {
                continue;
            }
            let library = not_read(specifier).filter(|_| !makers::reads(specifier));
            if let Some(library) = library.filter(|l| may_hold_tools(l, tree.text(tree.root()))) {
                if named.insert(library.to_string()) {
                    unread.push((At { file, node }, tools_of(library)));
                }
            }
        }
        for call in tree.subtree(tree.root()) {
            if matches!(tree.kind(call), "call_expression" | "new_expression") {
                let call = At { file, node: call };
                given(program, sets, call, &mut named, &mut unread, ends);
            }
        }
    }
    ends.unread
        .extend(unread.into_iter().map(|(at, reason)| NotRead {
            place: Place::of(program, at),
            reason,
            hides_code: false,
        }));
}

/// A call that is given `tools`.
fn given(
    program: &Program<'_>,
    sets: &Sets<'_, '_>,
    call: At,
    named: &mut BTreeSet<String>,
    unread: &mut Vec<(At, String)>,
    ends: &mut ToolEnds,
) {
    let Some(module) = program.module(call.file) else {
        return;
    };
    let here = |node| At { node, ..call };
    let options = module.arguments(call.node).into_iter().find_map(|node| {
        let options = members(program, object(program, here(node))?);
        let mut keys = options.list.iter().map(|(key, _)| *key);
        Some((options.get("tools")?, keys.any(is_of_a_question)))
    });
    let Some((tools, is_question)) = options else {
        return;
    };
    let callee = callee_of(program, call);
    if callee.is_some_and(|c| keeps_only(module.tree.text(c.node))) {
        return;
    }
    let library = callee.and_then(|c| library_of(program, c, MAX_INNER));
    // `@/store` is a folder of the app and no package.
    let is_folder = library.as_ref().is_some_and(|l| l.starts_with("@/"));
    if library.as_deref().is_some_and(asks_no_model) || (is_folder && !is_question) {
        return;
    }
    let library = library.filter(|_| !is_folder);
    let is_by_name = library
        .as_ref()
        .is_some_and(|l| gives_by_name(l) || l.starts_with("@mastra/"));
    let is_read = |l: &String| is_sdk(l) || makers::gives_to_a_model(l);
    // A list that is written out was read, whatever package takes it.
    let is_written = || {
        let list = match program.value(tools) {
            Value::Code(list) => list,
            _ => return false,
        };
        program.kind(list) == "array"
            && is_shown(program, tools, ends)
            && holds_tools(program, list, MAX_INNER, ends)
    };
    if let Some(library) = library.filter(|l| !is_read(l) && !is_written()) {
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
    let is_shown = if is_by_name {
        let set = sets.of(tools);
        for tool in set.tools {
            if !is_known(program, tool, MAX_INNER, ends) {
                unread.push((tool, TOOL_NOT_SHOWN.to_string()));
            }
        }
        set.whole
    } else {
        is_shown(program, tools, ends)
    };
    if !is_shown {
        unread.push((tools, TOOLS_NOT_SHOWN.to_string()));
    }
}

/// Whether a callee, as written, only writes something down or keeps it: `logger.info(...)`,
/// `byUser.set(...)`.
fn keeps_only(callee: &str) -> bool {
    let is_kept = callee.contains('.') && matches!(callee.rsplit('.').next(), Some("set" | "push"));
    is_kept || is_log(callee)
}

/// What a call or a `new` calls.
pub(super) fn callee_of(program: &Program<'_>, call: At) -> Option<At> {
    let tree = &program.module(call.file)?.tree;
    let callee = tree
        .child(call.node, "function")
        .or_else(|| tree.child(call.node, "constructor"))?;
    Some(At {
        node: callee,
        ..call
    })
}

/// The package behind what is called: `client.chat.create` where `client` is `new X()`.
pub(super) fn library_of(program: &Program<'_>, callee: At, left: usize) -> Option<String> {
    let left = left.checked_sub(1)?;
    match program.value(callee) {
        // A path that leads to no file is no package.
        Value::Outside(outside) if outside.specifier.starts_with(['.', '~', '#', '/']) => None,
        Value::Outside(outside) => Some(package(outside.specifier, 0).to_string()),
        Value::Code(code) => {
            let tree = &program.module(code.file)?.tree;
            let inner = ["constructor", "function", "object"]
                .iter()
                .find_map(|field| tree.child(code.node, field))?;
            library_of(
                program,
                At {
                    node: inner,
                    ..code
                },
                left,
            )
        }
        _ => {
            let tree = &program.module(callee.file)?.tree;
            let on = tree.child(callee.node, "object")?;
            library_of(program, At { node: on, ..callee }, left)
        }
    }
}

/// Whether the code shows the list of tools that stands for `tools`: a list it writes out, with
/// no part left open, or something made of tools that are described.
fn is_shown(program: &Program<'_>, tools: At, ends: &ToolEnds) -> bool {
    match program.value(tools) {
        Value::Code(code) if program.kind(code) == "array" => {
            let Some(module) = program.module(code.file) else {
                return false;
            };
            let tree = &module.tree;
            tree.children(code.node).all(|item| {
                let from = tree.children(item).next();
                match from.filter(|_| tree.is(item, "spread_element")) {
                    Some(node) => is_shown(program, At { node, ..code }, ends),
                    None => is_a_tool(program, At { node: item, ..code }, ends),
                }
            })
        }
        Value::Code(code) if matches!(program.kind(code), "undefined" | "null") => true,
        Value::Code(code) => holds_tools(program, code, MAX_INNER, ends),
        // The lists the callers write are read where they stand.
        Value::Param(..) => true,
        Value::Absent => true,
        _ => false,
    }
}

/// Whether what stands under a name is a tool that is described here, or one a package brings with
/// both its ends.
fn is_known(program: &Program<'_>, tool: At, left: usize, ends: &ToolEnds) -> bool {
    let Some(left) = left.checked_sub(1) else {
        return false;
    };
    match program.value(tool) {
        Value::Code(code) => {
            if holds_tools(program, code, MAX_INNER, ends) {
                return true;
            }
            if let Some(function) = program.callee(code) {
                let returns = program.returns(function);
                return returns
                    .iter()
                    .any(|one| is_known(program, *one, left, ends));
            }
            let tree = program.module(code.file).map(|m| &m.tree);
            let sides = tree.filter(|t| t.is(code.node, "ternary_expression"));
            if let Some(tree) = sides {
                return ["consequence", "alternative"].iter().all(|field| {
                    tree.child(code.node, field)
                        .is_some_and(|node| is_known(program, At { node, ..code }, left, ends))
                });
            }
            callee_of(program, code).is_some_and(|c| library_of(program, c, MAX_INNER).is_some())
        }
        Value::Outside(outside) => !outside.specifier.starts_with(['.', '~', '#', '/']),
        Value::Param(..) | Value::Absent => true,
        Value::Global(path) => path == ["undefined"],
        _ => false,
    }
}

/// Whether one entry of a list is a tool that is described, or named as not read.
fn is_a_tool(program: &Program<'_>, entry: At, ends: &ToolEnds) -> bool {
    match program.value(entry) {
        Value::Code(code) => {
            let place = Place::of(program, code);
            ends.described.iter().any(|tool| tool.place == place)
                || ends.unread.iter().any(|one| one.place == place)
                || holds_tools(program, code, MAX_INNER, ends)
        }
        Value::Param(..) => true,
        _ => false,
    }
}

/// Whether a described tool stands in the code an expression is made of.
fn holds_tools(program: &Program<'_>, at: At, left: usize, ends: &ToolEnds) -> bool {
    let (Some(left), Some(module)) = (left.checked_sub(1), program.module(at.file)) else {
        return false;
    };
    let place = Place::of(program, at);
    let is_inside = ends.described.iter().any(|tool| {
        tool.place.file == place.file
            && place.line <= tool.place.line
            && tool.place.end_line <= place.end_line
    });
    if is_inside {
        return true;
    }
    let tree = &module.tree;
    let mut parts: Vec<NodeId> = Vec::new();
    match tree.kind(at.node) {
        // `[...ONE, ...OTHER].filter(isOn)`.
        "array" => return tree.children(at.node).next().is_some() && is_shown(program, at, ends),
        "call_expression" => {
            let callee = tree.child(at.node, "function").map(|c| module.bare(c));
            parts.extend(callee.and_then(|c| tree.child(c, "object")));
            parts.extend(module.arguments(at.node));
        }
        "ternary_expression" => {
            parts.extend(tree.child(at.node, "consequence"));
            parts.extend(tree.child(at.node, "alternative"));
        }
        "binary_expression" => {
            parts.extend(tree.child(at.node, "left"));
            parts.extend(tree.child(at.node, "right"));
        }
        _ => {}
    }
    parts.into_iter().any(|node| {
        let part = At { node, ..at };
        constant(program, part).is_none()
            && matches!(program.value(part), Value::Code(code)
                if code != at && holds_tools(program, code, left, ends))
    })
}
