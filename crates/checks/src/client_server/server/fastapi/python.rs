//! A small reader of Python: what a name stands for, through imports, functions and classes.
//!
//! It answers only what the code shows for sure. A name that is assigned twice, a loop variable
//! and an import that fits more than one file are not shown.

use std::cell::{Cell, RefCell};
use std::collections::hash_map::Entry;
use std::collections::HashMap;

use crate::client_server::limits::{Work, MAX_FOLLOW, MAX_NODES, MAX_SCOPES, MAX_VALUE_STEPS};
use crate::client_server::server::packages::within;
use crate::client_server::syntax::in_parallel;
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::extract::python;
use crate::extract::resolver::{directory_of, normalize_join};

/// One Python file, by position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct PyFile(u32);

/// A node of one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct PyAt {
    pub(super) file: PyFile,
    pub(super) node: NodeId,
}

/// What a name or an expression stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Found<'s> {
    /// The expression, function or class that defines it.
    Code(PyAt),
    /// A parameter of a function: the function and the position.
    Param(PyAt, usize),
    /// A module of the repository.
    Module(PyFile),
    /// Something a package gives: `fastapi` and `["APIRouter"]`.
    Package(&'s str, Vec<&'s str>),
    /// An object made by a call of a class of the repository.
    Instance(PyAt),
    Unknown,
}

#[derive(Debug, Clone)]
enum Bound<'s> {
    Import {
        module: &'s str,
        /// `None` for `import x`.
        name: Option<&'s str>,
    },
    Node(NodeId),
    Param(NodeId, usize),
    Other,
}

#[derive(Debug)]
pub(super) struct PyModule<'s> {
    pub(super) tree: Syntax<'s>,
    names: HashMap<(NodeId, &'s str), Bound<'s>>,
    stars: Vec<&'s str>,
    pub(super) calls: Vec<NodeId>,
}

fn opens_scope(kind: &str) -> bool {
    matches!(
        kind,
        "module" | "function_definition" | "class_definition" | "lambda"
    )
}

impl<'s> PyModule<'s> {
    fn read(source: &'s str) -> Option<Self> {
        let parsed = python::parse(source)?;
        let tree = Syntax::new(&parsed, source, opens_scope);
        drop(parsed);
        let mut module = PyModule {
            tree,
            names: HashMap::new(),
            stars: Vec::new(),
            calls: Vec::new(),
        };
        module.declare_all();
        Some(module)
    }

    fn declare(&mut self, scope: NodeId, name: &'s str, bound: Bound<'s>) {
        match self.names.entry((scope, name)) {
            Entry::Vacant(free) => {
                free.insert(bound);
            }
            Entry::Occupied(mut taken) => {
                // `try: from a import x` and `except: from b import x`, and a second value.
                taken.insert(Bound::Other);
            }
        }
    }

    fn declare_all(&mut self) {
        for id in self.tree.subtree(self.tree.root()) {
            let scope = self.tree.scope(id);
            match self.tree.kind(id) {
                "call" => self.calls.push(id),
                "import_statement" => {
                    for part in self.tree.children(id).collect::<Vec<_>>() {
                        let (module, name) = match self.tree.child(part, "alias") {
                            Some(alias) => {
                                let full = self.tree.child(part, "name").unwrap_or(part);
                                (self.tree.text(full), self.tree.text(alias))
                            }
                            None => {
                                // `import a.b` binds `a`.
                                let full = self.tree.text(part);
                                let first = full.split('.').next().unwrap_or(full);
                                (first, first)
                            }
                        };
                        let import = Bound::Import { module, name: None };
                        // `import a.b` and `import a.c` bind the same `a`.
                        let same = matches!(self.names.get(&(scope, name)),
                            Some(Bound::Import { module: m, name: None }) if *m == module);
                        if !same {
                            self.declare(scope, name, import);
                        }
                    }
                }
                "import_from_statement" => self.import_from(id, scope),
                "assignment" => self.assign(id, scope),
                "augmented_assignment" | "for_statement" | "for_in_clause" => {
                    if let Some(left) = self.tree.child(id, "left") {
                        self.shadow(left, scope);
                    }
                }
                "as_pattern_target" => self.shadow(id, scope),
                kind @ ("function_definition" | "class_definition") => {
                    if let Some(name) = self.tree.child(id, "name") {
                        self.declare(scope, self.tree.text(name), Bound::Node(id));
                    }
                    if kind == "function_definition" {
                        self.parameters(id);
                    }
                }
                _ => {}
            }
        }
    }

    fn import_from(&mut self, id: NodeId, scope: NodeId) {
        let Some(module) = self
            .tree
            .child(id, "module_name")
            .map(|m| self.tree.text(m))
        else {
            return;
        };
        for part in self.tree.children(id).collect::<Vec<_>>() {
            if self.tree.is(part, "wildcard_import") {
                self.stars.push(module);
                continue;
            }
            if self.tree.field(part) != "name" {
                continue;
            }
            let (name, bound) = match self.tree.child(part, "alias") {
                Some(alias) => (self.tree.child(part, "name").unwrap_or(part), alias),
                None => (part, part),
            };
            let import = Bound::Import {
                module,
                name: Some(self.tree.text(name)),
            };
            self.declare(scope, self.tree.text(bound), import);
        }
    }

    fn assign(&mut self, id: NodeId, scope: NodeId) {
        let Some(left) = self.tree.child(id, "left") else {
            return;
        };
        let right = self.tree.child(id, "right");
        match (self.tree.kind(left), right) {
            ("identifier", Some(right)) => {
                self.declare(scope, self.tree.text(left), Bound::Node(right));
            }
            // `x: int` names a type and gives no value.
            ("identifier", None) => {}
            _ => self.shadow(left, scope),
        }
    }

    fn parameters(&mut self, function: NodeId) {
        let Some(list) = self.tree.child(function, "parameters") else {
            return;
        };
        for (index, parameter) in self.tree.children(list).enumerate().collect::<Vec<_>>() {
            if let Some(name) = self.name_of_parameter(parameter) {
                let bound = Bound::Param(function, index);
                self.declare(function, self.tree.text(name), bound);
            }
        }
    }

    /// The name of `a`, `a: int`, `a=1` and `a: int = 1`; `None` for `*args`.
    pub(super) fn name_of_parameter(&self, parameter: NodeId) -> Option<NodeId> {
        match self.tree.kind(parameter) {
            "identifier" => Some(parameter),
            "typed_parameter" => self
                .tree
                .children(parameter)
                .next()
                .filter(|n| self.tree.is(*n, "identifier")),
            _ => self.tree.child(parameter, "name"),
        }
    }

    /// Every plain name in `pattern` gets a value that is not read. `self.x = 1` binds no name.
    fn shadow(&mut self, pattern: NodeId, scope: NodeId) {
        let names: Vec<&'s str> = self
            .tree
            .subtree_without(pattern, |k| matches!(k, "attribute" | "subscript"))
            .filter(|n| self.tree.is(*n, "identifier"))
            .map(|n| self.tree.text(n))
            .collect();
        if matches!(self.tree.kind(pattern), "attribute" | "subscript") {
            return;
        }
        for name in names {
            self.declare(scope, name, Bound::Other);
        }
    }

    /// The positional arguments of a call.
    pub(super) fn arguments(&self, call: NodeId) -> Vec<NodeId> {
        let list = self.tree.child(call, "arguments");
        list.into_iter()
            .flat_map(|l| self.tree.children(l))
            .filter(|n| {
                !matches!(
                    self.tree.kind(*n),
                    "keyword_argument" | "dictionary_splat" | "comment"
                )
            })
            .collect()
    }

    /// The value of `name=...` in a call.
    pub(super) fn keyword(&self, call: NodeId, name: &str) -> Option<NodeId> {
        let list = self.tree.child(call, "arguments")?;
        self.tree
            .children(list)
            .filter(|n| self.tree.is(*n, "keyword_argument"))
            .find(|n| {
                self.tree
                    .child(*n, "name")
                    .is_some_and(|k| self.tree.text(k) == name)
            })
            .and_then(|n| self.tree.child(n, "value"))
    }

    /// Whether a call takes more arguments than it shows: `f(**options)`, `f(*list)`.
    pub(super) fn takes_more(&self, call: NodeId) -> bool {
        self.tree.child(call, "arguments").is_some_and(|list| {
            self.tree
                .children(list)
                .any(|n| matches!(self.tree.kind(n), "dictionary_splat" | "list_splat"))
        })
    }

    /// Whether the file imports `package` or a part of it.
    pub(super) fn imports(&self, package: &str) -> bool {
        self.names.values().any(|b| match b {
            Bound::Import { module, .. } => module.split('.').next() == Some(package),
            _ => false,
        })
    }
}

/// The text an expression may be: the part that is known, and whether that is all of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PyText {
    pub(super) start: String,
    pub(super) whole: bool,
}

/// The Python files of a repository.
pub(super) struct Python<'s> {
    paths: Vec<&'s str>,
    modules: Vec<Option<PyModule<'s>>>,
    /// The files by the last part of their module's name.
    by_last: HashMap<&'s str, Vec<PyFile>>,
    by_path: HashMap<&'s str, PyFile>,
    found: RefCell<HashMap<(PyFile, String), Option<PyFile>>>,
    /// Files that are not read, or not whole.
    pub(super) unread: Vec<&'s str>,
    pub(super) work: Work,
}

impl<'s> Python<'s> {
    pub(super) fn read(
        files: &'s [(String, String)],
        skipped: impl Fn(&str) -> bool,
    ) -> Python<'s> {
        let chosen: Vec<&'s (String, String)> = files
            .iter()
            .filter(|(path, _)| path.ends_with(".py") && !skipped(path))
            .collect();
        let modules = in_parallel(&chosen, |(_, source)| PyModule::read(source));
        let mut program = Python {
            paths: Vec::new(),
            modules: Vec::new(),
            by_last: HashMap::new(),
            by_path: HashMap::new(),
            found: RefCell::default(),
            unread: Vec::new(),
            work: Work::default(),
        };
        for ((path, _), module) in chosen.into_iter().zip(modules) {
            let id = PyFile(u32::try_from(program.paths.len()).unwrap_or(u32::MAX));
            let module = module.filter(|m| {
                let total = program.work.add(m.tree.len() as u64);
                total <= MAX_NODES
            });
            if module.as_ref().is_none_or(|m| m.tree.damaged()) {
                program.unread.push(path);
            }
            program.paths.push(path);
            program.modules.push(module);
            program.by_path.insert(path, id);
            if let Some(last) = segments(path).last() {
                program.by_last.entry(last).or_default().push(id);
            }
        }
        program
    }

    pub(super) fn path(&self, file: PyFile) -> &'s str {
        self.paths[file.0 as usize]
    }

    pub(super) fn module(&self, file: PyFile) -> Option<&PyModule<'s>> {
        self.modules[file.0 as usize].as_ref()
    }

    pub(super) fn files(&self) -> impl Iterator<Item = (PyFile, &PyModule<'s>)> {
        self.modules.iter().enumerate().filter_map(|(i, m)| {
            let id = PyFile(u32::try_from(i).unwrap_or(u32::MAX));
            m.as_ref().map(|m| (id, m))
        })
    }

    pub(super) fn kind(&self, at: PyAt) -> &'static str {
        self.module(at.file).map_or("", |m| m.tree.kind(at.node))
    }

    pub(super) fn text(&self, at: PyAt) -> &'s str {
        self.module(at.file).map_or("", |m| m.tree.text(at.node))
    }

    /// The file of the module `name` as written in `from`: `.routers.items`, `app.main`.
    fn module_file(&self, from: PyFile, name: &str) -> Option<PyFile> {
        let key = (from, name.to_string());
        if let Some(known) = self.found.borrow().get(&key) {
            return *known;
        }
        let found = self.look_up(from, name);
        self.found.borrow_mut().insert(key, found);
        found
    }

    fn look_up(&self, from: PyFile, name: &str) -> Option<PyFile> {
        let importer = self.path(from);
        let plain = name.trim_start_matches('.');
        let dots = name.len() - plain.len();
        let inner = plain.replace('.', "/");
        if dots > 0 {
            let up = "../".repeat(dots - 1);
            let folder = normalize_join(directory_of(importer), &format!("{up}{inner}"));
            return self.at(&folder);
        }
        let want: Vec<&str> = plain.split('.').collect();
        // The folder Python starts from stands above the importing file; the nearest one wins.
        let mut nearest: Option<(usize, PyFile)> = None;
        let mut elsewhere: Vec<PyFile> = Vec::new();
        for file in self.by_last.get(want.last()?).into_iter().flatten() {
            self.work.add(1);
            let all = segments(self.path(*file));
            if !all.ends_with(&want) {
                continue;
            }
            let root = all[..all.len() - want.len()].join("/");
            if within(importer, &root) {
                if nearest.is_none_or(|(length, _)| root.len() > length) {
                    nearest = Some((root.len(), *file));
                }
            } else {
                elsewhere.push(*file);
            }
        }
        match (nearest, elsewhere.as_slice()) {
            (Some((_, file)), _) => Some(file),
            (None, [only]) => Some(*only),
            _ => None,
        }
    }

    /// The module at `folder`: a file or a package.
    fn at(&self, folder: &str) -> Option<PyFile> {
        let package = if folder.is_empty() {
            "__init__.py".to_string()
        } else {
            format!("{folder}/__init__.py")
        };
        [format!("{folder}.py"), package]
            .iter()
            .find_map(|p| self.by_path.get(p.as_str()).copied())
    }

    /// What an expression stands for.
    pub(super) fn value(&self, at: PyAt) -> Found<'s> {
        let steps = Cell::new(MAX_VALUE_STEPS);
        self.value_in(at, MAX_FOLLOW, &steps)
    }

    fn value_in(&self, at: PyAt, left: usize, steps: &Cell<usize>) -> Found<'s> {
        let (Some(next), Some(rest)) = (left.checked_sub(1), steps.get().checked_sub(1)) else {
            return Found::Unknown;
        };
        steps.set(rest);
        self.work.add(1);
        let Some(module) = self.module(at.file) else {
            return Found::Unknown;
        };
        let tree = &module.tree;
        let here = |node| PyAt {
            file: at.file,
            node,
        };
        match tree.kind(at.node) {
            "identifier" => self.name(at, tree.text(at.node), next, steps),
            "parenthesized_expression" | "type" => match tree.children(at.node).next() {
                Some(inner) => self.value_in(here(inner), next, steps),
                None => Found::Unknown,
            },
            "attribute" => {
                let object = tree.child(at.node, "object");
                let name = tree.child(at.node, "attribute").map(|n| tree.text(n));
                match (object, name) {
                    (Some(object), Some(name)) => {
                        if tree.text(object) == "self" {
                            return self.own_field(at, name, next, steps);
                        }
                        let object = self.value_in(here(object), next, steps);
                        self.member(object, name, next, steps)
                    }
                    _ => Found::Unknown,
                }
            }
            "call" => {
                let function = tree
                    .child(at.node, "function")
                    .map(|f| self.value_in(here(f), next, steps));
                match function {
                    Some(Found::Code(f)) if self.kind(f) == "class_definition" => {
                        if self.is_router_class(f, next, steps) {
                            Found::Code(at)
                        } else {
                            Found::Instance(f)
                        }
                    }
                    // `get_router()`: the one thing the function gives back.
                    Some(Found::Code(f)) if self.kind(f) == "function_definition" => {
                        match self.returns(f).as_slice() {
                            [only] => match self.value_in(*only, next, steps) {
                                Found::Param(..) => Found::Unknown,
                                found => found,
                            },
                            _ => Found::Unknown,
                        }
                    }
                    _ => Found::Code(at),
                }
            }
            _ => Found::Code(at),
        }
    }

    /// Whether a class of the repository is a router or an app of FastAPI with more on it.
    fn is_router_class(&self, class: PyAt, left: usize, steps: &Cell<usize>) -> bool {
        self.bases(class).into_iter().any(|base| {
            matches!(self.value_in(base, left, steps),
                Found::Package("fastapi" | "fastapi.routing" | "fastapi.applications", path)
                    if matches!(path.last(), Some(&("APIRouter" | "FastAPI"))))
        })
    }

    /// The expressions a class lists as its bases.
    pub(super) fn bases(&self, class: PyAt) -> Vec<PyAt> {
        let Some(module) = self.module(class.file) else {
            return Vec::new();
        };
        let tree = &module.tree;
        let list = tree.child(class.node, "superclasses");
        list.into_iter()
            .flat_map(|l| tree.children(l).collect::<Vec<_>>())
            .filter(|n| !tree.is(*n, "keyword_argument"))
            .map(|node| PyAt {
                file: class.file,
                node,
            })
            .collect()
    }

    /// What a function gives back, nested functions left out.
    pub(super) fn returns(&self, function: PyAt) -> Vec<PyAt> {
        let Some(module) = self.module(function.file) else {
            return Vec::new();
        };
        let tree = &module.tree;
        let nested = |k: &str| matches!(k, "function_definition" | "class_definition" | "lambda");
        tree.subtree_without(function.node, nested)
            .filter(|n| tree.is(*n, "return_statement"))
            .filter_map(|n| tree.children(n).next())
            .map(|node| PyAt {
                file: function.file,
                node,
            })
            .collect()
    }

    fn name(&self, at: PyAt, name: &'s str, left: usize, steps: &Cell<usize>) -> Found<'s> {
        let Some(module) = self.module(at.file) else {
            return Found::Unknown;
        };
        let mut scope = module.tree.scope(at.node);
        let start = scope;
        for _ in 0..MAX_SCOPES {
            // The names of a class are seen by its own body only.
            let is_class = module.tree.is(scope, "class_definition");
            if scope == start || !is_class {
                if let Some(bound) = module.names.get(&(scope, name)) {
                    return self.bound(at.file, bound, left, steps);
                }
            }
            if scope == module.tree.root() {
                break;
            }
            scope = module.tree.scope(scope);
        }
        self.exported_by_star(at.file, name, left, steps)
    }

    fn exported_by_star(
        &self,
        file: PyFile,
        name: &'s str,
        left: usize,
        steps: &Cell<usize>,
    ) -> Found<'s> {
        let (Some(module), Some(left)) = (self.module(file), left.checked_sub(1)) else {
            return Found::Unknown;
        };
        for star in &module.stars {
            let from = self.module_file(file, star);
            match from.map(|from| self.exported(from, name, left, steps)) {
                None | Some(Found::Unknown) => {}
                Some(found) => return found,
            }
        }
        Found::Unknown
    }

    fn bound(
        &self,
        file: PyFile,
        bound: &Bound<'s>,
        left: usize,
        steps: &Cell<usize>,
    ) -> Found<'s> {
        let here = |node| PyAt { file, node };
        match bound {
            Bound::Other => Found::Unknown,
            Bound::Param(function, index) => Found::Param(here(*function), *index),
            Bound::Node(node) => match self.kind(here(*node)) {
                "function_definition" | "class_definition" => Found::Code(here(*node)),
                _ => self.value_in(here(*node), left, steps),
            },
            Bound::Import { module, name: None } => match self.module_file(file, module) {
                Some(found) => Found::Module(found),
                None => Found::Package(module, Vec::new()),
            },
            Bound::Import {
                module,
                name: Some(name),
            } => {
                let Some(left) = left.checked_sub(1) else {
                    return Found::Unknown;
                };
                let from = self.module_file(file, module);
                let given = from.map(|f| self.exported(f, name, left, steps));
                if let Some(found) = given.filter(|f| *f != Found::Unknown) {
                    return found;
                }
                // `from .routers import items` may name a file.
                let ends_open = module.ends_with('.');
                let inner = if ends_open {
                    format!("{module}{name}")
                } else {
                    format!("{module}.{name}")
                };
                match self.module_file(file, &inner) {
                    Some(found) => Found::Module(found),
                    None if from.is_none() && !module.starts_with('.') => {
                        Found::Package(module, vec![name])
                    }
                    None => Found::Unknown,
                }
            }
        }
    }

    /// What the module `file` holds as `name`.
    fn exported(&self, file: PyFile, name: &'s str, left: usize, steps: &Cell<usize>) -> Found<'s> {
        let (Some(module), Some(left)) = (self.module(file), left.checked_sub(1)) else {
            return Found::Unknown;
        };
        match module.names.get(&(module.tree.root(), name)) {
            Some(bound) => self.bound(file, bound, left, steps),
            None => self.exported_by_star(file, name, left, steps),
        }
    }

    fn member(
        &self,
        object: Found<'s>,
        name: &'s str,
        left: usize,
        steps: &Cell<usize>,
    ) -> Found<'s> {
        match object {
            Found::Module(file) => match self.exported(file, name, left, steps) {
                Found::Unknown => {
                    let folder = directory_of(self.path(file)).to_string();
                    let is_package = self.path(file).ends_with("__init__.py");
                    let inner = normalize_join(&folder, name);
                    match self.at(&inner).filter(|_| is_package) {
                        Some(file) => Found::Module(file),
                        None => Found::Unknown,
                    }
                }
                found => found,
            },
            Found::Package(module, mut path) => {
                path.push(name);
                Found::Package(module, path)
            }
            Found::Code(class) | Found::Instance(class)
                if self.kind(class) == "class_definition" =>
            {
                self.class_member(class, name, left, steps)
            }
            _ => Found::Unknown,
        }
    }

    /// A value the body of a class gives a name. One of a class with a base from a package may be
    /// set from outside (`BaseSettings` reads the environment), so it is not shown.
    fn class_member(
        &self,
        class: PyAt,
        name: &'s str,
        left: usize,
        steps: &Cell<usize>,
    ) -> Found<'s> {
        let (Some(module), Some(left)) = (self.module(class.file), left.checked_sub(1)) else {
            return Found::Unknown;
        };
        for base in self.bases(class) {
            match self.value_in(base, left, steps) {
                Found::Code(b) if self.kind(b) == "class_definition" => {}
                _ => return Found::Unknown,
            }
        }
        if let Some(bound) = module.names.get(&(class.node, name)) {
            return self.bound(class.file, bound, left, steps);
        }
        for base in self.bases(class) {
            if let Found::Code(base) = self.value_in(base, left, steps) {
                match self.class_member(base, name, left, steps) {
                    Found::Unknown => {}
                    found => return found,
                }
            }
        }
        Found::Unknown
    }

    /// `self.router`, set exactly once in its class.
    fn own_field(&self, at: PyAt, name: &str, left: usize, steps: &Cell<usize>) -> Found<'s> {
        let Some(module) = self.module(at.file) else {
            return Found::Unknown;
        };
        let tree = &module.tree;
        let mut class = tree.scope(at.node);
        for _ in 0..MAX_SCOPES {
            if tree.is(class, "class_definition") || class == tree.root() {
                break;
            }
            class = tree.scope(class);
        }
        let mut found = None;
        for node in tree.subtree(class) {
            let (true, Some(left)) = (tree.is(node, "assignment"), tree.child(node, "left")) else {
                continue;
            };
            let is_it = tree.is(left, "attribute")
                && tree
                    .child(left, "object")
                    .is_some_and(|o| tree.text(o) == "self")
                && tree
                    .child(left, "attribute")
                    .is_some_and(|a| tree.text(a) == name);
            if is_it {
                if found.is_some() {
                    return Found::Unknown;
                }
                found = tree.child(node, "right");
            }
        }
        steps.set(steps.get().saturating_sub(1));
        match found {
            Some(node) => self.value_in(
                PyAt {
                    file: at.file,
                    node,
                },
                left,
                steps,
            ),
            None => Found::Unknown,
        }
    }

    /// The text an expression is.
    pub(super) fn string(&self, at: PyAt) -> PyText {
        let steps = Cell::new(MAX_VALUE_STEPS);
        self.string_in(at, MAX_FOLLOW, &steps)
    }

    fn string_in(&self, at: PyAt, left: usize, steps: &Cell<usize>) -> PyText {
        let nothing = PyText {
            start: String::new(),
            whole: false,
        };
        let (Some(next), Some(rest)) = (left.checked_sub(1), steps.get().checked_sub(1)) else {
            return nothing;
        };
        steps.set(rest);
        let Some(module) = self.module(at.file) else {
            return nothing;
        };
        let tree = &module.tree;
        let here = |node| PyAt {
            file: at.file,
            node,
        };
        // The parts in order; the first one that is not shown ends the known start.
        let join = |parts: Vec<PyAt>| {
            let mut all = PyText {
                start: String::new(),
                whole: true,
            };
            for part in parts {
                let one = self.string_in(part, next, steps);
                all.start.push_str(&one.start);
                all.whole = one.whole;
                if !one.whole {
                    break;
                }
            }
            all
        };
        match tree.kind(at.node) {
            "string" => {
                let mut all = PyText {
                    start: String::new(),
                    whole: true,
                };
                let formats = tree
                    .child_of_kind(at.node, "string_start")
                    .is_some_and(|s| tree.text(s).contains(['f', 'F']));
                for part in tree.children(at.node) {
                    match tree.kind(part) {
                        "string_content" if formats => {
                            all.start
                                .push_str(&tree.text(part).replace("{{", "{").replace("}}", "}"));
                        }
                        "string_content" => all.start.push_str(tree.text(part)),
                        "interpolation" => {
                            // `{x!r}` and `{x:>3}` change the text.
                            let plain = tree.child(part, "type_conversion").is_none()
                                && tree.child(part, "format_specifier").is_none();
                            let inner = tree.child(part, "expression").filter(|_| plain);
                            let one = inner
                                .map_or(nothing.clone(), |i| self.string_in(here(i), next, steps));
                            all.start.push_str(&one.start);
                            if !one.whole {
                                all.whole = false;
                                return all;
                            }
                        }
                        _ => {}
                    }
                }
                all
            }
            "concatenated_string" => join(tree.children(at.node).map(here).collect()),
            "binary_operator"
                if tree
                    .child(at.node, "operator")
                    .is_some_and(|o| tree.text(o) == "+") =>
            {
                let sides = ["left", "right"].map(|s| tree.child(at.node, s));
                join(sides.into_iter().flatten().map(here).collect())
            }
            "identifier" | "attribute" | "parenthesized_expression" => {
                match self.value_in(at, next, steps) {
                    Found::Code(value) if value != at => self.string_in(value, next, steps),
                    _ => nothing,
                }
            }
            _ => nothing,
        }
    }
}

/// The parts of the module name of a file: `app/api/__init__.py` is `app.api`.
fn segments(path: &str) -> Vec<&str> {
    let plain = path.strip_suffix(".py").unwrap_or(path);
    let plain = plain.strip_suffix("/__init__").unwrap_or(plain);
    plain.split('/').collect()
}
