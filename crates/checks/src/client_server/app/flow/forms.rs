//! The forms of code that are known to leave a value as it is. Whatever is not listed here may
//! change it.

use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{Outside, Value};

/// Whether the name a call or a `new` starts with is the language's own and not one the file
/// declares.
pub(super) fn is_of_the_language<'s>(module: &Module<'s>, called: NodeId) -> bool {
    let root = module
        .tree
        .text(called)
        .split(['.', '[', '?', '('])
        .next()
        .unwrap_or_default();
    module.key_of(root, called).is_none()
}

/// Whether a value is one of the functions of React in `names`.
pub(super) fn is_from_react(value: &Value<'_>, names: &[&str]) -> bool {
    let path = match value {
        Value::Outside(Outside { specifier, path })
            if matches!(
                *specifier,
                "react" | "preact" | "preact/hooks" | "preact/compat"
            ) =>
        {
            path.as_slice()
        }
        // A page that loads React from a script, and a build that adds the import.
        Value::Global(path) => match path.as_slice() {
            [_] | ["React", _] => path.as_slice(),
            _ => return false,
        },
        _ => return false,
    };
    path.last().is_some_and(|last| names.contains(last))
}

/// `get client() {}`: reading the name runs it.
pub(super) fn is_getter(module: &Module<'_>, method: NodeId) -> bool {
    words_before_name(module, method).any(|w| w == "get")
}

/// `static client = ...`: the class has it and not its instances.
pub(super) fn is_static(module: &Module<'_>, member: NodeId) -> bool {
    words_before_name(module, member).any(|w| w == "static")
}

/// `function* all() {}`: a call gives something that gives the values.
pub(super) fn is_generator(module: &Module<'_>, function: NodeId) -> bool {
    let tree = &module.tree;
    tree.kind(function).starts_with("generator_")
        || (tree.is(function, "method_definition")
            && words_before_name(module, function).any(|w| w.contains('*')))
}

fn words_before_name<'s>(
    module: &Module<'s>,
    member: NodeId,
) -> impl Iterator<Item = &'s str> + use<'s> {
    let tree = &module.tree;
    let name = tree
        .child(member, "name")
        .or_else(|| tree.child(member, "property"));
    let start = tree.span(member).0;
    let end = name.map_or(start, |n| tree.span(n).0);
    // A decorator before the name may hold any word.
    let decorated = tree
        .children(member)
        .filter(|c| tree.is(*c, "decorator"))
        .last()
        .map_or(start, |d| tree.span(d).1);
    tree.between(decorated.min(end), end).split_whitespace()
}

/// The text of `` tag`${value}` `` goes to `tag` with the value itself.
pub(super) fn is_given_to_a_tag(module: &Module<'_>, substitution: NodeId) -> bool {
    let tree = &module.tree;
    let template = tree.parent(substitution);
    tree.is(tree.parent(template), "call_expression")
}

/// `a ||= b` gives one of its sides.
pub(super) fn is_logical(operator: &str) -> bool {
    matches!(operator, "||=" | "&&=" | "??=")
}

/// Operators that make something new of their sides.
pub(crate) fn only_compares(operator: &str) -> bool {
    matches!(
        operator,
        "==" | "==="
            | "!="
            | "!=="
            | "<"
            | "<="
            | ">"
            | ">="
            | "in"
            | "instanceof"
            | "+"
            | "-"
            | "*"
            | "/"
            | "%"
            | "**"
            | "&"
            | "|"
            | "^"
            | "<<"
            | ">>"
            | ">>>"
    )
}

/// Functions of the language that leave what they get as it is.
pub(super) fn is_harmless(called: &str) -> bool {
    called.starts_with("console.")
        || called.starts_with("JSON.")
        || matches!(
            called,
            "Object.keys"
                | "Object.fromEntries"
                | "Array.isArray"
                | "structuredClone"
                | "String"
                | "Boolean"
                | "Number"
        )
}

/// Functions of the language that hand out what lies behind the keys of what they get.
pub(super) fn opens_up(called: &str) -> bool {
    matches!(called, "Object.values" | "Object.entries")
}

/// Classes of the language that take what they are made with over as text.
pub(super) fn is_harmless_class(name: &str) -> bool {
    matches!(
        name,
        "URLSearchParams"
            | "URL"
            | "Request"
            | "Response"
            | "NextResponse"
            | "Headers"
            | "Error"
            | "Blob"
    )
}

/// Methods that go over a list and hand each item to a function.
pub(super) fn goes_over(method: &str) -> bool {
    matches!(
        method,
        "forEach" | "map" | "filter" | "find" | "some" | "every" | "flatMap"
    )
}

/// The outermost expression a value passes through on its own.
pub(super) fn is_wrapper(kind: &str) -> bool {
    matches!(
        kind,
        "parenthesized_expression"
            | "await_expression"
            | "as_expression"
            | "satisfies_expression"
            | "non_null_expression"
    )
}

/// Places where a value is only looked at.
pub(super) fn only_looks(kind: &str) -> bool {
    matches!(
        kind,
        "expression_statement"
            | "if_statement"
            | "while_statement"
            | "do_statement"
            | "for_statement"
            | "switch_statement"
            | "switch_case"
            | "template_substitution"
            | "type_query"
            | "export_statement"
            | "export_specifier"
            | "program"
    )
}

/// Places where a name is declared or named and no value is used.
pub(super) fn declares(kind: &str) -> bool {
    matches!(
        kind,
        "import_specifier"
            | "import_clause"
            | "namespace_import"
            | "import_require_clause"
            | "formal_parameters"
            | "rest_pattern"
            | "array_pattern"
            | "catch_clause"
            | "function_declaration"
            | "generator_function_declaration"
            | "function_expression"
            | "generator_function"
            | "class_declaration"
            | "abstract_class_declaration"
            | "class"
            | "nested_type_identifier"
            | "nested_identifier"
            | "labeled_statement"
            | "break_statement"
            | "continue_statement"
    )
}

/// `useEffect(() => { ... }, [value])`: a list of what to watch.
pub(super) fn is_watched(module: &Module<'_>, list: NodeId) -> bool {
    let tree = &module.tree;
    let arguments = tree.parent(list);
    let call = tree.parent(arguments);
    tree.is(arguments, "arguments")
        && tree.children(arguments).next() != Some(list)
        && tree.child(call, "function").is_some_and(|f| {
            let name = tree.text(f).rsplit('.').next().unwrap_or_default();
            matches!(name, "useMemo" | "useCallback" | "useImperativeHandle")
                || (name.starts_with("use") && name.ends_with("Effect"))
        })
}
