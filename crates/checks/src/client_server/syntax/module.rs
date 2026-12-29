//! What one JavaScript or TypeScript file declares, imports and exports, by name and scope.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use super::tree::{NodeId, Syntax};
use crate::client_server::limits::MAX_SCOPES;
use crate::extract::ecma_walk::{parse_path, unquote};

/// Which export of a module an import takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Origin<'s> {
    Named(&'s str),
    Default,
    /// `import * as x`.
    Namespace,
    /// `require("x")`: the module's `module.exports`.
    Require,
}

/// What a name stands for where it is declared.
#[derive(Debug, Clone)]
pub(crate) enum Binding<'s> {
    Import {
        specifier: &'s str,
        origin: Origin<'s>,
    },
    /// `const x = <node>`.
    Value(NodeId),
    /// `const { a: { x } } = <node>`: the keys that lead to the name.
    Taken {
        from: NodeId,
        path: Vec<&'s str>,
    },
    Param(Param<'s>),
    /// `...rest`: the parameters from this one on, as a list.
    Rest(Param<'s>),
    /// A function, class or enum declaration.
    Declared(NodeId),
    /// Declared in a way that shows no value: `let x;`, a loop variable, a `catch` parameter.
    Other,
}

/// A parameter: which function, which position, the keys that lead to the name when it is
/// destructured, and its default.
#[derive(Debug, Clone)]
pub(crate) struct Param<'s> {
    pub(crate) function: NodeId,
    pub(crate) index: usize,
    pub(crate) path: Vec<&'s str>,
    pub(crate) default: Option<NodeId>,
}

/// What a module gives out under one name.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Export<'s> {
    /// A name of this file.
    Local(&'s str),
    /// An expression or a declaration.
    Node(NodeId),
    /// An export of another module.
    From {
        specifier: &'s str,
        origin: Origin<'s>,
    },
}

/// The key of a name: the node that opens its scope, and the name.
pub(crate) type Scoped<'s> = (NodeId, &'s str);

/// One parsed file.
#[derive(Debug)]
pub(crate) struct Module<'s> {
    pub(crate) tree: Syntax<'s>,
    bindings: HashMap<Scoped<'s>, Binding<'s>>,
    /// Names assigned again after their declaration, and how often: their value is not the
    /// declared one.
    written: HashMap<Scoped<'s>, usize>,
    /// Names whose object is changed after its declaration, with the keys written (`None` when a
    /// key is computed or the whole object is handed to `Object.assign`).
    changed: HashMap<Scoped<'s>, Vec<Option<&'s str>>>,
    /// Fields written through `this`: their value is not the one the class declares.
    fields_written: HashMap<&'s str, Vec<Option<NodeId>>>,
    pub(crate) exports: HashMap<&'s str, Export<'s>>,
    pub(crate) star_exports: Vec<&'s str>,
    /// Every place a name is written as an expression.
    uses: HashMap<&'s str, Vec<NodeId>>,
    /// Every call and `new`, in document order.
    pub(crate) calls: Vec<NodeId>,
    /// Every tag of JSX that opens an element, in document order.
    pub(crate) tags: Vec<NodeId>,
    /// Every `this` and `super`, in document order.
    owns: Vec<NodeId>,
    /// Every place a member is read or written, by its key: `x.key` and `x["key"]`.
    members: HashMap<&'s str, Vec<NodeId>>,
    /// Every place a pattern takes a key out: `{ key }` and `{ key: name }`, the node that
    /// receives it.
    taken: HashMap<&'s str, Vec<NodeId>>,
    /// Every value that an object or a class is written with under a key: `{ key: x }`, `{ key }`
    /// and the field `key = x`.
    given: HashMap<&'s str, Vec<NodeId>>,
    /// The places of [`Self::uses`] by what the name stands for there. Built on first use.
    by_name: OnceLock<HashMap<Option<Scoped<'s>>, Vec<NodeId>>>,
}

/// A function, method or arrow.
pub(crate) fn is_function(kind: &str) -> bool {
    matches!(
        kind,
        "function_declaration"
            | "generator_function_declaration"
            | "function_expression"
            | "generator_function"
            | "arrow_function"
            | "method_definition"
    )
}

pub(crate) fn is_class(kind: &str) -> bool {
    matches!(
        kind,
        "class_declaration" | "class" | "abstract_class_declaration"
    )
}

fn opens_scope(kind: &str) -> bool {
    is_function(kind)
        || matches!(
            kind,
            "program"
                | "statement_block"
                | "for_statement"
                | "for_in_statement"
                | "catch_clause"
                | "switch_body"
                | "class_static_block"
        )
}

impl<'s> Module<'s> {
    /// Read the file at `path`. `None` when it is not JavaScript or TypeScript or is nested past
    /// the limit.
    pub(crate) fn read(path: &str, source: &'s str) -> Option<Self> {
        let parsed = parse_path(path, source)?;
        let tree = Syntax::new(&parsed, source, opens_scope);
        drop(parsed);
        let mut module = Module {
            tree,
            bindings: HashMap::new(),
            written: HashMap::new(),
            changed: HashMap::new(),
            fields_written: HashMap::new(),
            exports: HashMap::new(),
            star_exports: Vec::new(),
            uses: HashMap::new(),
            calls: Vec::new(),
            tags: Vec::new(),
            owns: Vec::new(),
            members: HashMap::new(),
            taken: HashMap::new(),
            given: HashMap::new(),
            by_name: OnceLock::new(),
        };
        module.declare_all();
        module.read_writes();
        Some(module)
    }

    /// The nearest enclosing scope of `node` that belongs to a function or the file.
    fn function_scope(&self, node: NodeId) -> NodeId {
        let mut scope = self.tree.scope(node);
        for _ in 0..MAX_SCOPES {
            if scope == self.tree.root() || is_function(self.tree.kind(scope)) {
                break;
            }
            scope = self.tree.scope(scope);
        }
        scope
    }

    /// The function `node` lies in, if any.
    pub(crate) fn function_of(&self, node: NodeId) -> Option<NodeId> {
        let scope = self.function_scope(node);
        (scope != self.tree.root()).then_some(scope)
    }

    fn declare(&mut self, scope: NodeId, name: &'s str, binding: Binding<'s>) {
        match self.bindings.entry((scope, name)) {
            Entry::Vacant(free) => {
                free.insert(binding);
            }
            Entry::Occupied(mut taken) => {
                taken.insert(Binding::Other);
                // Declared twice: it holds one value and then another.
                *self.written.entry((scope, name)).or_default() += 2;
            }
        }
    }

    fn declare_all(&mut self) {
        for id in self.tree.subtree(self.tree.root()) {
            match self.tree.kind(id) {
                kind @ ("identifier" | "shorthand_property_identifier") => {
                    let name = self.tree.text(id);
                    self.uses.entry(name).or_default().push(id);
                    if kind == "shorthand_property_identifier" {
                        self.given.entry(name).or_default().push(id);
                    }
                }
                "pair" | "field_definition" | "public_field_definition" => {
                    let key = ["key", "property", "name"]
                        .iter()
                        .find_map(|field| self.tree.child(id, field));
                    if let (Some(key), Some(value)) = (key, self.tree.child(id, "value")) {
                        let key = unquote(self.tree.text(key));
                        self.given.entry(key).or_default().push(value);
                    }
                }
                "call_expression" | "new_expression" => self.calls.push(id),
                "jsx_opening_element" | "jsx_self_closing_element" => self.tags.push(id),
                "this" | "super" => self.owns.push(id),
                "member_expression" => {
                    if let Some(key) = self.tree.child(id, "property") {
                        let key = self.tree.text(key);
                        self.members.entry(key).or_default().push(id);
                    }
                }
                "subscript_expression" => {
                    let key = self.tree.child(id, "index");
                    if let Some(key) = key.filter(|k| self.tree.is(*k, "string")) {
                        let key = unquote(self.tree.text(key));
                        self.members.entry(key).or_default().push(id);
                    }
                }
                "shorthand_property_identifier_pattern" => {
                    let key = self.tree.text(id);
                    self.taken.entry(key).or_default().push(id);
                }
                "pair_pattern" => {
                    let to = self.tree.child(id, "value");
                    if let (Some(key), Some(to)) = (self.tree.child(id, "key"), to) {
                        let key = unquote(self.tree.text(key));
                        self.taken.entry(key).or_default().push(to);
                    }
                }
                "import_statement" => self.read_import(id),
                "export_statement" => self.read_export(id),
                "variable_declarator" => self.read_variable(id),
                kind @ ("function_declaration"
                | "generator_function_declaration"
                | "class_declaration"
                | "abstract_class_declaration"
                | "enum_declaration") => {
                    if let Some(name) = self.tree.child(id, "name") {
                        let scope = self.tree.scope(id);
                        self.declare(scope, self.tree.text(name), Binding::Declared(id));
                    }
                    if is_function(kind) {
                        self.read_params(id);
                    }
                }
                "function_expression"
                | "generator_function"
                | "arrow_function"
                | "method_definition" => self.read_params(id),
                // What a loop gives its name is known inside it, also when the name is an older one:
                // see `read_writes`. `for (all.first of list)` names nothing.
                "for_in_statement" => {
                    let left = self.tree.child(id, "left");
                    if let Some(left) = left.filter(|l| !self.is_member(*l)) {
                        self.shadow(id, left);
                    }
                }
                "catch_clause" => {
                    if let Some(parameter) = self.tree.child(id, "parameter") {
                        self.shadow(id, parameter);
                    }
                }
                _ => {}
            }
        }
    }

    fn names_in(&self, pattern: NodeId) -> Vec<&'s str> {
        let is_name = |n: &NodeId| {
            matches!(
                self.tree.kind(*n),
                "identifier" | "shorthand_property_identifier_pattern"
            )
        };
        let all = self.tree.subtree(pattern).filter(is_name);
        all.map(|n| self.tree.text(n)).collect()
    }

    /// Every name in `pattern` is declared in `scope` with no value to read.
    fn shadow(&mut self, scope: NodeId, pattern: NodeId) {
        for name in self.names_in(pattern) {
            self.declare(scope, name, Binding::Other);
        }
    }

    fn read_import(&mut self, id: NodeId) {
        let root = self.tree.root();
        // `import express = require("express")`.
        if let Some(clause) = self.tree.child_of_kind(id, "import_require_clause") {
            let name = self.tree.child_of_kind(clause, "identifier");
            let from = self.tree.child(clause, "source");
            if let (Some(name), Some(from)) = (name, from) {
                let specifier = unquote(self.tree.text(from));
                let binding = Binding::Import {
                    specifier,
                    origin: Origin::Require,
                };
                self.declare(root, self.tree.text(name), binding);
            }
            return;
        }
        let Some(from) = self.tree.child(id, "source") else {
            return;
        };
        let specifier = unquote(self.tree.text(from));
        let Some(clause) = self.tree.child_of_kind(id, "import_clause") else {
            return;
        };
        let mut found: Vec<(&'s str, Origin<'s>)> = Vec::new();
        for part in self.tree.children(clause) {
            match self.tree.kind(part) {
                "identifier" => found.push((self.tree.text(part), Origin::Default)),
                "namespace_import" => {
                    if let Some(name) = self.tree.child_of_kind(part, "identifier") {
                        found.push((self.tree.text(name), Origin::Namespace));
                    }
                }
                "named_imports" => {
                    for item in self.tree.children(part) {
                        let Some(name) = self.tree.child(item, "name") else {
                            continue;
                        };
                        let local = self.tree.child(item, "alias").unwrap_or(name);
                        found.push((self.tree.text(local), origin(self.tree.text(name))));
                    }
                }
                _ => {}
            }
        }
        for (local, origin) in found {
            self.declare(root, local, Binding::Import { specifier, origin });
        }
    }

    fn read_export(&mut self, id: NodeId) {
        let from = self
            .tree
            .child(id, "source")
            .map(|s| unquote(self.tree.text(s)));
        if let Some(clause) = self.tree.child_of_kind(id, "export_clause") {
            for item in self.tree.children(clause) {
                let Some(name) = self.tree.child(item, "name") else {
                    continue;
                };
                let given = self.tree.child(item, "alias").unwrap_or(name);
                let given = unquote(self.tree.text(given));
                let name = unquote(self.tree.text(name));
                let export = match from {
                    Some(specifier) => Export::From {
                        specifier,
                        origin: origin(name),
                    },
                    None => Export::Local(name),
                };
                self.exports.insert(given, export);
            }
            return;
        }
        if let Some(specifier) = from {
            match self
                .tree
                .child_of_kind(id, "namespace_export")
                .and_then(|n| self.tree.children(n).next())
            {
                Some(name) => {
                    let export = Export::From {
                        specifier,
                        origin: Origin::Namespace,
                    };
                    self.exports.insert(self.tree.text(name), export);
                }
                None => self.star_exports.push(specifier),
            }
            return;
        }
        let given = self
            .tree
            .child(id, "value")
            .or_else(|| self.tree.child(id, "declaration"));
        let is_default = given.is_some_and(|given| {
            // A decorator may stand before `export`, so only the words next to the value count.
            self.tree
                .between(self.tree.span(id).0, self.tree.span(given).0)
                .trim_end()
                .ends_with("default")
        });
        if let Some(value) = self.tree.child(id, "value") {
            // `export default <expression>`.
            self.exports.insert("default", Export::Node(value));
            return;
        }
        let Some(declaration) = self.tree.child(id, "declaration") else {
            return;
        };
        if is_default {
            self.exports.insert("default", Export::Node(declaration));
            return;
        }
        if let Some(name) = self.tree.child(declaration, "name") {
            let name = self.tree.text(name);
            self.exports.insert(name, Export::Local(name));
            return;
        }
        let names: Vec<&'s str> = self
            .tree
            .children(declaration)
            .filter(|d| self.tree.is(*d, "variable_declarator"))
            .filter_map(|d| self.tree.child(d, "name"))
            .flat_map(|pattern| self.tree.subtree(pattern))
            .filter(|n| {
                matches!(
                    self.tree.kind(*n),
                    "identifier" | "shorthand_property_identifier_pattern"
                )
            })
            .map(|n| self.tree.text(n))
            .collect();
        for name in names {
            self.exports.insert(name, Export::Local(name));
        }
    }

    fn read_variable(&mut self, id: NodeId) {
        let Some(name) = self.tree.child(id, "name") else {
            return;
        };
        let hoisted = self.tree.is(self.tree.parent(id), "variable_declaration");
        let scope = if hoisted {
            self.function_scope(id)
        } else {
            self.tree.scope(id)
        };
        let Some(value) = self.tree.child(id, "value") else {
            self.shadow(scope, name);
            return;
        };
        if let Some(specifier) = self.required(value) {
            if self.tree.is(name, "identifier") {
                let binding = Binding::Import {
                    specifier,
                    origin: Origin::Require,
                };
                self.declare(scope, self.tree.text(name), binding);
                return;
            }
            for (local, path, _) in self.pattern_names(name) {
                let binding = match path.as_slice() {
                    [one] => Binding::Import {
                        specifier,
                        origin: origin(one),
                    },
                    _ => Binding::Other,
                };
                self.declare(scope, local, binding);
            }
            return;
        }
        if self.tree.is(name, "identifier") {
            self.declare(scope, self.tree.text(name), Binding::Value(value));
            return;
        }
        for (local, path, _) in self.pattern_names(name) {
            let binding = if path.is_empty() {
                Binding::Other
            } else {
                Binding::Taken { from: value, path }
            };
            self.declare(scope, local, binding);
        }
    }

    /// Every module the file names: `import`, `export ... from`, `require` and `import()`.
    pub(crate) fn specifiers(&self) -> Vec<&'s str> {
        self.imports().into_iter().map(|(name, _)| name).collect()
    }

    /// The same, each with where it stands.
    pub(crate) fn imports(&self) -> Vec<(&'s str, NodeId)> {
        let tree = &self.tree;
        let written = tree
            .children(tree.root())
            .filter(|n| matches!(tree.kind(*n), "import_statement" | "export_statement"))
            .filter_map(|n| tree.child(n, "source"))
            .map(|source| (unquote(tree.text(source)), source));
        let of = |call: &NodeId| self.required(*call).map(|name| (name, *call));
        let called = self.calls.iter().filter_map(of);
        written.chain(called).collect()
    }

    /// The module of `require("x")`, also inside `await import("x")`.
    pub(crate) fn required(&self, node: NodeId) -> Option<&'s str> {
        let node = self.bare(node);
        if !self.tree.is(node, "call_expression") {
            return None;
        }
        let function = self.tree.child(node, "function")?;
        if !matches!(self.tree.text(function), "require" | "import") {
            return None;
        }
        let first = self.arguments(node).into_iter().next()?;
        self.tree
            .is(first, "string")
            .then(|| unquote(self.tree.text(first)))
    }

    /// Whether the module a `require` or an `import()` gives is what a declaration names.
    pub(crate) fn is_declared_module(&self, call: NodeId) -> bool {
        let mut node = call;
        for _ in 0..MAX_SCOPES {
            let up = self.tree.parent(node);
            match self.tree.kind(up) {
                "variable_declarator" => return self.tree.child(up, "value") == Some(node),
                "parenthesized_expression"
                | "await_expression"
                | "as_expression"
                | "satisfies_expression"
                | "non_null_expression" => node = up,
                _ => return false,
            }
        }
        false
    }

    /// `node` without the wrappers that do not change a value: parentheses, `await`, `as T`,
    /// `satisfies T` and `x!`.
    pub(crate) fn bare(&self, node: NodeId) -> NodeId {
        let mut node = node;
        for _ in 0..MAX_SCOPES {
            let inner = match self.tree.kind(node) {
                "parenthesized_expression"
                | "await_expression"
                | "as_expression"
                | "satisfies_expression"
                | "non_null_expression"
                | "type_assertion" => {
                    let last = self.tree.is(node, "type_assertion");
                    let mut children = self.tree.children(node);
                    if last {
                        children.last()
                    } else {
                        children.next()
                    }
                }
                _ => None,
            };
            match inner {
                Some(inner) => node = inner,
                None => break,
            }
        }
        node
    }

    /// The arguments of a call or a `new`, in order.
    pub(crate) fn arguments(&self, call: NodeId) -> Vec<NodeId> {
        self.tree
            .child(call, "arguments")
            .filter(|a| self.tree.is(*a, "arguments"))
            .map(|a| self.tree.children(a).collect())
            .unwrap_or_default()
    }

    /// The names a destructuring pattern declares: the name, the keys that lead to it and its
    /// default. A name behind an array position or a rest has no path.
    fn pattern_names(&self, pattern: NodeId) -> Vec<(&'s str, Vec<&'s str>, Option<NodeId>)> {
        let mut out = Vec::new();
        let mut open = vec![(pattern, Some(Vec::new()), None)];
        while let Some((node, path, default)) = open.pop() {
            match self.tree.kind(node) {
                "identifier" => {
                    out.push((self.tree.text(node), path.unwrap_or_default(), default));
                }
                "shorthand_property_identifier_pattern" => {
                    let name = self.tree.text(node);
                    let path = path.map(|mut p| {
                        p.push(name);
                        p
                    });
                    out.push((name, path.unwrap_or_default(), default));
                }
                "object_pattern" => {
                    for part in self.tree.children(node) {
                        open.push((part, path.clone(), None));
                    }
                }
                "pair_pattern" => {
                    let key = self
                        .tree
                        .child(node, "key")
                        .filter(|k| !self.tree.is(*k, "computed_property_name"));
                    let path = path.and_then(|mut p| {
                        p.push(unquote(self.tree.text(key?)));
                        Some(p)
                    });
                    if let Some(value) = self.tree.child(node, "value") {
                        open.push((value, path, None));
                    }
                }
                "object_assignment_pattern" | "assignment_pattern" => {
                    if let Some(left) = self.tree.child(node, "left") {
                        open.push((left, path, self.tree.child(node, "right")));
                    }
                }
                _ => {
                    for part in self.tree.children(node) {
                        open.push((part, None, None));
                    }
                }
            }
        }
        out
    }

    fn read_params(&mut self, function: NodeId) {
        let mut patterns: Vec<(NodeId, Option<NodeId>)> = Vec::new();
        if let Some(single) = self.tree.child(function, "parameter") {
            patterns.push((single, None));
        }
        if let Some(list) = self.tree.child(function, "parameters") {
            for item in self.tree.children(list) {
                match self.tree.kind(item) {
                    "required_parameter" | "optional_parameter" => {
                        // `this: Window` names a type, not an argument.
                        if let Some(pattern) = self.tree.child(item, "pattern") {
                            if !self.tree.is(pattern, "this") {
                                patterns.push((pattern, self.tree.child(item, "value")));
                            }
                        }
                    }
                    "assignment_pattern" => {
                        if let Some(left) = self.tree.child(item, "left") {
                            patterns.push((left, self.tree.child(item, "right")));
                        }
                    }
                    _ => patterns.push((item, None)),
                }
            }
        }
        for (index, (pattern, default)) in patterns.into_iter().enumerate() {
            if self.tree.is(pattern, "rest_pattern") {
                let name = self.tree.children(pattern).next();
                match name.filter(|n| self.tree.is(*n, "identifier")) {
                    Some(name) => {
                        let rest = Param {
                            function,
                            index,
                            path: Vec::new(),
                            default: None,
                        };
                        self.declare(function, self.tree.text(name), Binding::Rest(rest));
                    }
                    None => self.shadow(function, pattern),
                }
                continue;
            }
            let whole = self.tree.is(pattern, "identifier");
            for (name, path, inner_default) in self.pattern_names(pattern) {
                let binding = if path.is_empty() && !whole {
                    Binding::Other
                } else {
                    Binding::Param(Param {
                        function,
                        index,
                        path,
                        default: if whole { default } else { inner_default },
                    })
                };
                self.declare(function, name, binding);
            }
        }
    }

    fn read_writes(&mut self) {
        for id in self.tree.subtree(self.tree.root()) {
            match self.tree.kind(id) {
                "assignment_expression" => {
                    if let Some(left) = self.tree.child(id, "left") {
                        self.read_common_js(id, left);
                        self.write(left, self.tree.child(id, "right"));
                    }
                }
                "augmented_assignment_expression" => {
                    if let Some(left) = self.tree.child(id, "left") {
                        self.write(left, None);
                    }
                }
                "for_in_statement" => self.write_in_loop(id),
                "update_expression" | "unary_expression" => {
                    let is_write = self.tree.is(id, "update_expression")
                        || self.tree.text(id).starts_with("delete");
                    if let (true, Some(target)) = (is_write, self.tree.child(id, "argument")) {
                        self.write(target, None);
                    }
                }
                "call_expression" => {
                    let assigns = self
                        .tree
                        .child(id, "function")
                        .is_some_and(|f| self.tree.text(f) == "Object.assign");
                    if let (true, Some(first)) = (assigns, self.arguments(id).first()) {
                        self.change(*first, None, None);
                    }
                }
                _ => {}
            }
        }
    }

    /// `for (name of list)` gives a name from before the loop another value, and so does `var`,
    /// which belongs to the whole function.
    fn write_in_loop(&mut self, id: NodeId) {
        let kind = self.tree.child(id, "kind").map(|k| self.tree.text(k));
        let left = self.tree.child(id, "left");
        let Some(left) = left.filter(|_| matches!(kind, None | Some("var"))) else {
            return;
        };
        if self.is_member(left) {
            return self.write(left, None);
        }
        for name in self.names_in(left) {
            if let Some(key) = self.key_of(name, self.tree.parent(id)) {
                *self.written.entry(key).or_default() += 1;
            }
        }
    }

    fn is_member(&self, node: NodeId) -> bool {
        matches!(
            self.tree.kind(self.bare(node)),
            "member_expression" | "subscript_expression"
        )
    }

    fn write(&mut self, target: NodeId, value: Option<NodeId>) {
        let target = self.bare(target);
        match self.tree.kind(target) {
            "identifier" => {
                if let Some(key) = self.key_of(self.tree.text(target), target) {
                    *self.written.entry(key).or_default() += 1;
                }
            }
            "member_expression" => {
                let key = self
                    .tree
                    .child(target, "property")
                    .map(|p| self.tree.text(p));
                if let Some(object) = self.tree.child(target, "object") {
                    self.change(object, key, value);
                }
            }
            "subscript_expression" => {
                let key = self
                    .tree
                    .child(target, "index")
                    .filter(|i| self.tree.is(*i, "string"))
                    .map(|i| unquote(self.tree.text(i)));
                if let Some(object) = self.tree.child(target, "object") {
                    self.change(object, key, value);
                }
            }
            "object_pattern" | "array_pattern" => {
                let names: Vec<NodeId> = self
                    .tree
                    .subtree(target)
                    .filter(|n| {
                        matches!(
                            self.tree.kind(*n),
                            "identifier" | "shorthand_property_identifier_pattern"
                        )
                    })
                    .collect();
                for name in names {
                    if let Some(key) = self.key_of(self.tree.text(name), name) {
                        *self.written.entry(key).or_default() += 1;
                    }
                }
            }
            _ => {}
        }
    }

    fn change(&mut self, object: NodeId, key: Option<&'s str>, value: Option<NodeId>) {
        let object = self.bare(object);
        if self.tree.is(object, "this") {
            if let Some(key) = key {
                self.fields_written.entry(key).or_default().push(value);
            }
        } else if self.tree.is(object, "identifier") {
            if let Some(name) = self.key_of(self.tree.text(object), object) {
                self.changed.entry(name).or_default().push(key);
            }
        } else if self.tree.is(object, "member_expression") {
            // `options.headers.x = 1` changes what `options.headers` holds.
            let outer = self
                .tree
                .child(object, "property")
                .map(|p| self.tree.text(p));
            if let Some(inner) = self.tree.child(object, "object").map(|o| self.bare(o)) {
                if self.tree.is(inner, "identifier") {
                    if let Some(name) = self.key_of(self.tree.text(inner), inner) {
                        self.changed.entry(name).or_default().push(outer);
                    }
                }
            }
        }
    }

    /// `module.exports = x`, `module.exports.a = x` and `exports.a = x`.
    fn read_common_js(&mut self, assignment: NodeId, left: NodeId) {
        let target = self.tree.text(left);
        let Some(value) = self.tree.child(assignment, "right") else {
            return;
        };
        if target == "module.exports" {
            self.exports.insert("default", Export::Node(value));
            let value = self.bare(value);
            if self.tree.is(value, "object") {
                let members: Vec<(&'s str, NodeId)> = self
                    .tree
                    .children(value)
                    .filter_map(|m| match self.tree.kind(m) {
                        "shorthand_property_identifier" => Some((self.tree.text(m), m)),
                        "pair" => Some((
                            unquote(self.tree.text(self.tree.child(m, "key")?)),
                            self.tree.child(m, "value")?,
                        )),
                        "method_definition" => {
                            Some((self.tree.text(self.tree.child(m, "name")?), m))
                        }
                        _ => None,
                    })
                    .collect();
                for (name, node) in members {
                    self.exports.insert(name, Export::Node(node));
                }
            }
            return;
        }
        let name = target
            .strip_prefix("module.exports.")
            .or_else(|| target.strip_prefix("exports."));
        if let Some(name) = name.filter(|n| !n.contains(['.', '[', '('])) {
            self.exports.insert(name, Export::Node(value));
        }
    }

    /// The scope and name `name` is declared under, as seen from `at`.
    pub(crate) fn key_of(&self, name: &'s str, at: NodeId) -> Option<Scoped<'s>> {
        let mut scope = if opens_scope(self.tree.kind(at)) {
            at
        } else {
            self.tree.scope(at)
        };
        for _ in 0..MAX_SCOPES {
            if self.bindings.contains_key(&(scope, name)) {
                return Some((scope, name));
            }
            if scope == self.tree.root() {
                return None;
            }
            scope = self.tree.scope(scope);
        }
        None
    }

    /// What `name` stands for at `at`: `None` when the file does not declare it, and
    /// [`Binding::Other`] when it is assigned again after its declaration.
    pub(crate) fn binding(&self, name: &'s str, at: NodeId) -> Option<&Binding<'s>> {
        let key = self.key_of(name, at)?;
        if self.written.contains_key(&key) {
            return Some(&Binding::Other);
        }
        self.bindings.get(&key)
    }

    /// Whether the name at `at` is given one value only: at its declaration, or once after a
    /// declaration with none (`let x;`, `let x = null;`).
    pub(crate) fn holds_one_value(&self, at: NodeId) -> bool {
        let Some(key) = self.key_of(self.tree.text(at), at) else {
            return false;
        };
        let declared = match self.bindings.get(&key) {
            None | Some(Binding::Other) => false,
            Some(Binding::Value(node)) => match self.tree.kind(*node) {
                "null" | "undefined" | "false" => false,
                "array" | "object" => self.tree.children(*node).next().is_some(),
                "string" => self.tree.text(*node).len() > 2,
                _ => true,
            },
            Some(_) => true,
        };
        self.written.get(&key).copied().unwrap_or_default() + usize::from(declared) <= 1
    }

    /// Whether `key` of the object behind the name `at` may have been changed after its
    /// declaration. With no `key`: whether anything of it may have.
    pub(crate) fn is_changed(&self, at: NodeId, key: Option<&str>) -> bool {
        self.key_of(self.tree.text(at), at)
            .and_then(|k| self.changed.get(&k))
            .is_some_and(|keys| match key {
                Some(key) => keys.iter().any(|k| k.is_none_or(|k| k == key)),
                None => !keys.is_empty(),
            })
    }

    /// Whether the file writes `this.<name>` anywhere.
    pub(crate) fn is_field_written(&self, name: &str) -> bool {
        self.fields_written.contains_key(name)
    }

    /// What `this.<name>` gets when the file assigns it exactly once.
    pub(crate) fn field_written(&self, name: &str) -> Option<NodeId> {
        match self.fields_written.get(name)?.as_slice() {
            [only] => *only,
            _ => None,
        }
    }

    /// What `name` is declared as at the top of the file, whatever it is given later.
    pub(crate) fn binding_of_file(&self, name: &'s str) -> Option<&Binding<'s>> {
        self.bindings.get(&(self.tree.root(), name))
    }

    /// What the name with this key is declared as, whatever it is given later.
    pub(crate) fn binding_at(&self, name: Scoped<'s>) -> Option<&Binding<'s>> {
        self.bindings.get(&name)
    }

    /// Every `this` and `super` inside `node`.
    pub(crate) fn owns_in(&self, node: NodeId) -> impl Iterator<Item = NodeId> + use<'_, 's> {
        let (start, end) = self.tree.span(node);
        let from = self.owns.partition_point(|n| self.tree.span(*n).0 < start);
        self.owns[from..]
            .iter()
            .copied()
            .take_while(move |n| self.tree.span(*n).1 <= end)
    }

    /// Whether `name`, as seen from `at`, is declared at the top of the file.
    pub(crate) fn is_top_level(&self, name: &'s str, at: NodeId) -> bool {
        self.key_of(name, at)
            .is_some_and(|(scope, _)| scope == self.tree.root())
    }

    /// The names the file declares, each with what it stands for.
    pub(crate) fn bindings(&self) -> impl Iterator<Item = (Scoped<'s>, &Binding<'s>)> {
        self.bindings.iter().map(|(key, binding)| (*key, binding))
    }

    /// The names whose object the file writes to after its declaration, with the key written.
    pub(crate) fn changed(&self) -> impl Iterator<Item = (Scoped<'s>, Option<&'s str>)> + '_ {
        self.changed
            .iter()
            .flat_map(|(name, keys)| keys.iter().map(|key| (*name, *key)))
    }

    /// Every place `key` of anything is read or written.
    pub(crate) fn members_called(&self, key: &str) -> &[NodeId] {
        self.members.get(key).map_or(&[], Vec::as_slice)
    }

    /// Every key [`Self::members_called`] or [`Self::taken_as`] knows.
    pub(crate) fn keys_named(&self) -> HashSet<&'s str> {
        self.members
            .keys()
            .chain(self.taken.keys())
            .copied()
            .collect()
    }

    /// Every place a pattern takes `key` out of anything: the node that receives it.
    pub(crate) fn taken_as(&self, key: &str) -> &[NodeId] {
        self.taken.get(key).map_or(&[], Vec::as_slice)
    }

    /// Every value that an object or a class of the file is written with under `key`. What an
    /// assignment gives is in [`Self::members_called`].
    pub(crate) fn given_as(&self, key: &str) -> &[NodeId] {
        self.given.get(key).map_or(&[], Vec::as_slice)
    }

    fn by_name(&self) -> &HashMap<Option<Scoped<'s>>, Vec<NodeId>> {
        self.by_name.get_or_init(|| {
            let mut by_name: HashMap<Option<Scoped<'s>>, Vec<NodeId>> = HashMap::new();
            for (name, places) in &self.uses {
                for place in places {
                    let key = self.key_of(name, *place);
                    by_name.entry(key).or_default().push(*place);
                }
            }
            by_name
        })
    }

    /// Every place the name with this key is written, its declaration included.
    pub(crate) fn places_of(&self, key: Scoped<'s>) -> &[NodeId] {
        self.by_name().get(&Some(key)).map_or(&[], Vec::as_slice)
    }

    /// Every place `name` is written where the file does not declare it.
    pub(crate) fn undeclared(&self, name: &str) -> Vec<NodeId> {
        self.uses
            .get(name)
            .into_iter()
            .flatten()
            .copied()
            .filter(|at| self.key_of(self.tree.text(*at), *at).is_none())
            .collect()
    }

    /// The places of [`Self::undeclared`] that `counts` accepts. A bundle writes one name in
    /// thousands of places, so `counts`, the cheaper question, is asked first.
    pub(crate) fn undeclared_where(
        &self,
        name: &str,
        counts: impl Fn(NodeId) -> bool,
    ) -> Vec<NodeId> {
        let uses = self.uses.get(name).into_iter().flatten().copied();
        uses.filter(|at| counts(*at) && self.key_of(self.tree.text(*at), *at).is_none())
            .collect()
    }

    /// The keys a class declares or writes through `this`.
    pub(crate) fn keys_of_class(&self, class: NodeId) -> Vec<&'s str> {
        let tree = &self.tree;
        let declared = tree
            .child(class, "body")
            .into_iter()
            .flat_map(|body| tree.children(body))
            .filter_map(|m| tree.child(m, "name").or_else(|| tree.child(m, "property")))
            .map(|name| tree.text(name))
            .filter(|name| *name != "constructor");
        let written = tree
            .subtree(class)
            .filter(|n| tree.is(*n, "assignment_expression"))
            .filter_map(|n| tree.child(n, "left"))
            .filter(|left| {
                tree.child(*left, "object")
                    .is_some_and(|object| tree.is(object, "this"))
            })
            .filter_map(|left| tree.child(left, "property"))
            .map(|name| tree.text(name));
        declared.chain(written).collect()
    }

    /// Whether the statement `node` stands in runs whenever the file is loaded: it is in no
    /// function, branch or loop.
    pub(crate) fn always_runs(&self, node: NodeId) -> bool {
        let mut node = node;
        for _ in 0..MAX_SCOPES {
            let up = self.tree.parent(node);
            if up == node || self.tree.is(up, "program") {
                return true;
            }
            if !matches!(
                self.tree.kind(up),
                "expression_statement"
                    | "parenthesized_expression"
                    | "assignment_expression"
                    | "call_expression"
                    | "arguments"
                    | "object"
                    | "pair"
            ) {
                return false;
            }
            node = up;
        }
        false
    }

    /// Every other place the name declared or used at `at` is used, and whether that is all of
    /// them (at most `limit` are looked at).
    pub(crate) fn uses_of(&self, name: &str, at: NodeId, limit: usize) -> (Vec<NodeId>, bool) {
        let Some((name, all)) = self.uses.get_key_value(name) else {
            return (Vec::new(), true);
        };
        let Some(key) = self.key_of(name, at) else {
            return (Vec::new(), false);
        };
        let found = all
            .iter()
            .take(limit)
            .copied()
            .filter(|u| *u != at && self.key_of(name, *u) == Some(key))
            .collect();
        (found, all.len() <= limit)
    }
}

fn origin(name: &str) -> Origin<'_> {
    if name == "default" {
        Origin::Default
    } else {
        Origin::Named(name)
    }
}
