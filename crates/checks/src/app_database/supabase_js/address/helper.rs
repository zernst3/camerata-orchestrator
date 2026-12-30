//! A small function of the app that reads one setting: `env("SUPABASE_URL")`.

use crate::client_server::syntax::module::{is_function, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Program, Value};

/// What a call with the name of a setting gives.
pub(super) enum Helped {
    /// The setting of this name.
    Setting(String),
    /// Something that the name alone does not say: a list of the app's own, a name with a word put
    /// before it, another setting that comes first.
    Unknown,
}

/// `None` when the call runs no function of the repository with the name of a setting alone.
pub(super) fn helped(program: &Program<'_>, call: At) -> Option<Helped> {
    let module = program.module(call.file)?;
    let tree = &module.tree;
    if !tree.is(call.node, "call_expression") {
        return None;
    }
    let arguments = module.arguments(call.node);
    let [only] = arguments[..] else {
        return None;
    };
    let name = plain_key(tree.text(only));
    let is_a_name = |c: char| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_';
    if !tree.is(only, "string") || !name.contains('_') || !name.chars().all(is_a_name) {
        return None;
    }
    let function = program.callee(call)?;
    let its_own = program.module(function.file)?;
    Some(match gives_the_setting(program, its_own, function) {
        true => Helped::Setting(name.to_string()),
        false => Helped::Unknown,
    })
}

/// Whether the function gives back what the environment has under its first parameter, and nothing
/// else. Every word in it has to be known: whatever is not makes the answer no.
fn gives_the_setting(program: &Program<'_>, module: &Module<'_>, function: At) -> bool {
    let tree = &module.tree;
    let Some(key) = first_parameter(module, function.node) else {
        return false;
    };
    let Some(body) = tree.child(function.node, "body") else {
        return false;
    };
    if takes_a_line(program, module, function, (key, body)) {
        return true;
    }
    let is_read = |node: NodeId| reads(module, node).is_some_and(|by| tree.text(by) == key);
    let nodes: Vec<NodeId> = tree
        .subtree(body)
        .filter(|node| !is_said_only(module, *node, body))
        .collect();
    // What the function names itself. A second value under one name is no longer the setting.
    let declared: Vec<&str> = nodes
        .iter()
        .filter(|node| tree.is(**node, "variable_declarator"))
        .filter_map(|node| tree.child(*node, "name"))
        .map(|name| tree.text(name))
        .collect();
    let is_known = |node: &NodeId| match tree.kind(*node) {
        "string" => plain_key(tree.text(*node)).is_empty(),
        "identifier" => {
            let text = tree.text(*node);
            let is_the_key = text == key && is_read_with(module, *node);
            is_the_key
                || text == "undefined"
                || declared.contains(&text)
                || in_a_read(module, *node)
        }
        "call_expression" => is_read(*node) || is_trimmed(module, *node),
        "member_expression" => in_a_read(module, *node) || is_trimmed(module, tree.parent(*node)),
        "subscript_expression" => is_read(*node),
        "template_string"
        | "object"
        | "array"
        | "assignment_expression"
        | "number"
        | "regex"
        | "augmented_assignment_expression"
        | "new_expression"
        | "class_body" => false,
        kind => !is_function(kind),
    };
    !declared.contains(&key)
        && nodes.iter().any(|node| is_read(*node))
        && nodes.iter().all(is_known)
        && !program.returns(function).is_empty()
}

/// `text.match(new RegExp(`^${name}=(.*)$`, "m"))?.[1]`, where the text is the app's own `.env` file
/// or what the command line tool says of the project on this machine.
fn takes_a_line(
    program: &Program<'_>,
    module: &Module<'_>,
    function: At,
    (key, body): (&str, NodeId),
) -> bool {
    let tree = &module.tree;
    let all = || tree.subtree(body);
    let of_kind = |kind: &'static str| all().filter(move |node| tree.is(*node, kind));
    let texts: Vec<NodeId> = of_kind("template_string").collect();
    let [line] = texts[..] else {
        return false;
    };
    let (before, whole_name) = (format!("`^${{{key}}}="), format!("`^${{{key}}}=\""));
    let line = tree.text(line);
    let is_the_line = line.starts_with(&before) || line.starts_with(&whole_name);
    let is_used_once = of_kind("identifier")
        .filter(|n| tree.text(*n) == key)
        .count()
        == 1;
    // No other text, setting or choice stands beside it.
    let has_more = of_kind("string").any(|text| !matches!(plain_key(tree.text(text)), "" | "m"))
        || of_kind("binary_expression").next().is_some()
        || of_kind("ternary_expression").next().is_some()
        || tree.text(body).contains(".env");
    let mut calls = of_kind("call_expression").filter_map(|call| {
        let called = tree.child(call, "function")?;
        let is_match = tree.child(called, "property").map(|p| tree.text(p)) == Some("match");
        tree.child(called, "object").filter(|_| is_match)
    });
    let (Some(of), None) = (calls.next(), calls.next()) else {
        return false;
    };
    let of = At {
        file: function.file,
        node: module.bare(of),
    };
    let is_its_own = match program.value(of) {
        Value::Code(made) => {
            let text = program.text(made);
            let files = [".env", ".env.local", ".env.development", ".env.test"];
            let is_a_file = |name: &&str| {
                ["'", "\"", "`"]
                    .iter()
                    .any(|q| text.contains(&format!("{name}{q}")))
            };
            files.iter().any(is_a_file) || text.contains("supabase status")
        }
        _ => false,
    };
    is_the_line && is_used_once && !has_more && is_its_own
}

/// The name of the first parameter, when nothing stands in for a missing one.
fn first_parameter<'s>(module: &Module<'s>, function: NodeId) -> Option<&'s str> {
    let tree = &module.tree;
    if let Some(only) = tree.child(function, "parameter") {
        return tree.is(only, "identifier").then(|| tree.text(only));
    }
    let all = tree.child(function, "parameters")?;
    let first = tree.children(all).find(|node| !tree.is(*node, "comment"))?;
    let name = match tree.kind(first) {
        "identifier" => first,
        "required_parameter" if tree.child(first, "value").is_none() => {
            tree.child(first, "pattern")?
        }
        _ => return None,
    };
    tree.is(name, "identifier").then(|| tree.text(name))
}

fn is_the_environment(text: &str) -> bool {
    let text = text.strip_prefix("globalThis.").unwrap_or(text);
    matches!(text, "process.env" | "import.meta.env")
}

/// The key of `process.env[name]` or `Deno.env.get(name)`.
fn reads(module: &Module<'_>, node: NodeId) -> Option<NodeId> {
    let tree = &module.tree;
    match tree.kind(node) {
        "subscript_expression" => {
            let object = tree.child(node, "object")?;
            let is_one = is_the_environment(tree.text(module.bare(object)));
            tree.child(node, "index").filter(|_| is_one)
        }
        "call_expression" => {
            let called = tree.text(tree.child(node, "function")?);
            let is_one = matches!(called, "Deno.env.get" | "Bun.env.get");
            module.arguments(node).first().copied().filter(|_| is_one)
        }
        _ => None,
    }
}

/// Whether the key stands alone in the place of the key.
fn is_read_with(module: &Module<'_>, key: NodeId) -> bool {
    let tree = &module.tree;
    let above = tree.parent(key);
    let of_a_call = tree.parent(above);
    [above, of_a_call]
        .into_iter()
        .any(|read| reads(module, read) == Some(key))
}

/// `process` and `process.env` of `process.env[name]`.
fn in_a_read(module: &Module<'_>, node: NodeId) -> bool {
    let tree = &module.tree;
    let mut at = node;
    for _ in 0..4 {
        let above = tree.parent(at);
        let is_object = [tree.child(above, "object"), tree.child(above, "function")];
        if !is_object.contains(&Some(at)) {
            return false;
        }
        if reads(module, above).is_some() {
            return true;
        }
        at = above;
    }
    false
}

/// `value.trim()`
fn is_trimmed(module: &Module<'_>, call: NodeId) -> bool {
    let tree = &module.tree;
    let called = tree
        .child(call, "function")
        .filter(|_| tree.is(call, "call_expression"));
    let property = called.and_then(|called| tree.child(called, "property"));
    let is_one = property.is_some_and(|p| matches!(tree.text(p), "trim" | "toString"));
    is_one && module.arguments(call).is_empty()
}

/// What stands in an error or in a call whose answer nobody takes changes no answer:
/// `throw new Error(...)`, `console.error(...)`, `process.exit(1)`.
fn is_said_only(module: &Module<'_>, node: NodeId, body: NodeId) -> bool {
    let tree = &module.tree;
    let mut at = node;
    while at != body {
        let above = tree.parent(at);
        let is_a_call = tree.is(above, "expression_statement") && tree.is(at, "call_expression");
        if tree.is(at, "throw_statement") || is_a_call {
            return true;
        }
        if above == at {
            return false;
        }
        at = above;
    }
    false
}
