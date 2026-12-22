//! What each call on a router does to its server: it adds addresses, mounts another router or
//! opens the server where it is not read.

use std::collections::BTreeSet;

use super::audit::is_quiet;
use super::{member_of, shown_paths, Key, Kind, Registration, Routers, Shown, View, What, VERBS};
use crate::client_server::app::slot::{slot, Slot};
use crate::client_server::fields::Fields;
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::server::handler;
use crate::client_server::server::middleware::front::front;
use crate::client_server::server::middleware::known::known_package;
use crate::client_server::server::middleware::{judge, Changes, Verdict};
use crate::client_server::server::pattern::{Dialect, Part, Pattern};
use crate::client_server::server::reply::Style;
use crate::client_server::server::{Methods, OpenReason, Route};
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::{At, Program, Value};
use crate::client_server::text::{plain, Reader};
use crate::client_server::Place;

/// What a call on a router does to the server.
#[derive(Debug, Clone)]
pub(super) enum Effect<'s> {
    Route(Route),
    Mount {
        below: Pattern,
        child: Key<'s>,
    },
    /// The server may answer more there.
    Open {
        below: Pattern,
        why: OpenReason,
        /// The code that is not read, where it is not the call itself.
        at: Option<At>,
    },
    /// What the routes there get or give may be changed on the way.
    Changed {
        below: Pattern,
        changes: Changes,
    },
}

impl<'s> Effect<'s> {
    fn open(below: Pattern) -> Self {
        Effect::Open {
            below,
            why: OpenReason::NotRead,
            at: None,
        }
    }

    fn changed(changes: Changes) -> Vec<Self> {
        vec![Effect::Changed {
            below: Pattern::default(),
            changes,
        }]
    }

    fn mount(below: &Pattern, view: View<'s>) -> Self {
        // The registrations of a router with a `basePath` carry it themselves.
        Effect::Mount {
            below: below.clone(),
            child: view.key,
        }
    }
}

impl<'s> Routers<'_, 's> {
    pub(super) fn effects(&self, call: &Registration<'s>, kind: Kind) -> Vec<Effect<'s>> {
        let name = match &call.what {
            What::Hands(key) => {
                return vec![Effect::Mount {
                    below: Pattern::default(),
                    child: key.clone(),
                }]
            }
            What::Lost => {
                return Effect::lost(Pattern::default(), OpenReason::NotRead, None);
            }
            What::Member(name) => *name,
        };
        let Some(module) = self.program.module(call.call.file) else {
            return Vec::new();
        };
        let arguments: Vec<At> = module
            .arguments(call.call.node)
            .into_iter()
            .map(|node| At {
                file: call.call.file,
                node,
            })
            .collect();
        match name {
            "use" => self.used(&arguments, kind, call.call),
            "route" => self.routed(&arguments, kind, call.call),
            "register" => self.registered(&arguments),
            "mount" => self.opened(arguments.first(), kind),
            "openapi" => self.described(&arguments, call.call),
            "on" if kind == Kind::Hono => self.listed(&arguments, call.call),
            "setNotFoundHandler" | "notFound" => self.fallback(arguments.last(), kind, call.call),
            "addHook" => self.hooked(&arguments),
            "setValidatorCompiler" | "addContentTypeParser" => Effect::changed(Changes {
                needs: true,
                ..Changes::default()
            }),
            "setSerializerCompiler" | "setReplySerializer" => Effect::changed(Changes {
                gives: true,
                ..Changes::default()
            }),
            // `app.set("json replacer", rename)`.
            "set" if kind == Kind::Express && self.names(arguments.first(), "json replacer") => {
                Effect::changed(Changes {
                    gives: true,
                    ..Changes::default()
                })
            }
            verb if VERBS.contains(&verb) => self.verb(call, verb, &arguments, kind),
            // Events of a server.
            "on" => Vec::new(),
            name if is_quiet(name) || self.is_decoration(name) => Vec::new(),
            // `app.search("/find", ...)`, `app.doc("/doc", ...)` and what else there may be.
            _ => self.unread(name, call.call, kind),
        }
    }

    /// Whether an argument may be `text`.
    fn names(&self, argument: Option<&At>, text: &str) -> bool {
        argument.is_some_and(|at| {
            Reader::new(self.program)
                .read(*at)
                .iter()
                .any(|t| plain(t).is_none_or(|t| t == text))
        })
    }

    /// What answers when no route does. One that only says 404 adds nothing.
    fn fallback(&self, handler: Option<&At>, kind: Kind, call: At) -> Vec<Effect<'s>> {
        let everything = Pattern(vec![Part::ManyOrNone]);
        let Some(Value::Code(function)) = handler.map(|h| self.program.value(*h)) else {
            return vec![Effect::open(Pattern::default())];
        };
        if !is_function(self.program.kind(function)) {
            return vec![Effect::open(Pattern::default())];
        }
        let front = front(self.program, function, style(kind), &|_| false);
        if front.hidden.is_some() {
            return vec![Effect::open(Pattern::default())];
        }
        if !front.answers {
            return Vec::new();
        }
        vec![Effect::Route(Route::unread_handler(
            everything,
            Methods::Any,
            Place::of(self.program, call),
        ))]
    }

    /// `fastify.addHook("preHandler", check)`.
    fn hooked(&self, arguments: &[At]) -> Vec<Effect<'s>> {
        let lost = || Effect::lost(Pattern::default(), OpenReason::NotRead, None);
        let [name, hook, ..] = arguments else {
            return lost();
        };
        let names = Reader::new(self.program).read(*name);
        let Some(name) = names
            .first()
            .and_then(|t| plain(t))
            .filter(|_| names.len() == 1)
        else {
            return lost();
        };
        match name.as_str() {
            "onRequest" | "preParsing" | "preValidation" | "preHandler" => {
                let mut effects = match self.judge_hook(*hook) {
                    Verdict::PassesOn(changes) => Effect::changed(changes),
                    Verdict::NotShown(why) => Effect::lost(Pattern::default(), why, None),
                    Verdict::Answers(_) => lost(),
                };
                if name == "preParsing" {
                    effects.extend(Effect::changed(Changes {
                        needs: true,
                        ..Changes::default()
                    }));
                }
                effects
            }
            "preSerialization" | "onSend" => Effect::changed(Changes {
                gives: true,
                ..Changes::default()
            }),
            "onResponse" | "onError" | "onTimeout" | "onRequestAbort" | "onReady" | "onListen"
            | "onClose" | "preClose" => Vec::new(),
            _ => lost(),
        }
    }

    /// `fastify.addHook("onRequest", fastify.authorize)` runs what `decorate` put there.
    fn judge_hook(&self, hook: At) -> Verdict {
        let program = self.program;
        let name = program.module(hook.file).and_then(|m| {
            let property = m.tree.child(m.bare(hook.node), "property")?;
            Some(m.tree.text(property))
        });
        let put = name.and_then(|n| self.decorations.get(n));
        match (name, put.map(Vec::as_slice)) {
            // Of `@fastify/csrf-protection`: it refuses a request without the token.
            (Some("csrfProtection"), None) => Verdict::PassesOn(Changes::default()),
            (_, Some([only])) => judge(program, *only, Style::Fastify),
            _ => judge(program, hook, Style::Fastify),
        }
    }

    /// What the functions between the address and the handler change about the fields.
    fn on_the_way(&self, between: &[At], kind: Kind) -> Changes {
        let mut changes = Changes::default();
        for argument in between {
            let hooks = match (kind, self.program.value(*argument)) {
                (Kind::Fastify, Value::Code(o)) if self.program.kind(o) == "object" => {
                    self.hooks_in(*argument, &mut changes)
                }
                _ => vec![*argument],
            };
            for hook in hooks {
                changes = changes.and(self.changes_of(hook, kind));
            }
        }
        changes
    }

    /// The hooks in the options of one route.
    fn hooks_in(&self, options: At, changes: &mut Changes) -> Vec<At> {
        let mut hooks = Vec::new();
        for key in ["onRequest", "preValidation", "preHandler"] {
            match self.slot(options, key) {
                Slot::Absent => {}
                Slot::Code(at) => hooks.push(at),
                _ => *changes = Changes::ALL,
            }
        }
        let is_given = |key| !matches!(self.slot(options, key), Slot::Absent);
        changes.needs |= is_given("preParsing") || is_given("validatorCompiler");
        changes.gives |=
            is_given("preSerialization") || is_given("onSend") || is_given("serializerCompiler");
        hooks
    }

    fn changes_of(&self, one: At, kind: Kind) -> Changes {
        let program = self.program;
        if let Value::Code(list) = program.value(one) {
            if program.kind(list) == "array" {
                let Some(module) = program.module(list.file) else {
                    return Changes::ALL;
                };
                return module
                    .tree
                    .children(list.node)
                    .map(|node| At {
                        file: list.file,
                        node,
                    })
                    .map(|at| match judge(program, at, style(kind)) {
                        Verdict::PassesOn(changes) => changes,
                        _ => Changes::ALL,
                    })
                    .fold(Changes::default(), Changes::and);
            }
        }
        let verdict = if kind == Kind::Fastify {
            self.judge_hook(one)
        } else {
            judge(program, one, style(kind))
        };
        match verdict {
            Verdict::PassesOn(changes) => changes,
            _ => Changes::ALL,
        }
    }

    /// The fields of a handler, with what stands between the address and it.
    fn fields(
        &self,
        handler: At,
        kind: Kind,
        between: &[At],
        arguments: &[At],
    ) -> (Fields, Fields) {
        let (mut needs, mut gives) = handler::fields(self.program, handler, style(kind), arguments);
        self.on_the_way(between, kind)
            .apply_to_fields(&mut needs, &mut gives);
        (needs, gives)
    }

    /// `app.get("/x", handler)`.
    fn verb(
        &self,
        call: &Registration<'s>,
        verb: &str,
        arguments: &[At],
        kind: Kind,
    ) -> Vec<Effect<'s>> {
        let methods = match verb {
            "all" => Methods::Any,
            "del" => Methods::of(["DELETE"]),
            verb => Methods::of([verb.to_ascii_uppercase().as_str()]),
        };
        let first = arguments.first().copied();
        let paths = match call.view.route {
            Some(path) => self.paths(path, kind.dialect()),
            None => match first {
                // `app.get("env")` of Express reads a setting.
                Some(_) if arguments.len() == 1 && kind == Kind::Express => return Vec::new(),
                None => return Vec::new(),
                Some(first)
                    if kind == Kind::Hono && (arguments.len() == 1 || self.is_handler(first)) =>
                {
                    self.path_before(call.call)
                }
                Some(first) => self.paths(first, kind.dialect()),
            },
        };
        let (needs, gives) = match arguments.split_last() {
            Some((last, before)) => {
                let has_path = first.is_some_and(|f| !before.is_empty() && self.is_path(f));
                let between = before.get(usize::from(has_path)..).unwrap_or(&[]);
                self.fields(*last, kind, between, arguments)
            }
            None => (Fields::not_shown(), Fields::not_shown()),
        };
        paths
            .into_iter()
            .map(|path| match path {
                Shown::Whole(pattern) => Effect::Route(Route {
                    pattern,
                    methods: methods.clone(),
                    place: Place::of(self.program, call.call),
                    needs: needs.clone(),
                    gives: gives.clone(),
                }),
                Shown::Start(below) => Effect::open(below),
            })
            .collect()
    }

    fn is_handler(&self, at: At) -> bool {
        match self.program.value(at) {
            Value::Code(node) => {
                let kind = self.program.kind(node);
                is_function(kind) || kind == "call_expression"
            }
            _ => false,
        }
    }

    /// `app.get("/x", a).post(b)`: the second one answers at the address before it.
    fn path_before(&self, call: At) -> Vec<Shown> {
        let mut at = call;
        for _ in 0..MAX_FOLLOW {
            let Some((object, _)) = member_of(self.program, at) else {
                break;
            };
            if self.program.kind(object) != "call_expression" {
                break;
            }
            at = object;
            let first = self.program.module(at.file).and_then(|m| {
                m.arguments(at.node).first().map(|node| At {
                    file: at.file,
                    node: *node,
                })
            });
            match first {
                Some(first) if self.is_path(first) => return self.paths(first, Dialect::Hono),
                _ => {}
            }
        }
        // With no address before it the handler answers everything.
        vec![Shown::Whole(Pattern(vec![Part::ManyOrNone]))]
    }

    /// `app.use("/api", a, router)`.
    fn used(&self, arguments: &[At], kind: Kind, call: At) -> Vec<Effect<'s>> {
        let (paths, rest) = match arguments.split_first() {
            Some((first, rest)) if self.is_path(*first) => {
                (self.paths(*first, kind.dialect()), rest)
            }
            // A first argument that is not shown, with more behind it, is an address.
            Some((first, rest))
                if !rest.is_empty()
                    && self.view_of_router(*first).is_none()
                    && matches!(
                        self.program.value(*first),
                        Value::Param(..) | Value::Unknown
                    ) =>
            {
                (vec![Shown::Start(Pattern::default())], rest)
            }
            _ => (vec![Shown::Whole(Pattern::default())], arguments),
        };
        let mut out = Vec::new();
        for path in paths {
            let below = match path {
                Shown::Whole(pattern) => {
                    // `use("/api/*", ...)` of Hono means the folder.
                    let mut parts = pattern.0;
                    if matches!(parts.last(), Some(Part::ManyOrNone | Part::Many)) {
                        parts.pop();
                    }
                    Pattern(parts)
                }
                Shown::Start(below) => {
                    let mut changes = Changes::default();
                    let adds = rest
                        .iter()
                        .any(|a| match judge(self.program, *a, style(kind)) {
                            Verdict::PassesOn(more) => {
                                changes = changes.and(more);
                                false
                            }
                            _ => true,
                        });
                    if adds {
                        out.extend(Effect::lost(below, OpenReason::NotRead, None));
                    } else {
                        out.push(Effect::Changed { below, changes });
                    }
                    continue;
                }
            };
            for argument in rest {
                self.use_one(*argument, &below, kind, call, &mut out);
            }
        }
        out
    }

    /// A router with a creation of its own, not a parameter that may be anything.
    fn view_of_router(&self, at: At) -> Option<View<'s>> {
        self.view(at, MAX_FOLLOW)
            .filter(|v| v.key.param.is_none() || self.is_router_parameter(&v.key))
    }

    fn use_one(
        &self,
        argument: At,
        below: &Pattern,
        kind: Kind,
        call: At,
        out: &mut Vec<Effect<'s>>,
    ) {
        if let Value::Code(list) = self.program.value(argument) {
            if self.program.kind(list) == "array" {
                if let Some(module) = self.program.module(list.file) {
                    for node in module.tree.children(list.node) {
                        let at = At {
                            file: list.file,
                            node,
                        };
                        // One list deep: a list in a list is not shown.
                        match self.view_of_router(at) {
                            Some(view) => out.push(Effect::mount(below, view)),
                            None => match judge(self.program, at, style(kind)) {
                                Verdict::PassesOn(changes) => out.push(Effect::Changed {
                                    below: below.clone(),
                                    changes,
                                }),
                                Verdict::NotShown(why) => {
                                    out.extend(Effect::lost(below.clone(), why, None));
                                }
                                Verdict::Answers(_) => out.push(Effect::open(below.clone())),
                            },
                        }
                    }
                }
                return;
            }
        }
        if let Some(view) = self.view_of_router(argument) {
            out.push(Effect::mount(below, view));
            return;
        }
        match judge(self.program, argument, style(kind)) {
            Verdict::PassesOn(changes) => out.push(Effect::Changed {
                below: below.clone(),
                changes,
            }),
            Verdict::NotShown(why) => out.extend(Effect::lost(below.clone(), why, None)),
            Verdict::Answers(handler) => {
                let (needs, gives) =
                    handler::fields(self.program, handler, style(kind), &[handler]);
                out.push(Effect::Route(Route {
                    pattern: below.join(&Pattern(vec![Part::ManyOrNone])),
                    methods: Methods::Any,
                    place: Place::of(self.program, call),
                    needs,
                    gives,
                }));
            }
        }
    }

    /// `app.route("/book", book)` of Hono and `fastify.route({ method, url })`.
    fn routed(&self, arguments: &[At], kind: Kind, call: At) -> Vec<Effect<'s>> {
        match arguments {
            [path, child] => self
                .paths(*path, kind.dialect())
                .into_iter()
                .map(|path| match (path, self.view_of_router(*child)) {
                    (Shown::Whole(below), Some(view)) => Effect::mount(&below, view),
                    (Shown::Whole(below) | Shown::Start(below), _) => Effect::open(below),
                })
                .collect(),
            [options] if kind == Kind::Fastify => {
                let get = |key| self.slot(*options, key);
                let paths = match get("url") {
                    Slot::Absent => get("path"),
                    slot => slot,
                };
                let methods = self.methods(&get("method"));
                let paths = match paths {
                    Slot::Code(at) => self.paths(at, Dialect::Fastify),
                    _ => vec![Shown::Start(Pattern::default())],
                };
                let handler = match get("handler") {
                    Slot::Code(at) => at,
                    _ => *options,
                };
                let (needs, gives) = self.fields(handler, Kind::Fastify, &[*options], &[*options]);
                self.routes(paths, methods, call, needs, gives)
            }
            _ => Vec::new(),
        }
    }

    fn routes(
        &self,
        paths: Vec<Shown>,
        methods: Methods,
        call: At,
        needs: Fields,
        gives: Fields,
    ) -> Vec<Effect<'s>> {
        paths
            .into_iter()
            .map(|path| match path {
                Shown::Whole(pattern) => Effect::Route(Route {
                    pattern,
                    methods: methods.clone(),
                    place: Place::of(self.program, call),
                    needs: needs.clone(),
                    gives: gives.clone(),
                }),
                Shown::Start(below) => Effect::open(below),
            })
            .collect()
    }

    /// The methods an option or an argument names: a text or a list of texts.
    fn methods(&self, slot: &Slot<'s>) -> Methods {
        let Slot::Code(at) = slot else {
            return Methods::NotShown;
        };
        methods_at(self.program, *at)
    }

    fn slot(&self, options: At, key: &'static str) -> Slot<'s> {
        slot(self.program, options, key)
    }

    /// `app.on(["PUT", "DELETE"], "/x", handler)`.
    fn listed(&self, arguments: &[At], call: At) -> Vec<Effect<'s>> {
        let [methods, path, between @ .., last] = arguments else {
            return Vec::new();
        };
        let (needs, gives) = self.fields(*last, Kind::Hono, between, arguments);
        self.routes(
            self.paths(*path, Dialect::Hono),
            self.methods(&Slot::Code(*methods)),
            call,
            needs,
            gives,
        )
    }

    /// `app.openapi(createRoute({ method, path }), handler)`.
    fn described(&self, arguments: &[At], call: At) -> Vec<Effect<'s>> {
        let options = arguments.first().and_then(|a| {
            let Value::Code(made) = self.program.value(*a) else {
                return None;
            };
            let module = self.program.module(made.file)?;
            let first = module.arguments(made.node).first().copied()?;
            Some(At {
                file: made.file,
                node: first,
            })
        });
        let Some(options) = options else {
            return vec![Effect::open(Pattern::default())];
        };
        let paths = match self.slot(options, "path") {
            Slot::Code(at) => shown_paths(self.program, at, Dialect::Braces),
            _ => vec![Shown::Start(Pattern::default())],
        };
        let methods = self.methods(&self.slot(options, "method"));
        let (needs, gives) = match arguments.last() {
            Some(last) => self.fields(*last, Kind::Hono, &[], arguments),
            None => (Fields::not_shown(), Fields::not_shown()),
        };
        self.routes(paths, methods, call, needs, gives)
    }

    /// `app.mount("/x", other)`: everything below belongs to something else.
    fn opened(&self, path: Option<&At>, kind: Kind) -> Vec<Effect<'s>> {
        let Some(path) = path else {
            return vec![Effect::open(Pattern::default())];
        };
        self.paths(*path, kind.dialect())
            .into_iter()
            .map(|p| match p {
                Shown::Whole(below) | Shown::Start(below) => Effect::open(below),
            })
            .collect()
    }

    /// `fastify.register(plugin, { prefix })`.
    fn registered(&self, arguments: &[At]) -> Vec<Effect<'s>> {
        let program = self.program;
        let Some(plugin) = arguments.first() else {
            return Vec::new();
        };
        let prefix = match arguments.get(1).map(|o| self.slot(*o, "prefix")) {
            None | Some(Slot::Absent) => vec![Shown::Whole(Pattern::default())],
            Some(Slot::Code(at)) => self.paths(at, Dialect::Fastify),
            Some(_) => vec![Shown::Start(Pattern::default())],
        };
        let open = |prefix: &[Shown]| {
            prefix
                .iter()
                .map(|p| match p {
                    Shown::Whole(below) | Shown::Start(below) => Effect::open(below.clone()),
                })
                .collect::<Vec<_>>()
        };
        let mount = |function: At, prefix: Vec<Shown>| {
            prefix
                .into_iter()
                .map(|p| match p {
                    Shown::Whole(below) => Effect::Mount {
                        below,
                        child: Key {
                            at: function,
                            param: Some((0, Vec::new())),
                        },
                    },
                    Shown::Start(below) => Effect::open(below),
                })
                .collect::<Vec<_>>()
        };
        match program.loaded(*plugin) {
            Value::Code(at) if is_function(program.kind(at)) => mount(at, prefix),
            // `fp(plugin)`: the plugin works on the server itself, so the prefix has no effect.
            Value::Code(at) if program.kind(at) == "call_expression" => {
                let Some(module) = program.module(at.file) else {
                    return open(&prefix);
                };
                let here = |node| At {
                    file: at.file,
                    node,
                };
                let wraps = module.tree.child(at.node, "function").is_some_and(|f| {
                    match program.value(here(f)) {
                        Value::Outside(o) => o.specifier == "fastify-plugin",
                        _ => false,
                    }
                });
                let inner = module.arguments(at.node);
                let keeps = inner
                    .get(1)
                    .is_some_and(|o| !matches!(self.slot(here(*o), "encapsulate"), Slot::Absent));
                match inner.first().map(|f| program.value(here(*f))) {
                    Some(Value::Code(f)) if wraps && !keeps && is_function(program.kind(f)) => {
                        mount(f, vec![Shown::Whole(Pattern::default())])
                    }
                    _ => open(&prefix),
                }
            }
            Value::Outside(outside) if known_package(outside.specifier) => Vec::new(),
            // Read 2026-12-22 on https://github.com/fastify/fastify-swagger-ui and
            // https://github.com/fastify/fastify-oauth2: the one address each of them adds.
            Value::Outside(outside)
                if matches!(outside.specifier, "@fastify/swagger-ui" | "@fastify/oauth2") =>
            {
                let (key, standard) = match outside.specifier {
                    "@fastify/swagger-ui" => ("routePrefix", Some("documentation")),
                    _ => ("startRedirectPath", None),
                };
                let below = match arguments.get(1).map(|o| self.slot(*o, key)) {
                    None | Some(Slot::Absent) => standard
                        .map(|s| Shown::Whole(Pattern(vec![Part::Text(s.to_string())])))
                        .into_iter()
                        .collect(),
                    Some(Slot::Code(at)) => self.paths(at, Dialect::Fastify),
                    Some(_) => vec![Shown::Start(Pattern::default())],
                };
                open(&below)
            }
            _ => open(&prefix),
        }
    }
}

fn style(kind: Kind) -> Style {
    match kind {
        Kind::Express => Style::Express,
        Kind::Fastify => Style::Fastify,
        Kind::Hono => Style::Hono,
    }
}

/// The methods a text or a list of texts names.
fn methods_at(program: &Program<'_>, at: At) -> Methods {
    let nodes = match program.value(at) {
        Value::Code(list) if program.kind(list) == "array" => match program.module(list.file) {
            Some(module) => module
                .tree
                .children(list.node)
                .map(|node| At {
                    file: list.file,
                    node,
                })
                .collect(),
            None => return Methods::NotShown,
        },
        _ => vec![at],
    };
    let mut all = BTreeSet::new();
    for node in nodes {
        for text in Reader::new(program).read(node) {
            match plain(&text) {
                Some(method) if method.eq_ignore_ascii_case("all") => return Methods::Any,
                Some(method) => {
                    all.insert(method.to_ascii_uppercase());
                }
                None => return Methods::NotShown,
            }
        }
    }
    Methods::Of(all)
}
