//! What a dict holds, and the function an expression stands for.

use crate::client_server::syntax::At;
use crate::extract::python_program::{is_function, PythonProgram, Star, Value};

/// Dicts put into one another.
const MAX_INNER: usize = 8;

/// The keys under which a dict that describes a tool holds the code that runs it.
const CODE_KEYS: &[&str] = &[
    "handler",
    "function",
    "func",
    "fn",
    "callable",
    "run",
    "execute",
    "call",
    "callback",
    "invoke",
    "implementation",
    "handle",
];

/// The entries of a dict, each key once, and whether those are all.
pub(super) struct Members {
    pub(super) list: Vec<(String, At)>,
    pub(super) whole: bool,
}

impl Members {
    pub(super) fn of(list: Vec<(String, At)>) -> Self {
        Members { list, whole: true }
    }

    pub(super) fn get(&self, key: &str) -> Option<At> {
        self.list.iter().find(|(k, _)| k == key).map(|(_, at)| *at)
    }

    /// A later entry wins.
    fn set(&mut self, key: String, value: At) {
        self.list.retain(|(k, _)| *k != key);
        self.list.push((key, value));
    }
}

/// Whether an expression of this kind may stand for a description, a tool call, or a part of one.
/// Most nodes of a file do not, and need not be remembered.
pub(super) fn holds_a_value(kind: &str) -> bool {
    matches!(
        kind,
        "identifier"
            | "attribute"
            | "subscript"
            | "call"
            | "dictionary"
            | "list"
            | "tuple"
            | "set"
            | "list_comprehension"
            | "set_comprehension"
            | "dictionary_comprehension"
            | "generator_expression"
            | "conditional_expression"
            | "boolean_operator"
            | "binary_operator"
    )
}

/// The expression inside parentheses, `await` and `name := ..`.
pub(super) fn bare(program: &PythonProgram<'_>, at: At) -> At {
    let Some(tree) = program.tree(at.file) else {
        return at;
    };
    let mut node = at.node;
    loop {
        let inner = match tree.kind(node) {
            "parenthesized_expression" | "await" => tree.children(node).next(),
            "named_expression" => tree.child(node, "value"),
            _ => None,
        };
        match inner {
            Some(inner) => node = inner,
            None => return At { node, ..at },
        }
    }
}

/// The full name of what a call calls, when it is not of the repository.
pub(super) fn outside(program: &PythonProgram<'_>, call: At) -> Option<String> {
    match program.value(program.child(call, "function")?) {
        Value::Outside(name) => Some(name),
        _ => None,
    }
}

/// Whether the code at `at` writes a dict: `{..}`, `dict(..)` or one of the SDKs' types, which
/// are dicts with names for their keys.
pub(super) fn is_dict(program: &PythonProgram<'_>, at: At) -> bool {
    match program.kind(at) {
        "dictionary" => true,
        "call" => outside(program, at).is_some_and(|name| {
            name == "builtins.dict"
                || name.starts_with("openai.types.")
                || name.starts_with("anthropic.types.")
                || name.starts_with("mcp.types.")
                || name.starts_with("mcp_types.")
                || name == "mcp.Tool"
        }),
        _ => false,
    }
}

/// The dict an expression stands for.
pub(super) fn dict(program: &PythonProgram<'_>, at: At) -> Option<At> {
    let Value::Code(code) = program.value(at) else {
        return None;
    };
    if is_dict(program, code) {
        return Some(code);
    }
    // `{"input_schema": schema_of(inner)}`.
    if program.kind(code) != "call" {
        return None;
    }
    let returns = program.returns(program.callee(code)?);
    match returns.as_slice() {
        [one] => match program.value(*one) {
            Value::Code(made) => is_dict(program, made).then_some(made),
            _ => None,
        },
        _ => None,
    }
}

/// The entries of the dict written at `dict`, with the ones that are set later.
pub(super) fn members(program: &PythonProgram<'_>, dict: At) -> Members {
    let mut found = Members {
        list: Vec::new(),
        whole: true,
    };
    add(program, dict, MAX_INNER, &mut found);
    found
}

fn add(program: &PythonProgram<'_>, at: At, left: usize, found: &mut Members) {
    let (Some(tree), Some(left)) = (program.tree(at.file), left.checked_sub(1)) else {
        found.whole = false;
        return;
    };
    let here = |node| At { node, ..at };
    let inner = |from: At, found: &mut Members| match dict(program, from) {
        Some(dict) => add(program, dict, left, found),
        None => found.whole = false,
    };
    if tree.is(at.node, "call") {
        for argument in program.arguments(at) {
            match (argument.name, argument.star) {
                (Some(name), _) => found.set(name.to_string(), here(argument.value)),
                _ => inner(here(argument.value), found),
            }
        }
    }
    for node in tree.children(at.node) {
        match tree.kind(node) {
            "pair" => {
                let key = tree.child(node, "key").map(here);
                match (key.and_then(|k| program.text(k)), tree.child(node, "value")) {
                    (Some(key), Some(value)) => found.set(key, here(value)),
                    _ => found.whole = false,
                }
            }
            "dictionary_splat" => match tree.children(node).next() {
                Some(from) => inner(here(from), found),
                None => found.whole = false,
            },
            _ => {}
        }
    }
    for change in program.changes(at) {
        match entry(program, *change).filter(|(on, ..)| program.value(*on) == Value::Code(at)) {
            Some((_, key, value)) => found.set(key, value),
            None => found.whole = false,
        }
    }
}

/// The dict, the key and the value of `dict["key"] = value`.
pub(super) fn entry(program: &PythonProgram<'_>, assignment: At) -> Option<(At, String, At)> {
    if program.kind(assignment) != "assignment" {
        return None;
    }
    let left = program.child(assignment, "left")?;
    if program.kind(left) != "subscript" {
        return None;
    }
    let key = program.text(program.child(left, "subscript")?)?;
    let value = program.child(assignment, "right")?;
    Some((program.child(left, "value")?, key, value))
}

/// The function of the repository an expression stands for.
pub(super) fn function(program: &PythonProgram<'_>, at: At) -> Option<At> {
    match program.value(at) {
        Value::Code(code) if is_function(program.kind(code)) => Some(code),
        _ => None,
    }
}

/// Whether an expression may stand for a function the code does not show. A text, a number or a
/// list never does.
pub(super) fn may_be_function(program: &PythonProgram<'_>, at: At) -> bool {
    match program.value(at) {
        Value::Code(code) => matches!(
            program.kind(code),
            "call" | "subscript" | "attribute" | "conditional_expression" | "class_definition"
        ),
        Value::Module(_) => false,
        Value::Param { .. } | Value::Outside(_) | Value::Unknown => true,
    }
}

/// What a dict holds beside a tool's description that runs it, or may do so, with its key.
pub(super) fn code_of(program: &PythonProgram<'_>, members: &Members) -> Option<(String, At)> {
    CODE_KEYS.iter().find_map(|key| {
        let code = members.get(key)?;
        let runs = function(program, code).is_some()
            || (may_be_function(program, code) && dict(program, code).is_none());
        runs.then(|| ((*key).to_string(), code))
    })
}

/// The value of the first argument that stands on its own.
pub(super) fn first_argument(program: &PythonProgram<'_>, call: At) -> Option<At> {
    let first = program.arguments(call).into_iter().next()?;
    (first.name.is_none() && first.star == Star::None).then_some(At {
        node: first.value,
        ..call
    })
}

/// Whether a callee, as written, only writes something down.
pub(super) fn is_log(callee: &str) -> bool {
    let mut parts = callee.rsplit('.');
    let last = parts.next().unwrap_or_default();
    callee == "print"
        || (parts.next().is_some()
            && matches!(
                last,
                "log" | "info" | "debug" | "warning" | "error" | "exception" | "critical"
            ))
}

/// The texts that `tool_of(kind)["name"]` may be: what each dict that the function gives back has
/// there. `None` when one is not shown.
pub(super) fn made_texts(program: &PythonProgram<'_>, at: At) -> Option<Vec<String>> {
    let at = bare(program, at);
    if program.kind(at) != "subscript" {
        return None;
    }
    let key = program.text(program.child(at, "subscript")?)?;
    let made = bare(program, program.child(at, "value")?);
    if program.kind(made) != "call" {
        return None;
    }
    let returns = program.returns(program.callee(made)?);
    let texts = returns.into_iter().map(|one| {
        let one = members(program, dict(program, one)?);
        program.text(one.get(&key)?)
    });
    texts
        .collect::<Option<Vec<_>>>()
        .filter(|texts| !texts.is_empty())
}
