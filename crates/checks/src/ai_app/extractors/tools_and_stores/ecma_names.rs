//! JavaScript and TypeScript declarations for [`Names`]: `const`, `let` and `var` (with their
//! value), plain assignments, functions, classes, parameters, imports, `catch` and loop
//! variables. Block scopes are read as their function's scope: a name declared twice in two
//! blocks of one function is [`super::names::Resolved::Several`], which every caller reads as
//! not determined.

use tree_sitter::{Node, Tree};

use super::names::{Bound, Decl, Names};
use crate::extract::ecma_walk::{
    descendants, import_bindings, is_binding_position, is_function_like, namespace_imports, text,
};

/// The declarations and uses of one file.
pub(super) fn read<'t>(tree: &'t Tree, source: &str) -> Names<'t> {
    let root = tree.root_node();
    let nodes = descendants(root);
    let mut names = Names::default();
    names.scope(root.byte_range(), false);
    for node in &nodes {
        if is_function_like(*node) {
            names.scope(node.byte_range(), false);
        }
    }
    let imports = import_bindings(tree, source);
    let namespaces = namespace_imports(tree, source);
    for node in &nodes {
        declare(&mut names, *node, source, root);
    }
    for (local, binding) in &imports {
        if let Some(at) = import_name_node(&nodes, local, source) {
            names.declare(Decl {
                name: local.clone(),
                scope: root.byte_range(),
                class_scope: false,
                // A type-only import makes nothing at runtime.
                bound: if type_only(at) {
                    Bound::Other
                } else {
                    Bound::Import {
                        module: binding.specifier.clone(),
                        export: Some(binding.origin.clone()),
                    }
                },
                at,
                exported: false,
            });
        }
    }
    for (local, specifier) in &namespaces {
        if let Some(at) = import_name_node(&nodes, local, source) {
            names.declare(Decl {
                name: local.clone(),
                scope: root.byte_range(),
                class_scope: false,
                bound: if type_only(at) {
                    Bound::Other
                } else {
                    Bound::Import {
                        module: specifier.clone(),
                        export: None,
                    }
                },
                at,
                exported: false,
            });
        }
    }
    // Plain assignments last: each belongs to the scope that declares its name.
    for node in &nodes {
        if matches!(
            node.kind(),
            "assignment_expression" | "augmented_assignment_expression"
        ) {
            assignment(&mut names, *node, source, root);
        }
    }
    for node in &nodes {
        if is_use(*node) {
            names.add_use(text(*node, source), *node);
        }
    }
    names
}

/// The identifier that an import binds `local` with.
fn import_name_node<'t>(nodes: &[Node<'t>], local: &str, source: &str) -> Option<Node<'t>> {
    nodes.iter().copied().find(|n| {
        n.kind() == "identifier"
            && text(*n, source) == local
            && is_binding_position(*n)
            && n.parent().is_some_and(|p| {
                matches!(
                    p.kind(),
                    "import_clause" | "import_specifier" | "namespace_import"
                )
            })
    })
}

/// Whether an import binding is type-only: `import type { X }`, `import { type X }`.
fn type_only(at: Node<'_>) -> bool {
    let has_type_keyword = |n: Node<'_>| {
        let mut cursor = n.walk();
        let found = n.children(&mut cursor).any(|c| c.kind() == "type");
        found
    };
    let mut current = at.parent();
    while let Some(n) = current {
        match n.kind() {
            "import_specifier" if has_type_keyword(n) => return true,
            "import_statement" => return has_type_keyword(n),
            _ => {}
        }
        current = n.parent();
    }
    false
}

/// The byte range of the function around `node` (not `node` itself), or the file's.
fn enclosing_scope(node: Node<'_>, root: Node<'_>) -> std::ops::Range<usize> {
    let mut current = node.parent();
    while let Some(n) = current {
        if is_function_like(n) {
            return n.byte_range();
        }
        current = n.parent();
    }
    root.byte_range()
}

fn declare<'t>(names: &mut Names<'t>, node: Node<'t>, source: &str, root: Node<'t>) {
    match node.kind() {
        "variable_declarator" => {
            let Some(name) = node.child_by_field_name("name") else {
                return;
            };
            let exported = node
                .parent()
                .and_then(|p| p.parent())
                .is_some_and(|g| g.kind() == "export_statement");
            if name.kind() == "identifier" {
                let bound = match node.child_by_field_name("value") {
                    Some(value) => Bound::Value(value),
                    None => Bound::Other,
                };
                names.declare(Decl {
                    name: text(name, source).to_string(),
                    scope: enclosing_scope(node, root),
                    class_scope: false,
                    bound,
                    at: name,
                    exported,
                });
            } else {
                pattern(names, name, source, enclosing_scope(node, root), exported);
            }
        }
        "function_declaration" | "generator_function_declaration" | "class_declaration" => {
            let Some(name) = node.child_by_field_name("name") else {
                return;
            };
            let bound = if node.kind() == "class_declaration" {
                Bound::Class(node)
            } else {
                Bound::Function(node)
            };
            names.declare(Decl {
                name: text(name, source).to_string(),
                scope: enclosing_scope(node, root),
                class_scope: false,
                bound,
                at: name,
                exported: node
                    .parent()
                    .is_some_and(|p| p.kind() == "export_statement"),
            });
            if is_function_like(node) {
                parameters(names, node, source);
            }
        }
        _ if is_function_like(node) => parameters(names, node, source),
        "catch_clause" => {
            if let Some(parameter) = node.child_by_field_name("parameter") {
                pattern(names, parameter, source, enclosing_scope(node, root), false);
            }
        }
        "for_in_statement" => {
            if let Some(left) = node.child_by_field_name("left") {
                pattern(names, left, source, enclosing_scope(node, root), false);
            }
        }
        _ => {}
    }
}

/// The parameters of a function, each bound to whatever the caller passes.
fn parameters<'t>(names: &mut Names<'t>, function: Node<'t>, source: &str) {
    let list: Vec<Node<'t>> = match (
        function.child_by_field_name("parameters"),
        function.child_by_field_name("parameter"),
    ) {
        (Some(params), _) => vec![params],
        (None, Some(single)) => vec![single],
        (None, None) => Vec::new(),
    };
    for params in list {
        for node in descendants(params) {
            if matches!(
                node.kind(),
                "identifier" | "shorthand_property_identifier_pattern"
            ) && is_binding_position(node)
            {
                names.declare(Decl {
                    name: text(node, source).to_string(),
                    scope: function.byte_range(),
                    class_scope: false,
                    bound: Bound::Param,
                    at: node,
                    exported: false,
                });
            }
        }
    }
}

/// Every name a destructuring pattern (or a loop or catch target) declares, none of them settled.
fn pattern<'t>(
    names: &mut Names<'t>,
    node: Node<'t>,
    source: &str,
    scope: std::ops::Range<usize>,
    exported: bool,
) {
    for n in descendants(node) {
        if matches!(
            n.kind(),
            "identifier" | "shorthand_property_identifier_pattern"
        ) && (n.id() == node.id() || is_binding_position(n))
        {
            names.declare(Decl {
                name: text(n, source).to_string(),
                scope: scope.clone(),
                class_scope: false,
                bound: Bound::Other,
                at: n,
                exported,
            });
        }
    }
}

/// `x = value` (or `x += value`) belongs to the scope that declares `x`, else to the file.
fn assignment<'t>(names: &mut Names<'t>, node: Node<'t>, source: &str, root: Node<'t>) {
    let Some(left) = node.child_by_field_name("left") else {
        return;
    };
    if left.kind() != "identifier" {
        return;
    }
    let name = text(left, source).to_string();
    let scope = names
        .declaring_scope(&name, node.start_byte())
        .unwrap_or_else(|| root.byte_range());
    let bound = match (node.kind(), node.child_by_field_name("right")) {
        ("assignment_expression", Some(right)) => Bound::Value(right),
        _ => Bound::Other,
    };
    names.declare(Decl {
        name,
        scope,
        class_scope: false,
        bound,
        at: left,
        exported: false,
    });
}

/// An identifier that reads a name: not a declaration, not an assignment's target, not a
/// property name (those are `property_identifier` nodes).
fn is_use(node: Node<'_>) -> bool {
    if !matches!(node.kind(), "identifier" | "shorthand_property_identifier") {
        return false;
    }
    if is_binding_position(node) {
        return false;
    }
    let Some(parent) = node.parent() else {
        return false;
    };
    if matches!(
        parent.kind(),
        "assignment_expression" | "augmented_assignment_expression"
    ) && parent
        .child_by_field_name("left")
        .is_some_and(|l| l.id() == node.id())
    {
        return false;
    }
    !matches!(
        parent.kind(),
        "import_specifier" | "import_clause" | "namespace_import"
    )
}
