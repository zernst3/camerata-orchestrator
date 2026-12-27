//! Where the code gives tools to a model, which files belong together, and what is named as not
//! read: tools of a library this reader does not take, and a list the code does not show.

use std::collections::BTreeSet;

use super::objects::{constant, members, object};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Program, Value};
use crate::client_server::Place;
use crate::tool_ends::form::{NotRead, ToolEnds};
use crate::tool_ends::reasons::{tools_of, TOOLS_NOT_SHOWN};
use crate::tool_ends::words::{is_sdk, not_read, package};

/// Calls inside one another that are looked through for the list they work on.
const MAX_INNER: usize = 6;

pub(super) fn read(program: &Program<'_>, ends: &mut ToolEnds) {
    let mut named = BTreeSet::new();
    let mut unread = Vec::new();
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
            if let Some(library) = not_read(specifier) {
                if named.insert(library.to_string()) {
                    unread.push((At { file, node }, tools_of(library)));
                }
            }
        }
        for call in tree.subtree(tree.root()) {
            if matches!(tree.kind(call), "call_expression" | "new_expression") {
                let call = At { file, node: call };
                given(program, call, &mut named, &mut unread, ends);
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
    call: At,
    named: &mut BTreeSet<String>,
    unread: &mut Vec<(At, String)>,
    ends: &mut ToolEnds,
) {
    let Some(module) = program.module(call.file) else {
        return;
    };
    let tree = &module.tree;
    let here = |node| At { node, ..call };
    let options = module.arguments(call.node).into_iter().find_map(|node| {
        let options = object(program, here(node))?;
        let tools = members(program, options).get("tools")?;
        Some(tools)
    });
    let Some(tools) = options else {
        return;
    };
    let callee = tree
        .child(call.node, "function")
        .or_else(|| tree.child(call.node, "constructor"));
    let library = callee.and_then(|callee| library_of(program, here(callee), MAX_INNER));
    if let Some(library) = library.filter(|l| !is_sdk(l)) {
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
    if !is_shown(program, tools, ends) {
        unread.push((tools, TOOLS_NOT_SHOWN.to_string()));
    }
}

/// The package behind what is called: `client.chat.create` where `client` is `new X()`.
fn library_of(program: &Program<'_>, callee: At, left: usize) -> Option<String> {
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
