//! Tools in a style of the code's own: an object with a name, a description, a schema and the code
//! that runs it, and a class for each tool.

use super::objects::{code_of, constant, members, object, Members};
use super::roles::parameter_name;
use super::schema::{converted, fields_shown, is_zod};
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::{plain_key, At, Program, Value};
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

/// Those that no model would give.
const ABOUT_THE_CALL: &[&str] = &["context", "ctx", "env", "logger", "session", "signal"];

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
    let fields = schema(program, &parts);
    let told = told_by_its_maker(program, code).and_then(|key| parts.get(key));
    let told = told.and_then(|at| fields_shown(program, at));
    let fields = match told {
        Some(told) => after_its_check(told, fields.as_ref()),
        None => fields?,
    };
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

/// The fields that a model is told, as the code finds them once `checked` has gone over them: a
/// default stands in for what is missing, and a value may be another one.
pub(super) fn after_its_check(
    mut told: DescribedFields,
    checked: Option<&DescribedFields>,
) -> DescribedFields {
    let nothing = DescribedFields::not_shown();
    let checked = checked.unwrap_or(&nothing);
    for (key, about) in &mut told.about {
        let there = checked.about.get(key);
        about.may_miss &= match checked.needed.get(key) {
            // It refuses the call.
            Some(true) => true,
            Some(false) => there.is_some_and(|there| there.may_miss),
            None => checked.whole,
        };
        let is_same = there.is_some_and(|there| there.kind == about.kind)
            || (checked.whole && !checked.needed.contains_key(key));
        if !is_same {
            about.kind = None;
            about.values = None;
            about.inside = None;
        }
    }
    told
}

/// The key of the schema that a model is told, where the function that takes the object at `code`
/// says so: `define({ shown, checked, .. })` with `z.toJSONSchema(options.shown)` in it.
pub(super) fn told_by_its_maker<'s>(program: &Program<'s>, code: At) -> Option<&'s str> {
    let module = program.module(code.file)?;
    let list = module.tree.parent(code.node);
    let is_first = module.tree.children(list).next() == Some(code.node);
    if !module.tree.is(list, "arguments") || !is_first {
        return None;
    }
    let call = At {
        node: module.tree.parent(list),
        ..code
    };
    let maker = program.callee(call)?;
    let module = program.module(maker.file)?;
    let (start, end) = module.tree.span(maker.node);
    let calls = module.calls.iter().filter(|call| {
        let (from, to) = module.tree.span(**call);
        start <= from && to <= end
    });
    let mut keys = calls.filter_map(|call| {
        let given = converted(
            program,
            At {
                node: *call,
                ..maker
            },
        )?;
        match program.value(given) {
            Value::Param(file, param) if file == maker.file && param.function == maker.node => {
                match param.path.as_slice() {
                    [key] if param.index == 0 => Some(*key),
                    _ => None,
                }
            }
            _ => None,
        }
    });
    let key = keys.next()?;
    keys.all(|other| other == key).then_some(key)
}

pub(super) fn schema(program: &Program<'_>, parts: &Members<'_>) -> Option<DescribedFields> {
    let mut found = SCHEMAS.iter().filter_map(|key| parts.get(key));
    let shown = found.find_map(|at| fields_shown(program, at));
    // `args: {}` says that it takes nothing. A JSON schema without a word allows all, and a file
    // that uses zod writes none.
    let empty = |key: &&'static str| {
        let at = object(program, parts.get(key)?)?;
        let inner = members(program, at);
        (inner.whole && inner.list.is_empty()).then_some((*key, at))
    };
    shown.or_else(|| {
        let (key, at) = SCHEMAS.iter().find_map(empty)?;
        let may_be_json = key.to_lowercase().contains("schema") || key == "parameters";
        let specifiers = program.module(at.file).map(|module| module.specifiers());
        let uses_zod = specifiers.is_some_and(|all| all.into_iter().any(is_zod));
        Some(match may_be_json && !uses_zod {
            true => DescribedFields::not_shown(),
            false => DescribedFields::none(),
        })
    })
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
/// usual name, or one that takes a described field out. With the key it has them under, if any:
/// `execute({ input, context })`.
pub(super) fn gets_arguments(
    program: &Program<'_>,
    function: At,
    fields: &DescribedFields,
) -> Option<(usize, Option<&'static str>)> {
    let module = program.module(function.file)?;
    let tree = &module.tree;
    let names: Vec<_> = (0..)
        .map_while(|index| parameter_name(module, function.node, index))
        .map(|(_, name)| name)
        .collect();
    let keys_of = |pattern| {
        let keys = tree.children(pattern).map(|part| {
            let key = tree.child(part, "key").or_else(|| tree.child(part, "left"));
            plain_key(tree.text(key.unwrap_or(part)))
        });
        keys.collect::<Vec<&str>>()
    };
    let fits = |name| match tree.kind(name) {
        "object_pattern" => {
            let keys = keys_of(name);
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
        return Some((0, None));
    }
    if let Some(found) = names.iter().position(|name| fits(*name)) {
        return Some((found, None));
    }
    // `({ input: { id }, context })`, where no field has one of these names.
    let around = names.iter().enumerate().find_map(|(index, name)| {
        let keys = tree.is(*name, "object_pattern").then(|| keys_of(*name))?;
        let is_known = |key: &&str| WHOLE.contains(key) || BESIDE.contains(key);
        // `({ context })` takes none of the arguments.
        let is_without = !keys.is_empty()
            && keys
                .iter()
                .all(|key| ABOUT_THE_CALL.contains(key) && !fields.needed.contains_key(*key));
        if is_without {
            return Some((index, Some("input")));
        }
        let mut whole = WHOLE.iter().filter(|key| keys.contains(key));
        let only = whole.next().filter(|_| whole.next().is_none())?;
        let is_it = keys
            .iter()
            .all(|key| is_known(key) && !fields.needed.contains_key(*key));
        is_it.then_some((index, Some(*only)))
    });
    let around = around.or(is_left_out.then_some((0, None)));
    if around.is_some() {
        return around;
    }
    let is_plain = |name: &NodeId| tree.is(*name, "identifier");
    let named = |name: &NodeId| tree.text(*name).trim_start_matches('_');
    // `(context) => ..` of a tool without a field: no parameter gets what there is not.
    let is_about = |name: &NodeId| is_plain(name) && ABOUT_THE_CALL.contains(&named(name));
    if fields.whole && fields.needed.is_empty() && names.iter().all(is_about) {
        return Some((names.len(), None));
    }
    // `(a, signal) => tides(a.port)`: the only one that something is read from, and a described
    // field is.
    let reads = |name: &NodeId, fits: &dyn Fn(&str) -> bool| {
        takes_out(tree, function.node, tree.text(*name), fits)
    };
    let mut read = names.iter().enumerate().filter(|(_, name)| {
        !BESIDE.contains(&named(name)) && (!is_plain(name) || reads(name, &|_| true))
    });
    let (index, name) = read.next()?;
    let is_it = is_plain(name) && reads(name, &|key| fields.needed.contains_key(key));
    (is_it && read.next().is_none()).then_some((index, None))
}

/// Whether `function` reads a key that `fits` from `name`: `name.key`, `const { key } = name`.
fn takes_out(tree: &Syntax<'_>, function: NodeId, name: &str, fits: &dyn Fn(&str) -> bool) -> bool {
    tree.subtree(function).any(|node| match tree.kind(node) {
        "member_expression" => {
            let from = tree.child(node, "object").map(|from| tree.text(from));
            let key = tree.child(node, "property").map(|key| tree.text(key));
            from == Some(name) && key.is_some_and(&fits)
        }
        "variable_declarator" => {
            let from = tree.child(node, "value").map(|from| tree.text(from));
            let pattern = tree.child(node, "name");
            let pattern = pattern.filter(|p| from == Some(name) && tree.is(*p, "object_pattern"));
            let mut parts = pattern
                .into_iter()
                .flat_map(|pattern| tree.children(pattern));
            parts.any(|part| {
                let key = tree.child(part, "key").or_else(|| tree.child(part, "left"));
                fits(plain_key(tree.text(key.unwrap_or(part))))
            })
        }
        _ => false,
    })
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
