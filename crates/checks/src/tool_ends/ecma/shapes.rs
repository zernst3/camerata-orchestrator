//! Schemas that other packages than zod make: `Schema.Struct({ .. })` of `effect`,
//! `Type.Object({ .. })` of TypeBox and `v.object({ .. })` of valibot.
//!
//! Read on 2026-12-29 in the packages: `effect` 4.2.2 (`dist/Schema.d.ts`), `@sinclair/typebox`
//! 0.34.52 (`build/cjs/type`) and `valibot` 1.6.0 (`dist/index.d.mts`).

use std::collections::BTreeSet;

use super::about::texts;
use super::objects::{constant, members, object};
use super::schema::{method, one_of, MAX_CHAIN};
use crate::client_server::syntax::module::is_class;
use crate::client_server::syntax::{At, Outside, Program, Value};
use crate::tool_ends::form::{About, DescribedFields, ValueKind};

/// Keys under which such an object holds its fields: `Input.fields`, `Input.entries`.
const FIELDS: &[&str] = &["fields", "entries", "properties"];

/// Whether a package makes schemas this file knows.
fn makes_schemas(outside: &Outside<'_>) -> bool {
    let is_of = |package: &str| {
        let rest = outside.specifier.strip_prefix(package);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    match outside.specifier {
        "effect" => outside.path.first() == Some(&"Schema"),
        _ => {
            ["effect/Schema", "@effect/schema", "valibot"]
                .into_iter()
                .any(is_of)
                || is_of("@sinclair/typebox")
                || is_of("typebox")
        }
    }
}

/// What a value of such a package is made with, and what is put around it.
struct Shown<'s> {
    /// `String`, `Struct`, and the call when it is one.
    name: &'s str,
    call: Option<At>,
    is_optional: bool,
    may_miss: bool,
    is_filled: bool,
    is_made_over: bool,
}

fn look<'s>(program: &Program<'s>, value: At) -> Option<Shown<'s>> {
    let mut shown = Shown {
        name: "",
        call: None,
        is_optional: false,
        may_miss: false,
        is_filled: false,
        is_made_over: false,
    };
    let mut at = value;
    for _ in 0..MAX_CHAIN {
        if let Some(field) = field_of(program, at) {
            at = field;
            continue;
        }
        let call = match program.value(at) {
            Value::Outside(outside) if makes_schemas(&outside) => {
                shown.name = outside.path.last()?;
                return Some(shown);
            }
            Value::Code(call) if program.kind(call) == "call_expression" => call,
            Value::Code(class) if is_class(program.kind(class)) => {
                shown.name = "Struct";
                shown.call = Some(class);
                return Some(shown);
            }
            _ => return None,
        };
        let module = program.module(call.file)?;
        let here = |node| At { node, ..call };
        let given: Vec<At> = module.arguments(call.node).into_iter().map(here).collect();
        let callee = here(module.tree.child(call.node, "function")?);
        if let Value::Outside(outside) = program.value(callee) {
            if makes_schemas(&outside) {
                let name = *outside.path.last()?;
                match name {
                    "optional" | "optionalKey" | "optionalWith" | "Optional" | "exactOptional"
                    | "nullish" => {
                        shown.is_optional = true;
                        shown.may_miss = true;
                        shown.is_filled |= given.len() > 1;
                    }
                    "NullOr" | "nullable" | "NullishOr" | "UndefinedOr" | "undefinedable" => {
                        shown.may_miss = true;
                        shown.is_filled |= given.len() > 1;
                    }
                    "mutableKey" | "mutable" | "Readonly" | "ReadonlyOptional" => {}
                    "pipe" => {
                        let more = given.iter().skip(1);
                        shown.is_made_over |= more
                            .map(|at| program.text(*at))
                            .any(|step| step.contains("transform") || step.contains(".to"));
                    }
                    _ => {
                        shown.name = name;
                        shown.call = Some(call);
                        return Some(shown);
                    }
                }
                at = *given.first()?;
                continue;
            }
        }
        let (on, name) = method(program, call)?;
        match name {
            "annotate" | "annotations" | "annotateKey" | "check" | "abort" => {}
            "pipe" => {
                for step in given.iter().map(|at| program.text(*at)) {
                    if step.contains("optional") {
                        shown.is_optional = true;
                        shown.may_miss = true;
                    }
                    if step.contains("Default") {
                        shown.is_optional = true;
                        shown.is_filled = true;
                    }
                    shown.is_made_over |= ["decode", "transform", "compose", "encode"]
                        .iter()
                        .any(|makes| step.contains(makes));
                }
            }
            _ => return None,
        }
        at = on;
    }
    None
}

/// The value of the field in `Input.fields.path`.
fn field_of(program: &Program<'_>, at: At) -> Option<At> {
    let (fields, key) = member(program, at)?;
    let (on, holds) = member(program, fields)?;
    if !FIELDS.contains(&holds) {
        return None;
    }
    let shape = shape_of(program, on)?;
    members(program, shape).get(key)
}

/// The object and the key of `object.key`.
fn member<'s>(program: &Program<'s>, at: At) -> Option<(At, &'s str)> {
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let node = module.bare(at.node);
    if !tree.is(node, "member_expression") {
        return None;
    }
    let on = tree.child(node, "object")?;
    let key = tree.child(node, "property")?;
    Some((At { node: on, ..at }, tree.text(key)))
}

/// The object literal with the fields of the schema at `at`.
fn shape_of(program: &Program<'_>, at: At) -> Option<At> {
    let shown = look(program, at)?;
    if !is_struct(shown.name) {
        return None;
    }
    shape_in(program, shown.call?)
}

fn is_struct(name: &str) -> bool {
    matches!(
        name,
        "Struct" | "Object" | "object" | "strictObject" | "looseObject"
    )
}

/// The fields in `Schema.Struct({ .. })`, and in the class
/// `class Input extends Schema.Class<Input>("Input")({ .. })`.
fn shape_in(program: &Program<'_>, made: At) -> Option<At> {
    let module = program.module(made.file)?;
    let tree = &module.tree;
    let here = |node| At { node, ..made };
    let call = if is_class(tree.kind(made.node)) {
        let heritage = tree.child_of_kind(made.node, "class_heritage")?;
        let mut calls = tree
            .subtree(heritage)
            .filter(|node| tree.is(*node, "call_expression"));
        let call = calls.next()?;
        let inner = tree.child(call, "function")?;
        let base = tree.child(inner, "function")?;
        match program.value(here(base)) {
            Value::Outside(outside) if makes_schemas(&outside) => call,
            _ => return None,
        }
    } else {
        made.node
    };
    object(program, here(*module.arguments(call).first()?))
}

/// The fields of a schema of such a package, or `None` when it is none.
pub(super) fn fields(program: &Program<'_>, at: At, left: usize) -> Option<DescribedFields> {
    let left = left.checked_sub(1)?;
    let shown = look(program, at)?;
    let call = shown.call?;
    if matches!(shown.name, "Union" | "union" | "variant") {
        let module = program.module(call.file)?;
        let last = module.arguments(call.node).into_iter();
        let list = last.map(|node| At { node, ..call }).find(
            |at| matches!(program.value(*at), Value::Code(c) if program.kind(c) == "array"),
        )?;
        let Value::Code(list) = program.value(list) else {
            return None;
        };
        let tree = &program.module(list.file)?.tree;
        let items = tree.children(list.node).map(|node| At { node, ..list });
        return one_of(items.map(|item| fields(program, item, left)));
    }
    if !is_struct(shown.name) {
        return None;
    }
    let mut found = of_shape(program, shape_in(program, call)?, left);
    found.whole &= shown.name != "looseObject";
    Some(found)
}

fn of_shape(program: &Program<'_>, shape: At, left: usize) -> DescribedFields {
    let mut found = DescribedFields::none();
    let named = members(program, shape);
    let Some(tree) = program.module(shape.file).map(|module| &module.tree) else {
        return DescribedFields::not_shown();
    };
    // `{ ...Base.fields, path }`.
    let spreads = tree
        .children(shape.node)
        .filter(|node| tree.is(*node, "spread_element"))
        .filter_map(|node| tree.children(node).next())
        .map(|node| At { node, ..shape })
        .filter(|at| object(program, *at).is_none());
    let mut are_shown = true;
    let mut any = false;
    for spread in spreads {
        any = true;
        let of = member(program, spread).filter(|(_, key)| FIELDS.contains(key));
        match of.and_then(|(on, _)| fields(program, on, left)) {
            Some(more) => found.add(more),
            None => are_shown = false,
        }
    }
    let has_made_keys = tree.children(shape.node).any(|node| {
        let key = tree.child(node, "key");
        key.is_some_and(|key| tree.is(key, "computed_property_name"))
    });
    found.whole &= if any {
        are_shown && !has_made_keys
    } else {
        named.whole
    };
    for (key, value) in named.list {
        let shown = look(program, value);
        // A value that is not shown may be one the model can leave out.
        let needed = shown.as_ref().is_some_and(|shown| !shown.is_optional);
        found.needed.insert(key.to_string(), needed);
        let about = shown.map_or_else(About::default, |shown| about(program, &shown));
        found.about.insert(key.to_string(), about);
    }
    found
}

fn about(program: &Program<'_>, shown: &Shown<'_>) -> About {
    if shown.is_made_over {
        return About::default();
    }
    let given = || {
        let call = shown.call?;
        let module = program.module(call.file)?;
        let given = module.arguments(call.node).into_iter();
        Some(given.map(|node| At { node, ..call }).collect::<Vec<_>>())
    };
    let mut values = None;
    let kind = match shown.name {
        "String" | "string" | "NonEmptyString" | "Trim" | "Trimmed" => Some(ValueKind::Text),
        "Number" | "number" | "Integer" | "Int" | "Finite" => Some(ValueKind::Number),
        "Boolean" | "boolean" => Some(ValueKind::YesOrNo),
        "Array" | "array" | "NonEmptyArray" | "Tuple" | "tuple" => Some(ValueKind::List),
        "Record" | "record" => Some(ValueKind::Object(None)),
        "Struct" | "Object" | "object" => Some(ValueKind::Object(None)),
        "Literal" | "literal" | "Literals" | "picklist" => {
            values = given().and_then(|given| match given.as_slice() {
                [only] => texts(program, *only)
                    .or_else(|| Some(BTreeSet::from([constant(program, *only)?]))),
                several => several.iter().map(|at| constant(program, *at)).collect(),
            });
            values.is_some().then_some(ValueKind::Text)
        }
        _ => None,
    };
    About {
        may_miss: shown.may_miss && !shown.is_filled,
        kind,
        values,
        ..About::default()
    }
}
