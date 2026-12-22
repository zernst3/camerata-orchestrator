//! Servers whose addresses are registered by calls: Express, Fastify and Hono.
//!
//! A router is the call that makes it, or the parameter a function takes it by. Registrations
//! and mounts are collected per router first and joined from the served app downwards afterwards,
//! so the order of the files plays no part. A registration that is not read is never dropped: it
//! makes the server open below the last known prefix.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use super::middleware::known_package;
use super::packages::Packages;
use super::pattern::{Dialect, Pattern};
use super::{OpenReason, Opening, Route};
use crate::client_server::limits::{MAX_FOLLOW, MAX_MOUNTS, MAX_ROUTES, MAX_VISITS};
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::{At, Outside, Program, Value};
use crate::client_server::text::{plain, Piece, Reader};
use crate::client_server::Place;
use crate::extract::resolver::directory_of;

mod effects;

use self::effects::Effect;

/// The framework of a router.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Kind {
    Express,
    Fastify,
    Hono,
}

impl Kind {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Kind::Express => "Express",
            Kind::Fastify => "Fastify",
            Kind::Hono => "Hono",
        }
    }

    fn dialect(self) -> Dialect {
        match self {
            Kind::Express => Dialect::Express,
            Kind::Fastify => Dialect::Fastify,
            Kind::Hono => Dialect::Hono,
        }
    }
}

/// A router: the call that makes it, or a parameter of a function (or a key of one).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct Key<'s> {
    at: At,
    param: Option<(usize, Vec<&'s str>)>,
}

/// A router as an expression shows it.
#[derive(Debug, Clone)]
struct View<'s> {
    key: Key<'s>,
    /// `new Hono().basePath("/api")`.
    prefix: Pattern,
    /// `app.route("/x")` of Express: the address of the calls on it.
    route: Option<At>,
}

/// An address as far as the code shows it.
#[derive(Debug, Clone)]
enum Shown {
    Whole(Pattern),
    /// Everything below this may be meant.
    Start(Pattern),
}

#[derive(Debug)]
struct Made {
    kind: Kind,
    /// `express()`, `fastify()` and a Hono that is served, and not a part to be mounted.
    is_app: bool,
}

/// One call on a router.
#[derive(Debug)]
struct Registration<'s> {
    view: View<'s>,
    call: At,
    what: What<'s>,
}

#[derive(Debug)]
enum What<'s> {
    Member(&'s str),
    /// The router is handed to a function of the repository.
    Hands(Key<'s>),
    /// The router is handed to code that is not shown.
    Lost,
}

/// One server: the app and everything mounted on it.
#[derive(Debug)]
pub(crate) struct Server {
    pub(crate) kind: Kind,
    /// The folder of its package.
    pub(crate) folder: String,
    pub(crate) routes: Vec<Route>,
    pub(crate) opens: Vec<Opening>,
    /// Routes past the limit.
    pub(crate) over_limit: usize,
}

pub(crate) struct Routers<'p, 's> {
    program: &'p Program<'s>,
    made: HashMap<Key<'s>, Made>,
    calls: HashMap<Key<'s>, Vec<Registration<'s>>>,
    served: HashSet<Key<'s>>,
    /// Files with a registration on something that is not known to be a router.
    unread: Vec<At>,
    /// The router behind each call of a chain.
    chains: RefCell<HashMap<At, Option<View<'s>>>>,
}

/// Functions that stand in front of one address.
const MAX_IN_FRONT: usize = 100;

const VERBS: [&str; 9] = [
    "get", "post", "put", "patch", "delete", "del", "head", "options", "all",
];

/// Functions that take a router and add no address to it.
const HARMLESS_TAKERS: [&str; 17] = [
    "createServer",
    "serve",
    "handle",
    "log",
    "info",
    "debug",
    "createAdaptorServer",
    "setupExpressErrorHandler",
    "setupFastifyErrorHandler",
    "serverless",
    "serverlessExpress",
    "awsLambdaFastify",
    "supertest",
    "request",
    "Promise.resolve",
    "resolve",
    "testClient",
];

impl<'p, 's> Routers<'p, 's> {
    pub(crate) fn read(program: &'p Program<'s>) -> Self {
        let mut found = Routers {
            program,
            made: HashMap::new(),
            calls: HashMap::new(),
            served: HashSet::new(),
            unread: Vec::new(),
            chains: RefCell::default(),
        };
        let files: Vec<_> = program
            .files()
            .map(|(id, m)| (id, m.calls.clone()))
            .collect();
        for (file, calls) in files {
            // `src/setupProxy.js` of Create React App says where its development server sends
            // requests. It is a setting of the app and no server.
            if is_dev_proxy(program.path(file)) {
                continue;
            }
            for node in calls {
                found.read_call(At { file, node });
            }
            found.read_served(file);
        }
        found
    }

    fn read_call(&mut self, call: At) {
        let program = self.program;
        if let Some((kind, is_app)) = created(program, call) {
            let key = Key {
                at: call,
                param: None,
            };
            self.made.insert(key, Made { kind, is_app });
            return;
        }
        let Some(module) = program.module(call.file) else {
            return;
        };
        let here = |node| At {
            file: call.file,
            node,
        };
        let arguments = module.arguments(call.node);
        let member = member_of(program, call);
        if let Some((object, name)) = member {
            if let Some(view) = self.view(object, MAX_FOLLOW) {
                let key = view.key.clone();
                self.calls.entry(key).or_default().push(Registration {
                    view,
                    call,
                    what: What::Member(name),
                });
                return;
            }
            if self.looks_registered(object, name, &arguments, call) {
                self.unread.push(call);
            }
        }
        let callee = program.callee(call);
        for (index, argument) in arguments.iter().enumerate() {
            for (path, given) in handed(program, here(*argument)) {
                let Some(view) = self.view(given, MAX_FOLLOW) else {
                    continue;
                };
                let what = match callee {
                    Some(function) => What::Hands(Key {
                        at: function,
                        param: Some((index, path)),
                    }),
                    None => {
                        let written = module
                            .tree
                            .child(call.node, "function")
                            .or_else(|| module.tree.child(call.node, "constructor"))
                            .map_or("", |f| module.tree.text(f));
                        let last = written.rsplit('.').next().unwrap_or(written);
                        // `require("@cypress/code-coverage/middleware/express")(app)`.
                        let function = module.tree.child(call.node, "function");
                        let known = function.is_some_and(|f| {
                            matches!(program.value(here(f)), Value::Outside(o) if known_package(o.specifier))
                        });
                        if known {
                            continue;
                        }
                        if HARMLESS_TAKERS.contains(&last) {
                            self.served.insert(view.key);
                            continue;
                        }
                        What::Lost
                    }
                };
                let key = view.key.clone();
                self.calls
                    .entry(key)
                    .or_default()
                    .push(Registration { view, call, what });
            }
        }
    }

    /// A Hono that is exported as the file's default or whose `fetch` is handed on is served.
    fn read_served(&mut self, file: crate::client_server::syntax::FileId) {
        let Some(module) = self.program.module(file) else {
            return;
        };
        let tree = &module.tree;
        let mut found = Vec::new();
        for node in tree.subtree(tree.root()) {
            let object = match tree.kind(node) {
                "member_expression"
                    if tree
                        .child(node, "property")
                        .is_some_and(|p| tree.text(p) == "fetch") =>
                {
                    tree.child(node, "object")
                }
                "export_statement" => tree.child(node, "value"),
                _ => None,
            };
            if let Some(node) = object {
                found.extend(self.view(At { file, node }, MAX_FOLLOW).map(|v| v.key));
            }
        }
        self.served.extend(found);
    }

    /// The router behind an expression.
    fn view(&self, at: At, left: usize) -> Option<View<'s>> {
        let left = left.checked_sub(1)?;
        let program = self.program;
        match program.value(at) {
            Value::Code(node) if program.kind(node) == "call_expression" => {
                if created(program, node).is_some() {
                    return Some(View::of(node));
                }
                if member_of(program, node).is_some() {
                    return self.chained(node, left);
                }
                let function = program.callee(node)?;
                let returns = program.returns(function);
                let [only] = returns.as_slice() else {
                    return None;
                };
                let view = self.view(*only, left)?;
                match &view.key.param {
                    // `withAuth(router)` gives back what it was given.
                    Some((index, path)) if view.key.at == function && path.is_empty() => {
                        let module = program.module(node.file)?;
                        let argument = *module.arguments(node.node).get(*index)?;
                        self.view(
                            At {
                                file: node.file,
                                node: argument,
                            },
                            left,
                        )
                    }
                    _ => Some(view),
                }
            }
            Value::Code(node) if created(program, node).is_some() => Some(View::of(node)),
            Value::Param(file, param) => Some(View {
                key: Key {
                    at: At {
                        file,
                        node: param.function,
                    },
                    param: Some((param.index, param.path)),
                },
                prefix: Pattern::default(),
                route: None,
            }),
            // `this.app`, set once in the constructor.
            Value::Unknown => self.view(program.field_value(at)?, left),
            _ => None,
        }
    }

    /// The router behind the last call of a chain such as `new Hono().get(...).post(...)`.
    ///
    /// The chain is walked down to its start in a loop, so its length has no limit, and each of
    /// its calls is kept: every call of a chain asks for the router, and without that a chain of
    /// `n` calls would take `n * n` steps.
    fn chained(&self, last: At, left: usize) -> Option<View<'s>> {
        let mut links = Vec::new();
        let mut at = last;
        let mut view = loop {
            if let Some(known) = self.chains.borrow().get(&at) {
                break known.clone();
            }
            self.program.work.add(1);
            let Some((object, member)) = member_of(self.program, at) else {
                break self.view(at, left);
            };
            links.push((at, member));
            let goes_on = self.program.kind(object) == "call_expression"
                && created(self.program, object).is_none();
            if !goes_on {
                break self.view(object, left);
            }
            at = object;
        };
        while let Some((call, member)) = links.pop() {
            view = view.and_then(|v| self.linked(v, call, member));
            self.chains.borrow_mut().insert(call, view.clone());
        }
        view
    }

    /// `router.get(...)`, `app.basePath("/x")`: most calls on a router give the router back.
    fn linked(&self, mut view: View<'s>, call: At, member: &str) -> Option<View<'s>> {
        let module = self.program.module(call.file)?;
        let arguments: Vec<At> = module
            .arguments(call.node)
            .into_iter()
            .map(|node| At {
                file: call.file,
                node,
            })
            .collect();
        match member {
            "basePath" => match self.paths(*arguments.first()?, Dialect::Hono).as_slice() {
                [Shown::Whole(prefix)] => {
                    view.prefix = view.prefix.join(prefix);
                    Some(view)
                }
                _ => None,
            },
            "route" if arguments.len() == 1 => {
                view.route = Some(*arguments.first()?);
                Some(view)
            }
            "use" | "route" | "on" | "register" | "withTypeProvider" | "onError" | "notFound"
            | "openapi" | "set" | "enable" | "disable" | "ready" | "after" | "param" => Some(view),
            m if VERBS.contains(&m) => Some(view),
            _ => None,
        }
    }

    /// Whether a call reads as `x.get("/orders", handler)` though nobody knows what `x` is.
    fn looks_registered(
        &self,
        object: At,
        name: &str,
        arguments: &[crate::client_server::syntax::tree::NodeId],
        call: At,
    ) -> bool {
        let program = self.program;
        let registers = VERBS.contains(&name) || matches!(name, "use" | "register" | "route");
        let (Some(first), Some(last), true) = (arguments.first(), arguments.last(), registers)
        else {
            return false;
        };
        if arguments.len() < 2 {
            return false;
        }
        let here = |node| At {
            file: call.file,
            node,
        };
        let is_path = Reader::new(program)
            .read(here(*first))
            .iter()
            .any(|t| matches!(t.first(), Some(Piece::Text(t)) if t.starts_with('/')));
        let handles = match program.value(here(*last)) {
            Value::Code(at) => is_function(program.kind(at)) || program.kind(at) == "array",
            Value::Outside(_) => true,
            _ => false,
        };
        // Test servers register the same way and answer nobody (`http.get("/x", ...)` of msw).
        let is_other = matches!(program.value(object), Value::Outside(_));
        is_path && handles && !is_other
    }

    /// The addresses an argument names: a text, or a list of them.
    fn paths(&self, at: At, dialect: Dialect) -> Vec<Shown> {
        if let Value::Code(list) = self.program.value(at) {
            if self.program.kind(list) == "array" {
                let Some(module) = self.program.module(list.file) else {
                    return vec![Shown::Start(Pattern::default())];
                };
                return module
                    .tree
                    .children(list.node)
                    .flat_map(|node| {
                        self.one_path(
                            At {
                                file: list.file,
                                node,
                            },
                            dialect,
                        )
                    })
                    .collect();
            }
        }
        self.one_path(at, dialect)
    }

    fn one_path(&self, at: At, dialect: Dialect) -> Vec<Shown> {
        shown_paths(self.program, at, dialect)
    }

    /// Whether an argument stands for an address: a text, a list of texts or a pattern.
    fn is_path(&self, at: At) -> bool {
        let program = self.program;
        match program.value(at) {
            Value::Code(node) => match program.kind(node) {
                "string" | "template_string" | "regex" | "binary_expression" => true,
                "array" => program.module(node.file).is_some_and(|m| {
                    m.tree
                        .children(node.node)
                        .all(|c| matches!(m.tree.kind(c), "string" | "template_string" | "regex"))
                }),
                "member_expression" => true,
                _ => false,
            },
            // `use(path, router)` in a loop: what is not shown may be either; it is read as an
            // address when more follows.
            _ => false,
        }
    }

    /// The servers, one for each package that has a served app, with those routers left out that
    /// `used` already serves inside another framework.
    pub(crate) fn servers(&self, packages: &Packages, used: &HashSet<Key<'s>>) -> Vec<Server> {
        let mut servers: Vec<Server> = Vec::new();
        let mut reached: HashSet<Key<'s>> = used.clone();
        let mut children: HashSet<Key<'s>> = HashSet::new();
        for calls in self.calls.values() {
            for call in calls {
                children.extend(self.children_of(call));
            }
        }
        let mut roots: Vec<(&Key<'s>, &Made)> = self
            .made
            .iter()
            .filter(|(key, made)| {
                let is_root = made.is_app || self.served.contains(*key);
                is_root && !children.contains(*key) && !used.contains(*key)
            })
            .collect();
        roots.sort_by_key(|(key, _)| *key);
        for (key, made) in roots {
            let folder = packages
                .folder_of(self.program.path(key.at.file))
                .to_string();
            let i = match servers.iter().position(|s| s.folder == folder) {
                Some(i) => i,
                None => {
                    servers.push(Server {
                        kind: made.kind,
                        folder,
                        routes: Vec::new(),
                        opens: Vec::new(),
                        over_limit: 0,
                    });
                    servers.len() - 1
                }
            };
            self.walk(key, made.kind, &mut servers[i], &mut reached);
        }
        // What is registered and reaches no served app belongs to a server all the same.
        let mut lost: Vec<At> = self.unread.clone();
        for (key, calls) in &self.calls {
            let registers = calls.iter().any(|c| self.registers(c));
            let hinted = match (&key.param, self.made.get(key)) {
                (None, made) => made.is_some(),
                (Some(_), _) => self.is_router_parameter(key),
            };
            if registers && hinted && !reached.contains(key) {
                lost.push(calls.first().map_or(key.at, |c| c.call));
            }
        }
        lost.sort();
        for at in lost {
            let path = self.program.path(at.file);
            let folder = packages.folder_of(path);
            let opening = Opening::new(
                Pattern::default(),
                OpenReason::NotRead,
                Some(Place::of(self.program, at)),
            );
            match servers.iter_mut().find(|s| s.folder == folder) {
                Some(server) => server.opens.push(opening),
                None => {
                    // The package names no framework: `cache.get("/x", load)` is no server.
                    let kind = packages.of(path).and_then(|p| {
                        [Kind::Express, Kind::Fastify, Kind::Hono]
                            .into_iter()
                            .find(|k| p.uses.contains(&k.name().to_lowercase()))
                    });
                    let known = self.made.keys().any(|k| k.at.file == at.file);
                    if let Some(kind) = kind.or(known.then_some(Kind::Express)) {
                        servers.push(Server {
                            kind,
                            folder: folder.to_string(),
                            routes: Vec::new(),
                            opens: vec![opening],
                            over_limit: 0,
                        });
                    }
                }
            }
        }
        servers
    }

    /// The routes of a Hono app that another server hands its requests to.
    pub(crate) fn inside(&self, app: At, used: &mut HashSet<Key<'s>>) -> Option<Server> {
        let view = self.view(app, MAX_FOLLOW)?;
        let made = self.made.get(&view.key)?;
        let mut server = Server {
            kind: made.kind,
            folder: directory_of(self.program.path(app.file)).to_string(),
            routes: Vec::new(),
            opens: Vec::new(),
            over_limit: 0,
        };
        self.walk(&view.key, made.kind, &mut server, used);
        Some(server)
    }

    fn registers(&self, call: &Registration<'s>) -> bool {
        match call.what {
            What::Member(name) => {
                VERBS.contains(&name)
                    || matches!(
                        name,
                        "use" | "route" | "register" | "on" | "openapi" | "mount"
                    )
            }
            What::Hands(_) | What::Lost => false,
        }
    }

    /// Whether a parameter is a router by its type or its name.
    fn is_router_parameter(&self, key: &Key<'s>) -> bool {
        let Some((index, path)) = &key.param else {
            return false;
        };
        let Some(module) = self.program.module(key.at.file) else {
            return false;
        };
        let tree = &module.tree;
        let parameter = tree
            .child(key.at.node, "parameters")
            .and_then(|list| tree.children(list).nth(*index))
            .or_else(|| tree.child(key.at.node, "parameter"));
        let written = parameter.map_or("", |p| tree.text(p));
        let name = path
            .last()
            .copied()
            .unwrap_or_else(|| written.split([':', '?', ' ', '=']).next().unwrap_or(""));
        if !path.is_empty() {
            // The type of the parameter says nothing about one key of it.
            return matches!(name, "app" | "router" | "server" | "fastify");
        }
        matches!(
            name,
            "app" | "router" | "server" | "fastify" | "instance" | "api" | "hono"
        ) || ["Express", "Router", "Fastify", "Hono", "Application"]
            .iter()
            .any(|t| {
                written
                    .split_once(':')
                    .is_some_and(|(_, kind)| kind.contains(t))
            })
    }

    fn children_of(&self, call: &Registration<'s>) -> Vec<Key<'s>> {
        let mut found = Vec::new();
        match &call.what {
            What::Hands(key) => found.push(key.clone()),
            What::Member("use" | "route" | "register") => {
                if let Some(module) = self.program.module(call.call.file) {
                    for node in module.arguments(call.call.node) {
                        let at = At {
                            file: call.call.file,
                            node,
                        };
                        found.extend(self.view(at, MAX_FOLLOW).map(|v| v.key));
                    }
                }
            }
            _ => {}
        }
        found
    }

    /// Whether `front` is registered before `call`. The last call of a chain stands around the ones
    /// before it, so the end tells. In two files the code does not show it: then it may be.
    fn precedes(&self, front: &Registration<'s>, call: &Registration<'s>) -> bool {
        let end = |at: At| {
            let module = self.program.module(at.file);
            module.map_or(0, |m| m.tree.span(at.node).1)
        };
        front.call.file != call.call.file || end(front.call) < end(call.call)
    }

    /// Join everything below `root` into `server`.
    fn walk(
        &self,
        root: &Key<'s>,
        kind: Kind,
        server: &mut Server,
        reached: &mut HashSet<Key<'s>>,
    ) {
        let start = (root.clone(), kind, Pattern::default(), 0usize, Vec::new());
        let mut open: Vec<(_, _, _, _, Vec<(Pattern, At)>)> = vec![start];
        let mut visits = 0;
        while let Some((key, kind, prefix, depth, fronts)) = open.pop() {
            reached.insert(key.clone());
            visits += 1;
            if visits > MAX_VISITS || depth > MAX_MOUNTS {
                server
                    .opens
                    .push(Opening::new(prefix, OpenReason::NotRead, None));
                continue;
            }
            let calls = self.calls.get(&key).map_or(&[][..], Vec::as_slice);
            let mut own: Vec<(&Registration<'s>, Pattern, At)> = Vec::new();
            for call in calls {
                let prefix = prefix.join(&call.view.prefix);
                let more = self.in_front(call, kind).into_iter();
                own.extend(more.map(|(below, at)| (call, prefix.join(&below), at)));
                if own.len() + fronts.len() > MAX_IN_FRONT {
                    own.truncate(MAX_IN_FRONT);
                    let place = Some(Place::of(self.program, call.call));
                    server
                        .opens
                        .push(Opening::new(prefix, OpenReason::NotRead, place));
                    break;
                }
            }
            for call in calls {
                let prefix = prefix.join(&call.view.prefix);
                let earlier = own
                    .iter()
                    .filter(|(front, _, _)| self.precedes(front, call));
                let mut fronts = fronts.clone();
                fronts.extend(earlier.map(|(_, below, at)| (below.clone(), *at)));
                fronts.truncate(MAX_IN_FRONT);
                for effect in self.effects(call, kind) {
                    match effect {
                        Effect::Route(mut route) => {
                            if server.routes.len() >= MAX_ROUTES {
                                server.over_limit += 1;
                                continue;
                            }
                            route.pattern = prefix.join(&route.pattern);
                            let before = fronts.iter().filter(|(b, _)| route.pattern.is_below(b));
                            route.in_front = before
                                .map(|(_, at)| *at)
                                .filter(|at| !holds(self.program, route.call, *at))
                                .collect();
                            server.routes.push(route);
                        }
                        Effect::Mount { below, child } => {
                            let kind = self.made.get(&child).map_or(kind, |m| m.kind);
                            let below = prefix.join(&below);
                            open.push((child, kind, below, depth + 1, fronts.clone()));
                        }
                        Effect::Open { below, why } => server.opens.push(Opening::new(
                            prefix.join(&below),
                            why,
                            Some(Place::of(self.program, call.call)),
                        )),
                    }
                }
            }
        }
    }
}

/// Whether the call that registers an address is the one that `at` is an argument of: a handler of
/// `app.use` that answers does not stand in front of itself.
fn holds(program: &Program<'_>, call: Option<At>, at: At) -> bool {
    call.filter(|call| call.file == at.file)
        .is_some_and(|call| {
            // The calls before it in a chain stand inside the call as well, and not in its arguments.
            program.module(call.file).is_some_and(|m| {
                let arguments = m.tree.child(call.node, "arguments");
                arguments.is_some_and(|a| m.tree.holds(a, at.node))
            })
        })
}

impl View<'_> {
    fn of(at: At) -> Self {
        View {
            key: Key { at, param: None },
            prefix: Pattern::default(),
            route: None,
        }
    }
}

/// The addresses a text may be, in the framework's signs.
fn shown_paths(program: &Program<'_>, at: At, dialect: Dialect) -> Vec<Shown> {
    Reader::new(program)
        .read(at)
        .iter()
        .map(|text| {
            let whole = plain(text).and_then(|t| Pattern::parse(&t, dialect));
            match whole {
                Some(pattern) => Shown::Whole(pattern),
                None => Shown::Start(known_start(text, dialect)),
            }
        })
        .collect()
}

/// The segments of a text that are shown for sure, up to its first hole or unread sign.
pub(crate) fn known_start(text: &[Piece<'_>], dialect: Dialect) -> Pattern {
    let Some(Piece::Text(start)) = text.first() else {
        return Pattern::default();
    };
    let mut known = Vec::new();
    let mut segments: Vec<&str> = start.split('/').collect();
    // The last one may go on in the hole.
    if text.len() > 1 {
        segments.pop();
    }
    for segment in segments.into_iter().filter(|s| !s.is_empty()) {
        match Pattern::parse(segment, dialect) {
            Some(one) => known.extend(one.0),
            None => break,
        }
    }
    Pattern(known)
}

/// Whether a file is `src/setupProxy.js`, which Create React App reads by its name.
pub(crate) fn is_dev_proxy(path: &str) -> bool {
    path == "src/setupProxy.js" || path.ends_with("/src/setupProxy.js")
}

/// The object and the member of a call `object.member(...)`.
fn member_of<'s>(program: &Program<'s>, call: At) -> Option<(At, &'s str)> {
    crate::client_server::app::request::member_call(program, call)
}

/// The routers an argument hands on: itself, or the values of an object written on the spot.
fn handed<'s>(program: &Program<'s>, argument: At) -> Vec<(Vec<&'s str>, At)> {
    let mut out = vec![(Vec::new(), argument)];
    let Some(module) = program.module(argument.file) else {
        return out;
    };
    let tree = &module.tree;
    if tree.is(argument.node, "object") {
        for member in tree.children(argument.node).take(MAX_FOLLOW) {
            let here = |node| At {
                file: argument.file,
                node,
            };
            match tree.kind(member) {
                "shorthand_property_identifier" => {
                    out.push((vec![tree.text(member)], here(member)));
                }
                "pair" => {
                    if let (Some(key), Some(value)) =
                        (tree.child(member, "key"), tree.child(member, "value"))
                    {
                        if tree.is(value, "identifier") {
                            out.push((
                                vec![crate::client_server::syntax::plain_key(tree.text(key))],
                                here(value),
                            ));
                        }
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// The framework of the router a call makes, and whether it is an app of its own.
fn created(program: &Program<'_>, call: At) -> Option<(Kind, bool)> {
    let module = program.module(call.file)?;
    let is_new = match module.tree.kind(call.node) {
        "call_expression" => false,
        "new_expression" => true,
        _ => return None,
    };
    let field = if is_new { "constructor" } else { "function" };
    let made_by = module.tree.child(call.node, field)?;
    let Value::Outside(Outside { specifier, path }) = program.value(At {
        file: call.file,
        node: made_by,
    }) else {
        return None;
    };
    let path = match path.as_slice() {
        ["default", rest @ ..] => rest,
        all => all,
    };
    match (specifier, path) {
        ("express", []) if !is_new => Some((Kind::Express, true)),
        ("express", ["Router"]) | ("express-promise-router", []) => Some((Kind::Express, false)),
        ("fastify", [] | ["fastify" | "Fastify"]) if !is_new => Some((Kind::Fastify, true)),
        ("hono" | "hono/quick" | "hono/tiny", ["Hono"])
        | ("@hono/zod-openapi", ["OpenAPIHono"]) => Some((Kind::Hono, false)),
        _ => None,
    }
}
