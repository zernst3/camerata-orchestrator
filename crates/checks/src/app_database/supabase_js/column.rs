//! The column that an argument names, also when it is a parameter: `.order(by)` in a function that
//! the repository calls with `"created_at"`, or that says `by: "name" | "created_at"`.

use std::collections::BTreeSet;

use super::callers::Callers;
use super::client::text;
use super::clients::Clients;
use super::typed;
use crate::client_server::syntax::module::Param;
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
    match of_a_parameter(program, at, MAX_DEEP).filter(|_| is_own) {
        Some(texts) if !texts.is_empty() => texts.into_iter().map(Some).collect(),
        _ => vec![None],
    }
}

fn of_a_parameter(program: &Clients<'_, '_>, at: At, deep: usize) -> Option<BTreeSet<String>> {
    let deep = deep.checked_sub(1)?;
    let Value::Param(file, param) = program.value(at) else {
        return None;
    };
    if let Some(texts) = typed::texts_of_param(program, file, &param) {
        return Some(texts);
    }
    if !param.path.is_empty() {
        return None;
    }
    given(program, file, &param, deep)
}

/// What all callers give for the parameter, with its default. `None` when one call is not shown.
fn given(
    program: &Clients<'_, '_>,
    file: FileId,
    param: &Param<'_>,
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
