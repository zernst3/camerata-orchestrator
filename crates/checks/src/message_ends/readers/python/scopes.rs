//! Which value a name stands for in Python: the one of a function around it, or that of the file.

use std::collections::{HashMap, HashSet};

use tree_sitter::Node;

use super::upward::{Upward, COMPREHENSIONS};
use crate::extract::ecma_walk::{named_children, text};

/// A part of a file with names of its own by its first byte, or the whole file.
pub(super) type Scope = Option<usize>;

/// One place that gives a name its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Given<'t> {
    /// `PAID = "paid"`
    Value(Node<'t>),
    Import,
    /// A parameter, a loop, a function, one of several names.
    Other,
}

/// A module, and what of it.
pub(super) type Import<'t> = (String, Option<&'t str>);

#[derive(Default)]
pub(super) struct Scopes<'t> {
    pub(super) upward: Upward<'t>,
    given: HashMap<(Scope, &'t str), Vec<Given<'t>>>,
    /// What a name is imported as.
    imports: HashMap<(Scope, &'t str), Import<'t>>,
    /// The classes of the file itself.
    classes: HashMap<&'t str, usize>,
    /// `global name` and `nonlocal name`, by the function that says so.
    globals: HashSet<(usize, &'t str)>,
    outer: HashSet<(usize, &'t str)>,
}

impl<'t> Scopes<'t> {
    pub(super) fn of(nodes: &[Node<'t>], source: &'t str) -> Self {
        let mut found = Scopes {
            upward: nodes
                .first()
                .map_or_else(Upward::default, |root| Upward::of(*root)),
            ..Scopes::default()
        };
        for node in nodes {
            let known = match node.kind() {
                "global_statement" => &mut found.globals,
                "nonlocal_statement" => &mut found.outer,
                _ => continue,
            };
            if let Some(around) = found.upward.scope(*node) {
                let names = named_children(*node).into_iter();
                known.extend(names.map(|name| (around.start_byte(), text(name, source))));
            }
        }
        for node in nodes {
            found.look_at(*node, source);
        }
        found
    }

    fn look_at(&mut self, node: Node<'t>, source: &'t str) {
        let field = |name: &str| node.child_by_field_name(name);
        let mut names = Vec::new();
        match node.kind() {
            "assignment" => {
                if let (Some(left), Some(right)) = (field("left"), field("right")) {
                    if left.kind() == "identifier" {
                        let name = text(left, source);
                        return self.give(node, name, Given::Value(right));
                    }
                }
                names.extend(field("left"));
            }
            // `data |= {"at": now()}` is the same dictionary, with more in it.
            "augmented_assignment"
                if field("right").is_some_and(|right| right.kind() == "dictionary") => {}
            "augmented_assignment" | "for_statement" => names.extend(field("left")),
            "named_expression" => names.extend(field("name")),
            "as_pattern" | "except_clause" => names.extend(field("alias")),
            "function_definition" | "class_definition" => {
                names.extend(field("name"));
                let is_class = node.kind() == "class_definition";
                if let (true, None, Some(name)) = (is_class, self.upward.scope(node), field("name"))
                {
                    let name = text(name, source);
                    self.classes.insert(name, node.start_byte());
                }
                self.take_parameters(node, source);
            }
            "lambda" => self.take_parameters(node, source),
            "for_in_clause" => {
                // The names of a comprehension are its own.
                let scope = self.upward.up(node).map(|up| up.start_byte());
                for name in field("left").into_iter().flat_map(targets) {
                    self.add(scope, text(name, source), Given::Other);
                }
            }
            // `case [name, *rest]:`
            "dotted_name" | "splat_pattern" => {
                let kinds = [
                    "case_pattern",
                    "import_statement",
                    "import_from_statement",
                    "decorator",
                ];
                let is_of_case = self
                    .upward
                    .above(node, &kinds)
                    .is_some_and(|up| up.kind() == kinds[0]);
                let up = self.upward.up(node);
                let is_class = up.is_some_and(|up| up.kind() == "class_pattern");
                if let ([name], true, false) =
                    (named_children(node).as_slice(), is_of_case, is_class)
                {
                    names.push(*name);
                }
            }
            "import_statement" | "import_from_statement" => self.import(node, source),
            _ => {}
        }
        for name in names.into_iter().flat_map(targets) {
            self.give(node, text(name, source), Given::Other);
        }
    }

    fn take_parameters(&mut self, function: Node<'t>, source: &'t str) {
        let all = function.child_by_field_name("parameters");
        for name in all.into_iter().flat_map(named_children).flat_map(targets) {
            let scope = Some(function.start_byte());
            self.add(scope, text(name, source), Given::Other);
        }
    }

    fn import(&mut self, node: Node<'t>, source: &'t str) {
        let is_from = node.kind() == "import_from_statement";
        let module = node.child_by_field_name("module_name");
        for part in named_children(node) {
            if part.kind() == "wildcard_import" || Some(part) == module {
                continue;
            }
            let name = part.child_by_field_name("name").unwrap_or(part);
            let name = text(name, source);
            let alias = part.child_by_field_name("alias").map(|a| text(a, source));
            // `import a.b` gives the name `a`, and `a.b.c` stands for what is in it.
            let local = alias.unwrap_or(name);
            let of = match is_from {
                true => {
                    let module = module.map_or("", |m| text(m, source));
                    (module.to_string(), Some(name))
                }
                false => (name.to_string(), None),
            };
            let given = local.split('.').next().unwrap_or(local);
            let scope = self.home(node, given);
            let before = self.imports.insert((scope, local), of.clone());
            let is_other = before.is_some_and(|before| before != of);
            self.add(
                scope,
                given,
                match is_other {
                    true => Given::Other,
                    false => Given::Import,
                },
            );
        }
    }

    fn add(&mut self, scope: Scope, name: &'t str, given: Given<'t>) {
        self.given.entry((scope, name)).or_default().push(given);
    }

    fn give(&mut self, node: Node<'t>, name: &'t str, given: Given<'t>) {
        self.add(self.home(node, name), name, given);
    }

    /// The scope that a statement gives a name in.
    fn home(&self, node: Node<'t>, name: &str) -> Scope {
        let mut at = self.upward.scope(node);
        while let Some(scope) = at {
            let start = scope.start_byte();
            if self.globals.contains(&(start, name)) {
                return None;
            }
            if !COMPREHENSIONS.contains(&scope.kind()) && !self.outer.contains(&(start, name)) {
                return Some(start);
            }
            at = self.upward.scope(scope);
        }
        None
    }

    /// The scope whose name an identifier is: a function, a class, or the file.
    pub(super) fn around(&self, node: Node<'t>, name: &str) -> Option<Node<'t>> {
        let mut at = self.upward.scope(node);
        let mut is_first = true;
        while let Some(scope) = at {
            let start = scope.start_byte();
            if self.globals.contains(&(start, name)) {
                return None;
            }
            // The methods of a class don't see its names.
            let is_seen = is_first || scope.kind() != "class_definition";
            let is_given = self.given.contains_key(&(Some(start), name));
            if is_seen && is_given && !self.outer.contains(&(start, name)) {
                return Some(scope);
            }
            is_first = false;
            at = self.upward.scope(scope);
        }
        None
    }

    /// What an identifier, or a dotted name that begins with `first`, is imported as, and whether
    /// it is for sure: another value of a function around it may have the name.
    pub(super) fn import_of(
        &self,
        node: Node<'t>,
        first: &str,
        whole: &'t str,
    ) -> Option<(&Import<'t>, bool)> {
        // What a call gives is no name, and its text may be long.
        if node.kind() != "identifier" {
            return None;
        }
        let scope = self.around(node, first).map(|scope| scope.start_byte());
        let own = self.imports.get(&(scope, whole)).map(|of| (of, true));
        own.or_else(|| Some((self.imports.get(&(None, whole))?, false)))
    }

    /// Every name that something is imported as, with its scope.
    pub(super) fn imports(&self) -> impl Iterator<Item = (Scope, &'t str, &Import<'t>)> {
        let all = self.imports.iter();
        all.map(|((scope, local), of)| (*scope, *local, of))
    }

    /// Whether a scope gives a name by nothing but one import.
    pub(super) fn is_only_imported(&self, scope: Scope, name: &'t str) -> bool {
        let given = self.given.get(&(scope, name));
        given.is_some_and(|all| all.iter().all(|given| *given == Given::Import))
    }

    /// Whether a scope gives a name without an import.
    pub(super) fn is_own(&self, scope: Scope, name: &'t str) -> bool {
        let given = self.given.get(&(scope, name));
        given.is_some_and(|all| !all.contains(&Given::Import))
    }

    /// The one value that a scope gives a name.
    pub(super) fn value_in(&self, scope: Scope, name: &'t str) -> Option<Node<'t>> {
        match self.values_in(scope, name)?.as_slice() {
            [value] => Some(*value),
            _ => None,
        }
    }

    /// The values that a scope gives a name, when each is written out.
    pub(super) fn values_in(&self, scope: Scope, name: &'t str) -> Option<Vec<Node<'t>>> {
        let given = self.given.get(&(scope, name))?.iter();
        let values = given.map(|given| match given {
            Given::Value(value) => Some(*value),
            _ => None,
        });
        values.collect()
    }

    /// The one value that the file or one of its classes gives a name. A name with two is no
    /// constant.
    pub(super) fn constant(&self, class: Option<&str>, name: &'t str) -> Option<Node<'t>> {
        let scope = match class {
            None => None,
            Some(class) => {
                let given = self.given.get(&(None, class))?;
                (given.len() == 1).then_some(())?;
                Some(*self.classes.get(class)?)
            }
        };
        match self.given.get(&(scope, name))?.as_slice() {
            [Given::Value(value)] => Some(*value),
            _ => None,
        }
    }
}

/// The names that a target or a parameter gives a value: `a, (b, *c)`, `a: str = "x"`.
fn targets(node: Node<'_>) -> Vec<Node<'_>> {
    match node.kind() {
        "identifier" => vec![node],
        "attribute" | "subscript" => Vec::new(),
        "typed_parameter" => named_children(node)
            .first()
            .map_or_else(Vec::new, |first| targets(*first)),
        "default_parameter" | "typed_default_parameter" => node
            .child_by_field_name("name")
            .map_or_else(Vec::new, targets),
        _ => named_children(node).into_iter().flat_map(targets).collect(),
    }
}
