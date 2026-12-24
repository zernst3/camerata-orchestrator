//! A Socket.IO server or client in Python: `python-socketio` and Flask-SocketIO.
//!
//! It reads no more of Python than this needs: where the server goes, and which names it gets.
//! A use that isn't one of the forms below may take and send any name, so nothing is compared
//! with that side then.

mod names;
mod uses;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use tree_sitter::{Node, Tree};

use super::socket_io::{MAIN, OWN, TO_APP, TO_SERVER};
use super::{is_installed, Source};
use crate::client_server::Place;
use crate::extract::ecma_walk::{descendants, line, named_children, text};
use crate::extract::paths::is_test_path;
use crate::extract::python;
use crate::extract::resolver::resolve_python_module;
use crate::message_ends::form::{End, Gap, Lists, OtherEnd, Road, Side};
use crate::message_ends::pattern::Pattern;

const NOT_FOLLOWED: &str = "this use of the connection in Python is not followed";
/// Holders of one server that are followed. Past them it may be anywhere.
const MAX_HOLDERS: usize = 5000;

/// The parts of a file that were read as an end, by the path of the file.
pub(super) type Read = HashMap<String, Vec<(usize, usize)>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Part {
    Server,
    Client,
}

impl Part {
    fn road(self, side: Side) -> Road {
        match (self, side) {
            (Part::Server, Side::Sends) | (Part::Client, Side::Receives) => TO_APP,
            (Part::Server, Side::Receives) | (Part::Client, Side::Sends) => TO_SERVER,
        }
    }
}

/// A server or a client, as one place has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Conn {
    part: Part,
    /// Whether the code shows that it is one. Another object may keep something else under the
    /// same key.
    proven: bool,
}

impl Conn {
    fn sure(part: Part) -> Self {
        Conn { part, proven: true }
    }
}

/// Something that stands for a server or a client.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Holder {
    conn: Conn,
    by: By,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum By {
    /// A name in a file: the function that has it, by its first byte, or the whole file.
    Name(usize, Option<usize>, String),
    /// What an object keeps under this key: `self.sio`, `app.state.sio`.
    Key(Owner, String),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Owner {
    /// The objects of a class, by its file and its first byte.
    Class(usize, usize),
    /// Whatever has this name or key: `state` in `app.state.sio`.
    Named(String),
}

struct File<'t> {
    path: &'t str,
    source: &'t str,
    nodes: Vec<Node<'t>>,
    /// The identifiers by their text.
    names: HashMap<&'t str, Vec<Node<'t>>>,
    /// What a name in the file is imported as: the module, and what of it.
    imports: HashMap<&'t str, (String, Option<&'t str>)>,
    /// Names of a module that are all imported at once.
    stars: Vec<String>,
}

struct Walk<'t> {
    repo: &'t str,
    files: Vec<File<'t>>,
    paths: HashSet<&'t str>,
    file_at: HashMap<&'t str, usize>,
    /// The files that whole module names lead to, so that each is looked up once.
    modules: RefCell<HashMap<String, Option<usize>>>,
    /// The files that import something of a file.
    importers: HashMap<usize, BTreeSet<usize>>,
    /// Whether a file names a namespace of its own.
    has_namespaces: bool,
    open: Vec<Holder>,
    seen: HashSet<Holder>,
    ends: Vec<End>,
    gaps: Vec<Gap>,
    /// The parts that were read, by file.
    read: Vec<Vec<(usize, usize)>>,
    /// The constants a name was read from, by their file and their first and last byte.
    constants: BTreeMap<(usize, usize, usize), Constant>,
}

struct Constant {
    name: String,
    /// The uses that were read as a name, by their file and their first byte.
    uses: HashSet<(usize, usize)>,
}

/// Adds the ends of the Python files, and says which parts of them were read.
pub(super) fn read(source: &Source<'_>, lists: &mut Lists) -> Read {
    let files = source
        .files
        .iter()
        .filter(|(path, _)| path.ends_with(".py") && !is_test_path(path) && !is_installed(path));
    let files: Vec<&(String, String)> = files.collect();
    if !files.iter().any(|(_, text)| text.contains("socketio")) {
        return Read::new();
    }
    let trees: Vec<(&str, &str, Tree)> = files
        .into_iter()
        .filter_map(|(path, text)| Some((path.as_str(), text.as_str(), python::parse(text)?)))
        .collect();
    let mut walk = Walk {
        repo: source.spec,
        files: trees
            .iter()
            .map(|(p, s, tree)| File::new(p, s, tree))
            .collect(),
        paths: source.files.iter().map(|(path, _)| path.as_str()).collect(),
        file_at: trees
            .iter()
            .enumerate()
            .map(|(at, (path, ..))| (*path, at))
            .collect(),
        modules: RefCell::default(),
        importers: HashMap::new(),
        has_namespaces: false,
        open: Vec::new(),
        seen: HashSet::new(),
        ends: Vec::new(),
        gaps: Vec::new(),
        read: vec![Vec::new(); trees.len()],
        constants: BTreeMap::new(),
    };
    walk.look_around();
    walk.start();
    while let Some(holder) = walk.open.pop() {
        if walk.seen.len() > MAX_HOLDERS {
            if let Some(file) = walk.files.first() {
                walk.lost(0, file.nodes[0], holder.conn);
            }
            break;
        }
        walk.follow(&holder);
    }
    walk.mark_constants();
    let ends = &mut walk.ends;
    ends.sort_by(|a, b| (&a.place.file, a.place.line).cmp(&(&b.place.file, b.place.line)));
    lists.ends.append(ends);
    lists.gaps.append(&mut walk.gaps);
    let read = walk.files.iter().zip(walk.read);
    read.map(|(file, mut parts)| {
        parts.sort_unstable();
        parts.dedup();
        (file.path.to_string(), parts)
    })
    .collect()
}

impl<'t> File<'t> {
    fn new(path: &'t str, source: &'t str, tree: &'t Tree) -> Self {
        let mut file = File {
            path,
            source,
            nodes: descendants(tree.root_node()),
            names: HashMap::new(),
            imports: HashMap::new(),
            stars: Vec::new(),
        };
        for node in &file.nodes {
            if node.kind() == "identifier" {
                let known = file.names.entry(text(*node, source));
                known.or_default().push(*node);
            }
            let is_from = node.kind() == "import_from_statement";
            if !is_from && node.kind() != "import_statement" {
                continue;
            }
            let module = node.child_by_field_name("module_name");
            let module = module.map_or("", |m| text(m, source));
            for part in named_children(*node) {
                if part.kind() == "wildcard_import" {
                    file.stars.push(module.to_string());
                    continue;
                }
                if Some(part) == node.child_by_field_name("module_name") {
                    continue;
                }
                let name = part.child_by_field_name("name").unwrap_or(part);
                let name = text(name, source);
                let alias = part.child_by_field_name("alias").map(|a| text(a, source));
                let (local, of) = match (is_from, alias) {
                    (true, alias) => (alias.unwrap_or(name), (module.to_string(), Some(name))),
                    (false, Some(alias)) => (alias, (name.to_string(), None)),
                    // `import a.b` gives the name `a`, and `a.b.c` stands for what is in it.
                    (false, None) => (name, (name.to_string(), None)),
                };
                file.imports.insert(local, of);
            }
        }
        file
    }

    fn text(&self, node: Node<'_>) -> &'t str {
        text(node, self.source)
    }

    fn is_broken(&self) -> bool {
        self.nodes.first().is_some_and(|root| root.has_error())
    }

    /// The package and the name in it that an expression stands for, when an import gives it.
    fn outside(&self, node: Node<'_>) -> Option<(&str, &'t str)> {
        let whole = self.text(node);
        if node.kind() == "attribute" {
            let object = self.text(node.child_by_field_name("object")?);
            let (module, None) = self.imports.get(object)? else {
                return None;
            };
            return Some((module, self.text(node.child_by_field_name("attribute")?)));
        }
        let (module, of) = self.imports.get(whole)?;
        Some((module, (*of)?))
    }
}

/// Whether a package is one of the library's.
fn is_library(module: &str) -> bool {
    matches!(
        module.split('.').next(),
        Some("socketio" | "flask_socketio")
    )
}

/// What a class of the library makes.
fn made_by(class: &str) -> Option<Part> {
    match class {
        "Server" | "AsyncServer" | "SocketIO" => Some(Part::Server),
        "Client" | "AsyncClient" => Some(Part::Client),
        // It sends for the server from another program.
        name if name.ends_with("Manager") => Some(Part::Server),
        _ => None,
    }
}

/// The innermost node around `node`, or itself, that has one of these kinds.
fn above<'t>(node: Node<'t>, kinds: &[&str]) -> Option<Node<'t>> {
    let mut at = Some(node);
    while let Some(node) = at {
        if kinds.contains(&node.kind()) {
            return Some(node);
        }
        at = node.parent();
    }
    None
}

/// The arguments by place, and those with a name.
struct Arguments<'t> {
    plain: Vec<Node<'t>>,
    named: Vec<(&'t str, Node<'t>)>,
    /// `*args`, `**options`
    is_open: bool,
}

impl<'t> Arguments<'t> {
    fn of(file: &File<'t>, call: Node<'t>) -> Self {
        let mut found = Arguments {
            plain: Vec::new(),
            named: Vec::new(),
            is_open: false,
        };
        let list = call.child_by_field_name("arguments");
        for part in list.into_iter().flat_map(named_children) {
            match part.kind() {
                "keyword_argument" => {
                    let name = part.child_by_field_name("name").map(|n| file.text(n));
                    let value = part.child_by_field_name("value");
                    found.named.extend(name.zip(value));
                }
                "list_splat" | "dictionary_splat" => found.is_open = true,
                "comment" => {}
                _ => found.plain.push(part),
            }
        }
        found
    }

    fn get(&self, index: usize, name: &str) -> Option<Node<'t>> {
        let named = self.named.iter().find(|(key, _)| *key == name);
        self.plain.get(index).copied().or(named.map(|(_, n)| *n))
    }
}

impl<'t> Walk<'t> {
    fn hold(&mut self, conn: Conn, by: By) {
        let holder = Holder { conn, by };
        if self.seen.insert(holder.clone()) {
            self.open.push(holder);
        }
    }

    /// The file a module of this repository stands in.
    fn file_of(&self, from: usize, module: &str) -> Option<usize> {
        let dots = module.chars().take_while(|c| *c == '.').count();
        let path = if dots == 0 {
            if let Some(known) = self.modules.borrow().get(module) {
                return *known;
            }
            let path = resolve_python_module(module, &self.paths);
            let found = path.and_then(|path| self.file_at.get(path.as_str()).copied());
            self.modules.borrow_mut().insert(module.to_string(), found);
            return found;
        } else {
            let mut folder: Vec<&str> = self.files[from].path.split('/').collect();
            folder.truncate(folder.len().checked_sub(dots)?);
            folder.extend(module[dots..].split('.').filter(|part| !part.is_empty()));
            let base = folder.join("/");
            let init = match base.is_empty() {
                true => "__init__.py".to_string(),
                false => format!("{base}/__init__.py"),
            };
            [format!("{base}.py"), init]
                .into_iter()
                .find(|path| self.paths.contains(path.as_str()))?
        };
        self.file_at.get(path.as_str()).copied()
    }

    /// Who imports what, and whether there are namespaces.
    fn look_around(&mut self) {
        let mut importers: HashMap<usize, BTreeSet<usize>> = HashMap::new();
        for (from, file) in self.files.iter().enumerate() {
            let named = file.imports.values().filter_map(|(module, of)| match of {
                Some(name) => Some(self.imported(from, module, name)?.0),
                None => self.file_of(from, module),
            });
            let stars = file.stars.iter().filter_map(|m| self.file_of(from, m));
            for target in named.chain(stars) {
                importers.entry(target).or_default().insert(from);
            }
        }
        self.importers = importers;
        self.has_namespaces = self.files.iter().any(|file| {
            let is_named = |node: &Node<'_>| {
                let up = node.parent().filter(|up| up.kind() == "keyword_argument");
                up.is_some_and(|up| up.child_by_field_name("name") == Some(*node))
            };
            let given = file.names.get("namespace");
            given.is_some_and(|all| all.iter().any(is_named))
                || file.names.contains_key("on_namespace")
        });
    }

    /// What `from module import name` gives: a module of that name, or a name in the module.
    fn imported(&self, from: usize, module: &str, name: &str) -> Option<(usize, bool)> {
        let sub = match module.ends_with('.') {
            true => format!("{module}{name}"),
            false => format!("{module}.{name}"),
        };
        if let Some(file) = self.file_of(from, &sub) {
            return Some((file, true));
        }
        Some((self.file_of(from, module)?, false))
    }

    /// The file and the name in it that an expression stands for: `sio` after
    /// `from .core import sio`, `core.sio` after `from . import core`, or a name of the file.
    fn names_in(&self, at: usize, node: Node<'t>) -> Option<(usize, &'t str)> {
        let file = &self.files[at];
        if node.kind() == "attribute" {
            let object = file.text(node.child_by_field_name("object")?);
            let key = file.text(node.child_by_field_name("attribute")?);
            let (module, of) = file.imports.get(object)?;
            let target = match of {
                None => self.file_of(at, module)?,
                Some(name) => match self.imported(at, module, name)? {
                    (target, true) => target,
                    _ => return None,
                },
            };
            return Some((target, key));
        }
        let name = file.text(node);
        match file.imports.get(name) {
            None => Some((at, name)),
            Some((module, Some(name))) => match self.imported(at, module, name)? {
                (target, false) => Some((target, name)),
                _ => None,
            },
            Some((_, None)) => None,
        }
    }

    fn place(&self, file: usize, node: Node<'_>) -> Place {
        let line = u32::try_from(line(node)).unwrap_or(u32::MAX);
        Place {
            file: self.files[file].path.to_string(),
            line,
            end_line: line,
        }
    }

    /// Anything may be sent and received here.
    fn lost(&mut self, file: usize, node: Node<'_>, conn: Conn) {
        let place = self.place(file, node);
        for side in [Side::Sends, Side::Receives] {
            let gap = Gap {
                repo: self.repo.to_string(),
                place: place.clone(),
                why: NOT_FOLLOWED.to_string(),
                side: Some(side),
                road: Some(conn.part.road(side).name),
                channel: Pattern::any(),
                name: Pattern::any(),
            };
            if !self.gaps.contains(&gap) {
                self.gaps.push(gap);
            }
        }
    }

    fn end(
        &mut self,
        (side, conn): (Side, Conn),
        channel: Pattern,
        name: Pattern,
        file: usize,
        node: Node<'_>,
    ) {
        let is_own = side == Side::Receives && name.plain().is_some_and(|n| OWN.contains(&n));
        self.ends.push(End {
            side,
            road: conn.part.road(side),
            channel,
            name,
            other_end: match is_own {
                true => OtherEnd::TheLibrary,
                false => OtherEnd::InTheCode,
            },
            handler: None,
            // What stands around a mistake in the file may be read wrongly.
            proven: conn.proven && !self.files[file].is_broken(),
            not_shown: None,
            repo: self.repo.to_string(),
            place: self.place(file, node),
        });
    }

    fn main(&self) -> Pattern {
        Pattern::text(MAIN)
    }
}
