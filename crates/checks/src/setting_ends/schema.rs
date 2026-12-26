//! The settings a zod schema names: `z.object({ URL: z.string() }).parse(process.env)`, and the
//! lists of `createEnv` from `@t3-oss/env`.

use super::without::is_value;
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Program, Value};

/// A field of a schema.
#[derive(Debug, Clone)]
pub(super) struct Field<'s> {
    pub(super) name: &'s str,
    pub(super) at: At,
    /// The schema takes it when it is missing: `.optional()`, `.default("x")`.
    pub(super) can_be_missing: bool,
}

/// Steps in one chain of calls: `z.string().min(1).optional()`.
const MAX_CHAIN: usize = 40;

/// Whether `call` is `createEnv(...)` of `@t3-oss/env`.
pub(super) fn is_create_env(program: &Program<'_>, call: At) -> bool {
    callee_value(program, call)
        .is_some_and(|v| matches!(v, Value::Outside(o) if o.specifier.starts_with("@t3-oss/env")))
}

/// Whether `at` only hands the setting `name` to a `createEnv` that lists it:
/// `runtimeEnv: { A: process.env.A }`. The list says whether it is needed.
pub(super) fn is_listed(program: &Program<'_>, at: At, name: &str) -> bool {
    let Some(module) = program.module(at.file) else {
        return false;
    };
    let tree = &module.tree;
    let mut node = tree.parent(at.node);
    let is_own_key = tree.is(node, "pair")
        && tree
            .child(node, "key")
            .is_some_and(|k| plain_key(tree.text(k)) == name);
    if !is_own_key {
        return false;
    }
    // The pair, its object, `runtimeEnv` with its object, and the arguments of the call.
    for _ in 0..5 {
        node = tree.parent(node);
    }
    let call = At { node, ..at };
    tree.is(node, "call_expression")
        && is_create_env(program, call)
        && of_create_env(program, call).is_some_and(|all| all.iter().any(|f| f.name == name))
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
            "partial" | "required" | "strict" | "strip" | "passthrough" | "loose" | "refine"
            | "superRefine" | "check" | "transform" | "describe" | "readonly" | "brand"
            | "catchall" | "pipe" => {}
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
            at: here(member),
            can_be_missing: tree
                .child(member, "value")
                .is_some_and(|value| can_be_missing(program, here(value))),
        });
    }
    Some(())
}

fn can_be_missing(program: &Program<'_>, schema: At) -> bool {
    let Some((base, steps)) = chain(program, schema) else {
        return false;
    };
    steps.into_iter().chain([base]).any(|step| match step.name {
        "optional" | "nullish" => true,
        "default" | "catch" | "prefault" => first_argument(program, step.call)
            .zip(program.module(step.call.file))
            .is_some_and(|(value, module)| is_value(module, value.node)),
        _ => false,
    })
}

/// One call of a chain.
struct Step<'s> {
    name: &'s str,
    call: At,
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
            return Some((Step { name, call }, steps));
        }
        if !tree.is(callee, "member_expression") {
            return None;
        }
        steps.push(Step {
            name: tree.text(tree.child(callee, "property")?),
            call,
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
