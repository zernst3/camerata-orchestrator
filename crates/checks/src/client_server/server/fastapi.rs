//! FastAPI: routers with their prefixes, joined from the app downwards.
//!
//! Read 2026-12-22 on https://fastapi.tiangolo.com/tutorial/bigger-applications/,
//! https://fastapi.tiangolo.com/advanced/sub-applications/ and
//! https://github.com/fastapi/fastapi/blob/master/fastapi/routing.py: a prefix may stand at the
//! router and at `include_router`, `api_route` and `add_api_route` answer GET when no methods are
//! given, and a mounted app answers everything below its path.

mod audit;
mod middleware;
mod python;
mod shape;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use self::audit::Set;
use self::middleware::Middleware;
use self::python::{Found, PyAt, PyFile, PyText, Python};
use super::middleware::Changes;
use super::packages::within;
use super::pattern::{Dialect, Part, Pattern};
use super::{Methods, OpenReason, Opening, Route};
use crate::client_server::limits::{MAX_MOUNTS, MAX_ROUTES, MAX_VISITS};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::Place;
use crate::extract::resolver::directory_of;

/// The FastAPI server of one Python project.
#[derive(Debug)]
pub(crate) struct FastApp {
    pub(crate) folder: String,
    pub(crate) routes: Vec<Route>,
    pub(crate) opens: Vec<Opening>,
    pub(crate) ports: BTreeSet<u16>,
    pub(crate) over_limit: usize,
    /// What is changed for the addresses below a path, and whether more fields may be asked for.
    changes: Vec<(Pattern, Changes, bool)>,
}

/// A router: the call that makes it, or a parameter of a function.
type Key = (PyAt, Option<usize>);

/// One call on a router.
#[derive(Debug)]
struct Registration<'s> {
    call: PyAt,
    what: What<'s>,
}

#[derive(Debug)]
enum What<'s> {
    Member(&'s str),
    /// The router is handed to a function of the repository.
    Hands(Key),
    /// The router is handed to code that is not shown.
    Lost,
    /// `Instrumentator().instrument(app).expose(app)` adds one address.
    Metrics,
}

/// An address as far as the code shows it.
struct Shown {
    pattern: Pattern,
    whole: bool,
}

const VERBS: [&str; 8] = [
    "get", "post", "put", "patch", "delete", "head", "options", "trace",
];

struct Reading<'p, 's> {
    python: &'p Python<'s>,
    /// Each router with whether it is an app.
    made: BTreeMap<PyAt, bool>,
    calls: HashMap<Key, Vec<Registration<'s>>>,
    /// Registrations on something that is not known to be a router.
    unread: Vec<PyAt>,
}

/// Every FastAPI server of the repository.
pub(crate) fn read(files: &[(String, String)], skipped: impl Fn(&str) -> bool) -> Vec<FastApp> {
    if !files
        .iter()
        .any(|(path, text)| path.ends_with(".py") && text.contains("fastapi"))
    {
        return Vec::new();
    }
    let python = Python::read(files, skipped);
    let reading = Reading::of(&python);
    let mut apps = reading.apps(&folders(files));
    for path in &python.unread {
        let text = files.iter().find(|(p, _)| p == path).map_or("", |f| &f.1);
        let may_register = [
            "fastapi",
            "APIRouter",
            "include_router",
            "@router.",
            "@app.",
        ]
        .iter()
        .any(|word| text.contains(word));
        if may_register {
            open_around(&mut apps, path, &Place::top(path));
        }
    }
    let in_code = reading.ports();
    for app in &mut apps {
        app.ports.extend(ports_in(files, &app.folder));
        let own = in_code.iter().filter(|(path, _)| within(path, &app.folder));
        app.ports.extend(own.map(|(_, port)| *port));
        if app.ports.is_empty() {
            // Read 2026-12-22 on https://www.uvicorn.org/settings/: the port when none is given.
            app.ports.insert(8000);
        }
    }
    apps
}

/// Folders of Python projects: those with a file that lists what the project needs.
fn folders(files: &[(String, String)]) -> BTreeSet<&str> {
    files
        .iter()
        .filter(|(path, _)| {
            matches!(
                path.rsplit('/').next(),
                Some("pyproject.toml" | "requirements.txt" | "setup.py" | "Pipfile")
            )
        })
        .map(|(path, _)| directory_of(path))
        .collect()
}

/// Something in the file at `path` is not read: the servers around it are open, or every one when
/// none is.
fn open_around(apps: &mut [FastApp], path: &str, place: &Place) {
    let around = apps.iter().any(|a| within(path, &a.folder));
    for app in apps {
        if !around || within(path, &app.folder) {
            app.opens.push(Opening::new(
                Pattern::default(),
                OpenReason::NotRead,
                Some(place.clone()),
            ));
        }
    }
}

/// `uvicorn main:app --port 8001` in a start script or a container file of the project.
fn ports_in(files: &[(String, String)], folder: &str) -> BTreeSet<u16> {
    let mut found = BTreeSet::new();
    for (path, text) in files.iter().filter(|(p, _)| within(p, folder)) {
        let name = path.rsplit('/').next().unwrap_or(path);
        let starts = name.contains("Dockerfile")
            || matches!(name, "Procfile" | "Makefile" | "package.json")
            || [".sh", ".yml", ".yaml"].iter().any(|e| name.ends_with(e));
        if !starts {
            continue;
        }
        for line in text.lines() {
            let runs = ["uvicorn", "gunicorn", "fastapi run", "fastapi dev"];
            if !runs.iter().any(|r| line.contains(r)) {
                continue;
            }
            let mut words = line
                .split(|c: char| {
                    c.is_whitespace() || matches!(c, '"' | '\'' | ',' | '=' | '[' | ']')
                })
                .filter(|w| !w.is_empty());
            while let Some(word) = words.next() {
                if word == "--port" {
                    found.extend(words.next().and_then(|p| p.parse::<u16>().ok()));
                }
            }
        }
    }
    found
}

impl<'p, 's> Reading<'p, 's> {
    fn of(python: &'p Python<'s>) -> Self {
        let mut found = Reading {
            python,
            made: BTreeMap::new(),
            calls: HashMap::new(),
            unread: Vec::new(),
        };
        for (file, module) in python.files() {
            for node in &module.calls {
                found.read_call(PyAt { file, node: *node });
            }
        }
        found.audit();
        found
    }

    /// Whether a call makes a router, and whether that is an app.
    fn created(&self, call: PyAt) -> Option<bool> {
        let module = self.python.module(call.file)?;
        if !module.tree.is(call.node, "call") {
            return None;
        }
        let callee = PyAt {
            file: call.file,
            node: module.tree.child(call.node, "function")?,
        };
        let name = match self.python.value(callee) {
            Found::Package(package, path) if package.split('.').next() == Some("fastapi") => {
                path.last().copied()?
            }
            // A class of the repository on top of one of them.
            Found::Code(class) if self.python.kind(class) == "class_definition" => {
                self.python.bases(class).into_iter().find_map(|base| {
                    match self.python.value(base) {
                        Found::Package(p, path) if p.split('.').next() == Some("fastapi") => {
                            path.last().copied()
                        }
                        _ => None,
                    }
                })?
            }
            _ => return None,
        };
        match name {
            "FastAPI" => Some(true),
            "APIRouter" => Some(false),
            _ => None,
        }
    }

    /// The router behind an expression.
    fn view(&self, at: PyAt) -> Option<Key> {
        match self.python.value(at) {
            Found::Code(call) if self.created(call).is_some() => Some((call, None)),
            Found::Param(function, index) => Some((function, Some(index))),
            // `app.router.include_router(...)`.
            _ => {
                let module = self.python.module(at.file)?;
                let tree = &module.tree;
                let is_router = tree.is(at.node, "attribute")
                    && tree
                        .child(at.node, "attribute")
                        .is_some_and(|a| tree.text(a) == "router");
                let object = tree.child(at.node, "object").filter(|_| is_router)?;
                let object = PyAt {
                    file: at.file,
                    node: object,
                };
                match self.python.value(object) {
                    Found::Code(call) if self.created(call).is_some() => Some((call, None)),
                    _ => None,
                }
            }
        }
    }

    fn read_call(&mut self, call: PyAt) {
        if let Some(is_app) = self.created(call) {
            self.made.insert(call, is_app);
            return;
        }
        let python = self.python;
        let Some(module) = python.module(call.file) else {
            return;
        };
        let tree = &module.tree;
        let here = |node| PyAt {
            file: call.file,
            node,
        };
        let Some(function) = tree.child(call.node, "function") else {
            return;
        };
        let member = tree.is(function, "attribute").then(|| {
            (
                tree.child(function, "object"),
                tree.child(function, "attribute"),
            )
        });
        if let Some((Some(object), Some(attribute))) = member {
            let name = tree.text(attribute);
            if let Some(key) = self.view(here(object)) {
                let what = What::Member(name);
                self.calls
                    .entry(key)
                    .or_default()
                    .push(Registration { call, what });
                return;
            }
            let registers = VERBS.contains(&name)
                || matches!(name, "api_route" | "add_api_route" | "include_router");
            let decorates = tree.is(tree.parent(call.node), "decorator");
            let is_path = module
                .arguments(call.node)
                .first()
                .is_some_and(|a| python.string(here(*a)).start.starts_with('/'));
            if registers
                && (decorates && is_path || !VERBS.contains(&name))
                && module.imports("fastapi")
                && python.value(here(object)) == Found::Unknown
            {
                self.unread.push(call);
            }
        }
        self.hand_on(call, function);
    }

    /// Routers among the arguments of a call.
    fn hand_on(&mut self, call: PyAt, function: NodeId) {
        let python = self.python;
        let Some(module) = python.module(call.file) else {
            return;
        };
        let tree = &module.tree;
        let here = |node| PyAt {
            file: call.file,
            node,
        };
        let Some(list) = tree.child(call.node, "arguments") else {
            return;
        };
        for (position, argument) in tree.children(list).enumerate() {
            let keyword = tree
                .is(argument, "keyword_argument")
                .then(|| tree.child(argument, "name").map_or("", |n| tree.text(n)));
            let given = match keyword {
                Some(_) => tree.child(argument, "value"),
                None => Some(argument),
            };
            let Some(given) =
                given.filter(|g| matches!(tree.kind(*g), "identifier" | "attribute" | "call"))
            else {
                continue;
            };
            let Some(key) = self.view(here(given)) else {
                continue;
            };
            let what = match python.value(here(function)) {
                Found::Code(f) if python.kind(f) == "function_definition" => {
                    match self.parameter(f, position, keyword) {
                        Some(index) => What::Hands((f, Some(index))),
                        None => What::Lost,
                    }
                }
                _ => match self.taken(here(function)) {
                    Some(what) => what,
                    None => continue,
                },
            };
            self.calls
                .entry(key)
                .or_default()
                .push(Registration { call, what });
        }
    }

    /// The ports of `uvicorn.run(app, port=8001)`.
    fn ports(&self) -> Vec<(&'s str, u16)> {
        let mut found = Vec::new();
        for (file, module) in self.python.files() {
            for node in &module.calls {
                let Some(function) = module.tree.child(*node, "function") else {
                    continue;
                };
                let Some(port) = module.keyword(*node, "port") else {
                    continue;
                };
                let callee = self.python.value(PyAt {
                    file,
                    node: function,
                });
                if !matches!(callee, Found::Package("uvicorn", _)) {
                    continue;
                }
                // `8001` and the last number of `int(os.getenv("PORT", 8001))`.
                let numbers = module
                    .tree
                    .subtree(port)
                    .filter_map(|n| module.tree.text(n).trim_matches(['"', '\'']).parse().ok());
                found.extend(numbers.last().map(|p| (self.python.path(file), p)));
            }
        }
        found
    }

    /// The position of the parameter an argument fills.
    fn parameter(&self, function: PyAt, position: usize, keyword: Option<&str>) -> Option<usize> {
        let module = self.python.module(function.file)?;
        let tree = &module.tree;
        let list = tree.child(function.node, "parameters")?;
        let names: Vec<Option<&str>> = tree
            .children(list)
            .map(|p| module.name_of_parameter(p).map(|n| tree.text(n)))
            .collect();
        match keyword {
            Some(keyword) => names.iter().position(|n| *n == Some(keyword)),
            None => {
                let own = matches!(names.first(), Some(Some("self" | "cls")));
                let index = position + usize::from(own);
                names.get(index).copied().flatten().map(|_| index)
            }
        }
    }

    /// The servers, one for each Python project with an app.
    fn apps(&self, folders: &BTreeSet<&str>) -> Vec<FastApp> {
        let mut apps: Vec<FastApp> = Vec::new();
        let mut reached: HashSet<Key> = HashSet::new();
        let children: HashSet<PyAt> = self
            .calls
            .values()
            .flatten()
            .filter(|r| matches!(r.what, What::Member("mount")))
            .filter_map(|r| self.argument(r.call, 1, "app"))
            .filter_map(|at| self.view(at))
            .map(|(at, _)| at)
            .collect();
        let roots = self
            .made
            .iter()
            .filter(|(at, is_app)| **is_app && !children.contains(*at))
            .map(|(at, _)| *at);
        for root in roots {
            let folder = self.folder_of(root.file, folders);
            let i = self.app_in(&mut apps, folder);
            self.walk(root, &mut apps[i], &mut reached);
        }
        for app in &mut apps {
            app.apply_changes();
        }
        // What is registered and reaches no app belongs to a server all the same.
        let mut lost = self.unread.clone();
        for (key, calls) in &self.calls {
            let registers = calls.iter().any(|c| {
                matches!(c.what, What::Member(m) if VERBS.contains(&m)
                    || matches!(m, "api_route" | "add_api_route" | "include_router"))
            });
            // A parameter nobody is shown to fill counts when what is done with it is only done
            // with a router: `x.get("/a")` alone may read a dictionary.
            let is_router = key.1.is_none() || calls.iter().any(|c| self.only_on_a_router(c));
            if registers && is_router && !reached.contains(key) {
                lost.extend(calls.first().map(|c| c.call));
            }
        }
        lost.sort();
        for at in lost {
            if apps.is_empty() {
                let folder = self.folder_of(at.file, folders);
                self.app_in(&mut apps, folder);
            }
            open_around(&mut apps, self.python.path(at.file), &self.place(at));
        }
        apps
    }

    fn only_on_a_router(&self, registration: &Registration<'_>) -> bool {
        let What::Member(name) = &registration.what else {
            return false;
        };
        let call = registration.call;
        let decorates = self
            .python
            .module(call.file)
            .is_some_and(|m| m.tree.is(m.tree.parent(call.node), "decorator"));
        matches!(*name, "api_route" | "add_api_route" | "include_router")
            || decorates && VERBS.contains(name)
    }

    fn app_in(&self, apps: &mut Vec<FastApp>, folder: &str) -> usize {
        if let Some(i) = apps.iter().position(|a| a.folder == folder) {
            return i;
        }
        apps.push(FastApp {
            folder: folder.to_string(),
            routes: Vec::new(),
            opens: Vec::new(),
            ports: BTreeSet::new(),
            over_limit: 0,
            changes: Vec::new(),
        });
        apps.len() - 1
    }

    /// The nearest Python project around a file, or its own folder without one.
    fn folder_of<'f>(&self, file: PyFile, folders: &BTreeSet<&'f str>) -> &'f str
    where
        's: 'f,
    {
        let path = self.python.path(file);
        folders
            .iter()
            .filter(|f| within(path, f))
            .max_by_key(|f| f.len())
            .copied()
            .unwrap_or_else(|| directory_of(path))
    }

    fn place(&self, at: PyAt) -> Place {
        let (line, end_line) = self
            .python
            .module(at.file)
            .map_or((0, 0), |m| (m.tree.line(at.node), m.tree.end_line(at.node)));
        Place {
            file: self.python.path(at.file).to_string(),
            line,
            end_line,
        }
    }

    /// An argument by its position or its name.
    fn argument(&self, call: PyAt, position: usize, name: &str) -> Option<PyAt> {
        let module = self.python.module(call.file)?;
        let node = module
            .keyword(call.node, name)
            .or_else(|| module.arguments(call.node).get(position).copied())?;
        Some(PyAt {
            file: call.file,
            node,
        })
    }

    /// Whether a call may take `name` in a way that is not shown.
    fn hides(&self, call: PyAt) -> bool {
        self.python
            .module(call.file)
            .is_none_or(|m| m.takes_more(call.node))
    }

    fn shown(&self, at: Option<PyAt>) -> Shown {
        let Some(at) = at else {
            return Shown {
                pattern: Pattern::default(),
                whole: false,
            };
        };
        let PyText { start, whole } = self.python.string(at);
        let parsed = Pattern::parse(&start, Dialect::Braces).filter(|_| whole);
        if let Some(pattern) = parsed {
            return Shown {
                pattern,
                whole: true,
            };
        }
        // The segments before the first one that is not shown. The last one may go on.
        let mut known: Vec<&str> = start.split('/').collect();
        known.pop();
        let parts = known
            .into_iter()
            .filter(|s| !s.is_empty())
            .map_while(|s| Pattern::parse(s, Dialect::Braces))
            .flat_map(|p| p.0)
            .collect();
        Shown {
            pattern: Pattern(parts),
            whole: false,
        }
    }

    /// The prefix a call gives, and whether it is shown.
    fn prefix(&self, call: PyAt) -> Shown {
        let given = self.python.module(call.file).and_then(|m| {
            m.keyword(call.node, "prefix").map(|node| PyAt {
                file: call.file,
                node,
            })
        });
        match given {
            None => Shown {
                pattern: Pattern::default(),
                whole: !self.hides(call),
            },
            given => self.shown(given),
        }
    }

    /// Join everything below `root` into `app`.
    fn walk(&self, root: PyAt, app: &mut FastApp, reached: &mut HashSet<Key>) {
        let mut open = vec![((root, None), Pattern::default(), 0usize)];
        let mut visits = 0;
        while let Some((key, above, depth)) = open.pop() {
            reached.insert(key);
            visits += 1;
            if visits > MAX_VISITS || depth > MAX_MOUNTS {
                app.open(above, None);
                continue;
            }
            let mut starts = vec![above.clone()];
            if key.1.is_none() {
                starts = self.start(key.0, &above, app);
            }
            for above in starts {
                for registration in self.calls.get(&key).into_iter().flatten() {
                    self.effect(registration, &above, depth, app, &mut open, reached);
                }
            }
        }
    }

    /// Every router below `key` belongs to the app that is read.
    fn reach(&self, key: Key, reached: &mut HashSet<Key>) {
        let mut open = vec![key];
        while let Some(key) = open.pop() {
            if !reached.insert(key) {
                continue;
            }
            for registration in self.calls.get(&key).into_iter().flatten() {
                match &registration.what {
                    What::Hands(child) => open.push(*child),
                    What::Member("include_router") => {
                        let child = self.argument(registration.call, 0, "router");
                        open.extend(child.and_then(|r| self.view(r)));
                    }
                    _ => {}
                }
            }
        }
    }

    /// The prefixes a router or an app stands at by itself, with the pages an app adds.
    fn start(&self, made: PyAt, above: &Pattern, app: &mut FastApp) -> Vec<Pattern> {
        let place = || Some(self.place(made));
        let Some(module) = self.python.module(made.file) else {
            return Vec::new();
        };
        let below = if self.made.get(&made) == Some(&false) {
            above.join(&self.prefix(made).pattern)
        } else {
            above.clone()
        };
        app.set(&below, self.set(made), place());
        if self.is_own_class(made) {
            app.lost(&below, place());
        }
        if self.made.get(&made) == Some(&false) {
            let own = self.prefix(made);
            let all = above.join(&own.pattern);
            if own.whole {
                return vec![all];
            }
            app.open(all, place());
            return Vec::new();
        }
        let page = |name: &str| {
            module.keyword(made.node, name).map(|node| PyAt {
                file: made.file,
                node,
            })
        };
        let is_none = |at: &PyAt| self.python.kind(*at) == "none";
        let has_description = !page("openapi_url").is_some_and(|p| is_none(&p));
        for (name, standard) in [
            ("openapi_url", "openapi.json"),
            ("docs_url", "docs"),
            ("redoc_url", "redoc"),
        ] {
            let given = page(name);
            if !has_description || given.is_some_and(|p| is_none(&p)) {
                continue;
            }
            // One whose address is not shown is taken at its usual one: it is a page for people.
            let own = given.map(|p| self.shown(Some(p))).filter(|s| s.whole);
            let own = own.map_or_else(|| text(standard), |s| s.pattern);
            app.open(above.join(&own), place());
        }
        // Behind a proxy an app answers below its root path as well (read 2026-12-22 on
        // https://fastapi.tiangolo.com/advanced/behind-a-proxy/).
        let mut starts = vec![above.clone()];
        if let Some(root) = page("root_path") {
            let root = self.shown(Some(root));
            if root.whole && !root.pattern.0.is_empty() {
                starts.push(above.join(&root.pattern));
            } else if !root.whole {
                app.open(above.clone(), place());
            }
        }
        starts
    }

    fn effect(
        &self,
        registration: &Registration<'s>,
        above: &Pattern,
        depth: usize,
        app: &mut FastApp,
        open: &mut Vec<(Key, Pattern, usize)>,
        reached: &mut HashSet<Key>,
    ) {
        let call = registration.call;
        let place = || Some(self.place(call));
        let name = match &registration.what {
            What::Hands(key) => return open.push((*key, above.clone(), depth + 1)),
            What::Lost => return app.lost(above, place()),
            What::Metrics => {
                let given = self.python.module(call.file).and_then(|m| {
                    m.keyword(call.node, "endpoint").map(|node| PyAt {
                        file: call.file,
                        node,
                    })
                });
                let own = given.map_or_else(|| text("metrics"), |g| self.shown(Some(g)).pattern);
                return app.open(above.join(&own), place());
            }
            What::Member(name) => *name,
        };
        match name {
            "include_router" => {
                let prefix = self.prefix(call);
                let below = above.join(&prefix.pattern);
                app.set(&below, self.set(call), place());
                let child = self.argument(call, 0, "router").and_then(|r| self.view(r));
                match child {
                    Some(child) if prefix.whole => open.push((child, below, depth + 1)),
                    child => {
                        app.open(below, place());
                        // Its addresses are not known, but where they belong is.
                        if let Some(child) = child {
                            self.reach(child, reached);
                        }
                    }
                }
            }
            "mount" => {
                let path = self.shown(self.argument(call, 0, "path"));
                let below = above.join(&path.pattern);
                let mounted = self.argument(call, 1, "app");
                if mounted.is_some_and(|m| self.serves_files(m)) {
                    return;
                }
                match mounted.and_then(|a| self.view(a)) {
                    Some(child @ (_, None)) if path.whole => open.push((child, below, depth + 1)),
                    _ => app.open(below, place()),
                }
            }
            "middleware" | "add_middleware" => match self.in_front(call, name) {
                Some(changes) => app.changes.push((above.clone(), changes, false)),
                None => app.lost(above, place()),
            },
            // `app.frontend("/", directory="dist")` serves files after every route (read
            // 2026-12-22 on https://github.com/fastapi/fastapi/blob/master/fastapi/applications.py).
            "frontend"
            | "websocket"
            | "websocket_route"
            | "add_api_websocket_route"
            | "add_websocket_route"
            | "on_event"
            | "add_event_handler"
            | "exception_handler"
            | "add_exception_handler"
            | "openapi"
            | "setup"
            | "url_path_for" => {}
            name if VERBS.contains(&name)
                || matches!(name, "api_route" | "route" | "add_api_route" | "add_route") =>
            {
                self.route(call, name, above, app);
            }
            _ => app.lost(above, place()),
        }
    }

    /// `StaticFiles(directory="static")` serves files and answers no other address, as
    /// `express.static` does.
    fn serves_files(&self, mounted: PyAt) -> bool {
        let Found::Code(made) = self.python.value(mounted) else {
            return false;
        };
        let function = self
            .python
            .module(made.file)
            .and_then(|m| m.tree.child(made.node, "function"));
        function.is_some_and(|node| {
            let callee = PyAt {
                file: made.file,
                node,
            };
            matches!(self.python.value(callee), Found::Package(_, path)
                if path.last() == Some(&"StaticFiles"))
        })
    }

    fn route(&self, call: PyAt, name: &str, above: &Pattern, app: &mut FastApp) {
        let path = self.shown(self.argument(call, 0, "path"));
        let pattern = above.join(&path.pattern);
        if !path.whole {
            return app.open(pattern, Some(self.place(call)));
        }
        if app.routes.len() >= MAX_ROUTES {
            app.over_limit += 1;
            return;
        }
        let methods = match name {
            verb if VERBS.contains(&verb) => Methods::of([verb.to_ascii_uppercase().as_str()]),
            _ => self.methods(call, name),
        };
        let handler = self.handler(call, name);
        let (mut needs, mut gives) = shape::fields(self.python, call, handler, above);
        let set = self.set(call);
        let mut changes = set.changes;
        if handler.is_some_and(|h| self.is_wrapped(h)) {
            changes.needs = true;
            changes.gives = true;
        }
        changes.apply_to_fields(&mut needs, &mut gives);
        needs.complete &= !set.asks_more;
        app.routes.push(Route {
            pattern,
            methods,
            place: self.place(handler.unwrap_or(call)),
            needs,
            gives,
        });
    }

    /// `methods=["GET", "POST"]`; without it FastAPI answers GET.
    fn methods(&self, call: PyAt, name: &str) -> Methods {
        let Some(module) = self.python.module(call.file) else {
            return Methods::NotShown;
        };
        let Some(node) = module.keyword(call.node, "methods") else {
            // What Starlette's `route` answers depends on what it is given.
            let is_api = matches!(name, "api_route" | "add_api_route");
            return if is_api && !module.takes_more(call.node) {
                Methods::of(["GET"])
            } else {
                Methods::NotShown
            };
        };
        let at = PyAt {
            file: call.file,
            node,
        };
        let Found::Code(list) = self.python.value(at) else {
            return Methods::NotShown;
        };
        let (Some(module), true) = (
            self.python.module(list.file),
            matches!(self.python.kind(list), "list" | "set" | "tuple"),
        ) else {
            return Methods::NotShown;
        };
        let mut all = BTreeSet::new();
        for node in module.tree.children(list.node) {
            let text = self.python.string(PyAt {
                file: list.file,
                node,
            });
            if !text.whole {
                return Methods::NotShown;
            }
            all.insert(text.start.to_ascii_uppercase());
        }
        Methods::Of(all)
    }

    /// The function an address runs.
    fn handler(&self, call: PyAt, name: &str) -> Option<PyAt> {
        let module = self.python.module(call.file)?;
        let tree = &module.tree;
        if name.starts_with("add_") {
            let given = self.argument(call, 1, "endpoint")?;
            return match self.python.value(given) {
                Found::Code(f) if self.python.kind(f) == "function_definition" => Some(f),
                _ => None,
            };
        }
        let up = tree.parent(call.node);
        let definition = tree.child(
            tree.is(up, "decorator").then(|| tree.parent(up))?,
            "definition",
        )?;
        Some(PyAt {
            file: call.file,
            node: definition,
        })
    }

    /// What a middleware changes, or `None` when it may answer by itself.
    fn in_front(&self, call: PyAt, name: &str) -> Option<Changes> {
        let given = if name == "middleware" {
            Middleware::Function(self.handler(call, name)?)
        } else {
            let class = self.argument(call, 0, "middleware_class")?;
            let is_base = matches!(self.python.value(class), Found::Package(p, path)
                if p.starts_with("starlette") && path.last() == Some(&"BaseHTTPMiddleware"));
            if is_base {
                // `app.add_middleware(BaseHTTPMiddleware, dispatch=function)`.
                match self.python.value(self.argument(call, 1, "dispatch")?) {
                    Found::Code(f) if self.python.kind(f) == "function_definition" => {
                        Middleware::Function(f)
                    }
                    _ => return None,
                }
            } else {
                Middleware::Class(class)
            }
        };
        middleware::judge(self.python, given)
    }

    /// Whether the class of a router of the repository does more than bear a name.
    fn is_own_class(&self, made: PyAt) -> bool {
        let function = self
            .python
            .module(made.file)
            .and_then(|m| m.tree.child(made.node, "function"));
        let Some(node) = function else {
            return true;
        };
        match self.python.value(PyAt {
            file: made.file,
            node,
        }) {
            Found::Package(..) => false,
            Found::Code(class) => {
                let Some(module) = self.python.module(class.file) else {
                    return true;
                };
                let body = module.tree.child(class.node, "body");
                body.is_none_or(|b| {
                    module.tree.children(b).any(|n| {
                        let is_text = module.tree.is(n, "expression_statement")
                            && module
                                .tree
                                .children(n)
                                .all(|c| matches!(module.tree.kind(c), "string" | "ellipsis"));
                        !is_text && !module.tree.is(n, "pass_statement")
                    })
                })
            }
            _ => true,
        }
    }
}

impl FastApp {
    fn open(&mut self, below: Pattern, place: Option<Place>) {
        if self.opens.len() < MAX_ROUTES {
            self.opens
                .push(Opening::new(below, OpenReason::NotRead, place));
        }
    }

    /// Something that is not known happens to what stands at `below`.
    fn lost(&mut self, below: &Pattern, place: Option<Place>) {
        self.open(below.clone(), place);
        self.changes.push((below.clone(), Changes::ALL, true));
    }

    fn set(&mut self, below: &Pattern, set: Set, place: Option<Place>) {
        if set.opens {
            self.open(below.clone(), place);
        }
        self.changes
            .push((below.clone(), set.changes, set.asks_more));
    }

    fn apply_changes(&mut self) {
        // One entry for each path, so the work stays small when many calls change the same one.
        let mut all: Vec<(Pattern, Changes, bool)> = Vec::new();
        for (below, changes, asks_more) in std::mem::take(&mut self.changes) {
            if changes == Changes::default() && !asks_more {
                continue;
            }
            match all.iter_mut().find(|(b, ..)| *b == below) {
                Some(known) => {
                    known.1 = known.1.and(changes);
                    known.2 |= asks_more;
                }
                None => all.push((below, changes, asks_more)),
            }
        }
        for route in &mut self.routes {
            for (below, changes, asks_more) in &all {
                if route.pattern.may_lie_below(below) {
                    changes.apply(route);
                    route.needs.complete &= !asks_more;
                }
            }
        }
    }
}

fn text(one: &str) -> Pattern {
    Pattern(vec![Part::Text(one.to_string())])
}
