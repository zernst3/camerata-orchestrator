//! A Socket.IO server or client in Python: `python-socketio` and Flask-SocketIO.
//!
//! It reads no more of Python than this needs: where the server goes, and which names it gets.
//! A use that isn't one of the forms below may take and send any name, so nothing is compared
//! with that side then.

mod by_type;
mod callers;
mod cases;
mod changes;
mod fields;
mod got;
mod kinds;
mod left_alone;
mod look;
mod models;
mod names;
mod onward;
mod prepared;
mod relays;
mod rows;
mod scopes;
mod sorted_out;
mod started;
pub(in crate::message_ends) mod tasks;
mod unions;
mod upward;
mod uses;
mod way_out;
mod web_sockets;

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use tree_sitter::{Node, Tree};

use super::socket_io::{MAIN, OWN, TO_APP, TO_SERVER};
use super::{is_installed, Source};
use crate::client_server::Place;
use crate::extract::ecma_walk::{descendants, line, named_children, text};
use crate::extract::paths::is_test_path;
use crate::extract::python;
use crate::extract::resolver::resolve_python_module;
use crate::message_ends::fields::got::Gets;
use crate::message_ends::fields::Body;
use crate::message_ends::form::{Apart, ByType, End, Gap, Lists, OtherEnd, Road, Side};
use crate::message_ends::near;
use crate::message_ends::pattern::Pattern;
use scopes::{Import, Scope, Scopes};

const NOT_FOLLOWED: &str = "this use of the connection in Python is not followed";
const HIDDEN: &str = "a function has its own value under the name of the connection";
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
    /// Whether a function around the place has its own value under this name. What that sends and
    /// receives is no end, and nobody can tell whether it is one.
    is_hidden: bool,
}

impl Conn {
    fn sure(part: Part) -> Self {
        Conn {
            part,
            proven: true,
            is_hidden: false,
        }
    }

    fn hidden_if(self, is_hidden: bool) -> Self {
        Conn {
            part: self.part,
            proven: self.proven && !is_hidden,
            is_hidden: self.is_hidden || is_hidden,
        }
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
    /// A name in a file: the function that has it, or the whole file.
    Name(usize, Scope, String),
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
    scopes: Scopes<'t>,
    /// Names of a module that are all imported at once.
    stars: Vec<String>,
}

/// The file of a node, and where it starts.
type Start = (usize, usize);

struct Walk<'t> {
    repo: &'t str,
    /// All files, also those that are not looked at.
    texts: Vec<(&'t str, &'t str)>,
    files: Vec<File<'t>>,
    paths: HashSet<&'t str>,
    /// The paths of modules by the last word of the module.
    by_module: OnceCell<HashMap<&'t str, Vec<&'t str>>>,
    file_at: HashMap<&'t str, usize>,
    /// The files that whole module names lead to, so that each is looked up once.
    modules: RefCell<HashMap<String, Option<usize>>>,
    /// The keys that some code puts into a dictionary that is there already.
    put_in: OnceCell<BTreeSet<String>>,
    /// The files that import something of a file.
    importers: HashMap<usize, BTreeSet<usize>>,
    /// Whether a file names a namespace of its own.
    has_namespaces: bool,
    /// Whether the packages of the app name a `pydantic` before version 2.
    is_old_pydantic: bool,
    open: Vec<Holder>,
    seen: HashSet<Holder>,
    held: HashSet<By>,
    /// The calls that a function gives the server back to.
    given_back: HashSet<(usize, usize, Conn)>,
    /// Uses of the name of a connection where a function has its own value for it. They are looked
    /// at last: that value may be found to be a connection itself.
    hidden: Vec<(By, Node<'t>, Conn)>,
    ends: Vec<End>,
    /// Whether the end that was looked at last is one, and no gap.
    is_added: bool,
    gaps: Vec<Gap>,
    /// The functions that get a message whole.
    gets: Vec<Gets>,
    /// Senders on web sockets whose messages don't say what they are.
    nameless: Vec<End>,
    /// The ends that are calls of a method of the app, by their place in `ends`.
    own_ways: Vec<usize>,
    /// Connections in one file whose messages stand in another.
    apart: BTreeSet<Apart>,
    /// What messages say of themselves.
    by_type: Vec<ByType>,
    /// The message or the handler that was looked at last.
    about: Cell<Option<About<'t>>>,
    /// The parts that were read, by file.
    read: Vec<Vec<(usize, usize)>>,
    /// The calls of helpers that were passed on the way to a call further out.
    passed: RefCell<HashMap<Start, Vec<Start>>>,
    /// The constants a name was read from, by their file and their first and last byte.
    constants: BTreeMap<(usize, usize, usize), Constant>,
}

/// What an end is about, for its types.
#[derive(Clone, Copy)]
enum About<'t> {
    /// What is sent, and the call of the helper that is meant.
    Message((usize, Node<'t>), Option<(usize, Node<'t>)>),
    /// A function, and which of its parameters is the message.
    Handler(usize, Node<'t>, usize),
}

struct Constant {
    name: String,
    /// The uses that were read as a name, by their file and their first byte.
    uses: HashSet<(usize, usize)>,
}

/// `shop/orders` of `shop/orders.py`, and `shop` of `shop/__init__.py`.
fn module_path(path: &str) -> Option<&str> {
    let whole = path
        .strip_suffix(".py")
        .or_else(|| path.strip_suffix(".pyi"))?;
    Some(whole.strip_suffix("/__init__").unwrap_or(whole))
}

/// Whether Socket.IO is followed in the Python files of a repository.
pub(super) fn follows_sockets(source: &Source<'_>) -> bool {
    let mut files = source.files.iter();
    files.any(|(path, text)| is_of_app(path) && text.contains("socketio"))
}

fn is_of_app(path: &str) -> bool {
    path.ends_with(".py") && !is_test_path(path) && !is_installed(path)
}

/// Adds the ends of the Python files, and says which parts of them were read.
pub(super) fn read(source: &Source<'_>, lists: &mut Lists) -> Read {
    let files = source.files.iter().filter(|(path, _)| is_of_app(path));
    let files: Vec<&(String, String)> = files.collect();
    let has_sockets = follows_sockets(source);
    // With Socket.IO every file is looked at anyway.
    let of_web_sockets = match has_sockets {
        true => Read::new(),
        false => web_sockets::read(source, &files, lists),
    };
    let has_tasks = files.iter().any(|(_, text)| tasks::is_named_in(text));
    if !has_sockets && !has_tasks {
        return of_web_sockets;
    }
    // Without a socket only the files that may hold a task are looked at.
    let texts = files.iter().map(|(p, t)| (p.as_str(), t.as_str()));
    let texts: Vec<(&str, &str)> = texts.collect();
    let trees: Vec<(&str, &str, Tree)> = files
        .into_iter()
        .filter(|(path, text)| has_sockets || tasks::may_hold_one(path, text))
        .filter_map(|(path, text)| Some((path.as_str(), text.as_str(), python::parse(text)?)))
        .collect();
    let mut walk = Walk::new(source, &trees, texts);
    if has_tasks {
        walk.tasks();
    }
    if has_sockets {
        walk.look_around();
        walk.all_web_sockets();
        walk.start();
    }
    while let Some(holder) = walk.next() {
        if walk.seen.len() > MAX_HOLDERS {
            if let Some(file) = walk.files.first() {
                walk.lost(0, file.nodes[0], holder.conn);
            }
            break;
        }
        walk.follow(&holder);
    }
    let mut read = walk.done(lists);
    for (path, parts) in of_web_sockets {
        let all = read.entry(path).or_default();
        all.extend(parts);
        all.sort_unstable();
        all.dedup();
    }
    read
}

impl<'t> File<'t> {
    fn new(path: &'t str, source: &'t str, tree: &'t Tree) -> Self {
        let nodes = descendants(tree.root_node());
        let scopes = Scopes::of(&nodes, source);
        let mut names: HashMap<&'t str, Vec<Node<'t>>> = HashMap::new();
        let mut stars = Vec::new();
        for node in &nodes {
            match node.kind() {
                "identifier" => names.entry(text(*node, source)).or_default().push(*node),
                "wildcard_import" => {
                    let from = scopes.upward.up(*node);
                    let module = from.and_then(|from| from.child_by_field_name("module_name"));
                    stars.push(module.map_or("", |m| text(m, source)).to_string());
                }
                _ => {}
            }
        }
        File {
            path,
            source,
            names,
            scopes,
            stars,
            nodes,
        }
    }

    fn text(&self, node: Node<'_>) -> &'t str {
        text(node, self.source)
    }

    fn up(&self, node: Node<'t>) -> Option<Node<'t>> {
        self.scopes.upward.up(node)
    }

    /// The innermost node around `node`, or itself, that has one of these kinds.
    fn above(&self, node: Node<'t>, kinds: &[&str]) -> Option<Node<'t>> {
        self.scopes.upward.above(node, kinds)
    }

    fn is_broken(&self) -> bool {
        self.nodes.first().is_some_and(|root| root.has_error())
    }

    /// What an identifier or a dotted name is imported as, and whether that is for sure.
    fn import_of(&self, node: Node<'t>) -> Option<(&Import<'t>, bool)> {
        let first = first_name(node);
        self.scopes
            .import_of(first, self.text(first), self.text(node))
    }

    /// The package and the name in it that an expression stands for, when an import gives it, and
    /// whether that is for sure.
    fn outside(&self, node: Node<'t>) -> Option<(&str, &'t str, bool)> {
        if node.kind() == "attribute" {
            let object = node.child_by_field_name("object")?;
            let ((module, None), is_sure) = self.import_of(object)? else {
                return None;
            };
            let key = self.text(node.child_by_field_name("attribute")?);
            return Some((module, key, is_sure));
        }
        let ((module, of), is_sure) = self.import_of(node)?;
        Some((module, (*of)?, is_sure))
    }

    /// Whether an expression stands for something of the library that `is_it` takes.
    fn is_of_library(&self, node: Node<'t>, is_it: impl Fn(&str) -> bool) -> bool {
        let of = self.outside(node);
        of.is_some_and(|(module, name, is_sure)| is_sure && is_library(module) && is_it(name))
    }
}

/// `app` of `app.state.sio`.
fn first_name(node: Node<'_>) -> Node<'_> {
    let mut first = node;
    while let Some(object) = first.child_by_field_name("object") {
        first = object;
    }
    first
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

/// The arguments by place, and those with a name.
struct Arguments<'t> {
    plain: Vec<Node<'t>>,
    named: Vec<(&'t str, Node<'t>)>,
    /// `*args`, `**options`
    is_open: bool,
    /// `*args`: nobody knows the places of the others.
    has_list: bool,
    /// `options` of `**options`
    spread: Vec<Node<'t>>,
}

impl<'t> Arguments<'t> {
    fn of(file: &File<'t>, call: Node<'t>) -> Self {
        let mut found = Arguments {
            plain: Vec::new(),
            named: Vec::new(),
            is_open: false,
            has_list: false,
            spread: Vec::new(),
        };
        let list = call.child_by_field_name("arguments");
        for part in list.into_iter().flat_map(named_children) {
            match part.kind() {
                "keyword_argument" => {
                    let name = part.child_by_field_name("name").map(|n| file.text(n));
                    let value = part.child_by_field_name("value");
                    found.named.extend(name.zip(value));
                }
                "list_splat" | "dictionary_splat" => {
                    found.is_open = true;
                    found.has_list |= part.kind() == "list_splat";
                    found.spread.extend(named_children(part));
                }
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
    fn new(
        source: &Source<'t>,
        trees: &'t [(&'t str, &'t str, Tree)],
        texts: Vec<(&'t str, &'t str)>,
    ) -> Self {
        let files = trees.iter();
        let files = files.map(|(p, s, tree)| File::new(p, s, tree));
        let at = trees.iter().enumerate();
        Walk {
            put_in: OnceCell::new(),
            repo: source.spec,
            texts,
            files: files.collect(),
            paths: source.files.iter().map(|(path, _)| path.as_str()).collect(),
            by_module: OnceCell::new(),
            file_at: at.map(|(at, (path, ..))| (*path, at)).collect(),
            modules: RefCell::default(),
            importers: HashMap::new(),
            has_namespaces: false,
            is_old_pydantic: source
                .files
                .iter()
                .any(|(path, text)| models::asks_for_old_pydantic(path, text)),
            open: Vec::new(),
            seen: HashSet::new(),
            held: HashSet::new(),
            given_back: HashSet::new(),
            hidden: Vec::new(),
            ends: Vec::new(),
            gaps: Vec::new(),
            gets: Vec::new(),
            nameless: Vec::new(),
            own_ways: Vec::new(),
            apart: BTreeSet::new(),
            read: vec![Vec::new(); trees.len()],
            is_added: false,
            by_type: Vec::new(),
            about: Cell::new(None),
            passed: RefCell::default(),
            constants: BTreeMap::new(),
        }
    }

    /// Hands over what was found, and says which parts of the files were read.
    fn done(mut self, lists: &mut Lists) -> Read {
        self.mark_constants();
        let ends = &mut self.ends;
        ends.sort_by(|a, b| (&a.place.file, a.place.line).cmp(&(&b.place.file, b.place.line)));
        lists.ends.append(ends);
        lists.apart.append(&mut self.apart);
        lists.gaps.append(&mut self.gaps);
        lists.sockets.extend(self.sockets());
        lists.gets.extend(self.gets);
        lists.nameless.extend(self.nameless);
        lists.by_type.append(&mut self.by_type);
        let read = self.files.iter().zip(self.read);
        read.map(|(file, mut parts)| {
            parts.sort_unstable();
            parts.dedup();
            (file.path.to_string(), parts)
        })
        .collect()
    }

    fn hold(&mut self, conn: Conn, by: By) {
        self.held.insert(by.clone());
        let holder = Holder { conn, by };
        if self.seen.insert(holder.clone()) {
            self.open.push(holder);
        }
    }

    fn next(&mut self) -> Option<Holder> {
        while self.open.is_empty() {
            let (by, node, conn) = self.hidden.pop()?;
            if let (By::Name(at, ..), false) = (&by, self.held.contains(&by)) {
                self.goes_to(*at, node, conn.hidden_if(true));
            }
        }
        self.open.pop()
    }

    /// The one file whose path ends like an absolute name: `shop/orders.py` for `shop.orders`.
    /// The same as `resolve_python_module`, without a look at every path for each name.
    fn file_of_module(&self, module: &str) -> Option<usize> {
        let last = module.rsplit('.').next()?;
        let ends = self.by_module.get_or_init(|| {
            let mut found: HashMap<&'t str, Vec<&'t str>> = HashMap::new();
            for path in &self.paths {
                if let Some(whole) = module_path(path) {
                    let last = whole.rsplit('/').next().unwrap_or(whole);
                    found.entry(last).or_default().push(path);
                }
            }
            found
        });
        let near = ends.get(last)?.iter().copied().collect();
        let path = resolve_python_module(module, &near)?;
        self.file_at.get(path.as_str()).copied()
    }

    /// The file a module of this repository stands in.
    fn file_of(&self, from: usize, module: &str) -> Option<usize> {
        let dots = module.chars().take_while(|c| *c == '.').count();
        let path = if dots == 0 {
            if let Some(known) = self.modules.borrow().get(module) {
                return *known;
            }
            let found = self.file_of_module(module);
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
            let named = file.scopes.imports();
            let named = named.filter_map(|(_, _, (module, of))| match of {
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
            let is_named = |node: &Node<'t>| {
                let up = file.up(*node);
                let up = up.filter(|up| up.kind() == "keyword_argument");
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
        let (target, name, is_sure) = self.may_be_in(at, node)?;
        let file = &self.files[at];
        let first = first_name(node);
        let of = file.text(first);
        let scope = file.scopes.around(first, of).map(|s| s.start_byte());
        // One that is imported and set too may be either.
        let is_one = file.scopes.is_own(scope, of)
            || file.scopes.is_only_imported(scope, of)
            || scope.is_none() && file.import_of(first).is_none();
        (is_sure && is_one).then_some((target, name))
    }

    /// The same, and whether that is for sure. A function around it may have another value there.
    fn may_be_in(&self, at: usize, node: Node<'t>) -> Option<(usize, &'t str, bool)> {
        let file = &self.files[at];
        if node.kind() == "attribute" {
            let object = node.child_by_field_name("object")?;
            let key = file.text(node.child_by_field_name("attribute")?);
            let ((module, of), is_sure) = file.import_of(object)?;
            let target = match of {
                None => self.file_of(at, module)?,
                Some(name) => match self.imported(at, module, name)? {
                    (target, true) => target,
                    _ => return None,
                },
            };
            return Some((target, key, is_sure));
        }
        let name = file.text(node);
        match file.import_of(node) {
            None => Some((at, name, file.scopes.around(node, name).is_none())),
            Some(((module, Some(name)), is_sure)) => match self.imported(at, module, name)? {
                (target, false) => Some((target, name, is_sure)),
                _ => None,
            },
            Some(((_, None), _)) => None,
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
                is_channel_in_text: false,
                is_built: false,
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
        self.is_added = !conn.is_hidden;
        if conn.is_hidden {
            let gap = Gap {
                repo: self.repo.to_string(),
                place: self.place(file, node),
                why: HIDDEN.to_string(),
                side: Some(side),
                road: Some(conn.part.road(side).name),
                channel,
                name,
                is_channel_in_text: false,
                is_built: false,
            };
            return self.gaps.push(gap);
        }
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
            body: Body::NotShown,
            repo: self.repo.to_string(),
            place: self.place(file, node),
        });
    }

    fn main(&self) -> Pattern {
        Pattern::text(MAIN)
    }
}
