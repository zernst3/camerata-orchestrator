//! What a schema says about one field beyond its name: whether the code may find nothing there,
//! what kind of value it is, and which values are allowed.

use std::collections::BTreeSet;

use super::choices;
use super::objects::{constant, members, object};
use super::schema::{field_of, is_zod, made_value, method, zod, MAX_CHAIN};
use crate::client_server::syntax::{At, Program, Value};
use crate::tool_ends::form::{About, ValueKind};

/// What a zod value says: `z.enum(["asc", "desc"]).optional()`.
pub(super) fn of_zod(program: &Program<'_>, value: At) -> About {
    let mut may_miss = false;
    // A default stands in, or the code gets something else than the model gave.
    let mut is_filled = false;
    let mut is_made_over = false;
    let mut never_refuses = false;
    let mut at = value;
    let mut about = About::default();
    for _ in 0..MAX_CHAIN {
        if let Some((on, key)) = field_of(program, at) {
            let known = zod(program, on).and_then(|fields| fields.about.get(key).cloned());
            about = known.unwrap_or_default();
            may_miss |= about.may_miss;
            break;
        }
        let Value::Code(call) = made_value(program, at) else {
            return About::default();
        };
        let Some((on, name)) = method(program, call) else {
            return About::default();
        };
        if let Value::Outside(outside) = program.value(on) {
            if !is_zod(outside.specifier) {
                return About::default();
            }
            let first = program
                .module(call.file)
                .and_then(|m| m.arguments(call.node).first().copied())
                .map(|node| At { node, ..call });
            if let ("optional" | "nullable" | "nullish", Some(inner)) = (name, first) {
                may_miss = true;
                at = inner;
                continue;
            }
            about = if outside.path.contains(&"iso") {
                of(ValueKind::Text)
            } else {
                base(program, name, call, first)
            };
            about.takes_all = outside.path.contains(&"coerce");
            break;
        }
        match name {
            "optional" | "nullish" | "nullable" => may_miss = true,
            // It never refuses.
            "catch" => (is_filled, never_refuses) = (true, true),
            "default" | "prefault" => is_filled = true,
            "transform" | "pipe" | "or" | "and" | "overwrite" | "unwrap" => is_made_over = true,
            _ => {}
        }
        at = on;
    }
    if is_made_over {
        return About::default();
    }
    about.may_miss = may_miss && !is_filled;
    about.takes_all |= never_refuses;
    about
}

fn of(kind: ValueKind) -> About {
    About {
        kind: Some(kind),
        ..About::default()
    }
}

fn one_of(values: Option<BTreeSet<String>>) -> About {
    About {
        kind: Some(ValueKind::Text),
        values,
        ..About::default()
    }
}

/// What `z.<name>(first)` takes.
fn base(program: &Program<'_>, name: &str, call: At, first: Option<At>) -> About {
    match name {
        "string" | "email" | "url" | "uuid" | "guid" | "cuid" | "cuid2" | "ulid" | "nanoid"
        | "base64" => of(ValueKind::Text),
        "number" | "int" | "float32" | "float64" | "int32" | "uint32" => of(ValueKind::Number),
        "boolean" => of(ValueKind::YesOrNo),
        "array" | "tuple" => of(ValueKind::List),
        "record" => of(ValueKind::Object(None)),
        "object" | "strictObject" => {
            let fields = zod(program, call).filter(|fields| fields.whole);
            of(ValueKind::Object(
                fields.map(|fields| fields.needed.into_keys().collect()),
            ))
        }
        // zod 4 takes an `enum` of the language here as well.
        "enum" | "nativeEnum" => match first
            .and_then(|list| texts(program, list).or_else(|| choices::of_enum(program, list)))
        {
            Some(values) => one_of(Some(values)),
            // The values of a list or an object that is not shown.
            None => About::default(),
        },
        "literal" => match first.and_then(|text| constant(program, text)) {
            Some(text) => one_of(Some(BTreeSet::from([text]))),
            None => About::default(),
        },
        _ => About::default(),
    }
}

/// Every text of a list the code writes out in full.
pub(super) fn texts(program: &Program<'_>, at: At) -> Option<BTreeSet<String>> {
    let Value::Code(list) = program.value(at) else {
        return None;
    };
    let tree = &program.module(list.file)?.tree;
    if tree.is(list.node, "call_expression") {
        return choices::of_values(program, list);
    }
    if !tree.is(list.node, "array") {
        return None;
    }
    let items = tree.children(list.node);
    items
        .map(|node| constant(program, At { node, ..list }))
        .collect()
}

/// What `{ type: "string", enum: [...] }` says. `may_miss`: the schema does not ask for the field.
pub(super) fn of_json(program: &Program<'_>, value: At, may_miss: bool) -> About {
    let mut about = About {
        may_miss,
        ..About::default()
    };
    let Some(schema) = object(program, value) else {
        return about;
    };
    let parts = members(program, schema);
    let Some(kind) = parts.get("type").and_then(|kind| constant(program, kind)) else {
        return about;
    };
    about.kind = match kind.as_str() {
        "string" => Some(ValueKind::Text),
        "number" | "integer" => Some(ValueKind::Number),
        "boolean" => Some(ValueKind::YesOrNo),
        "array" => Some(ValueKind::List),
        // Its own fields may be more than it lists.
        "object" => Some(ValueKind::Object(None)),
        _ => None,
    };
    if about.kind == Some(ValueKind::Text) {
        about.values = parts.get("enum").and_then(|list| texts(program, list));
    }
    about
}
