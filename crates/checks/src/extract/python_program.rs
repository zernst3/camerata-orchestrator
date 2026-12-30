//! The Python of a repository as names that can be followed from file to file: what a name, an
//! attribute or a call stands for. Read from the code alone, nothing is run.
//!
//! # How to use it
//!
//! ```ignore
//! let (program, unread) = PythonProgram::read(files, |path| !skipped(path));
//! for (file, tree) in program.files() {
//!     for node in tree.subtree(tree.root()).filter(|n| tree.is(*n, "call")) {
//!         let at = At { file, node };
//!         // Which function runs. `None`: a package's, or the code does not show it.
//!         let function = program.callee(at);
//!         // What is called: `Value::Outside("os.getenv")` for `os.getenv(..)`, for
//!         // `from os import getenv` and for `import os as o; o.getenv(..)` alike.
//!         let called = program.child(at, "function").map(|f| program.value(f));
//!     }
//! }
//! ```
//!
//! - [`PythonProgram::value`] follows names, imports, attributes of modules and classes, `self.x`
//!   and `Class().x`. [`PythonProgram::text`] gives the text of a constant.
//! - [`PythonProgram::callee`], [`PythonProgram::callers`], [`PythonProgram::given`] and
//!   [`PythonProgram::returns`] lead from calls to functions and back. A decorated function is
//!   the function itself; [`PythonProgram::decorators`] says what stands above it.
//! - [`PythonProgram::changes`] says where a list or a dict is changed after it is written, and
//!   [`PythonProgram::bound`] what gives a name its value when more than one place does.
//! - `unread` names the files that are missing or damaged. What stands there is not known.
//!
//! # When in doubt
//!
//! [`Value::Unknown`] is "the code does not show it", never "there is none". It is the answer for
//! a name that is given a value twice, a loop variable, a module that is loaded by its name, and
//! a method that a class of a package may bring. Not seen at all: an attribute that another file
//! overwrites (`module.name = other`), and a method that a subclass replaces.

use std::cell::OnceCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use crate::client_server::limits::MAX_NODES;
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::{in_parallel, At, FileId, Unread, DAMAGED, TOO_DEEP, TOO_MUCH};
use crate::client_server::Place;

/// Names, attributes and classes followed for one question.
const MAX_STEPS: usize = 400;

/// Methods that change the list, the dict or the set they are called on.
const CHANGING: &[&str] = &[
    "append",
    "extend",
    "insert",
    "update",
    "setdefault",
    "add",
    "pop",
    "popitem",
    "remove",
    "discard",
    "clear",
];

/// What an expression stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Value {
    /// The expression, function or class that defines it.
    Code(At),
    /// What the caller gives: parameter `index` of `function`, see [`PythonProgram::parameters`].
    Param { function: At, index: usize },
    /// A file of the repository.
    Module(FileId),
    /// Something of a package or of Python itself, by its full name: `os.environ`,
    /// `openai.OpenAI`, `builtins.len`.
    Outside(String),
    /// The code does not show it.
    Unknown,
}

/// One place that gives a name its value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Bound<'s> {
    /// `name = value`.
    Value(NodeId),
    /// A function or a class.
    Definition(NodeId),
    Param {
        function: NodeId,
        index: usize,
    },
    /// `import module`, or `from module import name`. A module may start with dots.
    Import {
        module: String,
        name: Option<&'s str>,
    },
    /// Anything else, at this node: a loop, `with`, a pattern, `del`.
    Other(NodeId),
}

/// How a parameter or an argument is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Star {
    None,
    /// `*args`
    One,
    /// `**args`
    Two,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Parameter<'s> {
    pub(crate) name: &'s str,
    /// Where the name stands.
    pub(crate) node: NodeId,
    pub(crate) default: Option<NodeId>,
    pub(crate) annotation: Option<NodeId>,
    pub(crate) star: Star,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Argument<'s> {
    /// The name in `name=value`.
    pub(crate) name: Option<&'s str>,
    pub(crate) value: NodeId,
    pub(crate) star: Star,
}

/// A name in the scope that holds it: the file's root, a function, a class or a comprehension.
pub(crate) type Name<'s> = (NodeId, &'s str);

/// One file, with who gives each name its value.
struct File<'s> {
    tree: Syntax<'s>,
    bound: HashMap<Name<'s>, Vec<Bound<'s>>>,
    /// `self.name = value` in the methods of a class.
    attributes: HashMap<Name<'s>, Vec<NodeId>>,
    /// The modules of `from module import *`.
    stars: Vec<String>,
}

pub(crate) struct PythonProgram<'s> {
    paths: Vec<&'s str>,
    files: Vec<Option<File<'s>>>,
    layout: Layout<'s>,
    callers: OnceCell<HashMap<At, Vec<At>>>,
    changes: OnceCell<HashMap<At, Vec<At>>>,
}

impl<'s> PythonProgram<'s> {
    /// Parse every Python file `wanted` names, in parallel. A file that cannot be read, or not in
    /// full, is in the second part.
    pub(crate) fn read(
        files: &'s [(String, String)],
        wanted: impl Fn(&str) -> bool + Sync,
    ) -> (Self, Unread) {
        let chosen: Vec<&'s (String, String)> = files
            .iter()
            .filter(|(path, _)| path.ends_with(".py") && wanted(path))
            .collect();
        let read = in_parallel(&chosen, |(_, source)| File::read(source));
        let mut unread = Unread::new();
        let mut nodes = 0;
        let mut kept = Vec::with_capacity(chosen.len());
        for ((path, _), file) in chosen.iter().zip(read) {
            nodes += file.as_ref().map_or(0, |f| f.tree.len() as u64);
            let fault = match &file {
                None => Some(TOO_DEEP),
                Some(_) if nodes > MAX_NODES => Some(TOO_MUCH),
                Some(f) if f.tree.damaged() => Some(DAMAGED),
                Some(_) => None,
            };
            unread.extend(fault.map(|reason| (path.clone(), reason)));
            kept.push(file.filter(|_| nodes <= MAX_NODES));
        }
        let paths: Vec<&'s str> = chosen.iter().map(|(path, _)| path.as_str()).collect();
        let program = PythonProgram {
            layout: Layout::new(&paths, &kept),
            paths,
            files: kept,
            callers: OnceCell::new(),
            changes: OnceCell::new(),
        };
        (program, unread)
    }

    /// Every file that was read.
    pub(crate) fn files(&self) -> impl Iterator<Item = (FileId, &Syntax<'s>)> {
        self.files.iter().enumerate().filter_map(|(i, f)| {
            let id = FileId(u32::try_from(i).unwrap_or(u32::MAX));
            f.as_ref().map(|f| (id, &f.tree))
        })
    }

    pub(crate) fn path(&self, file: FileId) -> &'s str {
        self.paths[file.0 as usize]
    }

    fn file(&self, file: FileId) -> Option<&File<'s>> {
        self.files[file.0 as usize].as_ref()
    }

    pub(crate) fn tree(&self, file: FileId) -> Option<&Syntax<'s>> {
        self.file(file).map(|f| &f.tree)
    }

    pub(crate) fn kind(&self, at: At) -> &'static str {
        self.tree(at.file).map_or("", |t| t.kind(at.node))
    }

    /// The source of `at`. [`Self::text`] gives what a constant says.
    pub(crate) fn source(&self, at: At) -> &'s str {
        self.tree(at.file).map_or("", |t| t.text(at.node))
    }

    pub(crate) fn child(&self, at: At, field: &str) -> Option<At> {
        let node = self.tree(at.file)?.child(at.node, field)?;
        Some(At { node, ..at })
    }

    pub(crate) fn place(&self, at: At) -> Place {
        let lines = self
            .tree(at.file)
            .map(|t| (t.line(at.node), t.end_line(at.node)));
        let (line, end_line) = lines.unwrap_or((0, 0));
        Place {
            file: self.path(at.file).to_string(),
            line,
            end_line,
        }
    }

    // ── what something stands for ──────────────────────────────────────────────────────────

    /// What the expression at `at` stands for.
    pub(crate) fn value(&self, at: At) -> Value {
        self.follow(at, &mut { MAX_STEPS })
    }

    /// The text `at` stands for: a string, strings put together, a member of an `Enum` and its
    /// `.value`. `None` when a part is made while the program runs, or holds an escape.
    pub(crate) fn text(&self, at: At) -> Option<String> {
        self.constant(at, &mut { MAX_STEPS })
    }

    /// What `key` is of the value at `at`: a member of a module, of a class or of an object of a
    /// class of the repository.
    pub(crate) fn attribute(&self, at: At, key: &str) -> Value {
        let left = &mut { MAX_STEPS };
        let found = self.follow(at, left);
        self.member(found, at.file, key, left)
    }

    /// Every name a file imports: where, its full name (`openai.types.chat`), and the file of the
    /// repository it comes from.
    pub(crate) fn imports(&self, id: FileId) -> Vec<(At, String, Option<FileId>)> {
        let Some(file) = self.file(id) else {
            return Vec::new();
        };
        let tree = &file.tree;
        let mut found = Vec::new();
        for node in tree.subtree(tree.root()) {
            let from = match tree.kind(node) {
                "import_statement" => None,
                "import_from_statement" => match tree.child(node, "module_name") {
                    Some(from) => Some(from),
                    None => continue,
                },
                _ => continue,
            };
            let module: String = from
                .map_or("", |n| tree.text(n))
                .split_whitespace()
                .collect();
            for name in tree.children(node).filter(|n| Some(*n) != from) {
                let name = aliased(tree, name).0;
                let full = match from {
                    None => name.to_string(),
                    Some(_) if tree.text(node).trim_end().ends_with('*') => module.clone(),
                    Some(_) if module.ends_with('.') => format!("{module}{name}"),
                    Some(_) => format!("{module}.{name}"),
                };
                let path = self.path(id);
                let of_name = self.layout.file(path, &full);
                let file = of_name.or_else(|| from.and_then(|_| self.layout.file(path, &module)));
                found.push((At { file: id, node }, full, file));
            }
        }
        found
    }

    fn constant(&self, at: At, left: &mut usize) -> Option<String> {
        let Value::Code(at) = self.follow(at, left) else {
            return None;
        };
        let tree = self.tree(at.file)?;
        let mut join = |nodes: &mut dyn Iterator<Item = NodeId>| {
            nodes
                .map(|node| self.constant(At { node, ..at }, left))
                .collect::<Option<String>>()
        };
        match tree.kind(at.node) {
            "string" => {
                let mut said = String::new();
                for part in tree.children(at.node) {
                    match tree.kind(part) {
                        "string_start" if tree.text(part).contains(['b', 'B']) => return None,
                        "string_content" if tree.children(part).next().is_some() => return None,
                        "string_content" => said.push_str(tree.text(part)),
                        "interpolation" => return None,
                        _ => {}
                    }
                }
                Some(said)
            }
            "concatenated_string" => join(&mut tree.children(at.node)),
            "binary_operator" => {
                let operator = tree.child(at.node, "operator")?;
                let sides = [tree.child(at.node, "left")?, tree.child(at.node, "right")?];
                (tree.text(operator) == "+").then(|| join(&mut sides.into_iter()))?
            }
            _ => None,
        }
    }

    fn follow(&self, at: At, left: &mut usize) -> Value {
        let (Some(file), Some(fewer)) = (self.file(at.file), left.checked_sub(1)) else {
            return Value::Unknown;
        };
        *left = fewer;
        let tree = &file.tree;
        let here = |node| At { node, ..at };
        let inner = match tree.kind(at.node) {
            "parenthesized_expression" | "await" | "type" => tree.children(at.node).next(),
            "named_expression" => tree.child(at.node, "value"),
            "decorated_definition" => tree.child(at.node, "definition"),
            "identifier" => return self.name(file, at, left),
            // `case Tool.GET_ORDER:`.
            "dotted_name" => {
                let mut parts = tree.children(at.node);
                let Some(first) = parts.next() else {
                    return Value::Unknown;
                };
                let first = self.name(file, here(first), left);
                return parts.fold(first, |found, key| {
                    self.member(found, at.file, tree.text(key), left)
                });
            }
            "attribute" => {
                let object = tree.child(at.node, "object");
                let key = tree.child(at.node, "attribute").map(|k| tree.text(k));
                return match (object, key) {
                    (Some(object), Some(key)) => {
                        let object = self.follow(here(object), left);
                        self.member(object, at.file, key, left)
                    }
                    _ => Value::Unknown,
                };
            }
            _ => return Value::Code(at),
        };
        inner.map_or(Value::Unknown, |node| self.follow(here(node), left))
    }

    fn name(&self, file: &File<'s>, at: At, left: &mut usize) -> Value {
        let name = file.tree.text(at.node);
        match file.holder(at.node, name) {
            Some(holder) => self.one(file, at.file, &file.bound[&(holder, name)], left),
            None => match self.starred(file, at.file, name, left) {
                Some(found) => found,
                None => Value::Outside(format!("builtins.{name}")),
            },
        }
    }

    /// The value when one place gives it.
    fn one(&self, file: &File<'s>, id: FileId, bound: &[Bound<'s>], left: &mut usize) -> Value {
        let here = |node| At { file: id, node };
        match bound {
            [Bound::Value(node)] => self.follow(here(*node), left),
            [Bound::Definition(node)] => Value::Code(here(*node)),
            [Bound::Param { function, index }] => Value::Param {
                function: here(*function),
                index: *index,
            },
            [Bound::Import { module, name }] => self.imported(file, id, module, *name, left),
            _ => Value::Unknown,
        }
    }

    /// A name that `from module import *` may bring. `None` when no such line stands in the file.
    fn starred(&self, file: &File<'s>, id: FileId, name: &str, left: &mut usize) -> Option<Value> {
        let mut found = None;
        for module in &file.stars {
            found = Some(Value::Unknown);
            if let Some(from) = self.layout.file(self.path(id), module) {
                match self.global(from, name, left) {
                    Value::Unknown => {}
                    known => return Some(known),
                }
            }
        }
        found
    }

    fn imported(
        &self,
        file: &File<'s>,
        id: FileId,
        module: &str,
        name: Option<&str>,
        left: &mut usize,
    ) -> Value {
        let from = self.layout.file(self.path(id), module);
        let Some(name) = name else {
            return match from {
                Some(module) => Value::Module(module),
                None => self.outside(id, module.to_string()),
            };
        };
        // `from . import name` in the package's own file means the file `name`.
        if let Some(from) = from.filter(|from| *from != id) {
            return self.global(from, name, left);
        }
        let dot = if module.ends_with('.') { "" } else { "." };
        let full = format!("{module}{dot}{name}");
        match self.layout.file(self.path(id), &full) {
            Some(module) => Value::Module(module),
            None if from.is_some() => {
                let own = file.bound.get(&(file.tree.root(), name));
                let own = own.filter(|b| !matches!(b.as_slice(), [Bound::Import { .. }]));
                own.map_or(Value::Unknown, |bound| self.one(file, id, bound, left))
            }
            None => self.outside(id, full),
        }
    }

    /// A dotted name that no file of the repository gives.
    fn outside(&self, from: FileId, name: String) -> Value {
        let first = name.split('.').next().unwrap_or_default();
        if first.is_empty() || (first != name && self.layout.file(self.path(from), first).is_some())
        {
            return Value::Unknown;
        }
        Value::Outside(name)
    }

    /// The name `name` of a file.
    fn global(&self, id: FileId, name: &str, left: &mut usize) -> Value {
        let (Some(file), Some(fewer)) = (self.file(id), left.checked_sub(1)) else {
            return Value::Unknown;
        };
        *left = fewer;
        if let Some(bound) = file.bound.get(&(file.tree.root(), name)) {
            return self.one(file, id, bound, left);
        }
        if let Some(module) = self.layout.inside(self.path(id), name) {
            return Value::Module(module);
        }
        self.starred(file, id, name, left).unwrap_or(Value::Unknown)
    }

    /// `found.key`, written in the file `from`.
    fn member(&self, found: Value, from: FileId, key: &str, left: &mut usize) -> Value {
        match &found {
            Value::Module(module) => self.global(*module, key, left),
            Value::Outside(name) => {
                let full = format!("{name}.{key}");
                match self.layout.file(self.path(from), &full) {
                    Some(module) => Value::Module(module),
                    None => Value::Outside(full),
                }
            }
            // `Tool.GET_ORDER.value` of an `Enum`: no text has a `value` of its own.
            Value::Code(at) if key == "value" && self.kind(*at) == "string" => found,
            Value::Code(at) if self.kind(*at) == "class_definition" => {
                self.of_class(*at, key, left)
            }
            _ => match self.class_behind(&found, left) {
                Some(class) => self.of_class(class, key, left),
                None => Value::Unknown,
            },
        }
    }

    /// The class of an object: `Class()`, `self`, or a parameter written `name: Class`.
    fn class_behind(&self, value: &Value, left: &mut usize) -> Option<At> {
        let class = |found| match found {
            Value::Code(at) if self.kind(at) == "class_definition" => Some(at),
            _ => None,
        };
        match value {
            Value::Code(at) if self.kind(*at) == "call" => {
                class(self.follow(self.child(*at, "function")?, left))
            }
            Value::Param { function, index } => {
                if *index == 0 && !self.is_static(*function) {
                    if let Some(class) = self.class_of_method(*function) {
                        return Some(class);
                    }
                }
                let node = self.parameters(*function).get(*index)?.annotation?;
                class(self.follow(At { node, ..*function }, left))
            }
            _ => None,
        }
    }

    /// What `key` is in a class, in what its methods write to `self`, or in the classes it is
    /// made from.
    fn of_class(&self, class: At, key: &str, left: &mut usize) -> Value {
        let mut open = VecDeque::from([class]);
        let mut seen = HashSet::from([class]);
        while let Some(class) = open.pop_front() {
            let Some(file) = self.file(class.file) else {
                return Value::Unknown;
            };
            if let Some(bound) = file.bound.get(&(class.node, key)) {
                let found = self.one(file, class.file, bound, left);
                return self.read_property(found, left);
            }
            match file.attributes.get(&(class.node, key)).map(Vec::as_slice) {
                Some([one]) => {
                    let at = At {
                        file: class.file,
                        node: *one,
                    };
                    return self.follow(at, left);
                }
                Some(_) => return Value::Unknown,
                None => {}
            }
            let Some(bases) = self.child(class, "superclasses") else {
                continue;
            };
            for node in file.tree.children(bases.node) {
                if file.tree.is(node, "keyword_argument") {
                    continue;
                }
                match self.follow(At { node, ..class }, left) {
                    Value::Code(base) if self.kind(base) == "class_definition" => {
                        if seen.insert(base) {
                            open.push_back(base);
                        }
                    }
                    // It may bring anything, before the classes after it.
                    _ => return Value::Unknown,
                }
            }
        }
        Value::Unknown
    }

    /// What a `@property` gives, when it gives one thing.
    fn read_property(&self, found: Value, left: &mut usize) -> Value {
        let Value::Code(at) = found else {
            return found;
        };
        let is_property = self.decorators(at).iter().any(|d| {
            let last = self.source(*d).rsplit('.').next().unwrap_or_default();
            matches!(last, "property" | "cached_property")
        });
        match self.returns(at).as_slice() {
            _ if !is_property => found,
            [one] => self.follow(*one, left),
            _ => Value::Unknown,
        }
    }

    // ── names ──────────────────────────────────────────────────────────────────────────────

    /// The name an identifier uses, in the scope that holds it. `None` for a name of Python
    /// itself, and for one that `import *` brings.
    pub(crate) fn name_at(&self, at: At) -> Option<Name<'s>> {
        let file = self.file(at.file)?;
        let name = file.tree.text(at.node);
        // The `key` of `args.key` and of `f(key=..)` is no name.
        file.is_name(at.node).then_some(())?;
        Some((file.holder(at.node, name)?, name))
    }

    /// Every place that gives a name its value, in the order of the file.
    pub(crate) fn bound(&self, file: FileId, name: Name<'s>) -> &[Bound<'s>] {
        self.file(file)
            .and_then(|f| f.bound.get(&name))
            .map_or(&[], Vec::as_slice)
    }

    /// Every place inside `scope` that writes `name` as a name of its own, the ones that give it
    /// a value included.
    pub(crate) fn places<'a>(
        &'a self,
        file: FileId,
        name: Name<'s>,
    ) -> impl Iterator<Item = NodeId> + 'a {
        self.file(file).into_iter().flat_map(move |f| {
            let nodes = f.tree.subtree(name.0);
            nodes.filter(move |n| {
                f.tree.is(*n, "identifier")
                    && f.tree.text(*n) == name.1
                    && f.is_name(*n)
                    && f.holder(*n, name.1) == Some(name.0)
            })
        })
    }

    // ── functions and calls ────────────────────────────────────────────────────────────────

    /// The innermost function around `node`.
    pub(crate) fn function_of(&self, at: At) -> Option<At> {
        let tree = self.tree(at.file)?;
        let mut scope = tree.scope(at.node);
        while scope != tree.root() {
            if is_function(tree.kind(scope)) {
                return Some(At { node: scope, ..at });
            }
            scope = tree.scope(scope);
        }
        None
    }

    /// The class whose method `function` is.
    pub(crate) fn class_of_method(&self, function: At) -> Option<At> {
        let tree = self.tree(function.file)?;
        let node = tree.scope(function.node);
        (tree.is(function.node, "function_definition") && tree.is(node, "class_definition"))
            .then_some(At { node, ..function })
    }

    fn is_static(&self, function: At) -> bool {
        let decorators = self.decorators(function);
        decorators.iter().any(|d| self.source(*d) == "staticmethod")
    }

    /// The expressions after the `@` above a function or a class.
    pub(crate) fn decorators(&self, definition: At) -> Vec<At> {
        let Some(tree) = self.tree(definition.file) else {
            return Vec::new();
        };
        let around = tree.parent(definition.node);
        if !tree.is(around, "decorated_definition") {
            return Vec::new();
        }
        tree.children(around)
            .filter(|n| tree.is(*n, "decorator"))
            .filter_map(|n| tree.children(n).next())
            .map(|node| At { node, ..definition })
            .collect()
    }

    /// The parameters of a function, `self` included.
    pub(crate) fn parameters(&self, function: At) -> Vec<Parameter<'s>> {
        self.tree(function.file)
            .map(|tree| parameters(tree, function.node))
            .unwrap_or_default()
    }

    pub(crate) fn arguments(&self, call: At) -> Vec<Argument<'s>> {
        let (Some(tree), Some(list)) = (self.tree(call.file), self.child(call, "arguments")) else {
            return Vec::new();
        };
        let plain = |value| Argument {
            name: None,
            value,
            star: Star::None,
        };
        if !tree.is(list.node, "argument_list") {
            return vec![plain(list.node)];
        }
        tree.children(list.node)
            .filter_map(|node| {
                let inner = |star| {
                    Some(Argument {
                        star,
                        ..plain(tree.children(node).next()?)
                    })
                };
                match tree.kind(node) {
                    "keyword_argument" => Some(Argument {
                        name: tree.child(node, "name").map(|n| tree.text(n)),
                        ..plain(tree.child(node, "value")?)
                    }),
                    "list_splat" => inner(Star::One),
                    "dictionary_splat" => inner(Star::Two),
                    _ => Some(plain(node)),
                }
            })
            .collect()
    }

    /// The function of the repository a call runs. For a class that is its `__init__`.
    pub(crate) fn callee(&self, call: At) -> Option<At> {
        let left = &mut { MAX_STEPS };
        let Value::Code(mut code) = self.follow(self.child(call, "function")?, left) else {
            return None;
        };
        if self.kind(code) == "class_definition" {
            let Value::Code(made_by) = self.of_class(code, "__init__", left) else {
                return None;
            };
            code = made_by;
        }
        is_function(self.kind(code)).then_some(code)
    }

    /// What a call gives each parameter of `function`, by the parameter's index. What `*list` and
    /// `**dict` fill is left out.
    pub(crate) fn given(&self, call: At, function: At) -> Vec<(usize, At)> {
        let parameters = self.parameters(function);
        // A value after these goes into `*list`, or nowhere.
        let takes = parameters.iter().take_while(|p| p.star == Star::None);
        let takes = takes.count();
        let mut next = self.first_given(call, function);
        let mut found = Vec::new();
        let mut is_open = false;
        for argument in self.arguments(call) {
            let index = match (argument.star, argument.name) {
                (Star::None, Some(name)) => parameters
                    .iter()
                    .position(|p| p.name == name && p.star == Star::None),
                (Star::None, None) if !is_open => {
                    next += 1;
                    Some(next - 1).filter(|i| *i < takes)
                }
                (Star::One, _) => {
                    is_open = true;
                    None
                }
                _ => None,
            };
            found.extend(index.map(|index| {
                let node = argument.value;
                (index, At { node, ..call })
            }));
        }
        found
    }

    /// The first parameter of `function` that the arguments of `call` fill: 1 for a method called
    /// on its object.
    pub(crate) fn first_given(&self, call: At, function: At) -> usize {
        usize::from(self.is_bound(call, function))
    }

    /// Whether a call fills the first parameter of `function` itself: `self` or `cls`.
    fn is_bound(&self, call: At, function: At) -> bool {
        if self.class_of_method(function).is_none() || self.is_static(function) {
            return false;
        }
        let on = self
            .child(call, "function")
            .and_then(|f| self.child(f, "object"));
        // `Class.method(object, ..)` gives it by hand, unless it is a class method.
        let by_hand = on.is_some_and(
            |on| matches!(self.value(on), Value::Code(c) if self.kind(c) == "class_definition"),
        );
        let decorators = self.decorators(function);
        !by_hand || decorators.iter().any(|d| self.source(*d) == "classmethod")
    }

    /// Every call that runs `function`.
    pub(crate) fn callers(&self, function: At) -> &[At] {
        let callers = self.callers.get_or_init(|| {
            let mut callers: HashMap<At, Vec<At>> = HashMap::new();
            for call in self.all("call") {
                if let Some(function) = self.callee(call) {
                    callers.entry(function).or_default().push(call);
                }
            }
            callers
        });
        callers.get(&function).map_or(&[], Vec::as_slice)
    }

    /// Every node of `kind` in the program.
    pub(crate) fn all<'a>(&'a self, kind: &'a str) -> impl Iterator<Item = At> + 'a {
        self.files().flat_map(move |(file, tree)| {
            tree.subtree(tree.root())
                .filter(move |n| tree.is(*n, kind))
                .map(move |node| At { file, node })
        })
    }

    /// What a function gives back, one expression for each `return`.
    pub(crate) fn returns(&self, function: At) -> Vec<At> {
        let Some(tree) = self.tree(function.file) else {
            return Vec::new();
        };
        let here = |node| At { node, ..function };
        if tree.is(function.node, "lambda") {
            return self.child(function, "body").into_iter().collect();
        }
        tree.subtree_without(function.node, is_function)
            .filter(|n| tree.is(*n, "return_statement"))
            .filter_map(|n| tree.children(n).next())
            .map(here)
            .collect()
    }

    /// Where the list, dict or set written at `code`, or something it holds, is changed later:
    /// `x.append(..)`, `x[key] = ..`, `x[key][other] = ..`, `module.x += ..`, `del x[key]`. A
    /// change through a parameter is not seen.
    pub(crate) fn changes(&self, code: At) -> &[At] {
        let changes = self.changes.get_or_init(|| {
            let mut changes: BTreeMap<At, Vec<At>> = BTreeMap::new();
            for (file, tree) in self.files() {
                for node in tree.subtree(tree.root()) {
                    let Some(on) = changed(tree, node) else {
                        continue;
                    };
                    if let Value::Code(code) = self.value(At { file, node: on }) {
                        changes.entry(code).or_default().push(At { file, node });
                    }
                }
            }
            changes.into_iter().collect()
        });
        changes.get(&code).map_or(&[], Vec::as_slice)
    }
}

pub(crate) fn is_function(kind: &str) -> bool {
    matches!(kind, "function_definition" | "lambda")
}

fn opens_scope(kind: &str) -> bool {
    is_function(kind) || kind == "class_definition" || is_comprehension(kind)
}

fn is_comprehension(kind: &str) -> bool {
    matches!(
        kind,
        "list_comprehension"
            | "set_comprehension"
            | "dictionary_comprehension"
            | "generator_expression"
    )
}

/// The object `node` changes in place, or the one that holds it.
fn changed(tree: &Syntax<'_>, node: NodeId) -> Option<NodeId> {
    let mut on = changed_part(tree, node)?;
    while tree.is(on, "subscript") {
        on = tree.child(on, "value")?;
    }
    Some(on)
}

fn changed_part(tree: &Syntax<'_>, node: NodeId) -> Option<NodeId> {
    let entry_of = |n| {
        tree.is(n, "subscript")
            .then(|| tree.child(n, "value"))
            .flatten()
    };
    match tree.kind(node) {
        "call" => {
            let method = tree.child(node, "function")?;
            let name = tree.child(method, "attribute")?;
            CHANGING
                .contains(&tree.text(name))
                .then(|| tree.child(method, "object"))?
        }
        "assignment" => entry_of(tree.child(node, "left")?),
        "augmented_assignment" => {
            let on = tree.child(node, "left")?;
            entry_of(on).or(tree.is(on, "attribute").then_some(on))
        }
        "delete_statement" => tree.children(node).find_map(entry_of),
        _ => None,
    }
}

fn parameters<'s>(tree: &Syntax<'s>, function: NodeId) -> Vec<Parameter<'s>> {
    let Some(list) = tree.child(function, "parameters") else {
        return Vec::new();
    };
    tree.children(list)
        .filter_map(|node| {
            let written = tree.child(node, "name").or_else(|| match tree.kind(node) {
                "identifier" | "list_splat_pattern" | "dictionary_splat_pattern" => Some(node),
                "typed_parameter" => tree.children(node).next(),
                _ => None,
            })?;
            let star = match tree.kind(written) {
                "list_splat_pattern" => Star::One,
                "dictionary_splat_pattern" => Star::Two,
                _ => Star::None,
            };
            let name = match star {
                Star::None => written,
                _ => tree.children(written).next()?,
            };
            Some(Parameter {
                name: tree.text(name),
                node: name,
                default: tree.child(node, "value"),
                annotation: tree.child(node, "type"),
                star,
            })
        })
        .collect()
}

impl<'s> File<'s> {
    fn read(source: &'s str) -> Option<Self> {
        let parsed = super::python::parse(source)?;
        let mut file = File {
            tree: Syntax::new(&parsed, source, opens_scope),
            bound: HashMap::new(),
            attributes: HashMap::new(),
            stars: Vec::new(),
        };
        // `global name` moves every assignment in its function to the file.
        let mut moved: HashMap<Name<'s>, NodeId> = HashMap::new();
        let nodes: Vec<NodeId> = file.tree.subtree(file.tree.root()).collect();
        for node in &nodes {
            let scope = file.tree.scope(*node);
            let to = match file.tree.kind(*node) {
                "global_statement" => file.tree.root(),
                "nonlocal_statement" => file.tree.scope(scope),
                _ => continue,
            };
            for name in file.tree.children(*node) {
                moved.insert((scope, file.tree.text(name)), to);
            }
        }
        for node in nodes {
            file.bind(node, &moved);
        }
        Some(file)
    }

    fn bind(&mut self, node: NodeId, moved: &HashMap<Name<'s>, NodeId>) {
        let this = &*self;
        let tree = &this.tree;
        let mut found: Vec<(NodeId, &'s str, Bound<'s>)> = Vec::new();
        let mut stars = Vec::new();
        let scope = tree.scope(node);
        let others = |target: NodeId| {
            let names = tree
                .subtree(target)
                .filter(move |n| this.is_target(*n, target));
            names.map(move |n| (scope, tree.text(n), Bound::Other(n)))
        };
        match tree.kind(node) {
            kind @ ("function_definition" | "class_definition" | "lambda") => {
                if let Some(name) = tree.child(node, "name") {
                    // The name stands in the scope around the definition.
                    found.push((scope, tree.text(name), Bound::Definition(node)));
                }
                if is_function(kind) {
                    for (index, parameter) in parameters(tree, node).into_iter().enumerate() {
                        let function = node;
                        found.push((node, parameter.name, Bound::Param { function, index }));
                    }
                }
            }
            "assignment" | "named_expression" => {
                let left = tree
                    .child(node, "left")
                    .or_else(|| tree.child(node, "name"));
                let mut right = tree
                    .child(node, "right")
                    .or_else(|| tree.child(node, "value"));
                // `a = b = value`.
                while let Some(next) = right.filter(|r| tree.is(*r, "assignment")) {
                    right = tree.child(next, "right");
                }
                // `name: Type` gives no value.
                let (Some(left), Some(right)) = (left, right) else {
                    return;
                };
                match tree.kind(left) {
                    "identifier" => found.push((scope, tree.text(left), Bound::Value(right))),
                    "attribute" => {
                        if let Some(name) = this.of_self(left) {
                            self.attributes.entry(name).or_default().push(right);
                        }
                        return;
                    }
                    _ => found.extend(others(left)),
                }
            }
            "augmented_assignment" | "for_statement" | "for_in_clause" => {
                found.extend(tree.child(node, "left").into_iter().flat_map(others));
            }
            "delete_statement" => {
                let names = tree.children(node).filter(|n| tree.is(*n, "identifier"));
                found.extend(names.flat_map(others));
            }
            "as_pattern_target" => found.extend(others(node)),
            "except_clause" | "except_group_clause" => {
                found.extend(tree.child(node, "alias").into_iter().flat_map(others));
            }
            "splat_pattern" => found.extend(others(node)),
            // `case 1 as name:`. Elsewhere the name stands in an `as_pattern_target`.
            "as_pattern" if tree.child_of_kind(node, "case_pattern").is_some() => {
                let name = tree.child_of_kind(node, "identifier");
                found.extend(name.into_iter().flat_map(others));
            }
            // `case name:` and `case Class(key=name):` take what stands there.
            "case_pattern" | "keyword_pattern" => {
                let name = tree.child_of_kind(node, "dotted_name");
                let mut parts = name.into_iter().flat_map(|n| tree.children(n));
                if let (Some(only), None) = (parts.next(), parts.next()) {
                    found.push((scope, tree.text(only), Bound::Other(only)));
                }
            }
            "import_statement" => {
                for name in tree.children(node) {
                    let (module, alias) = aliased(tree, name);
                    let first = module.split('.').next().unwrap_or(module);
                    let (to, module) = match alias {
                        Some(alias) => (alias, module),
                        None => (first, first),
                    };
                    let module = module.to_string();
                    found.push((scope, to, Bound::Import { module, name: None }));
                }
            }
            "import_from_statement" => {
                let Some(from) = tree.child(node, "module_name") else {
                    return;
                };
                let module: String = tree.text(from).split_whitespace().collect();
                for name in tree.children(node).filter(|n| *n != from) {
                    if tree.is(name, "wildcard_import") {
                        stars.push(module.clone());
                        continue;
                    }
                    let (name, alias) = aliased(tree, name);
                    let bound = Bound::Import {
                        module: module.clone(),
                        name: Some(name),
                    };
                    found.push((scope, alias.unwrap_or(name), bound));
                }
            }
            _ => {}
        }
        self.stars.extend(stars);
        for (scope, name, bound) in found {
            let scope = moved.get(&(scope, name)).copied().unwrap_or(scope);
            let all = self.bound.entry((scope, name)).or_default();
            // `import a.b` and `import a.c` both give `a`.
            if !(matches!(bound, Bound::Import { .. }) && all.contains(&bound)) {
                all.push(bound);
            }
        }
    }

    /// Whether an identifier inside the target of an assignment is given a value there. In
    /// `a.b, c[d] = ..` none of `a`, `b`, `c` and `d` is.
    fn is_target(&self, node: NodeId, target: NodeId) -> bool {
        if !self.tree.is(node, "identifier") {
            return false;
        }
        let mut node = node;
        while node != target {
            node = self.tree.parent(node);
            if matches!(self.tree.kind(node), "attribute" | "subscript") {
                return false;
            }
        }
        true
    }

    /// The class and the name in `self.name`, written in one of its methods.
    fn of_self(&self, attribute: NodeId) -> Option<Name<'s>> {
        let tree = &self.tree;
        let object = tree.child(attribute, "object")?;
        let name = tree.child(attribute, "attribute")?;
        let function = tree.scope(attribute);
        let class = tree.scope(function);
        let first = parameters(tree, function).first().map(|p| p.name);
        (tree.is(class, "class_definition")
            && tree.is(object, "identifier")
            && first == Some(tree.text(object)))
        .then(|| (class, tree.text(name)))
    }

    /// Whether an identifier is a name, and not the `key` of `object.key` or `f(key=..)`.
    fn is_name(&self, node: NodeId) -> bool {
        let around = self.tree.kind(self.tree.parent(node));
        match self.tree.field(node) {
            "attribute" => around != "attribute",
            "name" => around != "keyword_argument",
            _ => true,
        }
    }

    /// The scope whose `name` an identifier at `node` means.
    fn holder(&self, node: NodeId, name: &'s str) -> Option<NodeId> {
        let tree = &self.tree;
        let mut scope = tree.scope(node);
        if self.stands_before(node, scope) && !self.is_own_parameter(node, scope) {
            scope = tree.scope(scope);
        }
        let mut is_first = true;
        loop {
            // The names of a class are not seen from inside its methods.
            let is_seen = is_first || !tree.is(scope, "class_definition");
            if is_seen && self.bound.contains_key(&(scope, name)) {
                return Some(scope);
            }
            if scope == tree.root() {
                return None;
            }
            is_first = is_first && self.is_walked_over_first(node, scope);
            scope = tree.scope(scope);
        }
    }

    /// Whether `node` stands in what is worked out before `scope` is entered: the name of a
    /// function or class, a default, a type, a class it is made from.
    fn stands_before(&self, node: NodeId, scope: NodeId) -> bool {
        let tree = &self.tree;
        if tree.is(scope, "module") || is_comprehension(tree.kind(scope)) {
            return false;
        }
        let mut node = node;
        while tree.parent(node) != scope && node != tree.root() {
            node = tree.parent(node);
        }
        tree.field(node) != "body"
    }

    /// Whether `node` stands in what the first loop of a comprehension walks over. Python reads
    /// that part outside the comprehension, so there alone the names of a class are seen.
    fn is_walked_over_first(&self, node: NodeId, scope: NodeId) -> bool {
        let tree = &self.tree;
        let walked = Some(scope)
            .filter(|s| is_comprehension(tree.kind(*s)))
            .and_then(|s| tree.child_of_kind(s, "for_in_clause"))
            .and_then(|first| tree.child(first, "right"));
        let mut at = node;
        while at != scope && at != tree.root() {
            if Some(at) == walked {
                return true;
            }
            at = tree.parent(at);
        }
        false
    }

    fn is_own_parameter(&self, node: NodeId, scope: NodeId) -> bool {
        parameters(&self.tree, scope).iter().any(|p| p.node == node)
    }
}

/// `name` or `name as alias` of an import.
fn aliased<'s>(tree: &Syntax<'s>, node: NodeId) -> (&'s str, Option<&'s str>) {
    let alias = tree.child(node, "alias").map(|a| tree.text(a));
    let name = tree.child(node, "name").filter(|_| alias.is_some());
    (tree.text(name.unwrap_or(node)), alias)
}

/// Which file a dotted name means, from where it is written.
struct Layout<'s> {
    /// Each file by its path without `.py`, and a package by its folder.
    files: HashMap<&'s str, FileId>,
    /// The names a file has as the last part of its path, with the files.
    by_last: HashMap<&'s str, Vec<&'s str>>,
    /// Folders that are packages: with an `__init__.py`, or whose files import each other with a
    /// dot. No import starts inside one.
    packages: HashSet<&'s str>,
}

impl<'s> Layout<'s> {
    fn new(paths: &[&'s str], files: &[Option<File<'s>>]) -> Self {
        let mut layout = Layout {
            files: HashMap::new(),
            by_last: HashMap::new(),
            packages: HashSet::new(),
        };
        for (i, (path, file)) in paths.iter().zip(files).enumerate() {
            let id = FileId(u32::try_from(i).unwrap_or(u32::MAX));
            let base = path.strip_suffix(".py").unwrap_or(path);
            let folder = folder(path);
            let is_package = base == "__init__" || base.ends_with("/__init__");
            let has_dots = file.as_ref().is_some_and(|f| {
                let imports = f.bound.values().flatten();
                let mut modules = imports.filter_map(|b| match b {
                    Bound::Import { module, .. } => Some(module),
                    _ => None,
                });
                modules.any(|m| m.starts_with('.')) || f.stars.iter().any(|m| m.starts_with('.'))
            });
            if is_package || has_dots {
                layout.packages.insert(folder);
            }
            let base = if is_package { folder } else { base };
            layout.files.insert(base, id);
            let last = base.rsplit('/').next().unwrap_or(base);
            layout.by_last.entry(last).or_default().push(base);
        }
        layout
    }

    /// The file `module` means in the file at `from`. An import that starts at a folder above
    /// `from` is found there; otherwise the one file whose path ends in it, when it has at least
    /// two parts.
    fn file(&self, from: &str, module: &str) -> Option<FileId> {
        let name = module.trim_start_matches('.');
        let dots = module.len() - name.len();
        let inside = name.replace('.', "/");
        if dots > 0 {
            let mut base = folder(from);
            for _ in 1..dots {
                if base.is_empty() {
                    return None;
                }
                base = folder(base);
            }
            return self.files.get(join(base, &inside).as_str()).copied();
        }
        let own = from.strip_suffix(".py").unwrap_or(from);
        let mut base = folder(from);
        loop {
            if !self.packages.contains(base) {
                let path = join(base, &inside);
                if let Some(found) = self.files.get(path.as_str()).filter(|_| path != own) {
                    return Some(*found);
                }
            }
            if base.is_empty() {
                break;
            }
            base = folder(base);
        }
        let last = inside.rsplit_once('/')?.1;
        let ends = |path: &&&str| {
            path.strip_suffix(inside.as_str())
                .and_then(|root| root.strip_suffix('/'))
                .is_some_and(|root| !self.packages.contains(root))
        };
        let mut found = self.by_last.get(last)?.iter().filter(ends);
        match (found.next(), found.next()) {
            (Some(only), None) => self.files.get(only).copied(),
            _ => None,
        }
    }

    /// The file `name` of the package whose `__init__.py` is at `path`.
    fn inside(&self, path: &str, name: &str) -> Option<FileId> {
        let is_package = path == "__init__.py" || path.ends_with("/__init__.py");
        let path = join(folder(path), name);
        self.files
            .get(path.as_str())
            .copied()
            .filter(|_| is_package)
    }
}

fn folder(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

fn join(folder: &str, name: &str) -> String {
    match (folder, name) {
        ("", name) => name.to_string(),
        (folder, "") => folder.to_string(),
        (folder, name) => format!("{folder}/{name}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(p, c)| ((*p).to_string(), (*c).to_string()))
            .collect()
    }

    /// The first argument of `show(..)`.
    fn shown(program: &PythonProgram<'_>) -> At {
        let call = program
            .all("call")
            .find(|c| program.child(*c, "function").map(|f| program.source(f)) == Some("show"))
            .unwrap();
        At {
            node: program.arguments(call)[0].value,
            ..call
        }
    }

    /// What `show(x)` in the first file shows, in short: `shop/a.py:3 def f` (the first line of
    /// code), `outside os.getenv`, `param f.0`, `file shop/a.py` or `?`.
    fn value_in(pairs: &[(&str, &str)]) -> String {
        let files = files(pairs);
        let (program, unread) = PythonProgram::read(&files, |_| true);
        assert_eq!(unread, Unread::new());
        let name = |at: At| {
            program
                .child(at, "name")
                .map_or("lambda", |n| program.source(n))
        };
        match program.value(shown(&program)) {
            Value::Code(at) => {
                let place = program.place(at);
                let first = program.source(at).lines().next().unwrap_or_default();
                format!("{}:{} {first}", place.file, place.line)
            }
            Value::Param { function, index } => format!("param {}.{index}", name(function)),
            Value::Module(file) => format!("file {}", program.path(file)),
            Value::Outside(full) => format!("outside {full}"),
            Value::Unknown => "?".to_string(),
        }
    }

    fn value_of(source: &str) -> String {
        value_in(&[("a.py", source)])
    }

    fn text_of(source: &str) -> Option<String> {
        let files = files(&[("a.py", source)]);
        let (program, _) = PythonProgram::read(&files, |_| true);
        program.text(shown(&program))
    }

    #[test]
    fn a_name_leads_to_what_gives_it_its_value() {
        assert_eq!(value_of("X = [1]\nY = X\nshow(Y)"), "a.py:1 [1]");
        assert_eq!(value_of("def f(): pass\nshow(f)"), "a.py:1 def f(): pass");
        assert_eq!(
            value_of("@app.task\ndef f(): pass\nshow(f)"),
            "a.py:2 def f(): pass"
        );
        assert_eq!(value_of("def f(a, *, b=1): show(b)"), "param f.1");
        assert_eq!(value_of("a = b = {}\nshow(a)"), "a.py:1 {}");
        assert_eq!(value_of("show(y := 3)"), "a.py:1 3");
    }

    #[test]
    fn a_name_with_more_than_one_value_is_not_shown() {
        for source in [
            "x = 1\nx = 2\nshow(x)",
            "x = 1\nx += 2\nshow(x)",
            "x = 1\ndel x\nshow(x)",
            "for x in y: show(x)",
            "x, y = z\nshow(x)",
            "with a as x: show(x)",
            "try: pass\nexcept E as x: show(x)",
            "x = 1\ndef f():\n    global x\n    x = 2\nshow(x)",
            "[show(x) for x in y]",
            "match y:\n    case x: show(x)",
            "match y:\n    case {'a': x}: show(x)",
            "match y:\n    case Block(input=x): show(x)",
            "match y:\n    case [1, *x]: show(x)",
            "match y:\n    case 1 as x: show(x)",
            "x = x\nshow(x)",
        ] {
            assert_eq!(value_of(source), "?", "{source}");
        }
    }

    #[test]
    fn a_name_belongs_to_the_scope_that_holds_it() {
        // The function has its own `x`, the class one that its methods do not see.
        let source = "x = 1\ndef f():\n    x = 2\n    show(x)";
        assert_eq!(value_of(source), "a.py:3 2");
        let source = "x = 1\nclass A:\n    x = 2\n    def f(self):\n        show(x)";
        assert_eq!(value_of(source), "a.py:1 1");
        let source = "class A:\n    x = 2\n    show(x)";
        assert_eq!(value_of(source), "a.py:2 2");
        // A default is worked out outside the function.
        let source = "x = 1\ndef f(x=show(x)): pass";
        assert_eq!(value_of(source), "a.py:1 1");
        // What a match looks for is no name that it gives.
        let source = "x = 1\nmatch y:\n    case Block(x=3): show(x)";
        assert_eq!(value_of(source), "a.py:1 1");
        // `x` here is a key and not the name.
        let source = "x = 1\na.x = 2\nf(x=3)\nshow(x)";
        assert_eq!(value_of(source), "a.py:1 1");
    }

    #[test]
    fn a_package_is_known_by_the_full_name_of_what_it_gives() {
        for source in [
            "import os\nshow(os.environ)",
            "import os as system\nshow(system.environ)",
            "from os import environ\nshow(environ)",
            "from os import environ as env\nshow(env)",
            "import os.path\nimport os\nshow(os.environ)",
        ] {
            assert_eq!(value_of(source), "outside os.environ", "{source}");
        }
        assert_eq!(value_of("show(len)"), "outside builtins.len");
        assert_eq!(value_of("from os import *\nshow(environ)"), "?");
    }

    #[test]
    fn an_import_leads_to_the_file_it_means() {
        let f = "def f(): pass";
        for (from, line, to) in [
            ("main.py", "from orders import f", "orders.py"),
            (
                "shop/main.py",
                "from shop.orders import f",
                "shop/orders.py",
            ),
            ("shop/main.py", "from .orders import f", "shop/orders.py"),
            (
                "shop/main.py",
                "from . import orders\nf = orders.f",
                "shop/orders.py",
            ),
            (
                "shop/api/main.py",
                "from ..orders import f",
                "shop/orders.py",
            ),
            (
                "shop/main.py",
                "import shop.orders\nf = shop.orders.f",
                "shop/orders.py",
            ),
            (
                "shop/main.py",
                "import shop.orders as o\nf = o.f",
                "shop/orders.py",
            ),
            (
                "back/shop/main.py",
                "from shop.orders import f",
                "back/shop/orders.py",
            ),
            (
                "jobs/run.py",
                "from shop.orders import f",
                "src/shop/orders.py",
            ),
            (
                "shop/main.py",
                "from shop.orders import *",
                "shop/orders.py",
            ),
        ] {
            assert_eq!(
                value_in(&[(from, &format!("{line}\nshow(f)")), (to, f)]),
                format!("{to}:1 {f}"),
                "{from}: {line}"
            );
        }
    }

    #[test]
    fn a_package_gives_what_its_own_file_brings_together() {
        let all = [
            ("main.py", "from shop.tools import f\nshow(f)"),
            ("shop/__init__.py", ""),
            ("shop/tools/__init__.py", "from .orders import f"),
            ("shop/tools/orders.py", "def f(): pass"),
        ];
        assert_eq!(value_in(&all), "shop/tools/orders.py:1 def f(): pass");
        let file = [
            ("shop/__init__.py", "from . import orders\nshow(orders)"),
            ("shop/orders.py", ""),
        ];
        assert_eq!(value_in(&file), "file shop/orders.py");
    }

    #[test]
    fn a_file_named_like_a_package_is_not_taken_for_it() {
        // The import inside a package starts above it, so this is the package `openai`.
        let source = "from openai import OpenAI\nshow(OpenAI)";
        for other in [
            ("shop/__init__.py", ""),
            ("shop/x.py", "from . import openai"),
        ] {
            let all = [("shop/main.py", source), ("shop/openai.py", ""), other];
            assert_eq!(value_in(&all), "outside openai.OpenAI", "{}", other.0);
        }
        assert_eq!(
            value_in(&[("shop/openai.py", source)]),
            "outside openai.OpenAI"
        );
        // Two files fit, and the code does not say which.
        let both = [
            ("jobs/run.py", "from shop.orders import f\nshow(f)"),
            ("a/shop/orders.py", "def f(): pass"),
            ("b/shop/orders.py", "def f(): pass"),
        ];
        assert_eq!(value_in(&both), "outside shop.orders.f");
        // The repository has the file and not the name.
        let gone = [
            ("main.py", "from orders import g\nshow(g)"),
            ("orders.py", ""),
        ];
        assert_eq!(value_in(&gone), "?");
    }

    #[test]
    fn what_a_class_holds_is_found_through_its_objects() {
        let class = "class Base:\n    def f(self): pass\nclass A(Base):\n    NAME = 'a'\n    def __init__(self, given):\n        self.kept = [1]\n        self.given = given\n        self.two = 1\n        self.two = 2\n    @property\n    def made(self):\n        return {}\n";
        for (shown, expected) in [
            ("show(A.NAME)", "a.py:4 'a'"),
            ("show(A(1).f)", "a.py:2 def f(self): pass"),
            ("a = A(1)\nshow(a.kept)", "a.py:6 [1]"),
            ("show(A(1).made)", "a.py:12 {}"),
            ("show(A(1).given)", "param __init__.1"),
            ("show(A(1).two)", "?"),
            ("show(A(1).other)", "?"),
            ("def g(a: A): show(a.kept)", "a.py:6 [1]"),
            ("def g(a): show(a.kept)", "?"),
        ] {
            assert_eq!(value_of(&format!("{class}{shown}")), expected, "{shown}");
        }
        let inside = "class A:\n    x = 1\n    def f(self): show(self.x)";
        assert_eq!(value_of(inside), "a.py:2 1");
        let fixed = "class A:\n    x = 1\n    @staticmethod\n    def f(self): show(self.x)";
        assert_eq!(value_of(fixed), "?");
        // A class of a package may bring its own `x`.
        let open = "from lib import B\nclass C:\n    x = 1\nclass A(B, C): pass\nshow(A.x)";
        assert_eq!(value_of(open), "?");
        // Two classes made from each other end the search.
        let round = "class A(B): pass\nclass B(A): pass\nshow(A.x)";
        assert_eq!(value_of(round), "?");
    }

    #[test]
    fn a_constant_gives_its_text() {
        for (source, expected) in [
            ("show('a')", Some("a")),
            ("X = \"a\"\nshow(X)", Some("a")),
            ("X = 'a'\nshow(X + '_b')", Some("a_b")),
            ("show(('a' 'b'))", Some("ab")),
            ("show('')", Some("")),
            ("class T(Enum):\n    A = 'a'\nshow(T.A.value)", Some("a")),
            ("class T(Enum):\n    A = 'a'\nshow(T.A)", Some("a")),
            ("show(f'a{b}')", None),
            ("show(b'a')", None),
            ("show('a\\n')", None),
            ("show(1)", None),
            ("show('a' * 2)", None),
        ] {
            assert_eq!(text_of(source).as_deref(), expected, "{source}");
        }
    }

    /// Each parameter that the first call of `f` or `.f` fills: `b=2`.
    fn given_in(source: &str) -> Vec<String> {
        let files = files(&[("a.py", source)]);
        let (program, _) = PythonProgram::read(&files, |_| true);
        let mut calls = program.all("call");
        let (call, function) = calls
            .find_map(|c| Some((c, program.callee(c)?)))
            .expect("a call that runs a function");
        assert_eq!(program.callers(function)[0], call);
        let parameters = program.parameters(function);
        let given = program.given(call, function);
        given
            .into_iter()
            .map(|(i, at)| format!("{}={}", parameters[i].name, program.source(at)))
            .collect()
    }

    #[test]
    fn a_call_fills_the_parameters_of_the_function_it_runs() {
        assert_eq!(given_in("def f(a, b): pass\nf(1, b=2)"), ["a=1", "b=2"]);
        assert_eq!(given_in("f = lambda a, b=3: a\nf(1, 2)"), ["a=1", "b=2"]);
        assert_eq!(
            given_in("def f(a, *more, b): pass\nf(1, 2, 3, b=4)"),
            ["a=1", "b=4"]
        );
        assert_eq!(
            given_in("def f(a, b, c): pass\nf(1, *x, 2, c=3, **y)"),
            ["a=1", "c=3"]
        );
        let class = "class A:\n    def __init__(self, a): pass\n    def f(self, b): pass\n    @staticmethod\n    def s(b): pass\n    @classmethod\n    def c(cls, b): pass\n";
        assert_eq!(given_in(&format!("{class}A(1)")), ["a=1"]);
        assert_eq!(given_in(&format!("{class}A.s(1)")), ["b=1"]);
        assert_eq!(given_in(&format!("{class}A.c(1)")), ["b=1"]);
        assert_eq!(given_in(&format!("{class}A.f(x, 1)")), ["self=x", "b=1"]);
        let on_self = "class A:\n    def f(self, b): pass\n    def g(self): self.f(1)";
        assert_eq!(given_in(on_self), ["b=1"]);
    }

    #[test]
    fn a_function_says_what_it_gives_back_and_what_stands_above_it() {
        let source =
            "@a.b(1)\n@c\ndef f(x):\n    def g(): return 1\n    if x: return 2\n    return x";
        let files = files(&[("a.py", source)]);
        let (program, _) = PythonProgram::read(&files, |_| true);
        let f = program.all("function_definition").next().unwrap();
        let sources = |all: Vec<At>| all.iter().map(|a| program.source(*a)).collect::<Vec<_>>();
        assert_eq!(sources(program.returns(f)), ["2", "x"]);
        assert_eq!(sources(program.decorators(f)), ["a.b(1)", "c"]);
        let last = *program.returns(f).last().unwrap();
        assert_eq!(program.function_of(last), Some(f));
        assert_eq!(program.function_of(f), None);
        let name = program.name_at(last).unwrap();
        assert_eq!(name, (f.node, "x"));
        // The parameter, the test and the return.
        assert_eq!(program.places(f.file, name).count(), 3);
        assert_eq!(program.bound(f.file, name).len(), 1);
    }

    #[test]
    fn a_change_to_a_list_or_a_dict_is_seen_from_any_file() {
        let list = "X = [1]\nY = X\nshow(X)\n";
        for (change, expected) in [
            ("X.append(2)", 1),
            ("X[0] = 2", 1),
            ("Y.append(2)", 1),
            ("def f(): X.extend(z)", 1),
            ("del X[0]", 1),
            ("X[0]['a'] = 2", 1),
            ("X[0].append(2)", 1),
            ("X.index(2)", 0),
            ("Z = X[0]", 0),
            ("def f(X): X.append(2)", 0),
        ] {
            let files = files(&[("a.py", &format!("{list}{change}"))]);
            let (program, _) = PythonProgram::read(&files, |_| true);
            let Value::Code(x) = program.value(shown(&program)) else {
                panic!("{change}")
            };
            assert_eq!(program.changes(x).len(), expected, "{change}");
        }
        let two = files(&[
            ("a.py", list),
            ("b.py", "import a\na.X += [2]\nfrom a import X\nX.append(3)"),
        ]);
        let (program, _) = PythonProgram::read(&two, |_| true);
        let Value::Code(x) = program.value(shown(&program)) else {
            panic!()
        };
        let places: Vec<u32> = program
            .changes(x)
            .iter()
            .map(|c| program.place(*c).line)
            .collect();
        assert_eq!(places, [2, 4]);
    }

    #[test]
    fn a_pattern_leads_to_the_constant_it_names() {
        let files = files(&[(
            "a.py",
            "class T(Enum):\n    A = 'a'\nmatch y:\n    case T.A: pass",
        )]);
        let (program, _) = PythonProgram::read(&files, |_| true);
        let pattern = program.all("dotted_name").last().unwrap();
        assert_eq!(program.text(pattern).as_deref(), Some("a"));
    }

    #[test]
    fn a_file_that_is_not_read_in_full_is_named() {
        let files = files(&[
            ("a.py", "def f(:\n  x ="),
            ("b.py", "x = 1"),
            ("c.txt", "x"),
            ("tests/d.py", "x ="),
        ]);
        let (program, unread) = PythonProgram::read(&files, |p| !p.starts_with("tests/"));
        assert_eq!(unread, Unread::from([("a.py".to_string(), DAMAGED)]));
        assert_eq!(program.files().count(), 2);
    }

    /// The name of a loop inside brackets is another one than the file's.
    #[test]
    fn a_name_inside_a_comprehension_is_its_own() {
        for brackets in ["[x for x in y]", "{x for x in y}", "list(x for x in y)"] {
            let source = format!("x = 1\n{brackets}\nshow(x)");
            assert_eq!(value_of(&source), "a.py:1 1", "{brackets}");
            let source = format!("x = 1\n{}", brackets.replacen('x', "show(x)", 1));
            assert_eq!(value_of(&source), "?", "{source}");
        }
    }

    /// Python hides the names of a class from a comprehension in it, but for what its first loop
    /// walks over.
    #[test]
    fn a_comprehension_does_not_see_the_names_of_its_class() {
        let class = |line: &str| format!("x = 2\nclass A:\n    x = 1\n    y = {line}");
        assert_eq!(value_of(&class("[show(x) for i in z]")), "a.py:1 2");
        assert_eq!(
            value_of(&class("[[show(x) for j in z] for i in z]")),
            "a.py:1 2"
        );
        assert_eq!(value_of(&class("[i for i in show(x)]")), "a.py:3 1");
        let inner = "[i for i in [j for j in show(x)]]";
        assert_eq!(value_of(&class(inner)), "a.py:3 1");
        assert_eq!(value_of(&class("show(x)")), "a.py:3 1");
    }

    /// Only a text of an `Enum` is its own `value`.
    #[test]
    fn a_part_of_a_plain_value_is_not_the_value() {
        assert_eq!(value_of("X = 'a'\nshow(X.value)"), "a.py:1 'a'");
        assert_eq!(value_of("X = 'a'\nshow(X.upper)"), "?");
        assert_eq!(value_of("X = 1\nshow(X.value)"), "?");
    }

    /// A file beside another one is no part of it, and a folder of the repository that does not
    /// hold the name is no package from outside.
    #[test]
    fn a_file_is_found_only_in_the_package_that_holds_it() {
        let show = ("main.py", "import shop\nshow(shop.tax)");
        let package = [show, ("shop/__init__.py", ""), ("shop/tax.py", "")];
        assert_eq!(value_in(&package), "file shop/tax.py");
        assert_eq!(value_in(&[show, ("shop.py", ""), ("tax.py", "")]), "?");
        let missing = ("main.py", "import shop.price\nshow(shop.price)");
        assert_eq!(value_in(&[missing, ("shop/__init__.py", "")]), "?");
        assert_eq!(value_in(&[missing]), "outside shop.price");
    }

    /// `o.x = 1` in a method sets something of `o`, and in a plain function of nobody's class.
    #[test]
    fn only_the_first_parameter_of_a_method_is_the_object() {
        let class = |body: &str| format!("class A:\n    def f(self, o):\n        {body}\n");
        let of = |body: &str| value_of(&format!("{}show(A().x)", class(body)));
        assert_eq!(of("self.x = 1"), "a.py:3 1");
        assert_eq!(of("o.x = 1"), "?");
        assert_eq!(of("o().x = 1"), "?");
        assert_eq!(value_of("def f(a):\n    a.x = 1\n    show(a.x)"), "?");
    }

    #[test]
    fn a_long_chain_of_names_ends() {
        let mut source = String::from("x0 = 1\n");
        for i in 1..2_000 {
            source.push_str(&format!("x{i} = x{}\n", i - 1));
        }
        assert_eq!(value_of(&format!("{source}show(x5)")), "a.py:1 1");
        assert_eq!(value_of(&format!("{source}show(x1999)")), "?");
    }
}
