//! Whether an object still holds what its code shows by the time it is used.

use std::sync::Arc;

use super::flow::{self, Act, Found, Reach, Start, ANY};
use super::request::settled;
use super::slot::Slot;
use crate::client_server::limits::{MAX_SCOPES, MAX_USES};
use crate::client_server::syntax::module::{is_function, Binding, Module, Scoped};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, FileId, Program, Value};
use crate::client_server::text::Piece;

const REACH: Reach = Reach {
    everywhere: false,
    copies: false,
    steps: MAX_USES,
};

/// Methods that leave the value they are called on as it is.
pub(super) fn only_reads(method: &str) -> bool {
    matches!(
        method,
        "get"
            | "getAll"
            | "has"
            | "keys"
            | "values"
            | "entries"
            | "toString"
            | "toJSON"
            | "valueOf"
            | "hasOwnProperty"
            | "includes"
            | "indexOf"
            | "startsWith"
            | "endsWith"
            | "slice"
            | "concat"
            | "join"
            | "at"
            | "replace"
            | "replaceAll"
            | "split"
            | "trim"
            | "match"
            | "test"
            | "toLowerCase"
            | "toUpperCase"
            | "clone"
            | "json"
            | "text"
            | "formData"
            | "blob"
            | "arrayBuffer"
    )
}

/// What is done with the object made at `made`.
pub(crate) fn uses_of_made<'s>(program: &Program<'s>, made: At) -> Arc<Found<'s>> {
    program.walked_once(made, "", || {
        flow::uses(program, &[Start::Made(made)], REACH)
    })
}

/// What is done with what a name holds.
pub(crate) fn uses_of_name<'s>(
    program: &Program<'s>,
    file: FileId,
    name: Scoped<'s>,
) -> Arc<Found<'s>> {
    let scope = At { file, node: name.0 };
    program.walked_once(scope, name.1, || {
        flow::uses(program, &[Start::Name(file, name)], REACH)
    })
}

/// Options that hold a text. Code that gets one cannot change it in its place.
fn is_text(key: &str) -> bool {
    matches!(
        key,
        "method" | "url" | "baseURL" | "baseUrl" | "prefixUrl" | "prefix"
    )
}

/// Whether `key` of what the expression at `at` holds may have been changed after it was made.
/// With no `key`: whether any key of it may have been, or one more added.
pub(crate) fn is_changed<'s>(program: &Program<'s>, at: At, key: Option<&'s str>) -> bool {
    is_key_changed(program, at, key, key.is_some_and(is_text))
}

/// [`is_changed`]. `text` says that the key holds a text.
fn is_key_changed<'s>(program: &Program<'s>, at: At, key: Option<&'s str>, text: bool) -> bool {
    let Some(module) = program.module(at.file) else {
        return true;
    };
    let node = module.bare(at.node);
    let made = match program.value(At { node, ..at }) {
        Value::Code(made)
            if matches!(program.kind(made), "object" | "array" | "new_expression") =>
        {
            Some(made)
        }
        _ => None,
    };
    if made.is_some_and(|made| is_made_changed(program, made, key, text)) {
        return true;
    }
    // What a parameter brings: every use of its name in the function, and of the keys behind it.
    let Some((root, keys)) = chain(module, node) else {
        return false;
    };
    let Some(name) = module.key_of(module.tree.text(root), root) else {
        return false;
    };
    // A copy of a constant is no constant, and one made by a function is changed by its callers.
    if matches!(module.binding_at(name), Some(Binding::Value(made))
        if is_constant(program, At { node: module.bare(*made), ..at }))
    {
        return false;
    }
    let found = uses_of_name(program, at.file, name);
    changes(program, &found, made, &keys, key, text)
}

/// [`is_changed`] for the object made at `made`.
fn is_made_changed<'s>(program: &Program<'s>, made: At, key: Option<&'s str>, text: bool) -> bool {
    if is_constant(program, made) {
        return false;
    }
    let found = uses_of_made(program, made);
    changes(program, &found, Some(made), &[], key, text)
}

/// What the expression at `at` holds when what it is made from (`made`) may have been given
/// another address since: a `URL` that is written to, a key of an object that is.
pub(crate) fn changed_address<'s>(program: &Program<'s>, at: At, made: At) -> Option<Piece<'s>> {
    let module = program.module(made.file)?;
    let tree = &module.tree;
    if tree.is(made.node, "new_expression") {
        let is_url = tree
            .child(made.node, "constructor")
            .is_some_and(|c| tree.text(c) == "URL");
        // The names in its query are never said to be all of them.
        let moves = ["pathname", "href", "host", "hostname", "port", "protocol"];
        let changed = is_url && moves.iter().any(|key| is_changed(program, at, Some(key)));
        return changed.then_some(Piece::Changed);
    }
    let pair = tree.parent(made.node);
    let object = tree.parent(pair);
    if !tree.is(pair, "pair") || !tree.is(object, "object") {
        return None;
    }
    let key = plain_key(tree.text(tree.child(pair, "key")?));
    let object = At {
        file: made.file,
        node: object,
    };
    // What the code reads it from may be a copy, or what a function made of it.
    let read_from = program.module(at.file).and_then(|module| {
        let node = module.bare(at.node);
        let object = module.tree.child(node, "object")?;
        Some(At {
            file: at.file,
            node: object,
        })
    });
    let changed = is_made_changed(program, object, Some(key), true)
        || read_from.is_some_and(|from| is_key_changed(program, from, Some(key), true));
    changed.then_some(Piece::Open)
}

/// `{ ... } as const`: the compiler forbids to change it.
fn is_constant(program: &Program<'_>, made: At) -> bool {
    program.module(made.file).is_some_and(|module| {
        let around = module.tree.parent(made.node);
        module.tree.is(around, "as_expression")
            && module
                .tree
                .text(around)
                .split_whitespace()
                .rev()
                .take(2)
                .eq(["const", "as"])
    })
}

/// Whether one of the uses changes `key` of what the keys `inside` lead to.
fn changes<'s>(
    program: &Program<'s>,
    found: &Found<'s>,
    made: Option<At>,
    inside: &[&'s str],
    key: Option<&'s str>,
    text: bool,
) -> bool {
    let same = |a: &str, b: &str| a == b || a == ANY || b == ANY;
    found.uses.iter().any(|one| {
        let path = one.path.as_slice();
        // A method changes what it is called on.
        let (path, method) = match one.act {
            Act::Copied | Act::Replaced(_) => return false,
            Act::Called(_) => match path.split_last() {
                Some((method, on)) => (on, Some(*method)),
                None => return false,
            },
            _ => (path, None),
        };
        // `form.get("a")`, unless the object has a function of its own by that name.
        let is_own = |m| made.is_some_and(|at| has_method(program, at, m));
        let on_it = path.len() == inside.len();
        if method.is_some_and(|m| only_reads(m) && !(on_it && is_own(m))) {
            return false;
        }
        if !path.iter().zip(inside).all(|(a, b)| same(a, b)) {
            return false;
        }
        let written = matches!(one.act, Act::Written(_));
        let Some((first, below)) = path.get(inside.len()..).and_then(<[_]>::split_first) else {
            // It is used whole, or what holds it is.
            let own = method.filter(|_| path.len() == inside.len());
            return !own.is_some_and(|m| is_own_method(program, made, m));
        };
        match key {
            // A key more, a key less or another value for one.
            None => written,
            Some(key) => {
                same(first, key)
                    && (written || (below.is_empty() && !text && !is_plain(program, made, key)))
            }
        }
    })
}

/// Whether the object or the instance made at `made` has a function of the repository there.
fn has_method<'s>(program: &Program<'s>, made: At, method: &'s str) -> bool {
    matches!(program.member_of(program.value(made), method), Value::Code(f)
        if is_function(program.kind(f)))
}

/// Whether `method` is a function written in the object that does not touch the object.
fn is_own_method<'s>(program: &Program<'s>, made: Option<At>, method: &'s str) -> bool {
    let Some(Value::Code(function)) = made.map(|m| program.member_of(Value::Code(m), method))
    else {
        return false;
    };
    program.module(function.file).is_some_and(|module| {
        !module
            .tree
            .subtree(function.node)
            .any(|n| module.tree.is(n, "this"))
    })
}

/// Whether the object holds a text or a number under `key`, which nobody can change in its place.
fn is_plain<'s>(program: &Program<'s>, made: Option<At>, key: &'s str) -> bool {
    match made.map(|m| program.member_of(Value::Code(m), key)) {
        Some(Value::Code(at)) => match program.kind(at) {
            "string" | "template_string" | "number" | "true" | "false" | "null" | "undefined" => {
                true
            }
            // `a + b` is a text or a number, `a || b` is one of them.
            "binary_expression" => program.module(at.file).is_some_and(|m| {
                let operator = m.tree.child(at.node, "operator");
                !operator.is_some_and(|o| matches!(m.tree.text(o), "||" | "&&" | "??"))
            }),
            _ => false,
        },
        Some(Value::Global(path)) => matches!(
            path.as_slice(),
            ["undefined"] | ["process" | "Bun", "env", _] | ["import", "meta", "env", _]
        ),
        _ => false,
    }
}

/// The slot, or that it is not shown when it is a parameter the function around it changes.
pub(super) fn kept<'s>(program: &Program<'s>, slot: Slot<'s>) -> Slot<'s> {
    if let Slot::Code(at) = &slot {
        if matches!(program.value(*at), Value::Param(..)) && is_changed(program, *at, None) {
            return Slot::Unknown;
        }
    }
    settled(program, slot)
}

/// The name a chain of members starts with and its keys: `c.data.id` is `c` with `data` and `id`.
pub(super) fn chain<'s>(module: &Module<'s>, node: NodeId) -> Option<(NodeId, Vec<&'s str>)> {
    let tree = &module.tree;
    let mut node = module.bare(node);
    let mut keys = Vec::new();
    for _ in 0..MAX_SCOPES {
        let key = match tree.kind(node) {
            "member_expression" => tree.text(tree.child(node, "property")?),
            "subscript_expression" => match tree.child(node, "index")? {
                index if tree.is(index, "string") => plain_key(tree.text(index)),
                _ => ANY,
            },
            "identifier" | "shorthand_property_identifier" => {
                keys.reverse();
                return Some((node, keys));
            }
            _ => return None,
        };
        keys.push(key);
        node = module.bare(tree.child(node, "object")?);
    }
    None
}
