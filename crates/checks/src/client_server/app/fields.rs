//! The fields a request sends.

use std::collections::{BTreeSet, HashSet};

use super::flow::Act;
use super::kept::{is_changed, uses_of_made};
use super::slot::Slot;
use crate::client_server::fields::Fields;
use crate::client_server::limits::MAX_USES;
use crate::client_server::syntax::{plain_key, At, Program, Value};
use crate::client_server::text::Piece;

/// The keys of the object `at` stands for, and whether those are all.
pub(crate) fn keys(program: &Program<'_>, at: At) -> (BTreeSet<String>, bool) {
    let found = object_fields(program, at);
    (found.names, found.complete)
}

fn object_fields(program: &Program<'_>, at: At) -> Fields {
    let mut fields = Fields::none();
    let mut open = vec![at];
    let mut steps = MAX_USES;
    while let Some(at) = open.pop() {
        if is_changed(program, at, None) {
            fields.complete = false;
        }
        let Value::Code(object) = program.value(at) else {
            fields.complete = false;
            continue;
        };
        if program.kind(object) != "object" {
            fields.complete = false;
            continue;
        }
        let Some(module) = program.module(object.file) else {
            return Fields::not_shown();
        };
        let tree = &module.tree;
        for member in tree.children(object.node) {
            let Some(left) = steps.checked_sub(1) else {
                fields.complete = false;
                return fields;
            };
            steps = left;
            match tree.kind(member) {
                "pair" => match tree.child(member, "key") {
                    Some(key) if !tree.is(key, "computed_property_name") => {
                        fields.add(plain_key(tree.text(key)));
                    }
                    _ => fields.complete = false,
                },
                "shorthand_property_identifier" => fields.add(tree.text(member)),
                "spread_element" => match tree.children(member).next() {
                    Some(from) => open.push(At {
                        file: object.file,
                        node: from,
                    }),
                    None => fields.complete = false,
                },
                _ => fields.complete = false,
            }
        }
    }
    fields
}

/// The fields a body or a query holds.
pub(crate) fn sent(program: &Program<'_>, slot: &Slot<'_>) -> Fields {
    match slot {
        Slot::Absent => Fields::none(),
        Slot::Code(at) => sent_by(program, *at),
        Slot::Param(..) | Slot::Unknown | Slot::Fixed(_) => Fields::not_shown(),
    }
}

/// The names in the query that `at`, a `URLSearchParams` or a name for one, holds.
pub(crate) fn query(program: &Program<'_>, at: At) -> Piece<'static> {
    let found = sent_by(program, at);
    Piece::Query(found.names.into_iter().collect(), found.complete)
}

fn sent_by(program: &Program<'_>, at: At) -> Fields {
    let Value::Code(value) = program.value(at) else {
        return Fields::not_shown();
    };
    let Some(module) = program.module(value.file) else {
        return Fields::not_shown();
    };
    let tree = &module.tree;
    match tree.kind(value.node) {
        "object" => object_fields(program, at),
        "null" | "undefined" => Fields::none(),
        "call_expression" => {
            let stringifies = tree
                .child(value.node, "function")
                .is_some_and(|f| tree.text(f) == "JSON.stringify");
            let arguments = module.arguments(value.node);
            let here = |node| At {
                file: value.file,
                node,
            };
            match arguments.first() {
                Some(first) if stringifies => {
                    let fields = object_fields(program, here(*first));
                    picked(program, fields, arguments.get(1).map(|a| here(*a)))
                }
                _ => Fields::not_shown(),
            }
        }
        "new_expression" => {
            let class = tree
                .child(value.node, "constructor")
                .map_or("", |c| tree.text(c));
            let first = module.arguments(value.node).into_iter().next();
            match (class, first) {
                ("FormData", None) => appended(program, at),
                ("URLSearchParams", None) => appended(program, at),
                ("URLSearchParams", Some(first)) => {
                    let mut fields = object_fields(
                        program,
                        At {
                            file: value.file,
                            node: first,
                        },
                    );
                    fields.extend(&appended(program, at));
                    fields
                }
                _ => Fields::not_shown(),
            }
        }
        _ => Fields::not_shown(),
    }
}

/// What `JSON.stringify(value, only)` writes: a list keeps those names, and a function or a
/// `toJSON` of the value may write any other.
fn picked(program: &Program<'_>, mut fields: Fields, only: Option<At>) -> Fields {
    if fields.names.contains(TO_JSON) {
        return Fields::not_shown();
    }
    let Some(only) = only.map(|at| program.value(at)) else {
        return fields;
    };
    let Value::Code(only) = only else {
        return Fields::not_shown();
    };
    let names = match (program.kind(only), program.module(only.file)) {
        ("null" | "undefined", _) => return fields,
        ("array", Some(module)) => {
            let tree = &module.tree;
            let name = |n| tree.is(n, "string").then(|| plain_key(tree.text(n)));
            tree.children(only.node)
                .map(name)
                .collect::<Option<HashSet<&str>>>()
        }
        _ => None,
    };
    let Some(names) = names else {
        return Fields::not_shown();
    };
    fields.names.retain(|n| names.contains(n.as_str()));
    fields
}

/// The method that decides what `JSON.stringify` writes for an object.
const TO_JSON: &str = "toJSON";

/// What a form or a query can do without another name in it. Another method may add one.
fn leaves_the_names(method: &str) -> bool {
    matches!(
        method,
        "get"
            | "getAll"
            | "has"
            | "keys"
            | "values"
            | "entries"
            | "sort"
            | "toString"
            | "getHeaders"
    )
}

/// The names given to `append` and `set` on the form behind the name at `at`.
fn appended(program: &Program<'_>, at: At) -> Fields {
    let Value::Code(made) = program.value(at) else {
        return Fields::not_shown();
    };
    let mut fields = Fields::none();
    for one in &uses_of_made(program, made).uses {
        match (one.path.as_slice(), one.act) {
            ([], Act::Copied) => {}
            ([_], Act::Called(call)) if one.path == ["append"] || one.path == ["set"] => {
                let first = program.module(call.file).and_then(|module| {
                    let first = module.arguments(call.node).first().copied()?;
                    let tree = &module.tree;
                    tree.is(first, "string")
                        .then(|| plain_key(tree.text(first)))
                });
                match first {
                    Some(name) => fields.add(name),
                    None => fields.complete = false,
                }
            }
            ([method], Act::Called(_)) if leaves_the_names(method) => {}
            _ => fields.complete = false,
        }
    }
    fields
}
