//! The column that an argument names, also when it is a parameter: `.order(by)` in a function that
//! the repository calls with `"created_at"`, or that says `by: "name" | "created_at"`.

use std::collections::BTreeSet;

use super::callers::Callers;
use super::client::text;
use super::clients::Clients;
use super::typed;
use crate::client_server::syntax::module::{Binding, Param};
use crate::client_server::syntax::{At, FileId, Value};
use crate::client_server::text::{plain, Reader};

/// How often a function that hands its own parameter on is asked for its callers.
const MAX_DEEP: usize = 3;

/// Every text that the expression at `at` may be, `None` for one that the code does not show.
/// `is_own`: whether a parameter there belongs to this query alone.
pub(super) fn texts(program: &Clients<'_, '_>, at: At, is_own: bool) -> Vec<Option<String>> {
    let shown = Reader::new(program).read(at);
    let shown: Vec<Option<String>> = shown.iter().map(|t| plain(t)).collect();
    if shown.iter().all(Option::is_some) && !shown.is_empty() {
        return shown;
    }
    if let Some(texts) = of_a_loop(program, at) {
        return texts;
    }
    match of_a_parameter(program, at, MAX_DEEP).filter(|_| is_own) {
        Some(texts) if !texts.is_empty() => texts.into_iter().map(Some).collect(),
        _ => vec![None],
    }
}

/// What `name` stands for in `for (const name of NAMES)`, where the list is in the code.
fn of_a_loop(program: &Clients<'_, '_>, at: At) -> Option<Vec<Option<String>>> {
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let node = module.bare(at.node);
    let name = tree.is(node, "identifier").then(|| tree.text(node))?;
    let mut inside = node;
    let list = loop {
        let parent = tree.parent(inside);
        if parent == inside {
            return None;
        }
        inside = parent;
        let is_loop = tree.is(inside, "for_in_statement");
        let left = tree.child(inside, "left").filter(|_| is_loop);
        if left.is_some_and(|left| tree.text(left) == name) {
            let operator = tree.child(inside, "operator").map(|o| tree.text(o));
            break tree
                .child(inside, "right")
                .filter(|_| operator == Some("of"))?;
        }
    };
    // A name of the same letters inside the loop is another one.
    if !matches!(module.binding(name, node), Some(Binding::Other)) {
        return None;
    }
    let Value::Code(list) = program.value(At { node: list, ..at }) else {
        return None;
    };
    let module = program.module(list.file)?;
    let node = module.bare(list.node);
    let node = match module.tree.is(node, "as_expression") {
        true => module.tree.children(node).next()?,
        false => node,
    };
    let items = module.tree.children(node);
    let of = |node| text(program, At { node, ..list });
    let texts: Option<Vec<_>> = items.map(|item| of(item).map(Some)).collect();
    texts.filter(|t| module.tree.is(node, "array") && !t.is_empty())
}

fn of_a_parameter(program: &Clients<'_, '_>, at: At, deep: usize) -> Option<BTreeSet<String>> {
    let deep = deep.checked_sub(1)?;
    let Value::Param(file, param) = program.value(at) else {
        return None;
    };
    if let Some(texts) = typed::texts_of_param(program, file, &param) {
        return Some(texts);
    }
    given(program, file, &param, deep)
}

/// What all callers give for the parameter, with its default. `None` when one call is not shown.
fn given<'s>(
    program: &Clients<'_, 's>,
    file: FileId,
    param: &Param<'s>,
    deep: usize,
) -> Option<BTreeSet<String>> {
    let function = At {
        file,
        node: param.function,
    };
    let callers = Callers::of(program, function);
    if callers.known.is_empty() || !callers.not_followed.is_empty() {
        return None;
    }
    let mut found = BTreeSet::new();
    let default = param.default.map(|node| At { file, node });
    for call in &callers.known {
        let module = program.module(call.file)?;
        let argument = module.arguments(call.node).get(param.index).copied();
        let given = argument.map(|node| At {
            file: call.file,
            node,
        });
        // `useOrders({ by: "id" })` for `({ by }) => ...`
        let given = match (given, param.path.as_slice()) {
            (Some(at), [_, ..]) => {
                let keys = param.path.iter();
                match keys.fold(program.value(at), |v, key| program.member_of(v, key)) {
                    Value::Code(at) => Some(at),
                    Value::Absent => None,
                    _ => return None,
                }
            }
            (given, _) => given,
        };
        // A call without it gets the default, or nothing that names a column.
        let at = given.or(default)?;
        match text(program, at) {
            Some(text) => {
                found.insert(text);
            }
            None => found.extend(of_a_parameter(program, at, deep)?),
        }
    }
    Some(found)
}
