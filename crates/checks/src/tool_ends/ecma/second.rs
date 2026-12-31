//! The other functions of a tool that get its arguments: `tool.confirm(args)` before
//! `tool.run(args)`.

use std::collections::{BTreeSet, HashMap};

use super::described::Own;
use super::flow::Flow;
use super::objects::{function, may_be_function, members};
use super::reads::{calls_of_own, Runner, Start};
use super::roles::{Role, Roles};
use crate::client_server::syntax::{At, Program};
use crate::client_server::Place;
use crate::tool_ends::form::{Need, Run, ToolEnds, Unsure};
use crate::tool_ends::names::Names;
use crate::tool_ends::reasons::CODE_NOT_SHOWN;

/// What a tool has beside the code that runs it.
#[derive(Default)]
pub(super) struct Second {
    code: Vec<At>,
    /// What is called on it and not shown.
    hidden: Option<At>,
}

/// The keys under which these tools hold more functions.
pub(super) fn keys<'s>(program: &Program<'s>, own: &[Own<'s>]) -> BTreeSet<&'s str> {
    let objects = own
        .iter()
        .filter_map(|one| Some((one.key, members(program, one.object?))));
    let keys = objects.flat_map(|(own, parts)| {
        let mut list = parts.list;
        list.retain(|(key, at)| {
            *key != own && (function(program, *at).is_some() || may_be_function(program, *at))
        });
        list.into_iter().map(|(key, _)| key)
    });
    keys.collect()
}

/// Hand these functions the arguments, wherever the code calls them on a tool.
pub(super) fn hand<'s>(
    flow: &Flow<'_, '_, 's>,
    roles: &Roles<'_, 's>,
    own: &[Own<'s>],
    ends: &ToolEnds,
) -> HashMap<usize, Second> {
    let program = flow.program;
    let mut found: HashMap<usize, Second> = HashMap::new();
    for key in keys(program, own) {
        let calls: Vec<(At, usize, Role<'s>)> = calls_of_own(program, roles, key)
            .into_iter()
            .filter(|(call, ..)| !roles.tools_of(*call).is_empty())
            .collect();
        for one in own.iter().filter(|one| !one.by_library) {
            let mut calls = calls
                .iter()
                .filter(|(call, ..)| roles.tools_of(*call).contains(&one.tool))
                .peekable();
            let Some((first, ..)) = calls.peek().copied() else {
                continue;
            };
            let parts = one.object.map(|object| members(program, object));
            let value = parts.as_ref().and_then(|parts| parts.get(key));
            let second = found.entry(one.tool).or_default();
            match value.map(|at| function(program, at)) {
                Some(Some(code)) => {
                    let name = ends.described[one.tool].name.clone();
                    flow.hand(code, &Names::only([name]));
                    for (_, index, role) in calls {
                        roles.hand(code, *index, role.clone());
                    }
                    second.code.push(code);
                }
                None if parts.is_some_and(|parts| parts.whole) => {}
                _ => {
                    second.hidden.get_or_insert(*first);
                }
            }
        }
    }
    found
}

/// Put what they read into the `run` of the tool. They run at times, so that they use a field says
/// nothing about one that the model may leave out.
pub(super) fn read(
    runner: &Runner<'_, '_, '_, '_>,
    (one, second): (&Own<'_>, &Second),
    ends: &ToolEnds,
    run: &mut Run,
) {
    let program = runner.flow.program;
    let tool = &ends.described[one.tool];
    let unsure = |at| Unsure {
        place: Place::of(program, at),
        reason: CODE_NOT_SHOWN.to_string(),
    };
    if run.lost.is_none() {
        run.lost = second.hidden.map(unsure);
    }
    for code in &second.code {
        let start = Start {
            name: &tool.name,
            place: Place::of(program, *code),
            picked_in: Vec::new(),
            runs: vec![*code],
            lost: None,
            within: Some(*code),
            by_library: false,
        };
        let (more, _) = runner.run(start);
        for (key, mut read) in more.reads {
            if tool.fields.needed.contains_key(&key) {
                read.need = Need::Copes;
            }
            run.reads.entry(key).or_insert(read);
        }
        if run.lost.is_none() {
            run.lost = more.lost;
        }
    }
}
