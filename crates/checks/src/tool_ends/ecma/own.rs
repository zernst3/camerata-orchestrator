//! Tools in a style of the code's own: an object with a name, a description, a schema and the code
//! that runs it, and a class for each tool.

use super::objects::{code_of, constant, members, Members};
use super::roles::parameter_name;
use super::schema::fields_shown;
use crate::client_server::syntax::{plain_key, At, Program};
use crate::tool_ends::form::DescribedFields;

/// The keys such a tool has its schema under.
pub(super) const SCHEMAS: &[&str] = &[
    "inputSchema",
    "input_schema",
    "input",
    "parameters",
    "schema",
    "args",
    "argsSchema",
    "params",
    "paramsSchema",
];

/// Names of the parameter that gets the arguments.
const WHOLE: &[&str] = &[
    "args",
    "arguments",
    "input",
    "inputs",
    "params",
    "parameters",
    "toolInput",
    "toolArgs",
    "payload",
];

/// What code puts beside the arguments in one object: `({ orderId, user })`.
const BESIDE: &[&str] = &[
    "args", "auth", "config", "context", "ctx", "data", "db", "env", "input", "logger", "options",
    "params", "request", "session", "signal", "tenant", "tenantId", "user", "userId",
];

/// Steps up from an object to the call that gives the tool its name.
const MAX_UP: usize = 6;

/// A tool in a style of the code's own.
pub(super) struct OwnTool<'s> {
    pub(super) name: At,
    pub(super) fields: DescribedFields,
    /// The key its code stands under, and where.
    pub(super) code: (&'s str, At),
}

/// `{ name, description, schema, execute }`, and `define("search", { description, .. })`.
pub(super) fn of_object<'s>(program: &Program<'s>, code: At) -> Option<OwnTool<'s>> {
    let parts = members(program, code);
    parts.get("description")?;
    let held = code_of(program, &parts)?;
    let fields = schema(program, &parts)?;
    let name = match parts.get("name") {
        Some(name) => name,
        None => name_before(program, code)?,
    };
    Some(OwnTool {
        name,
        fields,
        code: held,
    })
}

pub(super) fn schema(program: &Program<'_>, parts: &Members<'_>) -> Option<DescribedFields> {
    let mut found = SCHEMAS.iter().filter_map(|key| parts.get(key));
    found.find_map(|at| fields_shown(program, at))
}

/// The name in `define("search", { .. })` and `define("search", async () => ({ .. }))`, for the
/// object at `code`.
fn name_before(program: &Program<'_>, code: At) -> Option<At> {
    let module = program.module(code.file)?;
    let tree = &module.tree;
    let mut node = code.node;
    for _ in 0..MAX_UP {
        let up = tree.parent(node);
        match tree.kind(up) {
            "parenthesized_expression"
            | "arrow_function"
            | "return_statement"
            | "statement_block" => node = up,
            "arguments" => {
                let first = tree.children(up).next().filter(|first| *first != node)?;
                let first = At {
                    node: first,
                    ..code
                };
                return constant(program, first).map(|_| first);
            }
            _ => return None,
        }
    }
    None
}

/// Which parameter of the code of a tool gets the arguments, when no call shows it: one of a
/// usual name, or one that takes a described field out.
pub(super) fn gets_arguments(
    program: &Program<'_>,
    function: At,
    fields: &DescribedFields,
) -> Option<usize> {
    let module = program.module(function.file)?;
    let tree = &module.tree;
    let names: Vec<_> = (0..)
        .map_while(|index| parameter_name(module, function.node, index))
        .map(|(_, name)| name)
        .collect();
    let fits = |name| match tree.kind(name) {
        "object_pattern" => {
            let keys: Vec<&str> = tree
                .children(name)
                .map(|part| {
                    let key = tree.child(part, "key").or_else(|| tree.child(part, "left"));
                    plain_key(tree.text(key.unwrap_or(part)))
                })
                .collect();
            keys.iter().any(|key| fields.needed.contains_key(*key))
                && !keys
                    .iter()
                    .any(|key| BESIDE.contains(key) && !fields.needed.contains_key(*key))
        }
        _ => {
            let name = tree.text(name).trim_start_matches('_');
            // `rawInput` and `raw_args`.
            let bare = name
                .strip_prefix("raw")
                .map(|name| name.trim_start_matches('_'));
            let bare = bare.map(str::to_lowercase).unwrap_or_default();
            WHOLE.contains(&name) || WHOLE.contains(&bare.as_str())
        }
    };
    // Code that takes nothing, or says that it does not look at it: `(_, context) => ..`.
    let is_left_out = names.first().is_none_or(|name| tree.text(*name) == "_");
    // Packages call the method of this name with the arguments first.
    let name = tree
        .child(function.node, "name")
        .map(|name| tree.text(name));
    if name == Some("_call") {
        return Some(0);
    }
    let found = names.iter().position(|name| fits(*name));
    found.or(is_left_out.then_some(0))
}

/// Whether a function takes `key` out of its first parameter: `({ context }) => ..`, or
/// `(input) => input.context`.
pub(super) fn takes_key(program: &Program<'_>, function: At, key: &str) -> bool {
    let Some(module) = program.module(function.file) else {
        return false;
    };
    let tree = &module.tree;
    let Some((_, name)) = parameter_name(module, function.node, 0) else {
        return false;
    };
    if tree.is(name, "object_pattern") {
        return tree.children(name).any(|part| {
            let taken = tree.child(part, "key").or_else(|| tree.child(part, "left"));
            plain_key(tree.text(taken.unwrap_or(part))) == key
        });
    }
    let read = format!("{}.{key}", tree.text(name));
    let mut inner = tree.subtree(function.node);
    inner.any(|node| tree.is(node, "member_expression") && tree.text(node) == read)
}
