//! The fields a schema asks for: zod and the JSON schemas of Fastify.

use std::collections::HashSet;

use super::super::reply::Style;
use crate::client_server::app::fields::keys;
use crate::client_server::app::request::member_call;
use crate::client_server::app::slot::{slot, Slot};
use crate::client_server::fields::Fields;
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::syntax::{plain_key, At, Program, Value};

/// What a schema beside the handler declares.
#[derive(Default)]
pub(super) struct Declared {
    pub(super) needs: Option<Fields>,
    pub(super) gives: Option<Fields>,
}

/// The schemas in the arguments a handler was registered with.
pub(super) fn declared(program: &Program<'_>, style: Style, arguments: &[At]) -> Declared {
    let mut found = Declared::default();
    for argument in arguments {
        match style {
            // `zValidator("json", schema)`.
            Style::Hono => {
                if let Some(schema) = validated(program, *argument) {
                    found.needs = Some(required_by(program, schema));
                }
            }
            // `{ schema: { body, response } }`.
            Style::Fastify => {
                let Slot::Code(schema) = slot(program, *argument, "schema") else {
                    continue;
                };
                // The handler gets a wrong body too, and decides itself.
                let is_refused =
                    matches!(slot(program, *argument, "attachValidation"), Slot::Absent);
                if let Slot::Code(body) = slot(program, schema, "body") {
                    found.needs = Some(if is_refused {
                        json_required(program, body)
                    } else {
                        Fields::not_shown()
                    });
                }
                if let Slot::Code(response) = slot(program, schema, "response") {
                    found.gives = given_by(program, response);
                }
            }
            Style::Express | Style::Web => {}
        }
    }
    found
}

/// The schema in `zValidator("json", schema)`.
fn validated(program: &Program<'_>, argument: At) -> Option<At> {
    let Value::Code(call) = program.value(argument) else {
        return None;
    };
    let module = program.module(call.file)?;
    let function = module.tree.child(call.node, "function")?;
    let is_validator = matches!(
        program.value(At { file: call.file, node: function }),
        Value::Outside(o) if o.specifier == "@hono/zod-validator"
    );
    let inner = module.arguments(call.node);
    let [target, schema, ..] = inner.as_slice() else {
        return None;
    };
    let is_body = matches!(plain_key(module.tree.text(*target)), "json" | "form");
    (is_validator && is_body).then_some(At {
        file: call.file,
        node: *schema,
    })
}

/// The answers a Fastify schema lists: every one that is no error. What it does not list is sent
/// as the handler wrote it, so only `2xx` and `default` say that these are all.
fn given_by(program: &Program<'_>, response: At) -> Option<Fields> {
    let Value::Code(at) = program.value(response) else {
        return None;
    };
    let module = program.module(at.file)?;
    let tree = &module.tree;
    if !tree.is(at.node, "object") {
        return None;
    }
    let mut fields = Fields::none();
    let mut lists_all = false;
    let mut any = false;
    for member in tree.children(at.node) {
        let (Some(code), Some(schema)) = (tree.child(member, "key"), tree.child(member, "value"))
        else {
            fields.complete = false;
            continue;
        };
        let code = plain_key(tree.text(code));
        if !code.starts_with('2') && code != "default" {
            continue;
        }
        any = true;
        lists_all |= matches!(code, "2xx" | "2XX" | "default");
        let schema = At {
            file: at.file,
            node: schema,
        };
        fields.extend(&json_properties(program, schema));
    }
    let is_one = tree.children(at.node).count() == 1;
    fields.complete &= lists_all || is_one;
    any.then_some(fields)
}

/// `required: ["a", "b"]` of a JSON schema. A field with a `default` is filled in, so a request
/// may do without it.
fn json_required(program: &Program<'_>, schema: At) -> Fields {
    let mut fields = required_here(program, schema);
    fields.complete &= has_no_other_part(program, schema);
    fields
}

/// Whether a JSON schema is written in one place, with no part that adds fields.
fn has_no_other_part(program: &Program<'_>, schema: At) -> bool {
    [
        "$ref",
        "allOf",
        "anyOf",
        "oneOf",
        "if",
        "dependentRequired",
        "content",
    ]
    .iter()
    .all(|key| matches!(slot(program, schema, key), Slot::Absent))
}

fn required_here(program: &Program<'_>, schema: At) -> Fields {
    match slot(program, schema, "required") {
        Slot::Absent if is_object(program, schema) => Fields::none(),
        Slot::Code(at) => {
            let Value::Code(list) = program.value(at) else {
                return Fields::not_shown();
            };
            let Some(module) = program.module(list.file) else {
                return Fields::not_shown();
            };
            if !module.tree.is(list.node, "array") {
                return Fields::not_shown();
            }
            let properties = slot(program, schema, "properties");
            let mut fields = Fields::none();
            for item in module.tree.children(list.node) {
                if !module.tree.is(item, "string") {
                    fields.complete = false;
                    continue;
                }
                let name = plain_key(module.tree.text(item));
                let is_filled = match &properties {
                    Slot::Absent => Some(false),
                    Slot::Code(at) => match slot(program, *at, name) {
                        Slot::Absent => Some(false),
                        Slot::Code(one) => match slot(program, one, "default") {
                            Slot::Absent => Some(false),
                            Slot::Code(_) => Some(true),
                            _ => None,
                        },
                        _ => None,
                    },
                    _ => None,
                };
                match is_filled {
                    Some(false) => fields.add(name),
                    Some(true) => {}
                    None => fields.complete = false,
                }
            }
            fields
        }
        // `Type.Object({ ... })` and a schema from elsewhere.
        _ => Fields::not_shown(),
    }
}

fn is_object(program: &Program<'_>, at: At) -> bool {
    matches!(program.value(at), Value::Code(o) if program.kind(o) == "object")
}

fn json_properties(program: &Program<'_>, schema: At) -> Fields {
    let mut fields = match slot(program, schema, "properties") {
        Slot::Code(at) => {
            let (names, complete) = keys(program, at);
            Fields { names, complete }
        }
        _ => return Fields::not_shown(),
    };
    fields.complete &= has_no_other_part(program, schema);
    fields.complete &= ["additionalProperties", "patternProperties"]
        .iter()
        .all(|key| match slot(program, schema, key) {
            Slot::Absent => true,
            Slot::Code(at) => program.text(at) == "false",
            _ => false,
        });
    fields
}

/// The keys a zod object needs: those that are not optional and have no default.
pub(crate) fn required_by(program: &Program<'_>, schema: At) -> Fields {
    let mut at = schema;
    let mut fields = Fields::none();
    // The outer `extend` replaces a key of the inner object.
    let mut decided: HashSet<String> = HashSet::new();
    for _ in 0..MAX_FOLLOW {
        let Value::Code(call) = program.value(at) else {
            return Fields::not_shown();
        };
        let Some((object, member)) = member_call(program, call) else {
            return Fields::not_shown();
        };
        let argument = program.module(call.file).and_then(|m| {
            m.arguments(call.node).first().map(|node| At {
                file: call.file,
                node: *node,
            })
        });
        match member {
            "object" | "strictObject" | "looseObject" => {
                if !is_zod(&program.value(object)) {
                    return Fields::not_shown();
                }
                add_required(program, argument, &mut fields, &mut decided);
                return fields;
            }
            "extend" | "safeExtend" => {
                if !add_required(program, argument, &mut fields, &mut decided) {
                    // A key that is not shown may replace one further in.
                    return fields;
                }
            }
            // Every key further in may be left out, or those that are named.
            "partial" => {
                fields.complete &= argument.is_none();
                return fields;
            }
            "strict" | "passthrough" | "strip" | "describe" | "refine" | "superRefine"
            | "transform" | "readonly" | "brand" | "loose" | "catchall" | "check" | "meta" => {}
            _ => return Fields::not_shown(),
        }
        at = object;
    }
    Fields::not_shown()
}

/// Whether a value is the `z` of zod. Other packages with an `object` of the same shape let
/// every field be left out unless it says `required()`.
fn is_zod(value: &Value<'_>) -> bool {
    matches!(value, Value::Outside(o)
        if o.specifier == "zod" || o.specifier.starts_with("zod/")
            || o.specifier == "@hono/zod-openapi")
}

/// Add what one shape needs. False when it may have a key that is not shown.
fn add_required(
    program: &Program<'_>,
    shape: Option<At>,
    fields: &mut Fields,
    decided: &mut HashSet<String>,
) -> bool {
    let shape = match shape.map(|at| program.value(at)) {
        Some(Value::Code(shape)) if program.kind(shape) == "object" => shape,
        _ => {
            fields.complete = false;
            return false;
        }
    };
    let Some(module) = program.module(shape.file) else {
        fields.complete = false;
        return false;
    };
    let tree = &module.tree;
    let mut shows_keys = true;
    let mut own = HashSet::new();
    for member in tree.children(shape.node) {
        let key = tree
            .child(member, "key")
            .filter(|k| !tree.is(*k, "computed_property_name"));
        let (Some(key), Some(value)) = (key, tree.child(member, "value")) else {
            fields.complete = false;
            shows_keys = false;
            continue;
        };
        let key = plain_key(tree.text(key));
        own.insert(key.to_string());
        if decided.contains(key) {
            continue;
        }
        let value = At {
            file: shape.file,
            node: value,
        };
        match may_be_left_out(program, value) {
            Some(false) => fields.add(key),
            Some(true) => {}
            // A schema from elsewhere: whether it is optional is not shown.
            None => fields.complete = false,
        }
    }
    decided.extend(own);
    shows_keys
}

/// Whether a zod value accepts a key that is left out, or `None` when it is not shown.
fn may_be_left_out(program: &Program<'_>, value: At) -> Option<bool> {
    let mut at = value;
    let mut is_coerced = false;
    for _ in 0..MAX_FOLLOW * 2 {
        let Value::Code(call) = program.value(at) else {
            return None;
        };
        let (object, member) = member_call(program, call)?;
        if matches!(
            member,
            "optional" | "nullish" | "default" | "catch" | "prefault"
        ) {
            return Some(true);
        }
        let inner = program.value(object);
        // The start of the chain: `z.string()`, `z.coerce.number()`.
        if let Value::Outside(o) = &inner {
            is_coerced |= o.path.last() == Some(&"coerce");
            if !is_zod(&inner) {
                return None;
            }
            return match member {
                // `z.coerce.string()` makes a text of nothing too.
                "string" | "boolean" if is_coerced => Some(true),
                "any" | "unknown" | "undefined" | "void" => Some(true),
                "string" | "number" | "boolean" | "bigint" | "date" | "enum" | "nativeEnum"
                | "object" | "strictObject" | "looseObject" | "array" | "tuple" | "record"
                | "map" | "set" | "email" | "uuid" | "url" | "int" | "iso" | "cuid" | "cuid2"
                | "ulid" | "nanoid" | "discriminatedUnion" => Some(false),
                _ => None,
            };
        }
        if !keeps_need(member) {
            return None;
        }
        match inner {
            Value::Code(inner) if program.kind(inner) == "call_expression" => at = inner,
            _ => return None,
        }
    }
    None
}

/// The methods of zod that keep a value as needed as it was.
fn keeps_need(member: &str) -> bool {
    matches!(
        member,
        "min"
            | "max"
            | "length"
            | "email"
            | "url"
            | "uuid"
            | "cuid"
            | "cuid2"
            | "ulid"
            | "nanoid"
            | "regex"
            | "startsWith"
            | "endsWith"
            | "includes"
            | "datetime"
            | "date"
            | "time"
            | "ip"
            | "trim"
            | "toLowerCase"
            | "toUpperCase"
            | "int"
            | "positive"
            | "negative"
            | "nonnegative"
            | "nonpositive"
            | "finite"
            | "safe"
            | "multipleOf"
            | "gt"
            | "gte"
            | "lt"
            | "lte"
            | "nonempty"
            | "nullable"
            | "refine"
            | "superRefine"
            | "transform"
            | "describe"
            | "meta"
            | "brand"
            | "readonly"
            | "check"
            | "strict"
            | "passthrough"
            | "strip"
            | "loose"
            | "extend"
            | "partial"
            | "pick"
            | "omit"
    )
}
