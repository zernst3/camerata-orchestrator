//! The fields a schema names: a JSON schema written as an object, or a zod object.

use std::collections::BTreeSet;

use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Program, Value};
use crate::tool_ends::form::DescribedFields;
use crate::tool_ends::words::gives_by_name;

use super::about;
use super::makers::{self, Schema};
use super::named::named;
use super::objects::{constant, either, members, object, pattern_of_rest, Members};
use super::schema_helper;
use super::shapes;
use crate::tool_ends::parts::SCHEMAS;

/// Calls followed along one zod chain, and schemas inside one another.
pub(super) const MAX_CHAIN: usize = 16;

/// Methods of a zod object that leave its fields as they are.
pub(super) const KEEPS_FIELDS: &[&str] = &[
    "strict", "strip", "describe", "readonly", "brand", "meta", "register", "openapi",
];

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
    fields_in(program, at, MAX_CHAIN).unwrap_or_else(DescribedFields::not_shown)
}

/// The same for a value that may be no schema at all. `None`: it is none, or it is not shown.
pub(super) fn fields_shown(program: &Program<'_>, at: At) -> Option<DescribedFields> {
    if let Some(parts) = object(program, at).map(|object| (object, members(program, object))) {
        let (object, parts) = parts;
        let kind = parts.get("type").and_then(|at| constant(program, at));
        let is_json = parts.get("properties").is_some() || kind.as_deref() == Some("object");
        if !is_json && (parts.list.is_empty() || !is_shape(program, object)) {
            return None;
        }
    }
    fields_in(program, at, MAX_CHAIN).filter(|fields| fields.whole || !fields.needed.is_empty())
}

fn fields_in(program: &Program<'_>, at: At, left: usize) -> Option<DescribedFields> {
    let left = left.checked_sub(1)?;
    let Value::Code(code) = program.value(at) else {
        return match of_a_tool(program, at, left) {
            Some(fields) => Some(fields),
            None => shape_in(program, at, left),
        };
    };
    let tree = &program.module(code.file)?.tree;
    let here = |node| At { node, ..code };
    match tree.kind(code.node) {
        "object" if is_shape(program, code) => {
            let mut fields = DescribedFields::none();
            shape(program, Some(code), &mut fields);
            Some(fields)
        }
        "object" => Some(json(program, code)),
        "null" => Some(DescribedFields::none()),
        "ternary_expression" => {
            let sides = ["consequence", "alternative"].map(|f| tree.child(code.node, f));
            let sides = sides.into_iter().flatten().map(here);
            one_of(sides.map(|side| fields_in(program, side, left)))
        }
        "call_expression" => {
            if let Some(schema) = converted(program, code) {
                return fields_in(program, schema, left);
            }
            if let Some(fields) = zod_in(program, code, left) {
                return Some(fields);
            }
            if let Some(fields) = shapes::fields(program, code, left) {
                return Some(fields);
            }
            if let Some(parts) = schema_helper::filled(program, code) {
                return Some(json_of(program, parts));
            }
            // `schemaFor(model)`: one of those it gives back.
            let returns = program.returns(program.callee(code)?);
            one_of(returns.into_iter().map(|at| {
                let made = made_of(program, code, at);
                made.map_or_else(
                    || fields_in(program, at, left),
                    |from| fields_in(program, from, left),
                )
            }))
        }
        "class_declaration" | "class" => shapes::fields(program, code, left),
        _ => None,
    }
}

/// The shape or the schema that `call` gives to a function which only wraps it up:
/// `z.object(shape).meta({ .. })`. `returned` is what the function gives back.
fn made_of(program: &Program<'_>, call: At, returned: At) -> Option<At> {
    let mut at = returned;
    for _ in 0..MAX_CHAIN {
        if let Value::Param(file, param) = program.value(at) {
            let is_its_own = program.callee(call)
                == Some(At {
                    file,
                    node: param.function,
                });
            let arguments = program.module(call.file)?.arguments(call.node);
            let given = arguments.get(param.index).filter(|_| is_its_own)?;
            let is_plain = param.path.is_empty() && param.default.is_none();
            return is_plain.then_some(At {
                node: *given,
                ..call
            });
        }
        let Value::Code(link) = program.value(at) else {
            return None;
        };
        // `toParameters(schema)` turns it into another form.
        if let Some(schema) = converted(program, link) {
            at = schema;
            continue;
        }
        let (on, name) = method(program, link)?;
        at = match name {
            "object" | "strictObject" if is_zod_value(program, on) => {
                let node = *program.module(link.file)?.arguments(link.node).first()?;
                At { node, ..link }
            }
            name if KEEPS_FIELDS.contains(&name) => on,
            _ => return None,
        };
    }
    None
}

/// The shape in `z.object(shape)`.
pub(super) fn shape_in_call(program: &Program<'_>, schema: At) -> Option<At> {
    let Value::Code(call) = program.value(schema) else {
        return None;
    };
    let (on, method) = method(program, call)?;
    let is_it = matches!(method, "object" | "strictObject") && is_zod_value(program, on);
    let arguments = program.module(call.file)?.arguments(call.node);
    let shape = arguments.first().filter(|_| is_it)?;
    Some(At {
        node: *shape,
        ..call
    })
}

/// The fields of `search.inputSchema`, where `search` is a tool that a library made, or that a
/// function of the repository gives back.
fn of_a_tool(program: &Program<'_>, at: At, left: usize) -> Option<DescribedFields> {
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let member = module.bare(at.node);
    if !tree.is(member, "member_expression")
        || !SCHEMAS.contains(&tree.text(tree.child(member, "property")?))
    {
        return None;
    }
    let tool = At {
        node: tree.child(member, "object")?,
        ..at
    };
    schema_of_a_tool(program, tool, left)
}

fn schema_of_a_tool(program: &Program<'_>, tool: At, left: usize) -> Option<DescribedFields> {
    let left = left.checked_sub(1)?;
    let Value::Code(call) = program.value(tool) else {
        return None;
    };
    if program.kind(call) != "call_expression" {
        return None;
    }
    if let Some(made) = makers::made(program, call) {
        return match made.schema {
            Schema::At(schema) => fields_in(program, schema, left),
            _ => None,
        };
    }
    let returns = program.returns(program.callee(call)?);
    let schemas = returns.into_iter();
    one_of(schemas.map(|at| schema_of_a_tool(program, at, left)))
}

/// The fields when the code takes one of several schemas. A field that one of them lacks may be
/// missing. `None` when one is not shown.
pub(super) fn one_of(
    schemas: impl Iterator<Item = Option<DescribedFields>>,
) -> Option<DescribedFields> {
    let mut all: Option<DescribedFields> = None;
    for one in schemas {
        let one = one?;
        all = Some(match all {
            None => one,
            Some(mut known) => {
                known.whole &= one.whole;
                known.takes_more |= one.takes_more;
                for (key, needed) in &mut known.needed {
                    *needed &= one.needed.get(key) == Some(&true);
                }
                // What only one of them says about a value is not always true.
                known.about.retain(|key, about| {
                    about.may_miss = false;
                    one.about.get(key).is_some_and(|other| {
                        other.kind == about.kind && other.values == about.values
                    })
                });
                for key in one.needed.into_keys() {
                    known.needed.entry(key).or_insert(false);
                }
                known
            }
        });
    }
    all
}

/// The zod object in `schema.shape`.
fn shape_of(program: &Program<'_>, at: At) -> Option<At> {
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let node = module.bare(at.node);
    let is_shape = tree.is(node, "member_expression")
        && tree
            .child(node, "property")
            .is_some_and(|p| tree.text(p) == "shape");
    let on = tree.child(node, "object").filter(|_| is_shape)?;
    Some(At { node: on, ..at })
}

/// Whether an object holds a zod value for each field: `{ id: z.string() }`.
fn is_shape(program: &Program<'_>, object: At) -> bool {
    let parts = members(program, object);
    let is_json = |key: &str| parts.get(key).is_some_and(|at| !is_zod_value(program, at));
    !is_json("properties")
        && !is_json("type")
        && !is_json("$ref")
        && (parts.list.iter().any(|(_, at)| is_zod_value(program, *at)) || parts.list.is_empty())
}

/// The zod object and the key in `schema.shape.id`.
pub(super) fn field_of<'s>(program: &Program<'s>, at: At) -> Option<(At, &'s str)> {
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let node = module.bare(at.node);
    if !tree.is(node, "member_expression") {
        return None;
    }
    let on = tree.child(node, "object")?;
    let key = tree.child(node, "property")?;
    let on = shape_of(program, At { node: on, ..at })?;
    Some((on, tree.text(key)))
}

/// What an expression stands for, through a function of the repository that makes one value:
/// `lenientText()`.
pub(super) fn made_value<'s>(program: &Program<'s>, at: At) -> Value<'s> {
    let mut value = program.value(at);
    for _ in 0..MAX_CHAIN {
        let Value::Code(call) = &value else {
            break;
        };
        let returns = match program.kind(*call) {
            "call_expression" => program
                .callee(*call)
                .map(|made_by| program.returns(made_by)),
            _ => None,
        };
        let Some([only]) = returns.as_deref() else {
            break;
        };
        value = program.value(*only);
    }
    value
}

/// The value inside `z.preprocess(change, inner)`.
pub(super) fn preprocessed(program: &Program<'_>, call: At) -> Option<At> {
    let (on, name) = method(program, call)?;
    let is_it = name == "preprocess"
        && matches!(program.value(on), Value::Outside(outside) if is_zod(outside.specifier));
    let arguments = program.module(call.file)?.arguments(call.node);
    let node = *arguments.get(1).filter(|_| is_it)?;
    Some(At { node, ..call })
}

/// `counted(name, schema)`, a function of the repository that gives back
/// `{ "~standard": { ...schema["~standard"], validate } }`: the same schema, which says who failed.
fn standard_around(program: &Program<'_>, call: At) -> Option<At> {
    const STANDARD: &str = "~standard";
    let function = program.callee(call)?;
    let returned = program.returns(function);
    let [only] = returned.as_slice() else {
        return None;
    };
    let around = members(program, object(program, *only)?).get(STANDARD)?;
    let module = program.module(function.file)?;
    let tree = &module.tree;
    let around = object(program, around).filter(|around| around.file == function.file)?;
    // What is kept of the schema stands in the object, and it still checks.
    tree.children(around.node)
        .find(|part| tree.is(*part, "spread_element"))?;
    let body = tree.child(function.node, "body")?;
    tree.text(body).contains(".validate(").then_some(())?;
    let mut schemas = tree.subtree(body).filter_map(|node| {
        let is_it = tree.is(node, "subscript_expression")
            && plain_key(tree.text(tree.child(node, "index")?)) == STANDARD;
        let on = tree.child(node, "object").filter(|_| is_it)?;
        match program.value(At {
            node: on,
            ..function
        }) {
            Value::Param(file, param) if param.path.is_empty() => {
                (file == function.file && param.function == function.node).then_some(param.index)
            }
            _ => None,
        }
    });
    let index = schemas.next()?;
    let arguments = program.module(call.file)?.arguments(call.node);
    let node = *arguments
        .get(index)
        .filter(|_| schemas.all(|i| i == index))?;
    Some(At { node, ..call })
}

/// Whether an expression is a chain that starts at zod: `z.string().min(1)`.
pub(super) fn is_zod_value(program: &Program<'_>, value: At) -> bool {
    let mut at = value;
    for _ in 0..MAX_CHAIN {
        match made_value(program, at) {
            Value::Outside(outside) => return is_zod(outside.specifier),
            Value::Code(call) => match method(program, call) {
                Some((on, _)) => at = on,
                None => return false,
            },
            // `schema.shape.id`.
            _ => match field_of(program, at) {
                Some((on, _)) => at = on,
                None => return false,
            },
        }
    }
    false
}

/// Whether an object tells a page about a tool and names no field: `{ readOnlyHint: true }`.
pub(super) fn is_notes(program: &Program<'_>, at: At) -> bool {
    object(program, at).is_some_and(|object| {
        let parts = members(program, object).list;
        !parts.is_empty()
            && parts
                .iter()
                .all(|(key, _)| *key == "title" || key.ends_with("Hint"))
    })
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

pub(super) fn json(program: &Program<'_>, schema: At) -> DescribedFields {
    json_of(program, members(program, schema))
}

/// The same for the members of one.
pub(super) fn json_of(program: &Program<'_>, parts: Members<'_>) -> DescribedFields {
    let mut fields = DescribedFields {
        whole: parts.whole
            && parts.list.iter().all(|(key, at)| {
                let is_choice = matches!(*key, "anyOf" | "oneOf" | "allOf");
                PLAIN_KEYS.contains(key) || (is_choice && only_needs(program, *at, &parts))
            }),
        ..DescribedFields::none()
    };
    let needs_all = parts.get("required").is_some_and(|list| {
        let of = schema_helper::keys_of(program, list).unwrap_or(list);
        let of = object(program, of);
        of.is_some() && of == parts.get("properties").and_then(|at| object(program, at))
    });
    let needed = match parts.get("required") {
        Some(_) if needs_all => parts
            .get("properties")
            .and_then(|at| named(program, at))
            .map(|named| {
                let names = named.list.iter().map(|(key, _)| (*key).to_string());
                names.collect()
            }),
        Some(list) => about::texts(program, list),
        None => parts.whole.then(BTreeSet::new),
    };
    if let Some(properties) = parts.get("properties") {
        match named(program, properties) {
            Some(named) => {
                let at_times = named.at_times.into_iter();
                fields
                    .needed
                    .extend(at_times.map(|key| (key.to_string(), false)));
                fields.whole &= named.whole;
                for (key, at) in named.list {
                    fields.needed.insert(key.to_string(), false);
                    // A list of the needed ones that is not shown in full may name any.
                    let may_miss = needed
                        .as_ref()
                        .is_some_and(|needed| !needed.iter().any(|n| n == key));
                    let about = about::of_json(program, at, may_miss);
                    fields.about.insert(key.to_string(), about);
                }
            }
            None => fields.whole = false,
        }
    }
    // One of several must be there, so none of them is surely missing.
    if parts.list.iter().any(|(key, _)| key.ends_with("Of")) {
        let about = fields.about.values_mut();
        about.for_each(|about| about.may_miss = false);
    }
    if let Some(more) = parts.get("additionalProperties") {
        fields.takes_more = program.text(more) == "true";
        fields.whole &= matches!(program.text(more), "false" | "true");
    }
    let described = fields.needed.keys().cloned().collect();
    if let Some(required) = parts.get("required") {
        let needed = match needs_all {
            true => needed.into_iter().flatten().collect(),
            false => texts(program, required),
        };
        for name in needed {
            fields.needed.insert(name, true);
        }
    }
    fields.note_only_required(&described);
    fields
}

/// Whether every part of `anyOf: [{ required: ["id"] }, ..]` only says which of the fields in
/// `schema` must be there.
fn only_needs(program: &Program<'_>, at: At, schema: &Members<'_>) -> bool {
    let properties = schema.get("properties").and_then(|at| object(program, at));
    let Some(named) = properties.map(|at| members(program, at)) else {
        return false;
    };
    let Value::Code(list) = program.value(at) else {
        return false;
    };
    let Some(module) = program.module(list.file) else {
        return false;
    };
    module.tree.is(list.node, "array")
        && module.tree.children(list.node).all(|node| {
            let part = object(program, At { node, ..list }).map(|part| members(program, part));
            part.is_some_and(|part| {
                let is_known = |names: Vec<String>| names.iter().all(|n| named.get(n).is_some());
                let mut keys = part.list.iter();
                part.whole
                    && keys.all(|(key, at)| *key == "required" && is_known(texts(program, *at)))
            })
        })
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

/// The schema in `z.toJSONSchema(schema)`, `zodToJsonSchema(schema)` or `jsonSchema(schema)`.
pub(super) fn converted(program: &Program<'_>, call: At) -> Option<At> {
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
        Some(&"fromJsonSchema") => outside.specifier.starts_with("@modelcontextprotocol/"),
        Some(&"jsonSchema" | &"zodSchema" | &"asSchema") => gives_by_name(outside.specifier),
        _ => false,
    };
    let first = module.arguments(call.node).first().copied()?;
    converts.then_some(At {
        file: call.file,
        node: first,
    })
}

pub(super) fn is_zod(specifier: &str) -> bool {
    matches!(specifier, "zod" | "@hono/zod-openapi" | "astro/zod") || specifier.starts_with("zod/")
}

/// The object and the method of `object.method(...)`.
pub(super) fn method<'s>(program: &Program<'s>, call: At) -> Option<(At, &'s str)> {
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
    // `(isAdmin ? adminSchema : schema).parse(args)`.
    if program.kind(call) == "ternary_expression" {
        let tree = &program.module(call.file)?.tree;
        let sides = ["consequence", "alternative"].map(|field| tree.child(call.node, field));
        let sides = sides.into_iter().flatten().map(|node| At { node, ..call });
        return one_of(sides.map(|side| zod_in(program, side, left)));
    }
    // `z.preprocess(change, z.object({ .. }))`: the model is told of the inner one.
    if let Some(inner) = preprocessed(program, call) {
        return zod_in(program, inner, left);
    }
    if let Some(inner) = standard_around(program, call) {
        return zod_in(program, inner, left);
    }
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
            "union" | "discriminatedUnion" | "intersection" => {
                return several(program, call, name, left);
            }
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
        "merge" | "and" => match first.and_then(|other| zod_in(program, other, left)) {
            Some(other) => fields.add(other),
            None => fields.whole = false,
        },
        "partial" => match first {
            None => {
                let needed = fields.needed.values_mut();
                needed.for_each(|needed| *needed = false);
                // A default inside still fills it, and is not told apart here.
                let about = fields.about.values_mut();
                about.for_each(|about| about.may_miss = false);
            }
            Some(_) => fields.whole = false,
        },
        "omit" | "pick" => match first.and_then(|at| object(program, at)) {
            Some(keys) => {
                let keys = members(program, keys);
                fields.whole &= keys.whole;
                let is_named = |key: &str| keys.get(key).is_some();
                fields.retain(|key| is_named(key) == (name == "pick"));
            }
            None => return Some(DescribedFields::not_shown()),
        },
        // A check of the whole may ask for a field that may be left out by itself.
        "refine" | "superRefine" | "check" => {
            let about = fields.about.values_mut();
            about.for_each(|about| about.may_miss = false);
        }
        name if KEEPS_FIELDS.contains(&name) => {}
        "passthrough" | "loose" | "catchall" => fields.whole = false,
        // The chain does something else to the object (`or`), so its fields say nothing.
        _ => return Some(DescribedFields::not_shown()),
    }
    Some(fields)
}

/// `z.union([a, b])`, `z.discriminatedUnion("kind", [a, b])` and `z.intersection(a, b)`.
fn several(program: &Program<'_>, call: At, name: &str, left: usize) -> Option<DescribedFields> {
    let module = program.module(call.file)?;
    let arguments = module.arguments(call.node).into_iter();
    let mut arguments = arguments.map(|node| At { node, ..call });
    if name == "intersection" {
        let mut all = DescribedFields::none();
        for one in arguments {
            let one = zod_in(program, one, left)?;
            all.add(one);
        }
        return Some(all);
    }
    let Value::Code(list) = program.value(arguments.next_back()?) else {
        return None;
    };
    let tree = &program.module(list.file)?.tree;
    let items = tree.children(list.node).map(|node| At { node, ..list });
    // The arguments of a tool call are an object, so a text or a list beside one never fits.
    let items = items.filter(|item| !is_no_object(program, *item));
    one_of(items.map(|item| zod_in(program, item, left)))
}

/// `z.string().min(1)` or `z.array(..)`.
fn is_no_object(program: &Program<'_>, schema: At) -> bool {
    let mut at = schema;
    for _ in 0..MAX_CHAIN {
        let Value::Code(call) = program.value(at) else {
            return false;
        };
        let Some((on, name)) = method(program, call) else {
            return false;
        };
        if matches!(program.value(on), Value::Outside(outside) if is_zod(outside.specifier)) {
            return matches!(
                name,
                "string" | "number" | "boolean" | "array" | "enum" | "literal"
            );
        }
        // It makes something else of the value or takes others as well.
        if matches!(name, "or" | "transform" | "pipe") {
            return false;
        }
        at = on;
    }
    false
}

/// Add the keys of a zod shape.
fn shape(program: &Program<'_>, shape: Option<At>, fields: &mut DescribedFields) {
    let added = shape.and_then(|at| shape_in(program, at, MAX_CHAIN));
    let Some(added) = added else {
        fields.whole = false;
        return;
    };
    fields.add(added);
}

fn shape_in(program: &Program<'_>, at: At, left: usize) -> Option<DescribedFields> {
    let left = left.checked_sub(1)?;
    let Some(shape) = object(program, at) else {
        // `isOpen ? { note: z.string() } : {}`, `isOpen && { .. }`: at times it has them.
        if let Some(keys) = either(program, at) {
            let mut fields = DescribedFields::none();
            fields.needed = keys
                .iter()
                .map(|(key, _)| (key.to_string(), false))
                .collect();
            return Some(fields);
        }
        if let Some(schema) = shape_of(program, at) {
            return zod_in(program, schema, left);
        }
        // `const { sort, ...rest } = schema.shape`.
        let (from, taken) = rest_of(program, at)?;
        let mut fields = shape_in(program, from, left)?;
        fields.retain(|key| !taken.iter().any(|t| t == key));
        return Some(fields);
    };
    written_shape(program, shape, None, left)
}

/// The fields of a zod shape: `{ id: z.string() }`.
pub(super) fn of_shape(program: &Program<'_>, at: At) -> Option<DescribedFields> {
    shape_in(program, at, MAX_CHAIN)
}

/// The fields that a zod shape has beside those spread into it at `spread`:
/// `{ ...tool.args, team: z.string() }`. `None`: it is no such shape.
pub(super) fn beside(program: &Program<'_>, shape: At, spread: NodeId) -> Option<DescribedFields> {
    let tree = &program.module(shape.file)?.tree;
    let others = tree.children(shape.node).filter(|node| *node != spread);
    let is_field = |(_, at): &(&str, At)| is_zod_value(program, *at);
    // `z.object({ ...more(), ...tool.args })`.
    let call = At {
        node: tree.parent(tree.parent(shape.node)),
        ..shape
    };
    let is_shape = is_zod_value(program, call)
        || members(program, shape).list.iter().any(is_field)
        || others
            .filter_map(|node| tree.children(node).next())
            .any(|node| {
                let more = either(program, At { node, ..shape });
                more.is_some_and(|more| more.iter().any(is_field))
            });
    is_shape.then(|| written_shape(program, shape, Some(spread), MAX_CHAIN))?
}

fn written_shape(
    program: &Program<'_>,
    shape: At,
    without: Option<NodeId>,
    left: usize,
) -> Option<DescribedFields> {
    let mut fields = DescribedFields::none();
    let tree = &program.module(shape.file)?.tree;
    let spreads = tree.children(shape.node);
    let spreads: Vec<At> = spreads
        .filter(|node| Some(*node) != without)
        .filter(|node| tree.is(*node, "spread_element"))
        .filter_map(|node| tree.children(node).next())
        .map(|node| At { node, ..shape })
        .filter(|at| object(program, *at).is_none())
        .collect();
    let has_spreads = !spreads.is_empty() || without.is_some();
    let named = members(program, shape);
    // A spread that is no object literal is looked at here, and hides nothing when it is shown.
    let is_only_spreads = has_spreads
        && tree.children(shape.node).all(|node| match tree.kind(node) {
            "pair" => !tree
                .child(node, "key")
                .is_some_and(|key| tree.is(key, "computed_property_name")),
            _ => true,
        });
    fields.whole = named.whole || is_only_spreads;
    for spread in spreads {
        match shape_in(program, spread, left) {
            Some(added) => fields.add(added),
            None => fields.whole = false,
        }
    }
    for (key, value) in named.list {
        let needed = !may_be_left_out(program, value);
        fields.needed.insert(key.to_string(), needed);
        let about = about::of_zod(program, value);
        fields.about.insert(key.to_string(), about);
    }
    Some(fields)
}

/// What `rest` in `const { a, b, ...rest } = from` is taken from, and the keys it lacks.
fn rest_of(program: &Program<'_>, at: At) -> Option<(At, Vec<String>)> {
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let pattern = pattern_of_rest(module, at.node)?;
    let from = tree.child(tree.parent(pattern), "value")?;
    let mut taken = Vec::new();
    for part in tree.children(pattern) {
        let key = match tree.kind(part) {
            "shorthand_property_identifier_pattern" => part,
            "pair_pattern" => tree.child(part, "key")?,
            "object_assignment_pattern" => tree.child(part, "left")?,
            _ => continue,
        };
        taken.push(plain_key(tree.text(key)).to_string());
    }
    Some((At { node: from, ..at }, taken))
}

/// Whether a zod value takes a key that is missing.
fn may_be_left_out(program: &Program<'_>, value: At) -> bool {
    let mut at = value;
    for _ in 0..MAX_CHAIN {
        if let Some((on, key)) = field_of(program, at) {
            let fields = zod(program, on);
            return fields.is_some_and(|f| f.needed.get(key) == Some(&false));
        }
        let Value::Code(call) = made_value(program, at) else {
            return false;
        };
        let Some((on, name)) = method(program, call) else {
            return false;
        };
        if let Some(inner) = preprocessed(program, call) {
            at = inner;
            continue;
        }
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
