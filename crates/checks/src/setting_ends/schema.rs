//! The settings a zod schema names: `z.object({ URL: z.string() }).parse(process.env)`, and the
//! lists of `createEnv` from `@t3-oss/env`.

use super::form::Need;
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Program, Value};

/// A field of a schema.
#[derive(Debug, Clone)]
pub(super) struct Field<'s> {
    pub(super) name: &'s str,
    pub(super) need: Need,
    pub(super) at: At,
}

/// Steps in one chain of calls: `z.string().min(1).optional()`.
const MAX_CHAIN: usize = 40;

/// Whether `call` is `createEnv(...)` of `@t3-oss/env`.
pub(super) fn is_create_env(program: &Program<'_>, call: At) -> bool {
    callee_value(program, call)
        .is_some_and(|v| matches!(v, Value::Outside(o) if o.specifier.starts_with("@t3-oss/env")))
}

/// The settings `createEnv` lists, or `None` when a list is not shown.
pub(super) fn of_create_env<'s>(program: &Program<'s>, call: At) -> Option<Vec<Field<'s>>> {
    let options = first_argument(program, call)?;
    let mut found = Vec::new();
    for list in ["server", "client", "shared"] {
        match program.member_of(program.value(options), list) {
            Value::Absent => {}
            Value::Code(object) => fields_of_object(program, object, &mut found)?,
            _ => return None,
        }
    }
    Some(found)
}

/// The settings the schema `x` of `x.parse(...)` names, or `None` when they are not shown.
pub(super) fn of_parse<'s>(program: &Program<'s>, call: At) -> Option<Vec<Field<'s>>> {
    let module = program.module(call.file)?;
    let callee = module.bare(module.tree.child(call.node, "function")?);
    let is_parse = module.tree.child(callee, "property").is_some_and(|p| {
        matches!(
            module.tree.text(p),
            "parse" | "safeParse" | "parseAsync" | "safeParseAsync"
        )
    });
    let schema = module.tree.child(callee, "object").filter(|_| is_parse)?;
    fields(
        program,
        At {
            file: call.file,
            node: schema,
        },
        MAX_FOLLOW,
    )
}

fn fields<'s>(program: &Program<'s>, schema: At, left: usize) -> Option<Vec<Field<'s>>> {
    let left = left.checked_sub(1)?;
    let (base, steps) = chain(program, schema)?;
    if base.name != "object" && base.name != "strictObject" && base.name != "looseObject" {
        return None;
    }
    let mut found = Vec::new();
    fields_of_object(program, first_argument(program, base.call)?, &mut found)?;
    for step in steps {
        match step.name {
            "extend" | "safeExtend" => {
                let mut more = Vec::new();
                fields_of_object(program, first_argument(program, step.call)?, &mut more)?;
                replace(&mut found, more);
            }
            "merge" => {
                let other = first_argument(program, step.call)?;
                replace(&mut found, fields(program, other, left)?);
            }
            "partial" if first_argument(program, step.call).is_none() => {
                for field in &mut found {
                    field.need = Need::Optional;
                }
            }
            "strict" | "strip" | "passthrough" | "loose" | "refine" | "superRefine" | "check"
            | "transform" | "describe" | "readonly" | "brand" | "catchall" | "pipe" => {}
            _ => return None,
        }
    }
    Some(found)
}

fn replace<'s>(found: &mut Vec<Field<'s>>, more: Vec<Field<'s>>) {
    found.retain(|f| more.iter().all(|m| m.name != f.name));
    found.extend(more);
}

/// Every field of an object literal, or `None` when it may have more.
fn fields_of_object<'s>(
    program: &Program<'s>,
    object: At,
    found: &mut Vec<Field<'s>>,
) -> Option<()> {
    let Value::Code(object) = program.value(object) else {
        return None;
    };
    let module = program.module(object.file)?;
    let tree = &module.tree;
    if !tree.is(object.node, "object") {
        return None;
    }
    for member in tree.children(object.node) {
        if !tree.is(member, "pair") {
            return None;
        }
        let key = tree.child(member, "key")?;
        if tree.is(key, "computed_property_name") {
            return None;
        }
        let here = |node| At {
            file: object.file,
            node,
        };
        found.push(Field {
            name: plain_key(tree.text(key)),
            need: need_of(program, here(tree.child(member, "value")?)),
            at: here(member),
        });
    }
    Some(())
}

/// Whether a field may be left out, from the calls that make it.
fn need_of(program: &Program<'_>, value: At) -> Need {
    let Some((base, steps)) = chain(program, value) else {
        return Need::NotShown;
    };
    let gives_way = |name: &str| {
        matches!(
            name,
            "optional" | "nullish" | "default" | "prefault" | "catch" | "any" | "unknown"
        )
    };
    let is_coerced_flag = base.name == "boolean" && base.coerced;
    if gives_way(base.name) || is_coerced_flag || steps.iter().any(|s| gives_way(s.name)) {
        return Need::Optional;
    }
    // `preprocess`, `union` and others may turn nothing into something.
    let is_plain = matches!(
        base.name,
        "string"
            | "number"
            | "bigint"
            | "boolean"
            | "enum"
            | "nativeEnum"
            | "literal"
            | "url"
            | "email"
            | "uuid"
            | "int"
            | "stringbool"
    );
    if is_plain {
        Need::Needed
    } else {
        Need::NotShown
    }
}

/// One call of a chain.
struct Step<'s> {
    name: &'s str,
    call: At,
    /// `z.coerce.number()`.
    coerced: bool,
}

/// The call of zod a chain begins with, and the calls after it in their order. Names of constants
/// are followed. `None` when it doesn't begin with zod.
fn chain<'s>(program: &Program<'s>, at: At) -> Option<(Step<'s>, Vec<Step<'s>>)> {
    let mut steps = Vec::new();
    let mut at = at;
    for _ in 0..MAX_CHAIN {
        let Value::Code(call) = program.value(at) else {
            return None;
        };
        let module = program.module(call.file)?;
        let tree = &module.tree;
        if !tree.is(call.node, "call_expression") {
            return None;
        }
        let callee: NodeId = module.bare(tree.child(call.node, "function")?);
        if let Some(Value::Outside(outside)) = callee_value(program, call) {
            let is_zod = outside.specifier == "zod" || outside.specifier.starts_with("zod/");
            let name = outside.path.last().copied().filter(|_| is_zod)?;
            steps.reverse();
            let coerced = outside.path.contains(&"coerce");
            return Some((
                Step {
                    name,
                    call,
                    coerced,
                },
                steps,
            ));
        }
        if !tree.is(callee, "member_expression") {
            return None;
        }
        steps.push(Step {
            name: tree.text(tree.child(callee, "property")?),
            call,
            coerced: false,
        });
        at = At {
            file: call.file,
            node: tree.child(callee, "object")?,
        };
    }
    None
}

fn callee_value<'s>(program: &Program<'s>, call: At) -> Option<Value<'s>> {
    let node = program
        .module(call.file)?
        .tree
        .child(call.node, "function")?;
    Some(program.value(At {
        file: call.file,
        node,
    }))
}

fn first_argument(program: &Program<'_>, call: At) -> Option<At> {
    let node = program
        .module(call.file)?
        .arguments(call.node)
        .first()
        .copied()?;
    Some(At {
        file: call.file,
        node,
    })
}
