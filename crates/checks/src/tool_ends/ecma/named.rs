//! The fields under `properties`, with those a description only has at times:
//! `{ note: {..}, ...(codes ? { code: {..} } : {}) }`, `isOpen ? all : {}`.

use super::objects::{either, members, object};
use crate::client_server::syntax::{At, Program, Value};

/// Objects inside one another that are followed.
const MAX_INNER: usize = 6;
/// No field has this name, so asking for it says whether anything else writes to an object.
const NO_KEY: &str = "\0";

pub(super) struct Named<'s> {
    pub(super) list: Vec<(&'s str, At)>,
    /// What only some ways have. It is described, and nothing more is sure about it.
    pub(super) at_times: Vec<&'s str>,
    pub(super) whole: bool,
}

pub(super) fn named<'s>(program: &Program<'s>, at: At) -> Option<Named<'s>> {
    named_in(program, at, MAX_INNER)
}

fn named_in<'s>(program: &Program<'s>, at: At, left: usize) -> Option<Named<'s>> {
    let left = left.checked_sub(1)?;
    if let Some(written) = object(program, at) {
        let parts = members(program, written);
        let more = match parts.whole {
            true => Some(Vec::new()),
            false => at_times(program, written, left),
        };
        return Some(Named {
            whole: more.is_some(),
            at_times: more.unwrap_or_default(),
            list: parts.list,
        });
    }
    let Value::Code(code) = program.value(at) else {
        return None;
    };
    let keys = either(program, code)?.into_iter();
    Some(Named {
        list: Vec::new(),
        at_times: keys.map(|(key, _)| key).collect(),
        whole: true,
    })
}

/// The names that the spreads of an object add at times. `None`: something else in it is not
/// shown.
fn at_times<'s>(program: &Program<'s>, written: At, left: usize) -> Option<Vec<&'s str>> {
    let tree = &program.module(written.file)?.tree;
    if program.is_rewritten(written, NO_KEY) {
        return None;
    }
    let mut found = Vec::new();
    for node in tree.children(written.node) {
        match tree.kind(node) {
            "pair" => {
                let key = tree.child(node, "key")?;
                if tree.is(key, "computed_property_name") {
                    return None;
                }
            }
            "shorthand_property_identifier" | "comment" => {}
            "spread_element" => {
                let node = tree.children(node).next()?;
                let from = At { node, ..written };
                match either(program, from) {
                    Some(keys) => found.extend(keys.into_iter().map(|(key, _)| key)),
                    None => {
                        let inner = named_in(program, from, left).filter(|inner| inner.whole)?;
                        found.extend(inner.at_times);
                    }
                }
            }
            _ => return None,
        }
    }
    Some(found)
}
