//! Uses of a library that its reader doesn't follow: a class made from the library's, an addition
//! by somebody else, the library handed to a function. Any end may stand behind one.

use std::collections::HashSet;

use super::Library;
use crate::client_server::syntax::module::{is_class, is_function, Module};
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::{At, FileId, Value};
use crate::message_ends::code::Code;
use crate::message_ends::form::Gap;
use crate::model_calls::normalize_specifier;

/// What a reader makes of one name that a package gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Use {
    /// The reader follows what is made or called with it.
    Followed,
    /// It sends and receives nothing.
    Harmless,
    NotFollowed,
}

pub(super) fn gaps(code: &Code<'_, '_>, library: &Library) -> Vec<Gap> {
    let belongs = |specifier: &str| normalize_specifier(specifier).contains(library.family);
    if library.family.is_empty() || !code.uses_package(|p| p.contains(library.family)) {
        return Vec::new();
    }
    let mut places: Vec<At> = Vec::new();
    for (file, module) in code.program.files() {
        for (key, _) in module.bindings() {
            for node in module.places_of(key) {
                let at = At { file, node: *node };
                let Value::Outside(outside) = code.program.value(at) else {
                    continue;
                };
                if belongs(outside.specifier) {
                    let package = normalize_specifier(outside.specifier);
                    let path: Vec<&str> = outside.path.clone();
                    places.extend(not_followed(module, at, library, &package, path));
                }
            }
        }
        places.extend(imports(module, file, library, &belongs));
    }
    let mut lines = HashSet::new();
    places.sort();
    let mut found = Vec::new();
    for at in places {
        let place = code.place(at);
        if lines.insert((place.file, place.line)) {
            let why = "this use of the library is not followed";
            found.extend(library.roads.iter().map(|r| code.gap(None, *r, at, why)));
        }
    }
    found
}

fn not_followed(
    module: &Module<'_>,
    at: At,
    library: &Library,
    package: &str,
    path: Vec<&str>,
) -> Option<At> {
    let tree = &module.tree;
    let mut path = path;
    let mut node = at.node;
    let up = loop {
        let up = tree.parent(node);
        if tree.is(up, "member_expression") && tree.child(up, "object") == Some(node) {
            path.push(tree.child(up, "property").map_or("", |key| tree.text(key)));
            node = up;
        } else if matches!(
            tree.kind(up),
            "parenthesized_expression" | "await_expression"
        ) {
            node = up;
        } else {
            break up;
        }
    };
    let name = path.iter().find(|name| **name != "default").copied();
    let of = (library.follows)(package, name.unwrap_or_default());
    if of == Use::Harmless {
        return None;
    }
    let is_right = |field: &str| tree.child(up, field) == Some(node);
    let is_fine = match tree.kind(up) {
        "call_expression" => is_right("function") && of == Use::Followed,
        "new_expression" => is_right("constructor") && of == Use::Followed,
        // The name itself, and another name for it, whose uses are found on their own.
        "variable_declarator" => true,
        "import_specifier" | "import_clause" | "namespace_import" | "export_specifier" => true,
        "nested_type_identifier" | "nested_identifier" | "type_query" => true,
        "extends_type_clause" | "implements_clause" => true,
        "object_pattern" | "pair_pattern" | "object_assignment_pattern" => true,
        // `x instanceof Worker`
        "binary_expression" => is_right("right"),
        _ => false,
    };
    let at = At { node, ..at };
    (!is_fine).then_some(at)
}

/// Imports whose names say too little: an addition whose name stands only in a page, a package
/// that is loaded while the app runs.
fn imports(
    module: &Module<'_>,
    file: FileId,
    library: &Library,
    belongs: &impl Fn(&str) -> bool,
) -> Vec<At> {
    let tree = &module.tree;
    let mut found: Vec<NodeId> = Vec::new();
    for import in tree.children(tree.root()) {
        let source = tree.child(import, "source").map(|s| tree.text(s));
        let source = source.map(|s| s.trim_matches(['"', '\'']));
        let Some(source) = source.filter(|s| belongs(s)) else {
            continue;
        };
        let package = normalize_specifier(source);
        // `<IoProvider>`
        let names = tree.subtree(import).filter(|n| tree.is(*n, "identifier"));
        let mut names = names.map(|n| tree.text(n));
        let elements = ["jsx_opening_element", "jsx_self_closing_element"];
        let is_element = names.any(|name| {
            (library.follows)(&package, name) == Use::NotFollowed
                && tree.subtree(tree.root()).any(|n| {
                    elements.contains(&tree.kind(n))
                        && tree.child(n, "name").is_some_and(|e| tree.text(e) == name)
                })
        });
        if is_element {
            found.push(import);
        }
    }
    for call in &module.calls {
        if !module.required(*call).is_some_and(belongs) {
            continue;
        }
        let mut node = *call;
        let up = loop {
            let up = tree.parent(node);
            if !matches!(
                tree.kind(up),
                "parenthesized_expression" | "await_expression"
            ) {
                break up;
            }
            node = up;
        };
        // `let connection: import("socket.io-client").Socket`
        if is_in_a_type(tree, *call) {
            continue;
        }
        let is_loaded_later = tree.child(*call, "function").map(|f| tree.text(f)) == Some("import");
        // A name for it, a call of it and a member of it are followed like those of an import.
        let is_fine = match tree.kind(up) {
            "variable_declarator" | "expression_statement" | "new_expression" => true,
            "call_expression" => tree.child(up, "function") == Some(node),
            // `import("x").then(...)`
            "member_expression" => !is_loaded_later || node != *call,
            kind => is_class(kind),
        };
        if !is_fine {
            found.push(node);
        }
    }
    found.into_iter().map(|node| At { file, node }).collect()
}

fn is_in_a_type(tree: &Syntax<'_>, node: NodeId) -> bool {
    let mut node = node;
    loop {
        let kind = tree.kind(node);
        if kind.contains("type") {
            return true;
        }
        let up = tree.parent(node);
        if up == node || kind.ends_with("statement") || is_function(kind) {
            return false;
        }
        node = up;
    }
}
