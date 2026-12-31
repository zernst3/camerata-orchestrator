//! The code of a tool under a key that does not say so: `{ name, parameters, fetch: (input) => .. }`.

use super::described::Own;
use super::objects::{code_of, function, members, Members};
use super::own;
use super::reads::calls_of_own;
use super::roles::{Role, Roles};
use crate::client_server::syntax::{At, FileId, Program};
use crate::tool_ends::added::Added;
use crate::tool_ends::form::{Described, DescribedFields, RunBy};
use crate::tool_ends::watching::{asks_leave, does, Does};

/// First words of what only looks at the arguments, or says something about the tool.
const ASIDE: &[&str] = &[
    "check",
    "describe",
    "format",
    "label",
    "parse",
    "preview",
    "summarize",
    "title",
    "transform",
];

/// The functions of a tool that shows no code, when all of its object is shown. `made`: the tool,
/// and where it stands.
pub(super) fn functions<'s>(
    program: &Program<'s>,
    (tool, code): (usize, At),
    parts: &Members<'s>,
    outer: Option<&Members<'s>>,
) -> Vec<Own<'s>> {
    let all = [Some(parts), outer];
    if all.into_iter().flatten().any(|members| !members.whole) {
        return Vec::new();
    }
    let list = all.into_iter().flatten().flat_map(|members| &members.list);
    let functions = list.filter(|(key, at)| *key != "function" && function(program, *at).is_some());
    let functions = functions.map(|(key, at)| Own {
        tool,
        key,
        at: *at,
        object: Some(code).filter(|code| program.kind(*code) == "object"),
        by_library: false,
        within: None,
    });
    functions.collect()
}

/// `register({ name: tool.name, execute: (input) => tool.fetch(input) })`: what stands around the
/// tools of `maybe` gets the arguments of a call. Gives back where it does.
pub(super) fn around(
    program: &Program<'_>,
    roles: &Roles<'_, '_>,
    maybe: &[Own<'_>],
) -> Vec<FileId> {
    let is_one = |tool: &usize| maybe.iter().any(|one| one.tool == *tool);
    // One that is written beside its description is that tool itself.
    let is_itself = |at: &At| maybe.iter().any(|one| one.object == Some(*at));
    let made: Vec<At> = {
        let made = roles.made_of_tools();
        let of_these = made.iter().filter(|(_, tools)| tools.iter().all(is_one));
        of_these
            .map(|(at, _)| *at)
            .filter(|at| !is_itself(at))
            .collect()
    };
    let codes = made.into_iter().filter_map(|at| {
        let (_, code) = code_of(program, &members(program, at))?;
        let code = function(program, code)?;
        let fields = DescribedFields::none();
        let (index, inside) = own::gets_arguments(program, code, &fields)?;
        let role = inside.map_or_else(|| Role::Args(Added::default()), Role::Around);
        roles.hand(code, index, role);
        Some(code.file)
    });
    codes.collect()
}

/// Those of `maybe` that run their tool, each with whether a call shows it. Without a call it is
/// the only function, and it takes the arguments by the look of it.
pub(super) fn chosen<'s>(
    program: &Program<'s>,
    roles: &Roles<'_, 's>,
    maybe: Vec<Own<'s>>,
    described: &[Described],
) -> Vec<(Own<'s>, bool)> {
    let is_called = |one: &Own<'_>| {
        let is_beside = described[one.tool].by == RunBy::Code;
        let mut calls = calls_of_own(program, roles, one.key).into_iter();
        calls.any(|(call, _, role)| {
            let is_changed = is_beside && role == Role::Sifted;
            !is_changed && roles.tools_of(call).contains(&one.tool)
        })
    };
    let is_aside = |key: &str| {
        does(key) != Does::NotSaid || asks_leave(key) || ASIDE.iter().any(|w| key.starts_with(w))
    };
    let count = |tool: usize| maybe.iter().filter(|one| one.tool == tool).count();
    let called: Vec<bool> = maybe
        .iter()
        .map(|one| !is_aside(one.key) && is_called(one))
        .collect();
    let calls = |tool: usize| {
        let of_tool = maybe.iter().zip(&called);
        of_tool
            .filter(|(one, called)| one.tool == tool && **called)
            .count()
    };
    let is_it: Vec<bool> = maybe
        .iter()
        .zip(&called)
        .map(|(one, called)| match calls(one.tool) {
            // The description of a tool that is written beside its code says nothing about it.
            0 if described[one.tool].by == RunBy::Code => false,
            0 => {
                let fields = &described[one.tool].fields;
                let takes = function(program, one.at)
                    .and_then(|code| own::gets_arguments(program, code, fields));
                count(one.tool) == 1 && takes.is_some()
            }
            1 => *called,
            _ => false,
        })
        .collect();
    maybe
        .into_iter()
        .zip(called)
        .zip(is_it)
        .filter_map(|(one, is_it)| is_it.then_some(one))
        .collect()
}
