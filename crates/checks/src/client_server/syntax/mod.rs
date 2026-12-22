//! The JavaScript and TypeScript of a repository as names that can be followed: each file as a
//! flat tree with its scopes ([`module`]) and the lookups that cross files ([`Program`]).

mod given;
pub(crate) mod module;
pub(crate) mod programs;
pub(crate) mod readers;
pub(crate) mod tree;

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use self::module::{is_class, is_function, Binding, Export, Module, Origin, Param, Scoped};
use self::programs::Programs;
use self::readers::Readers;
use self::tree::NodeId;
use super::app::flow::Found;
use super::limits::{Work, MAX_FOLLOW, MAX_NODES, MAX_VALUE_STEPS};
use crate::extract::resolver::NameResolver;

/// One file of a [`Program`], by position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct FileId(pub(crate) u32);

/// A node of one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct At {
    pub(crate) file: FileId,
    pub(crate) node: NodeId,
}

/// Where a value comes from when it is not in the code that is read: a package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Outside<'s> {
    pub(crate) specifier: &'s str,
    /// The names that lead to it from the package, the export first (`default` for the default
    /// export, nothing for the module itself).
    pub(crate) path: Vec<&'s str>,
}

impl Outside<'_> {
    /// Whether this is what `import x from "package"`, `import * as x` or `require` gives.
    pub(crate) fn is_main(&self) -> bool {
        matches!(self.path.as_slice(), [] | ["default"])
    }

    /// The names after the module's main export.
    pub(crate) fn members(&self) -> &[&str] {
        match self.path.as_slice() {
            ["default", rest @ ..] => rest,
            all => all,
        }
    }
}

/// What a name or an expression stands for.
#[derive(Debug, Clone)]
pub(crate) enum Value<'s> {
    /// The expression, function, class or enum that defines it.
    Code(At),
    /// A parameter of a function of the repository.
    Param(FileId, Param<'s>),
    /// All of a file's exports.
    Module(FileId),
    /// Something a package gives.
    Outside(Outside<'s>),
    /// A name nothing in the file declares (`fetch`, `window`), with the members read from it.
    Global(Vec<&'s str>),
    /// An instance of a class of the repository.
    Instance(At),
    /// The object is known and has no such key.
    Absent,
    /// The code does not show it.
    Unknown,
}

/// What is left of the work one lookup may do: the names it may still follow in a row, and the
/// steps it may still take in all, shared by every branch, so no shape of code multiplies it.
#[derive(Clone, Copy)]
struct Left<'c> {
    follow: usize,
    steps: &'c Cell<usize>,
}

impl Left<'_> {
    /// One name further, or `None` when either limit is reached.
    fn next(self) -> Option<Self> {
        self.step()?;
        Some(Left {
            follow: self.follow.checked_sub(1)?,
            ..self
        })
    }

    fn step(self) -> Option<()> {
        self.steps.set(self.steps.get().checked_sub(1)?);
        Some(())
    }
}

/// Run one lookup with a full allowance.
fn fresh<T>(look: impl FnOnce(Left<'_>) -> T) -> T {
    let steps = Cell::new(MAX_VALUE_STEPS);
    look(Left {
        follow: MAX_FOLLOW,
        steps: &steps,
    })
}

/// A name of one file.
pub(crate) type Named<'s> = (FileId, Scoped<'s>);

/// The files a program reads, in the order of the repository.
pub(crate) struct Program<'s> {
    paths: Vec<&'s str>,
    modules: Vec<Option<Module<'s>>>,
    by_path: HashMap<&'s str, FileId>,
    resolver: NameResolver<'s>,
    /// Keys of an object or a class that code far from it gives another value, `None` for a key
    /// that is not shown: `config.base = x` in another file, a field a class below declares anew.
    rewritten: HashSet<(At, Option<&'s str>)>,
    /// The names that stand for an expression written elsewhere. Built on first use.
    names: OnceLock<HashMap<At, Vec<Named<'s>>>>,
    /// What is done with an object, once looked up: many calls share one.
    walks: Mutex<HashMap<(At, &'s str), Arc<Found<'s>>>>,
    /// The file each module name leads to, looked up once: a name is followed through many.
    imports: HashMap<(FileId, &'s str), Option<FileId>>,
    /// The files that name each key of an object. Built on first use.
    keys: OnceLock<HashMap<&'s str, Vec<FileId>>>,
    /// Which files run together. Built on first use.
    programs: OnceLock<Programs>,
    /// Who reads what a file gives out. Built on first use.
    readers: OnceLock<Readers<'s>>,
    manifests: Vec<(&'s str, &'s str)>,
    pub(crate) work: Work,
}

/// Files that could not be read, with the reason.
pub(crate) type Unread = BTreeMap<String, &'static str>;

pub(crate) const TOO_DEEP: &str = "the file is nested too deeply to read";
/// The rest of the file is read. What stands in the damaged part may be missing.
pub(crate) const DAMAGED: &str = "a part of the file could not be read";
pub(crate) const TOO_MUCH: &str = "the repository holds more code than one map reads";

impl<'s> Program<'s> {
    /// Parse every JavaScript and TypeScript file `wanted` names, in parallel. A file that cannot
    /// be read is in the second part.
    pub(crate) fn read(
        files: &'s [(String, String)],
        wanted: impl Fn(&str) -> bool + Sync,
    ) -> (Self, Unread) {
        let chosen: Vec<&'s (String, String)> = files
            .iter()
            .filter(|(path, _)| wanted(path) && is_ecma(path))
            .collect();
        let modules = in_parallel(&chosen, |(path, source)| Module::read(path, source));
        let mut program = Program {
            paths: Vec::with_capacity(chosen.len()),
            modules: Vec::with_capacity(chosen.len()),
            by_path: HashMap::with_capacity(chosen.len()),
            resolver: NameResolver::new(files),
            rewritten: HashSet::new(),
            names: OnceLock::new(),
            walks: Mutex::default(),
            imports: HashMap::new(),
            keys: OnceLock::new(),
            programs: OnceLock::new(),
            readers: OnceLock::new(),
            manifests: files
                .iter()
                .filter(|(path, _)| path.rsplit('/').next() == Some("package.json"))
                .map(|(path, text)| (path.as_str(), text.as_str()))
                .collect(),
            work: Work::default(),
        };
        let mut unread = Unread::new();
        for ((path, _), module) in chosen.into_iter().zip(modules) {
            let module = match module {
                None => {
                    unread.insert(path.clone(), TOO_DEEP);
                    None
                }
                Some(m) if program.work.add(m.tree.len() as u64) > MAX_NODES => {
                    unread.insert(path.clone(), TOO_MUCH);
                    None
                }
                Some(m) => {
                    if m.tree.damaged() {
                        unread.insert(path.clone(), DAMAGED);
                    }
                    Some(m)
                }
            };
            let id = FileId(u32::try_from(program.paths.len()).unwrap_or(u32::MAX));
            program.by_path.insert(path.as_str(), id);
            program.paths.push(path.as_str());
            program.modules.push(module);
        }
        let files: Vec<FileId> = program.files().map(|(file, _)| file).collect();
        let imports = in_parallel(&files, |file| {
            let named = program.module(*file).map(Module::specifiers);
            let found = named.into_iter().flatten();
            found
                .map(|name| ((*file, name), program.resolve(*file, name)))
                .collect::<Vec<_>>()
        });
        program.imports = imports.into_iter().flatten().collect();
        program.rewritten = program.find_rewritten();
        (program, unread)
    }

    /// See [`Self::rewritten`].
    fn find_rewritten(&self) -> HashSet<(At, Option<&'s str>)> {
        let files: Vec<FileId> = self.files().map(|(file, _)| file).collect();
        let found = in_parallel(&files, |file| {
            let mut found = Vec::new();
            let Some(module) = self.module(*file) else {
                return found;
            };
            for (name, key) in module.changed() {
                let value = self.named(*file, name);
                // `config.api.base = x` is kept as a write to `api`: what it holds is changed too.
                if let Some(key) = key {
                    if let Value::Code(inner) = self.member_of(value.clone(), key) {
                        if self.kind(inner) == "object" {
                            found.push((inner, None));
                        }
                    }
                }
                match value {
                    Value::Instance(at) => found.push((at, key)),
                    Value::Code(at) if self.kind(at) == "object" => found.push((at, key)),
                    _ => {}
                }
            }
            let tree = &module.tree;
            for class in tree
                .subtree(tree.root())
                .filter(|n| is_class(tree.kind(*n)))
            {
                let class = At {
                    file: *file,
                    node: class,
                };
                let mut above = self.base_class(class);
                if above.is_none() {
                    continue;
                }
                let own = module.keys_of_class(class.node);
                for _ in 0..MAX_FOLLOW {
                    let Some(base) = above.filter(|b| *b != class) else {
                        break;
                    };
                    found.extend(own.iter().map(|key| (base, Some(*key))));
                    above = self.base_class(base);
                }
            }
            found
        });
        found.into_iter().flatten().collect()
    }

    pub(crate) fn is_rewritten(&self, at: At, key: &'s str) -> bool {
        self.rewritten.contains(&(at, Some(key))) || self.rewritten.contains(&(at, None))
    }

    /// The class of the repository a class extends.
    pub(crate) fn base_class(&self, class: At) -> Option<At> {
        let base = self.extended(class)?;
        match self.value(base) {
            Value::Code(base) if is_class(self.kind(base)) => Some(base),
            _ => None,
        }
    }

    /// The expression a class extends.
    fn extended(&self, class: At) -> Option<At> {
        let tree = &self.module(class.file)?.tree;
        let heritage = tree.child_of_kind(class.node, "class_heritage")?;
        let node = match tree.child_of_kind(heritage, "extends_clause") {
            Some(clause) => tree.child(clause, "value"),
            None => tree.children(heritage).next(),
        }?;
        Some(At {
            file: class.file,
            node,
        })
    }

    /// What the name with this key stands for.
    pub(crate) fn named(&self, file: FileId, name: Scoped<'s>) -> Value<'s> {
        fresh(|left| self.name_in(At { file, node: name.0 }, name.1, left))
    }

    /// The names that stand for the expression at `at` and are not declared with it: an import, a
    /// name taken out of an object, an alias.
    pub(crate) fn names_of(&self, at: At) -> &[Named<'s>] {
        let names = self.names.get_or_init(|| {
            let files: Vec<FileId> = self.files().map(|(file, _)| file).collect();
            let found = in_parallel(&files, |file| {
                let mut found = Vec::new();
                for (name, binding) in self.module(*file).into_iter().flat_map(Module::bindings) {
                    let written_here = |node: NodeId| {
                        let kind = self.kind(At { file: *file, node });
                        is_function(kind)
                            || is_class(kind)
                            || matches!(kind, "object" | "array" | "new_expression" | "string")
                    };
                    let direct = match binding {
                        Binding::Value(node) if written_here(*node) => continue,
                        Binding::Value(node) => Some(At {
                            file: *file,
                            node: self.module(*file).map_or(*node, |m| m.bare(*node)),
                        }),
                        Binding::Import { .. } | Binding::Taken { .. } => None,
                        _ => continue,
                    };
                    if let Value::Code(target) = self.named(*file, name) {
                        if Some(target) != direct {
                            found.push((target, (*file, name)));
                        }
                    }
                }
                found
            });
            let mut names: HashMap<At, Vec<Named<'s>>> = HashMap::new();
            for (target, name) in found.into_iter().flatten() {
                names.entry(target).or_default().push(name);
            }
            names
        });
        names.get(&at).map_or(&[], Vec::as_slice)
    }

    /// What `look` finds for the value made at `at` or, with a name, for that name in the scope
    /// `at`, worked out once.
    pub(crate) fn walked_once(
        &self,
        at: At,
        name: &'s str,
        look: impl FnOnce() -> Found<'s>,
    ) -> Arc<Found<'s>> {
        // A lock that a panic left behind still holds whole answers.
        let known = || self.walks.lock().unwrap_or_else(PoisonError::into_inner);
        let found = known().get(&(at, name)).cloned();
        found.unwrap_or_else(|| {
            let found = Arc::new(look());
            known().insert((at, name), Arc::clone(&found));
            found
        })
    }

    /// The files that name `key` as a member, or take it out of an object in a pattern.
    pub(crate) fn files_with(&self, key: &str) -> &[FileId] {
        let keys = self.keys.get_or_init(|| {
            let mut keys: HashMap<&'s str, Vec<FileId>> = HashMap::new();
            for (file, module) in self.files() {
                for key in module.keys_named() {
                    keys.entry(key).or_default().push(file);
                }
            }
            keys
        });
        keys.get(key).map_or(&[], Vec::as_slice)
    }

    /// Who reads what a file gives out.
    pub(crate) fn readers(&self) -> &Readers<'s> {
        self.readers.get_or_init(|| Readers::read(self))
    }

    /// Which files run in one program.
    pub(crate) fn programs(&self) -> &Programs {
        self.programs
            .get_or_init(|| Programs::read(self, &self.manifests))
    }

    pub(crate) fn path(&self, file: FileId) -> &'s str {
        self.paths[file.0 as usize]
    }

    pub(crate) fn module(&self, file: FileId) -> Option<&Module<'s>> {
        self.modules[file.0 as usize].as_ref()
    }

    /// Every file that was read.
    pub(crate) fn files(&self) -> impl Iterator<Item = (FileId, &Module<'s>)> {
        self.modules.iter().enumerate().filter_map(|(i, m)| {
            let id = FileId(u32::try_from(i).unwrap_or(u32::MAX));
            m.as_ref().map(|m| (id, m))
        })
    }

    pub(crate) fn file_at(&self, path: &str) -> Option<FileId> {
        self.by_path.get(path).copied()
    }

    /// The file `specifier`, written in `from`, names.
    pub(crate) fn import(&self, from: FileId, specifier: &str) -> Option<FileId> {
        match self.imports.get(&(from, specifier)) {
            Some(known) => *known,
            None => self.resolve(from, specifier),
        }
    }

    fn resolve(&self, from: FileId, specifier: &str) -> Option<FileId> {
        let path = self.resolver.resolve(self.path(from), specifier)?;
        self.file_at(&path)
    }

    /// The source text of a node.
    pub(crate) fn text(&self, at: At) -> &'s str {
        self.module(at.file).map_or("", |m| m.tree.text(at.node))
    }

    pub(crate) fn kind(&self, at: At) -> &'static str {
        self.module(at.file).map_or("", |m| m.tree.kind(at.node))
    }

    /// What an expression stands for: names, members, imports and `new` are followed, at most
    /// [`MAX_FOLLOW`] steps. Anything else is the expression itself.
    pub(crate) fn value(&self, at: At) -> Value<'s> {
        fresh(|left| self.value_in(at, left))
    }

    /// What the name at `at` stands for, also where it names a type.
    pub(crate) fn name_at(&self, at: At) -> Value<'s> {
        fresh(|left| self.name_in(at, self.text(at), left))
    }

    fn name_in(&self, at: At, name: &'s str, left: Left<'_>) -> Value<'s> {
        let Some(module) = self.module(at.file) else {
            return Value::Unknown;
        };
        let Some(left) = left.next() else {
            return Value::Unknown;
        };
        let here = |node| At {
            file: at.file,
            node,
        };
        match module.binding(name, at.node) {
            None => Value::Global(vec![name]),
            Some(Binding::Other | Binding::Rest(_)) => Value::Unknown,
            Some(Binding::Declared(node)) => Value::Code(here(*node)),
            Some(Binding::Value(node)) => self.value_in(here(*node), left),
            Some(Binding::Param(param)) => Value::Param(at.file, param.clone()),
            Some(Binding::Taken { from, path }) => {
                let mut value = self.value_in(here(*from), left);
                for key in path {
                    value = self.member(value, key, left);
                }
                value
            }
            Some(Binding::Import { specifier, origin }) => {
                self.imported(at.file, specifier, *origin, left)
            }
        }
    }

    fn imported(
        &self,
        from: FileId,
        specifier: &'s str,
        origin: Origin<'s>,
        left: Left<'_>,
    ) -> Value<'s> {
        let Some(file) = self.import(from, specifier) else {
            return Value::Outside(Outside {
                specifier,
                path: match origin {
                    Origin::Named(name) => vec![name],
                    Origin::Default => vec!["default"],
                    Origin::Namespace | Origin::Require => Vec::new(),
                },
            });
        };
        match origin {
            Origin::Namespace => Value::Module(file),
            Origin::Named(name) => self.export(file, name, left),
            Origin::Default => self.export(file, "default", left),
            Origin::Require => {
                let whole = self
                    .module(file)
                    .is_some_and(|m| m.exports.contains_key("default"));
                if whole {
                    self.export(file, "default", left)
                } else {
                    Value::Module(file)
                }
            }
        }
    }

    /// What `file` exports as `name`.
    pub(crate) fn exported(&self, file: FileId, name: &'s str) -> Value<'s> {
        fresh(|left| self.export(file, name, left))
    }

    /// What an expression stands for, with `import("./x")` read as the default export of `./x`.
    pub(crate) fn loaded(&self, at: At) -> Value<'s> {
        let value = self.value(at);
        let Value::Code(call) = &value else {
            return value;
        };
        let specifier = self.module(call.file).and_then(|m| {
            m.tree
                .child(call.node, "function")
                .filter(|f| m.tree.is(*f, "import"))?;
            let first = m.arguments(call.node).first().copied()?;
            m.tree
                .is(first, "string")
                .then(|| plain_key(m.tree.text(first)))
        });
        match specifier.and_then(|s| self.import(call.file, s)) {
            Some(file) => self.exported(file, "default"),
            None => value,
        }
    }

    /// What `this.name` gets when its class assigns it exactly once and declares no value.
    pub(crate) fn field_value(&self, at: At) -> Option<At> {
        let module = self.module(at.file)?;
        let node = module.bare(at.node);
        if !module.tree.is(node, "member_expression") {
            return None;
        }
        let object = module.bare(module.tree.child(node, "object")?);
        let name = module.tree.text(module.tree.child(node, "property")?);
        let value = module.field_written(name)?;
        let here = |node| At {
            file: at.file,
            node,
        };
        let same_class = self.class_of(here(value)) == self.class_of(at);
        (module.tree.is(object, "this") && same_class).then(|| here(value))
    }

    fn export(&self, file: FileId, name: &'s str, left: Left<'_>) -> Value<'s> {
        let Some(left) = left.next() else {
            return Value::Unknown;
        };
        let Some(module) = self.module(file) else {
            return Value::Unknown;
        };
        let root = At {
            file,
            node: module.tree.root(),
        };
        match module.exports.get(name) {
            Some(Export::Local(local)) => self.name_in(root, local, left),
            Some(Export::Node(node)) => self.value_in(At { file, node: *node }, left),
            Some(Export::From { specifier, origin }) => {
                self.imported(file, specifier, *origin, left)
            }
            None => self.star_export(file, name, left),
        }
    }

    fn star_export(&self, file: FileId, name: &'s str, left: Left<'_>) -> Value<'s> {
        match self.star_source_in(file, name, left) {
            Some(only) => self.export(only, name, left),
            None => Value::Unknown,
        }
    }

    pub(crate) fn star_source(&self, file: FileId, name: &str) -> Option<FileId> {
        fresh(|left| self.star_source_in(file, name, left))
    }

    /// The one module behind `export * from` that has the name. Two that differ show nothing.
    fn star_source_in(&self, file: FileId, name: &str, left: Left<'_>) -> Option<FileId> {
        let mut seen: HashSet<FileId> = HashSet::from([file]);
        let mut open = vec![file];
        let mut found: Vec<FileId> = Vec::new();
        while let Some(at) = open.pop() {
            let module = self.module(at)?;
            for specifier in &module.star_exports {
                left.step()?;
                let Some(next) = self.import(at, specifier).filter(|n| seen.insert(*n)) else {
                    continue;
                };
                let has = self
                    .module(next)
                    .is_some_and(|m| m.exports.contains_key(name));
                if has {
                    found.push(next);
                } else {
                    open.push(next);
                }
            }
        }
        match found.as_slice() {
            [only] => Some(*only),
            _ => None,
        }
    }

    fn value_in(&self, at: At, left: Left<'_>) -> Value<'s> {
        let Some(module) = self.module(at.file) else {
            return Value::Unknown;
        };
        let tree = &module.tree;
        let node = module.bare(at.node);
        let here = At {
            file: at.file,
            node,
        };
        let Some(next) = left.next() else {
            return Value::Unknown;
        };
        match tree.kind(node) {
            "identifier" | "shorthand_property_identifier" => {
                self.name_in(here, tree.text(node), left)
            }
            "this" => match self.class_of(here) {
                Some(class) => Value::Instance(class),
                None => Value::Unknown,
            },
            "member_expression" => {
                let object = tree.child(node, "object");
                let key = tree.child(node, "property");
                match (object, key) {
                    (Some(object), Some(key)) => {
                        let bare = module.bare(object);
                        let key = tree.text(key);
                        // What the code writes later to this key is not what the object says.
                        if tree.is(bare, "identifier") && module.is_changed(bare, Some(key)) {
                            return Value::Unknown;
                        }
                        let object = self.value_in(
                            At {
                                file: at.file,
                                node: object,
                            },
                            next,
                        );
                        self.member(object, key, next)
                    }
                    _ => Value::Unknown,
                }
            }
            "new_expression" => {
                let class = tree.child(node, "constructor").map(|c| {
                    self.value_in(
                        At {
                            file: at.file,
                            node: c,
                        },
                        next,
                    )
                });
                match class {
                    Some(Value::Code(class)) if is_class(self.kind(class)) => {
                        Value::Instance(class)
                    }
                    _ => Value::Code(here),
                }
            }
            "meta_property" => Value::Global(vec!["import", "meta"]),
            "call_expression" => {
                if let Some(specifier) = module.required(node) {
                    return self.imported(at.file, specifier, Origin::Require, next);
                }
                match self.kept_function(here, next) {
                    Some(function) => self.value_in(function, next),
                    None => Value::Code(here),
                }
            }
            _ => Value::Code(here),
        }
    }

    /// The function React keeps for `useCallback(function, [...])` and `cache(function)`: the same
    /// function.
    fn kept_function(&self, call: At, left: Left<'_>) -> Option<At> {
        let module = self.module(call.file)?;
        let here = |node| At {
            file: call.file,
            node,
        };
        let callee = module.tree.child(call.node, "function")?;
        let last = module.tree.text(callee).rsplit('.').next();
        if !matches!(last, Some("useCallback" | "cache")) {
            return None;
        }
        match self.value_in(here(callee), left) {
            Value::Outside(outside) if outside.specifier == "react" => {
                module.arguments(call.node).first().map(|a| here(*a))
            }
            _ => None,
        }
    }

    /// The rest parameter a spread argument hands on whole: the `args` of `f(...args)`.
    pub(crate) fn rest_of(&self, spread: At) -> Option<&Param<'s>> {
        let module = self.module(spread.file)?;
        let name = module.tree.children(spread.node).next()?;
        match module.binding(module.tree.text(name), name) {
            Some(Binding::Rest(param)) if module.tree.is(name, "identifier") => Some(param),
            _ => None,
        }
    }

    /// The class whose body holds `at`.
    pub(crate) fn class_of(&self, at: At) -> Option<At> {
        let module = self.module(at.file)?;
        let mut node = at.node;
        for _ in 0..super::limits::MAX_SCOPES {
            if node == module.tree.root() {
                return None;
            }
            let inner = node;
            node = module.tree.parent(node);
            // A function with a `this` of its own: a method of an object, or a plain function that
            // is no member of the class.
            let has_own_this = match module.tree.kind(inner) {
                "method_definition" => module.tree.is(node, "object"),
                "function_expression" | "generator_function" => !matches!(
                    module.tree.kind(node),
                    "public_field_definition" | "field_definition"
                ),
                "function_declaration" | "generator_function_declaration" => true,
                _ => false,
            };
            if has_own_this && inner != at.node {
                return None;
            }
            if is_class(module.tree.kind(node)) {
                return Some(At {
                    file: at.file,
                    node,
                });
            }
        }
        None
    }

    /// The member `key` of a value.
    pub(crate) fn member_of(&self, value: Value<'s>, key: &'s str) -> Value<'s> {
        fresh(|left| self.member(value, key, left))
    }

    fn member(&self, value: Value<'s>, key: &'s str, left: Left<'_>) -> Value<'s> {
        let Some(left) = left.next() else {
            return Value::Unknown;
        };
        match value {
            Value::Global(mut path) => {
                path.push(key);
                Value::Global(path)
            }
            Value::Outside(mut outside) => {
                outside.path.push(key);
                Value::Outside(outside)
            }
            Value::Module(file) => self.export(file, key, left),
            Value::Param(file, mut param) => {
                param.path.push(key);
                param.default = None;
                Value::Param(file, param)
            }
            Value::Instance(class) => self.class_member(class, key, left),
            Value::Code(at) => match self.kind(at) {
                "object" => self.object_member(at, key, left),
                "enum_declaration" => self.enum_member(at, key),
                kind if is_class(kind) => self.class_member(at, key, left),
                // `createClient().get`: the object the function returns.
                "call_expression" => match self.returned_object(at, left) {
                    Some(object) => self.object_member(object, key, left),
                    None => Value::Unknown,
                },
                _ => Value::Unknown,
            },
            Value::Absent | Value::Unknown => Value::Unknown,
        }
    }

    /// The value `key` has in an object literal. A spread after the key may replace it, so the
    /// key is then not shown.
    fn object_member(&self, object: At, key: &'s str, left: Left<'_>) -> Value<'s> {
        let Some(module) = self.module(object.file) else {
            return Value::Unknown;
        };
        if self.is_rewritten(object, key) {
            return Value::Unknown;
        }
        let tree = &module.tree;
        let here = |node| At {
            file: object.file,
            node,
        };
        let members: Vec<NodeId> = tree.children(object.node).collect();
        for member in members.into_iter().rev() {
            if left.step().is_none() {
                return Value::Unknown;
            }
            match tree.kind(member) {
                "pair" => {
                    let name = tree.child(member, "key");
                    if name.is_some_and(|n| tree.is(n, "computed_property_name")) {
                        return Value::Unknown;
                    }
                    if name.is_some_and(|n| plain_key(tree.text(n)) == key) {
                        return tree
                            .child(member, "value")
                            .map_or(Value::Unknown, |v| self.value_in(here(v), left));
                    }
                }
                "shorthand_property_identifier" if tree.text(member) == key => {
                    return self.name_in(here(member), key, left);
                }
                "method_definition"
                    if tree
                        .child(member, "name")
                        .is_some_and(|n| tree.text(n) == key) =>
                {
                    return Value::Code(here(member));
                }
                "spread_element" => {
                    let Some(from) = tree.children(member).next() else {
                        return Value::Unknown;
                    };
                    match self.value_in(here(from), left) {
                        Value::Code(inner) if self.kind(inner) == "object" => {
                            let Some(left) = left.next() else {
                                return Value::Unknown;
                            };
                            match self.object_member(inner, key, left) {
                                Value::Absent => {}
                                found => return found,
                            }
                        }
                        _ => return Value::Unknown,
                    }
                }
                "shorthand_property_identifier" | "method_definition" => {}
                _ => return Value::Unknown,
            }
        }
        Value::Absent
    }

    fn enum_member(&self, at: At, key: &str) -> Value<'s> {
        let Some(module) = self.module(at.file) else {
            return Value::Unknown;
        };
        let tree = &module.tree;
        tree.child(at.node, "body")
            .into_iter()
            .flat_map(|body| tree.children(body))
            .filter(|m| tree.is(*m, "enum_assignment"))
            .find(|m| {
                tree.child(*m, "name")
                    .is_some_and(|n| plain_key(tree.text(n)) == key)
            })
            .and_then(|m| tree.child(m, "value"))
            .map_or(Value::Unknown, |node| {
                Value::Code(At {
                    file: at.file,
                    node,
                })
            })
    }

    /// The method `key` as the class or the nearest class above it writes it, also when a class
    /// below puts another in its place.
    pub(crate) fn written_method(&self, class: At, key: &str) -> Option<At> {
        let mut class = class;
        for _ in 0..MAX_FOLLOW {
            let tree = &self.module(class.file)?.tree;
            let mut members = tree.children(tree.child(class.node, "body")?);
            let found = members.find(|m| {
                let name = tree.child(*m, "name");
                tree.is(*m, "method_definition") && name.is_some_and(|n| tree.text(n) == key)
            });
            if let Some(node) = found {
                return Some(At {
                    file: class.file,
                    node,
                });
            }
            class = self.base_class(class)?;
        }
        None
    }

    /// A method, a field with its value, or a member of the class it extends.
    fn class_member(&self, class: At, key: &'s str, left: Left<'_>) -> Value<'s> {
        let Some(module) = self.module(class.file) else {
            return Value::Unknown;
        };
        let tree = &module.tree;
        let here = |node| At {
            file: class.file,
            node,
        };
        if self.is_rewritten(class, key) {
            return Value::Unknown;
        }
        let Some(body) = tree.child(class.node, "body") else {
            return Value::Unknown;
        };
        for member in tree.children(body) {
            if left.step().is_none() {
                return Value::Unknown;
            }
            let name = tree
                .child(member, "name")
                .or_else(|| tree.child(member, "property"));
            if name.is_none_or(|n| tree.text(n) != key) {
                continue;
            }
            match tree.kind(member) {
                "method_definition" => return Value::Code(here(member)),
                "public_field_definition" | "field_definition" => {
                    if module.is_field_written(key) {
                        return Value::Unknown;
                    }
                    return tree
                        .child(member, "value")
                        .map_or(Value::Unknown, |v| self.value_in(here(v), left));
                }
                _ => {}
            }
        }
        let extended = self.extended(class);
        let Some(next) = left.next() else {
            return Value::Unknown;
        };
        match extended.map(|e| self.value_in(e, next)) {
            Some(Value::Code(base)) if is_class(self.kind(base)) => {
                self.class_member(base, key, next)
            }
            _ => Value::Unknown,
        }
    }

    /// The object a call gives back, when the function it calls has one `return` and that is an
    /// object.
    fn returned_object(&self, call: At, left: Left<'_>) -> Option<At> {
        let function = self.callee_in(call, left)?;
        let returns = self.returns(function);
        let [only] = returns.as_slice() else {
            return None;
        };
        match self.value_in(*only, left) {
            Value::Code(object) if self.kind(object) == "object" => Some(object),
            _ => None,
        }
    }

    /// The function of the repository a call runs, or `None`.
    pub(crate) fn callee(&self, call: At) -> Option<At> {
        fresh(|left| self.callee_in(call, left))
    }

    fn callee_in(&self, call: At, left: Left<'_>) -> Option<At> {
        let module = self.module(call.file)?;
        let node = module.tree.child(call.node, "function")?;
        let here = At {
            file: call.file,
            node,
        };
        match self.value_in(here, left) {
            Value::Code(f) if is_function(self.kind(f)) => Some(f),
            _ => None,
        }
    }

    /// The expressions a function can give back, nested functions left out.
    pub(crate) fn returns(&self, function: At) -> Vec<At> {
        let Some(module) = self.module(function.file) else {
            return Vec::new();
        };
        let tree = &module.tree;
        let Some(body) = tree.child(function.node, "body") else {
            return Vec::new();
        };
        let here = |node| At {
            file: function.file,
            node,
        };
        if !tree.is(body, "statement_block") {
            return vec![here(body)];
        }
        tree.subtree_without(body, |k| is_function(k) || is_class(k))
            .filter(|n| tree.is(*n, "return_statement"))
            .filter_map(|n| tree.children(n).next())
            .map(here)
            .collect()
    }
}

/// An object key as text: `a`, `"a"` and `'a'` are the same key.
pub(crate) fn plain_key(text: &str) -> &str {
    crate::extract::ecma_walk::unquote(text)
}

/// Whether the tree layer reads `path` as JavaScript or TypeScript.
pub(crate) fn is_ecma(path: &str) -> bool {
    crate::extract::ecma_walk::dialect_for(path).is_some()
}

/// `read` over `items` on up to eight threads, the results in the order of the items.
pub(crate) fn in_parallel<T: Sync, R: Send>(items: &[T], read: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let workers = std::thread::available_parallelism()
        .map(std::num::NonZero::get)
        .unwrap_or(1)
        .clamp(1, 8);
    if workers == 1 || items.len() < 2 {
        return items.iter().map(read).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut found: Vec<(usize, R)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(item) = items.get(i) else {
                            break mine;
                        };
                        mine.push((i, read(item)));
                    }
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| match h.join() {
                Ok(mine) => mine,
                // A fault in a reader is a fault of the map: it stops with it, never quietly
                // with a part of the files.
                Err(fault) => std::panic::resume_unwind(fault),
            })
            .collect()
    });
    found.sort_by_key(|(i, _)| *i);
    found.into_iter().map(|(_, r)| r).collect()
}
