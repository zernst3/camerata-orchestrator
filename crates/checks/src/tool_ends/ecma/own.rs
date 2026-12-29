//! Tools in a style of the code's own: an object with a name, a description, a schema and the code
//! that runs it, and a class for each tool.

use super::objects::{code_of, constant, members, object, Members};
use super::roles::parameter_name;
use super::schema::fields_shown;
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::{plain_key, At, Program, Value};
use crate::tool_ends::form::DescribedFields;

/// The keys such a tool has its schema under.
const SCHEMAS: &[&str] = &[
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

/// The methods that run the tool a class is.
const METHODS: &[&str] = &[
    "execute", "run", "_call", "call", "invoke", "handle", "handler", "forward",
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

fn schema(program: &Program<'_>, parts: &Members<'_>) -> Option<DescribedFields> {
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

/// `class Search extends BaseTool { name = "search"; schema = ..; execute(args) { .. } }`.
pub(super) fn of_class<'s>(program: &Program<'s>, class: At) -> Option<OwnTool<'s>> {
    let module = program.module(class.file)?;
    let own = module.keys_of_class(class.node);
    let value = |key: &'static str| match program.member_of(Value::Instance(class), key) {
        Value::Code(at) => Some(at),
        _ => None,
    };
    let method = METHODS.iter().find_map(|key| {
        let code = value(key).filter(|at| is_function(program.kind(*at)))?;
        Some((*key, code))
    })?;
    let is_own = |key: &str| own.contains(&key);
    if is_own("name") || SCHEMAS.iter().any(|key| is_own(key)) {
        let name = value("name").filter(|at| constant(program, *at).is_some());
        let mut schemas = SCHEMAS.iter().filter_map(|key| value(key));
        let fields = schemas.find_map(|at| fields_shown(program, at));
        if let (Some(name), Some(fields)) = (name, fields) {
            return Some(OwnTool {
                name,
                fields,
                code: method,
            });
        }
    }
    // `super({ name: "search", description: "..", schema })`.
    let tree = &module.tree;
    let mut calls = tree
        .subtree(class.node)
        .filter(|node| tree.is(*node, "call_expression"));
    let call = calls.find(|call| {
        let callee = tree.child(*call, "function");
        callee.is_some_and(|callee| tree.is(callee, "super"))
    })?;
    let given = At {
        node: *module.arguments(call).first()?,
        ..class
    };
    let parts = members(program, object(program, given)?);
    Some(OwnTool {
        name: parts.get("name")?,
        fields: schema(program, &parts)?,
        code: method,
    })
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
        _ => WHOLE.contains(&tree.text(name).trim_start_matches('_')),
    };
    // Code that takes nothing, or says that it does not look at it: `(_, context) => ..`.
    let is_left_out = names.first().is_none_or(|name| tree.text(*name) == "_");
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
