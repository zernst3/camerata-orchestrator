//! The fields a schema names: a JSON schema written as an object, or a zod object.

use crate::client_server::syntax::{At, Program, Value};
use crate::tool_ends::form::DescribedFields;

use super::objects::{constant, members, object};

/// Calls followed along one zod chain, and schemas inside one another.
const MAX_CHAIN: usize = 16;

/// Keys of a JSON schema that say nothing about which fields there are.
const PLAIN_KEYS: &[&str] = &[
    "type",
    "properties",
    "required",
    "additionalProperties",
    "description",
    "title",
    "examples",
    "default",
    "$schema",
    "$id",
    "$defs",
    "definitions",
    "strict",
];

/// The fields of what a tool's description holds as its schema.
pub(super) fn fields(program: &Program<'_>, at: At) -> DescribedFields {
    match program.value(at) {
        Value::Code(code) => match program.kind(code) {
            "object" => json(program, code),
            "call_expression" => converted(program, code).map_or_else(
                || zod(program, code).unwrap_or_else(DescribedFields::not_shown),
                |schema| zod(program, schema).unwrap_or_else(DescribedFields::not_shown),
            ),
            "null" => DescribedFields::none(),
            _ => DescribedFields::not_shown(),
        },
        _ => DescribedFields::not_shown(),
    }
}

/// Whether an expression is a schema of the fields of an object, not any other value a key of the
/// same name may hold.
pub(super) fn is_schema(program: &Program<'_>, at: At) -> bool {
    match program.value(at) {
        Value::Code(code) if program.kind(code) == "object" => {
            let members = members(program, code);
            members.get("properties").is_some()
                || members
                    .get("type")
                    .is_some_and(|t| constant(program, t).as_deref() == Some("object"))
        }
        Value::Code(code) => program.kind(code) == "call_expression",
        Value::Absent => false,
        _ => true,
    }
}

fn json(program: &Program<'_>, schema: At) -> DescribedFields {
    let parts = members(program, schema);
    let mut fields = DescribedFields {
        whole: parts.whole && parts.list.iter().all(|(key, _)| PLAIN_KEYS.contains(key)),
        ..DescribedFields::none()
    };
    if let Some(properties) = parts.get("properties") {
        match object(program, properties) {
            Some(properties) => {
                let named = members(program, properties);
                fields.whole &= named.whole;
                for (key, _) in named.list {
                    fields.needed.insert(key.to_string(), false);
                }
            }
            None => fields.whole = false,
        }
    }
    if let Some(more) = parts.get("additionalProperties") {
        fields.whole &= program.text(more) == "false";
    }
    if let Some(required) = parts.get("required") {
        for name in texts(program, required) {
            fields.needed.insert(name, true);
        }
    }
    fields
}

/// The texts of a list the code writes out. One that is not shown is left out: the field is then
/// taken as one the model may leave out.
fn texts(program: &Program<'_>, at: At) -> Vec<String> {
    let Value::Code(list) = program.value(at) else {
        return Vec::new();
    };
    let Some(module) = program.module(list.file) else {
        return Vec::new();
    };
    if !module.tree.is(list.node, "array") {
        return Vec::new();
    }
    let items = module.tree.children(list.node).map(|node| At {
        file: list.file,
        node,
    });
    items.filter_map(|item| constant(program, item)).collect()
}

/// The zod schema in `z.toJSONSchema(schema)` or `zodToJsonSchema(schema)`.
fn converted(program: &Program<'_>, call: At) -> Option<At> {
    let module = program.module(call.file)?;
    let callee = module.tree.child(call.node, "function")?;
    let Value::Outside(outside) = program.value(At {
        file: call.file,
        node: callee,
    }) else {
        return None;
    };
    let converts = match outside.path.last() {
        Some(&"toJSONSchema") => is_zod(outside.specifier),
        Some(&"zodToJsonSchema" | &"default") => outside.specifier == "zod-to-json-schema",
        _ => false,
    };
    let first = module.arguments(call.node).first().copied()?;
    converts.then_some(At {
        file: call.file,
        node: first,
    })
}

fn is_zod(specifier: &str) -> bool {
    specifier == "zod" || specifier.starts_with("zod/")
}

/// The object and the method of `object.method(...)`.
fn method<'s>(program: &Program<'s>, call: At) -> Option<(At, &'s str)> {
    let tree = &program.module(call.file)?.tree;
    if !tree.is(call.node, "call_expression") {
        return None;
    }
    let callee = tree.child(call.node, "function")?;
    if !tree.is(callee, "member_expression") {
        return None;
    }
    let on = tree.child(callee, "object")?;
    let name = tree.child(callee, "property")?;
    Some((
        At {
            file: call.file,
            node: on,
        },
        tree.text(name),
    ))
}

/// The fields of a zod object, or `None` when the expression is no zod object.
pub(super) fn zod(program: &Program<'_>, schema: At) -> Option<DescribedFields> {
    zod_in(program, schema, MAX_CHAIN)
}

fn zod_in(program: &Program<'_>, schema: At, left: usize) -> Option<DescribedFields> {
    let left = left.checked_sub(1)?;
    let Value::Code(call) = program.value(schema) else {
        return None;
    };
    let (on, name) = method(program, call)?;
    let first = program.module(call.file).and_then(|m| {
        m.arguments(call.node).first().map(|node| At {
            file: call.file,
            node: *node,
        })
    });
    if let Value::Outside(outside) = program.value(on) {
        if !is_zod(outside.specifier) {
            return None;
        }
        let mut fields = DescribedFields::none();
        match name {
            "object" | "strictObject" => {}
            "looseObject" => fields.whole = false,
            _ => return None,
        }
        shape(program, first, &mut fields);
        return Some(fields);
    }
    let mut fields = zod_in(program, on, left)?;
    match name {
        "extend" | "safeExtend" => shape(program, first, &mut fields),
        "merge" => match first.and_then(|other| zod_in(program, other, left)) {
            Some(other) => {
                fields.whole &= other.whole;
                fields.needed.extend(other.needed);
            }
            None => fields.whole = false,
        },
        "partial" => match first {
            None => fields
                .needed
                .values_mut()
                .for_each(|needed| *needed = false),
            Some(_) => fields.whole = false,
        },
        "omit" | "pick" => match first.and_then(|at| object(program, at)) {
            Some(keys) => {
                let keys = members(program, keys);
                fields.whole &= keys.whole;
                let is_named = |key: &str| keys.get(key).is_some();
                fields
                    .needed
                    .retain(|key, _| is_named(key) == (name == "pick"));
            }
            None => return Some(DescribedFields::not_shown()),
        },
        "strict" | "strip" | "describe" | "refine" | "superRefine" | "readonly" | "brand"
        | "check" | "meta" | "register" => {}
        "passthrough" | "loose" | "catchall" => fields.whole = false,
        // The chain does something else to the object (`or`), so its fields say nothing.
        _ => return Some(DescribedFields::not_shown()),
    }
    Some(fields)
}

/// Add the keys of a zod shape.
fn shape(program: &Program<'_>, shape: Option<At>, fields: &mut DescribedFields) {
    let Some(shape) = shape.and_then(|at| object(program, at)) else {
        fields.whole = false;
        return;
    };
    let named = members(program, shape);
    fields.whole &= named.whole;
    for (key, value) in named.list {
        fields
            .needed
            .insert(key.to_string(), !may_be_left_out(program, value));
    }
}

/// Whether a zod value takes a key that is missing.
fn may_be_left_out(program: &Program<'_>, value: At) -> bool {
    let mut at = value;
    for _ in 0..MAX_CHAIN {
        let Value::Code(call) = program.value(at) else {
            return false;
        };
        let Some((on, name)) = method(program, call) else {
            return false;
        };
        if matches!(
            name,
            "optional" | "nullish" | "default" | "catch" | "prefault" | "any" | "unknown"
        ) {
            return true;
        }
        at = on;
    }
    false
}
