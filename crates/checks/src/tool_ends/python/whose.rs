//! Whose field is read in a function that many call: `shown(args)` in one tool and
//! `shown(args["place"])` in another.

use std::cell::Cell;

use super::dicts::bare;
use super::flow::Flow;
use super::passed::given;
use super::roles::Role;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::At;
use crate::extract::python_program::Bound;
use crate::tool_ends::added::By;

/// Functions followed from the one that reads the field to the code of the tool.
const MAX_CALLERS: usize = 6;
/// Calls looked at for one question. Functions that call one another have endless ways back.
const MAX_CALLS: usize = 500;

/// What is asked, and how much may still be done for it.
struct Question<'a> {
    key: &'a str,
    name: &'a str,
    calls: Cell<usize>,
}

/// Who gives the field `key` that is read at `at` when the code of the tool `name` runs. `None`:
/// nobody gives that tool's own field, since its code hands in something else.
pub(super) fn whose(flow: &Flow<'_, '_, '_>, at: At, key: &str, name: &str) -> Option<By> {
    let question = Question {
        key,
        name,
        calls: Cell::new(MAX_CALLS),
    };
    in_function(flow, at, &question, MAX_CALLERS)
}

fn in_function(
    flow: &Flow<'_, '_, '_>,
    at: At,
    question: &Question<'_>,
    left: usize,
) -> Option<By> {
    let program = flow.program;
    let Some(tree) = program.tree(at.file) else {
        return Some(By::Others);
    };
    let here = |node| At { node, ..at };
    let mut at = bare(program, at);
    for _ in 0..MAX_CALLERS {
        let node = at.node;
        // `args["place"]`, `args.place` and `args.get("place")`.
        let on = match tree.kind(node) {
            "subscript" => tree.child(node, "value"),
            "attribute" => tree.child(node, "object"),
            "call" => {
                let callee = tree.child(node, "function");
                let on = callee.and_then(|callee| tree.child(callee, "object"));
                on.or_else(|| program.arguments(at).first().map(|first| first.value))
            }
            _ => None,
        };
        if let Some(on) = on {
            return at_object(flow, here(on), question, left);
        }
        // `args.get("place") or ""`.
        let is_field = |node: &NodeId| matches!(flow.roles.of(here(*node)), Some(Role::Field(..)));
        if let Some(side) = tree.children(node).find(is_field) {
            at = bare(program, here(side));
            continue;
        }
        let bounds = program
            .name_at(at)
            .map(|named| program.bound(at.file, named));
        match bounds {
            Some([Bound::Value(value)]) => at = bare(program, here(*value)),
            Some([Bound::Param { function, index }]) => {
                return by_callers(flow, here(*function), *index, question, left);
            }
            _ => break,
        }
    }
    Some(By::Others)
}

/// Who gives the field of the dict at `on`.
fn at_object(flow: &Flow<'_, '_, '_>, on: At, question: &Question<'_>, left: usize) -> Option<By> {
    let mut function = flow.program.function_of(on);
    for _ in 0..MAX_CALLERS {
        let Some(to) = function else {
            break;
        };
        if let Some((index, keys)) = flow.roles.parameter_at(on, to) {
            return match keys.by(question.key)? {
                By::Model => by_callers(flow, to, index, question, left),
                by => Some(by),
            };
        }
        function = flow.program.function_of(to);
    }
    Some(By::Others)
}

fn by_callers(
    flow: &Flow<'_, '_, '_>,
    function: At,
    index: usize,
    question: &Question<'_>,
    left: usize,
) -> Option<By> {
    let Some(left) = left.checked_sub(1) else {
        return Some(By::Others);
    };
    let mut all = None;
    let calls = flow.roles.callers(function).iter();
    for call in calls.filter(|call| flow.names(**call).has(question.name)) {
        let Some(calls) = question.calls.get().checked_sub(1) else {
            return Some(By::Others);
        };
        question.calls.set(calls);
        let given = given(flow.program, *call, function);
        let argument = given.into_iter().find(|(own, _)| *own == index);
        let own = argument.and_then(|(_, argument)| match flow.roles.of(argument)? {
            // `trimmed(args["place"])` for `text` of that function.
            Role::Field(own, by) if own == question.key => match by {
                By::Others => in_function(flow, argument, question, left),
                by => Some(by),
            },
            Role::Args(added) => match added.by(question.key)? {
                By::Others => at_object(flow, argument, question, left),
                by => Some(by),
            },
            Role::Checked(..) => Some(By::Model),
            _ => None,
        });
        if all.is_some() && all != Some(own) {
            return Some(By::Others);
        }
        all.get_or_insert(own);
    }
    // What a tool holds is called by way of the tool, and no call names it.
    if all.is_none() && flow.roles.is_handed(function) {
        return Some(By::Others);
    }
    all.flatten()
}
