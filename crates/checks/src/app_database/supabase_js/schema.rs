//! Rows whose names a schema says: `Order.parse(body)`, `z.infer<typeof Order>`, and what a
//! procedure gets after its input was checked, `.input(Order).mutation(({ input }) => ...)`.
//!
//! A schema of an object drops every name that it does not have, so its names are all.

use super::clients::Clients;
use super::origin::package;
use super::typed::Typed;
use crate::client_server::syntax::module::{Binding, Param};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Program, Value};

/// Steps from one schema to the one that it is made of.
const MAX_STEPS: usize = 12;

/// What keeps the names of an object.
const KEEP: &[&str] = &[
    "partial",
    "required",
    "deepPartial",
    "strict",
    "strip",
    "optional",
    "nullable",
    "nullish",
    "refine",
    "superRefine",
    "check",
    "describe",
    "default",
    "catch",
    "readonly",
    "brand",
    "array",
    "openapi",
    "meta",
    "min",
    "max",
    "nonempty",
];

/// What checks a value, and where it puts the checked one.
const CHECKS: &[(&str, &[&str])] = &[
    ("parse", &[]),
    ("parseAsync", &[]),
    ("safeParse", &["data"]),
    ("safeParseAsync", &["data"]),
];

/// The names a type has that says `z.infer<typeof Order>`.
pub(super) const TYPES: &[&str] = &["infer", "output", "input", "TypeOf", "Infer"];

/// What runs a function after the input was checked.
const RUNS: &[&str] = &["mutation", "query", "subscription", "action", "handler"];

/// What gets the schema of the input before.
const INPUTS: &[&str] = &[
    "input",
    "inputSchema",
    "schema",
    "validator",
    "inputValidator",
];

/// The names under which the function gets the checked input.
const GIVEN: &[&str] = &["input", "parsedInput", "data"];

type Found = Option<Typed>;

/// The names of the checked value at `at`: `Order.parse(body)`, `parsed.data`, or a name for one.
pub(super) fn checked(program: &Clients<'_, '_>, at: At) -> Found {
    let (call, path) = call_behind(program, at)?;
    let module = program.module(call.file)?;
    let tree = &module.tree;
    let function = tree.child(call.node, "function")?;
    let method = tree.text(tree.child(function, "property")?);
    let (_, field) = CHECKS.iter().find(|(name, _)| *name == method)?;
    let schema = At {
        node: tree.child(function, "object")?,
        ..call
    };
    (path == *field).then(|| names(program, schema, MAX_STEPS))?
}

/// The call that gives the value, with the fields that are taken out of what it gives.
fn call_behind<'s>(program: &Program<'s>, at: At) -> Option<(At, Vec<&'s str>)> {
    let mut path: Vec<&'s str> = Vec::new();
    let mut at = at;
    for _ in 0..MAX_STEPS {
        let module = program.module(at.file)?;
        let tree = &module.tree;
        let node = module.bare(at.node);
        let here = |node| At { node, ..at };
        at = match tree.kind(node) {
            "call_expression" => return Some((here(node), path)),
            "member_expression" => {
                path.insert(0, tree.text(tree.child(node, "property")?));
                here(tree.child(node, "object")?)
            }
            "identifier" | "shorthand_property_identifier" => {
                match module.binding(tree.text(node), node)? {
                    Binding::Value(value) => here(*value),
                    Binding::Taken { from, path: taken } => {
                        path.splice(0..0, taken.iter().copied());
                        here(*from)
                    }
                    _ => return None,
                }
            }
            _ => return None,
        };
    }
    None
}

/// The names of the schema at `at`. `None` when it may let others through.
pub(super) fn names(program: &Program<'_>, at: At, left: usize) -> Found {
    let left = left.checked_sub(1)?;
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let node = module.bare(at.node);
    let here = |node| At { node, ..at };
    if !tree.is(node, "call_expression") {
        return match program.value(here(node)) {
            Value::Code(value) if value != at && value != here(node) => names(program, value, left),
            _ => None,
        };
    }
    let function = tree.child(node, "function")?;
    let arguments = module.arguments(node);
    let first = arguments.first().map(|node| here(*node));
    let Some(object) = tree.child(function, "object").map(here) else {
        // `object({ ... })`, or a function of the app that gives a schema.
        if is_of_a_schema(program, here(function)) {
            return match tree.text(function) {
                "object" | "strictObject" => fields(program, first?, left),
                _ => None,
            };
        }
        let given = program.returns(program.callee(here(node))?);
        let [only] = given.as_slice() else {
            return None;
        };
        return names(program, *only, left);
    };
    let method = tree.text(tree.child(function, "property")?);
    if is_of_a_schema(program, object) && !is_a_call(program, object) {
        let every = |list: At| -> Found {
            let list_module = program.module(list.file)?;
            let list_node = list_module.bare(list.node);
            let is_list = list_module.tree.is(list_node, "array");
            let sides = is_list.then(|| list_module.tree.children(list_node))?;
            let all: Option<Vec<_>> = sides
                .map(|node| names(program, At { node, ..list }, left))
                .collect();
            all?.into_iter().reduce(Typed::or)
        };
        return match method {
            "object" | "strictObject" => fields(program, first?, left),
            "formData" => fields(program, first?, left).or_else(|| names(program, first?, left)),
            "array" | "optional" | "nullable" | "nullish" => names(program, first?, left),
            "union" => every(first?),
            "discriminatedUnion" => every(here(*arguments.get(1)?)),
            "intersection" => {
                let second = names(program, here(*arguments.get(1)?), left)?;
                Some(names(program, first?, left)?.with(second))
            }
            _ => None,
        };
    }
    if KEEP.contains(&method) {
        return names(program, object, left);
    }
    let mut own = names(program, object, left)?;
    match method {
        "extend" | "augment" | "safeExtend" => own = own.with(fields(program, first?, left)?),
        "merge" | "and" => own = own.with(names(program, first?, left)?),
        "or" => own = own.or(names(program, first?, left)?),
        "omit" => {
            let keys = fields(program, first?, left)?;
            own.names.retain(|name| !keys.names.contains(name));
        }
        "pick" => {
            let keys = fields(program, first?, left)?;
            own.names.retain(|name| keys.names.contains(name));
        }
        _ => return None,
    }
    Some(own)
}

fn is_a_call(program: &Program<'_>, at: At) -> bool {
    let is_call = |at| program.kind(at) == "call_expression";
    is_call(at) || matches!(program.value(at), Value::Code(value) if is_call(value))
}

fn is_of_a_schema(program: &Program<'_>, at: At) -> bool {
    package(program, at).is_some_and(|from| from.contains("zod"))
}

/// The keys of an object: `{ id: z.string(), ...shared, ...Order.shape }`.
fn fields(program: &Program<'_>, at: At, left: usize) -> Found {
    let left = left.checked_sub(1)?;
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let node = module.bare(at.node);
    let here = |node| At { node, ..at };
    if tree.is(node, "member_expression") {
        let is_shape = tree.text(tree.child(node, "property")?) == "shape";
        if is_shape {
            return names(program, here(tree.child(node, "object")?), left);
        }
    }
    if !tree.is(node, "object") {
        return match program.value(here(node)) {
            Value::Code(value) if value != here(node) => fields(program, value, left),
            _ => None,
        };
    }
    let mut found = Typed::default();
    for member in tree.children(node) {
        match tree.kind(member) {
            "pair" => {
                let key = tree.child(member, "key")?;
                if tree.is(key, "computed_property_name") {
                    return None;
                }
                // `z.never().optional()`: no row has it.
                let value = tree.child(member, "value").map(|value| tree.text(value));
                if value.is_some_and(|value| value.contains(".never()")) {
                    continue;
                }
                found.names.insert(plain_key(tree.text(key)).to_string());
            }
            "shorthand_property_identifier" => {
                found.names.insert(tree.text(member).to_string());
            }
            "spread_element" => {
                let from = here(tree.children(member).next()?);
                found = found.with(fields(program, from, left)?);
            }
            _ => return None,
        }
    }
    Some(found)
}

/// The words that a tool of a model has beside its function: `{ inputSchema: Order, execute }`,
/// `tool(async (input) => ..., { schema: Order })`.
const OF_A_TOOL: &[&str] = &["inputSchema", "parameters", "schema", "argsSchema"];

fn of_a_tool(program: &Clients<'_, '_>, file: super::FileId, param: &Param<'_>) -> Found {
    let module = program.module(file)?;
    let tree = &module.tree;
    let up = tree.parent(param.function);
    let settings = match tree.kind(up) {
        "pair" | "arguments" => tree.parent(up),
        _ if tree.is(param.function, "method_definition") => up,
        _ => return None,
    };
    let mut objects = vec![settings];
    if tree.is(up, "arguments") {
        objects = tree
            .children(up)
            .filter(|one| *one != param.function)
            .collect();
    }
    let mut pairs = objects
        .into_iter()
        .filter(|one| tree.is(*one, "object"))
        .flat_map(|one| tree.children(one));
    let schema = pairs.find(|pair| {
        let key = tree
            .child(*pair, "key")
            .map(|key| plain_key(tree.text(key)));
        key.is_some_and(|key| OF_A_TOOL.contains(&key))
    })?;
    let node = tree.child(schema, "value")?;
    names(program, At { file, node }, MAX_STEPS)
}

/// What the parameter of a function holds that runs after a check of its input. A step before may
/// add names of its own, so there may be more.
pub(super) fn of_param(program: &Clients<'_, '_>, file: super::FileId, param: &Param<'_>) -> Found {
    if param.path.is_empty() && param.index == 0 {
        return of_a_tool(program, file, param);
    }
    let [key] = param.path.as_slice() else {
        return None;
    };
    if param.index != 0 || !GIVEN.contains(key) {
        return None;
    }
    let module = program.module(file)?;
    let tree = &module.tree;
    let list = tree.parent(param.function);
    let mut call = tree.is(list, "arguments").then(|| tree.parent(list))?;
    let method = |call: NodeId| -> Option<(NodeId, &str)> {
        let function = tree.child(call, "function")?;
        let name = tree.text(tree.child(function, "property")?);
        Some((module.bare(tree.child(function, "object")?), name))
    };
    if !RUNS.contains(&method(call)?.1) {
        return None;
    }
    let mut found: Found = None;
    while let Some((before, name)) = method(call) {
        if INPUTS.contains(&name) {
            let node = *module.arguments(call).first()?;
            let own = names(program, At { file, node }, MAX_STEPS)?;
            found = Some(found.unwrap_or_default().with(own));
        }
        if !tree.is(before, "call_expression") {
            break;
        }
        call = before;
    }
    found
}
