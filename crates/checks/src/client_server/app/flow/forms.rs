//! The forms of code that are known to leave a value as it is. Whatever is not listed here may
//! change it.

use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;

/// Functions of the language and of the frameworks that leave what they get as it is:
/// `response.json(body)` and `reply.send(body)` write it out.
pub(super) fn is_harmless(called: &str) -> bool {
    let writes_out = called
        .rsplit_once('.')
        .is_some_and(|(_, method)| matches!(method, "json" | "jsonp" | "send"));
    writes_out
        || called.starts_with("console.")
        || called.starts_with("JSON.")
        || matches!(
            called,
            "Object.keys"
                | "Object.values"
                | "Object.entries"
                | "Object.fromEntries"
                | "Array.isArray"
                | "structuredClone"
                | "String"
                | "Boolean"
                | "Number"
        )
}

/// Classes of the language that leave what they are made with as it is.
pub(super) fn is_harmless_class(name: &str) -> bool {
    matches!(
        name,
        "URLSearchParams"
            | "URL"
            | "Request"
            | "Response"
            | "NextResponse"
            | "Headers"
            | "Map"
            | "Set"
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
            | "throw_statement"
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
