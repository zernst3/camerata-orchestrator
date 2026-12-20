//! Python declarations for [`Names`]: assignments, `with ... as`, functions, classes,
//! parameters, imports, loop and `except` targets. A name assigned in a function is that
//! function's (unless the function declares it `global`); a class body is a scope its methods do
//! not see, as in Python itself.

use std::collections::HashSet;
use std::ops::Range;

use tree_sitter::{Node, Tree};

use super::names::{Bound, Decl, Names};
use crate::extract::ecma_walk::{descendants, named_children, text};

/// The declarations and uses of one file.
pub(super) fn read<'t>(tree: &'t Tree, source: &str) -> Names<'t> {
    let root = tree.root_node();
    let nodes = descendants(root);
    let mut names = Names::default();
    names.scope(root.byte_range(), false);
    for node in &nodes {
        match node.kind() {
            "function_definition" | "lambda" => names.scope(node.byte_range(), false),
            "class_definition" => {
                if let Some(body) = node.child_by_field_name("body") {
                    names.scope(body.byte_range(), true);
                }
            }
            _ => {}
        }
    }
    let mut declared: HashSet<usize> = HashSet::new();
    let mut reader = Reader {
        names: &mut names,
        source,
        root,
        declared: &mut declared,
    };
    for node in &nodes {
        reader.declare(*node);
    }
    for node in &nodes {
        if node.kind() == "identifier" && !declared.contains(&node.id()) && is_use(*node) {
            names.add_use(text(*node, source), *node);
        }
    }
    names
}

struct Reader<'a, 't> {
    names: &'a mut Names<'t>,
    source: &'a str,
    root: Node<'t>,
    declared: &'a mut HashSet<usize>,
}

impl<'t> Reader<'_, 't> {
    fn add(&mut self, at: Node<'t>, scope: Range<usize>, class_scope: bool, bound: Bound<'t>) {
        self.declared.insert(at.id());
        self.names.declare(Decl {
            name: text(at, self.source).to_string(),
            scope,
            class_scope,
            bound,
            at,
            exported: false,
        });
    }

    /// The scope a name written at `node` belongs to.
    fn scope_for(&self, node: Node<'t>, name: &str) -> (Range<usize>, bool) {
        let mut current = node.parent();
        while let Some(n) = current {
            match n.kind() {
                "function_definition" | "lambda" => {
                    if declares_global(n, name, self.source) {
                        return (self.root.byte_range(), false);
                    }
                    return (n.byte_range(), false);
                }
                "block" if n.parent().is_some_and(|p| p.kind() == "class_definition") => {
                    return (n.byte_range(), true);
                }
                _ => {}
            }
            current = n.parent();
        }
        (self.root.byte_range(), false)
    }

    fn declare_at(&mut self, at: Node<'t>, bound: Bound<'t>) {
        let name = text(at, self.source).to_string();
        let (scope, class_scope) = self.scope_for(at, &name);
        self.add(at, scope, class_scope, bound);
    }

    fn declare(&mut self, node: Node<'t>) {
        match node.kind() {
            "assignment" => {
                let Some(left) = node.child_by_field_name("left") else {
                    return;
                };
                if left.kind() == "identifier" {
                    // `x: int` with no value declares nothing.
                    if let Some(right) = node.child_by_field_name("right") {
                        self.declare_at(left, Bound::Value(right));
                    }
                } else {
                    self.pattern(left);
                }
            }
            "augmented_assignment" => {
                if let Some(left) = node
                    .child_by_field_name("left")
                    .filter(|l| l.kind() == "identifier")
                {
                    self.declare_at(left, Bound::Other);
                }
            }
            "named_expression" => {
                if let (Some(name), Some(value)) = (
                    node.child_by_field_name("name"),
                    node.child_by_field_name("value"),
                ) {
                    self.declare_at(name, Bound::Value(value));
                }
            }
            "for_statement" | "for_in_clause" => {
                if let Some(left) = node.child_by_field_name("left") {
                    self.pattern(left);
                }
            }
            "as_pattern" => self.as_pattern(node),
            "function_definition" => {
                // The name belongs to the scope around the `def`, not to the function itself.
                if let Some(name) = node.child_by_field_name("name") {
                    let (scope, class_scope) = self.scope_for(node, text(name, self.source));
                    self.add(name, scope, class_scope, Bound::Function(node));
                }
                self.parameters(node);
            }
            "lambda" => self.parameters(node),
            "class_definition" => {
                if let Some(name) = node.child_by_field_name("name") {
                    self.declare_at(name, Bound::Class(node));
                }
            }
            "import_statement" => self.import(node, None),
            "import_from_statement" => {
                let module = node
                    .child_by_field_name("module_name")
                    .map(|m| compact(text(m, self.source)));
                self.import(node, module);
            }
            "nonlocal_statement" => {
                // A name another function owns: not settled here.
                for name in named_children(node)
                    .into_iter()
                    .filter(|n| n.kind() == "identifier")
                {
                    self.declare_at(name, Bound::Other);
                }
            }
            _ => {}
        }
    }

    /// `with value as name` binds the value; `except E as name` binds nothing the code settles.
    fn as_pattern(&mut self, node: Node<'t>) {
        let Some(alias) = node.child_by_field_name("alias") else {
            return;
        };
        let target = descendants(alias)
            .into_iter()
            .find(|n| n.kind() == "identifier");
        let Some(target) = target else {
            return;
        };
        let in_with = node.parent().is_some_and(|p| p.kind() == "with_item");
        let value = named_children(node).into_iter().next();
        match (in_with, value) {
            (true, Some(value)) if value.id() != alias.id() => {
                self.declare_at(target, Bound::Value(value))
            }
            _ => self.declare_at(target, Bound::Other),
        }
    }

    fn pattern(&mut self, node: Node<'t>) {
        for n in descendants(node) {
            if n.kind() == "identifier" && !is_attribute_name(n) {
                self.declare_at(n, Bound::Other);
            }
        }
    }

    fn parameters(&mut self, function: Node<'t>) {
        let Some(params) = function.child_by_field_name("parameters") else {
            return;
        };
        for param in named_children(params) {
            let name = match param.kind() {
                "identifier" => Some(param),
                "default_parameter" | "typed_default_parameter" => {
                    param.child_by_field_name("name")
                }
                _ => named_children(param)
                    .into_iter()
                    .find(|n| n.kind() == "identifier"),
            };
            if let Some(name) = name {
                self.add(name, function.byte_range(), false, Bound::Param);
            }
        }
    }

    /// `import a.b` binds `a`; `import a.b as c` and `from m import x as c` bind `c`.
    fn import(&mut self, node: Node<'t>, from: Option<String>) {
        let skip = node.child_by_field_name("module_name").map(|m| m.id());
        for child in named_children(node) {
            if Some(child.id()) == skip {
                continue;
            }
            let (module, local) = match child.kind() {
                "dotted_name" => {
                    let full = compact(text(child, self.source));
                    let first = named_children(child).into_iter().next();
                    match &from {
                        Some(m) => (format!("{m}.{full}"), first),
                        None => (full, first),
                    }
                }
                "aliased_import" => {
                    let name = child
                        .child_by_field_name("name")
                        .map(|n| compact(text(n, self.source)))
                        .unwrap_or_default();
                    let module = match &from {
                        Some(m) => format!("{m}.{name}"),
                        None => name,
                    };
                    (module, child.child_by_field_name("alias"))
                }
                _ => continue,
            };
            if let Some(local) = local {
                self.declare_at(
                    local,
                    Bound::Import {
                        module,
                        export: None,
                    },
                );
            }
        }
    }
}

/// Whether a function declares `name` with `global` in its own body.
fn declares_global(function: Node<'_>, name: &str, source: &str) -> bool {
    let Some(body) = function.child_by_field_name("body") else {
        return false;
    };
    descendants(body).into_iter().any(|n| {
        n.kind() == "global_statement"
            && named_children(n)
                .into_iter()
                .any(|i| i.kind() == "identifier" && text(i, source) == name)
    })
}

/// The `attr` of `obj.attr`.
fn is_attribute_name(node: Node<'_>) -> bool {
    node.parent().is_some_and(|p| {
        p.kind() == "attribute"
            && p.child_by_field_name("attribute")
                .is_some_and(|a| a.id() == node.id())
    })
}

/// An identifier that reads a name: not an attribute's name, a keyword argument's name, part of
/// an import or a `global` statement.
fn is_use(node: Node<'_>) -> bool {
    if is_attribute_name(node) {
        return false;
    }
    let Some(parent) = node.parent() else {
        return false;
    };
    match parent.kind() {
        "keyword_argument" => parent
            .child_by_field_name("name")
            .is_none_or(|n| n.id() != node.id()),
        "dotted_name"
        | "aliased_import"
        | "global_statement"
        | "nonlocal_statement"
        | "import_statement"
        | "import_from_statement" => false,
        _ => true,
    }
}

fn compact(text: &str) -> String {
    text.split_whitespace().collect()
}
