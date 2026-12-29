//! Servers whose addresses are registered by calls: Express, Fastify and Hono.
//!
//! A router is the call that makes it, or the parameter a function takes it by. Registrations
//! and mounts are collected per router first and joined from the served app downwards afterwards,
//! so the order of the files plays no part. A registration that is not read is never dropped: it
//! makes the server open below the last known prefix.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use super::middleware::known::known_package;
use super::middleware::Changes;
use super::pattern::{Dialect, Pattern};
use super::{Opening, Route};
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::{At, Program, Value};
use crate::client_server::text::{plain, Piece, Reader};

mod audit;
mod effects;
mod forms;
mod hooks;
mod join;
mod listeners;
mod listens;
mod plugins;
mod served;

use self::effects::Effect;
use self::forms::{created, decoration, handed};
pub(crate) use self::forms::{is_dev_proxy, reads_options};
use self::listeners::raw_server;
use self::served::only_serves;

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
    /// What stands in front of the addresses below a pattern may change about them.
    changes: Vec<(Pattern, Changes)>,
    /// Routes past the limit.
    pub(crate) over_limit: usize,
}

impl Server {
    fn new(kind: Kind, folder: &str) -> Self {
        Server {
            kind,
            folder: folder.to_string(),
            routes: Vec::new(),
            opens: Vec::new(),
            changes: Vec::new(),
            over_limit: 0,
        }
    }

    /// Say of each route what is no longer shown because of what stands in front of it.
    fn settle(&mut self) {
        // Many registrations change the same thing: each pattern is looked at once.
        let mut changes: HashMap<Pattern, Changes> = HashMap::new();
        for (below, more) in std::mem::take(&mut self.changes) {
            let known = changes.entry(below).or_default();
            *known = known.and(more);
        }
        for route in &mut self.routes {
            for (below, more) in &changes {
                if route.pattern.may_lie_below(below) {
                    more.apply(route);
                }
            }
        }
    }
}

pub(crate) struct Routers<'p, 's> {
    program: &'p Program<'s>,
    made: HashMap<Key<'s>, Made>,
    calls: HashMap<Key<'s>, Vec<Registration<'s>>>,
    served: HashSet<Key<'s>>,
    /// Files with a registration on something that is not known to be a router.
    unread: Vec<At>,
    /// Every call that is read as something done to a router.
    read: HashSet<At>,
    /// What the app puts on its server under a name: `fastify.decorate("authorize", check)`.
    decorations: HashMap<&'s str, Vec<At>>,
    /// Functions given to `http.createServer`: they get each request first.
    raw: Vec<At>,
    /// `express.response.json = ...`: the answers of every app are made from it.
    changes_express: bool,
    /// Calls that give such a server a function that is not shown.
    listened: Vec<At>,
    /// What is done to a router and is not read, kept because one router may be mounted often.
    audits: RefCell<HashMap<Key<'s>, Vec<Effect<'s>>>>,
    /// The router behind each call of a chain.
    chains: RefCell<HashMap<At, Option<View<'s>>>>,
}

pub(super) const VERBS: [&str; 9] = [
    "get", "post", "put", "patch", "delete", "del", "head", "options", "all",
];

/// Whether a call of this member gives the router back.
fn gives_router_back(member: &str) -> bool {
    VERBS.contains(&member)
        || matches!(
            member,
            "use"
                | "route"
                | "on"
                | "register"
                | "withTypeProvider"
                | "onError"
                | "notFound"
                | "openapi"
                | "set"
                | "enable"
                | "disable"
                | "ready"
                | "after"
                | "param"
        )
}

impl<'p, 's> Routers<'p, 's> {
    pub(crate) fn read(program: &'p Program<'s>) -> Self {
        let mut found = Routers {
            program,
            made: HashMap::new(),
            calls: HashMap::new(),
            served: HashSet::new(),
            unread: Vec::new(),
            read: HashSet::new(),
            raw: Vec::new(),
            changes_express: false,
            listened: Vec::new(),
            decorations: HashMap::new(),
            audits: RefCell::default(),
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
        if let Some((name, value)) = decoration(program, call) {
            self.decorations.entry(name).or_default().push(value);
        }
        let arguments = module.arguments(call.node);
        let member = member_of(program, call);
        if let Some((object, name)) = member {
            if let Some(view) = self.view(object, MAX_FOLLOW) {
                let key = view.key.clone();
                // What stands around `app.fetch(request)` is looked at on its own.
                if !matches!(name, "fetch" | "handle") {
                    self.read.insert(call);
                }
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
        self.raw.extend(raw_server(program, call));
        self.read_listener(call);
        let callee = program.callee(call);
        for (index, argument) in arguments.iter().enumerate() {
            for (path, given) in handed(program, here(*argument)) {
                let Some(view) = self.view(given, MAX_FOLLOW) else {
                    continue;
                };
                self.read.insert(call);
                let what = match callee {
                    Some(function) => What::Hands(Key {
                        at: function,
                        param: Some((index, path)),
                    }),
                    None => {
                        // `require("@cypress/code-coverage/middleware/express")(app)`.
                        let function = module.tree.child(call.node, "function");
                        let known = function.is_some_and(|f| {
                            matches!(program.value(here(f)), Value::Outside(o) if known_package(&o))
                        });
                        if known {
                            continue;
                        }
                        if only_serves(program, call) {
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
                "assignment_expression" => {
                    self.changes_express |= tree
                        .child(node, "left")
                        .is_some_and(|left| self.is_part_of_express(At { file, node: left }));
                    None
                }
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

    /// `express.response.json` and `express.request`.
    fn is_part_of_express(&self, written: At) -> bool {
        let Some(module) = self.program.module(written.file) else {
            return false;
        };
        let tree = &module.tree;
        let mut node = module.bare(written.node);
        let mut of_prototype = false;
        for _ in 0..MAX_FOLLOW {
            let Some(object) = tree.child(node, "object") else {
                break;
            };
            let key = tree.child(node, "property").map_or("", |p| tree.text(p));
            of_prototype = matches!(key, "request" | "response");
            node = module.bare(object);
        }
        let at = At {
            file: written.file,
            node,
        };
        of_prototype
            && matches!(self.program.value(at), Value::Outside(o) if o.specifier == "express")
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
            m if gives_router_back(m) => Some(view),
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

/// The object and the member of a call `object.member(...)`.
fn member_of<'s>(program: &Program<'s>, call: At) -> Option<(At, &'s str)> {
    crate::client_server::app::request::member_call(program, call)
}
