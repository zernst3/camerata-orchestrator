//! Socket.IO. Each direction is a road of its own, and a namespace is a channel. A room only
//! says who gets a message, so it is no part of what must agree.

pub(in crate::message_ends) mod answers;
mod by_name;

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use super::web_socket::{messages, names_in};
use super::{apart, by_type, Library, Use};
use crate::client_server::app::flow::{Act, Start};
use crate::client_server::syntax::{At, FileId, Value};
use crate::message_ends::code::behind::Callers;
use crate::message_ends::code::{both, By, Code, Item, Maker, Written};
use crate::message_ends::fields::given::given;
use crate::message_ends::fields::got::gets;
use crate::message_ends::fields::kinds::{kinds_of_value, Others, HOLDERS};
use crate::message_ends::fields::taken::{changes_first, sets_a_field, taken};
use crate::message_ends::fields::{Body, Given, Shape, What};
use crate::message_ends::form::{ByType, End, Lists, OtherEnd, Road, Side, NOBODY_KNOWS};
use crate::message_ends::pattern::{Pattern, Piece};
use by_name::is_called_a_server;

pub(super) const TO_APP: Road = Road {
    name: "Socket.IO, server to app",
    back: Some("Socket.IO, app to server"),
    any_case: false,
    takes_whole_channels: false,
    names_say_enough: true,
    signs: &["emit", "socket"],
};
pub(super) const TO_SERVER: Road = Road {
    name: "Socket.IO, app to server",
    back: Some("Socket.IO, server to app"),
    any_case: false,
    takes_whole_channels: false,
    names_say_enough: true,
    signs: &["emit", "socket"],
};
const MAY_BE_OWN: &str =
    "up to version 2 the library itself sends this, and the code does not show the version";
/// How far a name is followed to the socket it stands for.
const MAX_STEPS: usize = 6;
/// What ends a listener.
const STOPS: &[&str] = &["off", "removeListener", "removeAllListeners", "offAny"];
/// The namespace of a connection that names none.
pub(super) const MAIN: &str = "/";
/// What the library tells every socket itself (`RESERVED_EVENTS` in its code).
pub(super) const OWN: &[&str] = &[
    "connect",
    "connect_error",
    "disconnect",
    "disconnecting",
    "newListener",
    "removeListener",
];
/// What only the server's side is told, when a function of `socket.use` fails.
const OWN_OF_SERVER: &str = "error";
/// What the server itself is told. It comes here only when nothing shows that `io` is a server.
const OWN_OF_SERVERS: &str = "connection";
/// What the app's side was told up to version 2, and isn't any more.
const OWN_UP_TO_2: &[&str] = &[
    "error",
    "connect_timeout",
    "reconnect",
    "reconnect_attempt",
    "reconnecting",
    "reconnect_error",
    "reconnect_failed",
    "ping",
    "pong",
];

pub(super) const LIBRARY: Library = Library {
    read,
    settle,
    roads: &[
        TO_APP,
        TO_SERVER,
        by_type::ROADS[0],
        by_type::ROADS[1],
        answers::TO_APP,
        answers::TO_SERVER,
    ],
    family: "socket.io",
    follows: |package, name| match (package, name) {
        ("socket.io", "" | "Server" | "listen")
        | ("socket.io-client", "" | "io" | "connect" | "lookup" | "Manager")
        | (
            "@socket.io/redis-emitter" | "@socket.io/postgres-emitter" | "socket.io-emitter",
            "" | "Emitter",
        ) => Use::Followed,
        // Types, and the parts between the library's own servers.
        (
            "socket.io" | "socket.io-client",
            "Socket" | "Namespace" | "RemoteSocket" | "protocol",
        ) => Use::Harmless,
        ("socket.io-adapter" | "socket.io-redis" | "socket.io-parser", _) => Use::Harmless,
        _ if package.starts_with("@socket.io/") => Use::Harmless,
        _ => Use::NotFollowed,
    },
};

/// What a value of the library is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Part {
    /// The server, a namespace of it or a choice of its sockets: it sends to the app.
    Server,
    /// The server's side of one connection.
    ServerSocket,
    AppSocket,
}

impl Part {
    fn is_app(self) -> bool {
        self == Part::AppSocket
    }

    fn sends_on(self) -> Road {
        if self.is_app() {
            TO_SERVER
        } else {
            TO_APP
        }
    }

    fn receives_on(self) -> Road {
        if self.is_app() {
            TO_APP
        } else {
            TO_SERVER
        }
    }
}

fn read(code: &Code<'_, '_>, lists: &mut Lists) {
    let mut walk = Walk {
        code,
        lists,
        open: Vec::new(),
        started: HashSet::new(),
        found: BTreeMap::new(),
        files: HashSet::new(),
        not_sure: Vec::new(),
        sides: HashMap::new(),
        methods: OnceCell::new(),
    };
    for call in code.calls() {
        walk.made_by(call);
    }
    for call in code.calls() {
        walk.handed_in(call);
    }
    while let Some((start, part, namespace)) = walk.open.pop() {
        for (path, act) in code.uses(start) {
            match act {
                Act::Called(call) => walk.called(part, &path, call, &namespace),
                // `socket.emit = (name, message) => ...`
                Act::Written(_) if path == ["emit"] => {
                    walk.lists.added_to.insert(part.sends_on().name);
                }
                Act::Leaves(Some(call)) if path.is_empty() => walk.handed_on(part, call),
                _ => {}
            }
        }
    }
    walk.add_found();
    walk.not_proven();
}

/// The library or one of its own additions, which send and receive nothing of the app.
fn is_own(package: &str) -> bool {
    matches!(package, "socket.io" | "socket.io-client") || package.starts_with("@socket.io/")
}

/// Packages that keep what they are given for the app, and do nothing with it.
fn keeps_values(package: &str) -> bool {
    const KEEPERS: &[&str] = &[
        "react",
        "preact",
        "vue",
        "svelte",
        "svelte/store",
        "pinia",
        "vuex",
        "zustand",
        "jotai",
        "valtio",
        "mobx",
        "nanostores",
        "solid-js",
        "solid-js/store",
        "@angular/core",
        "rxjs",
        "@reduxjs/toolkit",
        "redux",
        "recoil",
    ];
    KEEPERS.contains(&package)
}

struct Found {
    side: Side,
    part: Part,
    names: Vec<Written>,
    /// More than one when connections of several namespaces go through one function.
    namespaces: BTreeSet<Pattern>,
}

struct Walk<'c, 'p, 's> {
    code: &'c Code<'p, 's>,
    lists: &'c mut Lists,
    open: Vec<(Start<'s>, Part, Pattern)>,
    /// The calls and the handlers a walk has started at.
    started: HashSet<(At, Part, Pattern)>,
    /// The calls that are ends, on the server's or the app's side.
    found: BTreeMap<(At, bool), Found>,
    /// The files where the app's or the server's side is made or used.
    files: HashSet<(FileId, bool)>,
    /// Ends whose name a call gives that may run something else.
    not_sure: Vec<(At, End)>,
    /// What [`Walk::sides_of`] found.
    sides: HashMap<FileId, (bool, bool)>,
    /// The names of all methods of the repository that take something.
    methods: OnceCell<HashSet<&'s str>>,
}

impl<'s> Walk<'_, '_, 's> {
    fn start(&mut self, at: At, start: Start<'s>, part: Part, namespace: &Pattern) {
        if self.started.insert((at, part, namespace.clone())) {
            self.open.push((start, part, namespace.clone()));
        }
    }

    fn follow(&mut self, call: At, part: Part, namespace: &Pattern) {
        if self.started.contains(&(call, part, namespace.clone())) {
            return;
        }
        let sends = self
            .code
            .gap_elsewhere(Some(Side::Sends), part.sends_on(), call);
        let receives = self
            .code
            .gap_elsewhere(Some(Side::Receives), part.receives_on(), call);
        self.lists.gaps.extend(sends.into_iter().chain(receives));
        self.start(call, Start::Made(call), part, namespace);
    }

    /// `new Server()`, `io(address)`.
    fn made_by(&mut self, call: At) {
        let Some((package, path)) = self.code.called_from(call) else {
            return;
        };
        let path = match path.as_slice() {
            ["default", rest @ ..] => rest,
            all => all,
        };
        match (package.as_str(), path) {
            ("socket.io", [] | ["Server" | "listen"]) => {
                self.files.insert((call.file, false));
                self.follow(call, Part::Server, &Pattern::text(MAIN));
            }
            // A page that loads the library from its server has it as a global name.
            ("socket.io-client", [] | ["io" | "connect" | "lookup"] | ["io", "connect"])
            | ("", ["io"] | ["io", "connect"]) => {
                self.files.insert((call.file, true));
                for namespace in self.namespaces(call) {
                    self.follow(call, Part::AppSocket, &namespace);
                }
            }
            // A script of the page that wraps `io`. Which argument names the namespace isn't known.
            ("", ["socketio" | "socketIO" | "SocketIO", "connect"]) => {
                self.files.insert((call.file, true));
                self.follow(call, Part::AppSocket, &Pattern::open());
            }
            // Another process that sends to the app through the server's store.
            (
                "@socket.io/redis-emitter" | "@socket.io/postgres-emitter" | "socket.io-emitter",
                [] | ["Emitter"],
            ) => {
                self.files.insert((call.file, false));
                self.follow(call, Part::Server, &Pattern::text(MAIN));
            }
            ("socket.io-client", ["Manager"]) => {
                self.files.insert((call.file, true));
                self.hide(
                    Part::AppSocket,
                    call,
                    "a manager of connections is not read",
                );
            }
            _ => {}
        }
    }

    /// `(io) => io.on("connection", (socket) => ...)`: a server that the code only shows by its
    /// name and by what it does here.
    fn handed_in(&mut self, call: At) {
        let Some((object, "on" | "once" | "of")) = self.code.method(call) else {
            return;
        };
        let is_server = matches!(self.code.last_name(object), Some(name) if is_called_a_server(name))
            || self.code.method(object).is_some_and(|(of, method)| {
                method == "of" && self.code.last_name(of).is_some_and(is_called_a_server)
            });
        if !is_server || !self.code.maker(object).is_open() {
            return;
        }
        let first = self.code.argument(call, 0).map(|a| self.code.names(a));
        let first = first.and_then(|names| Some(names.first()?.pattern.plain()?.to_string()));
        let is_of = matches!(self.code.method(call), Some((_, "of")));
        match first.as_deref() {
            Some("connection" | "connect") if !is_of => {}
            Some(name) if is_of && name.starts_with('/') => {}
            _ => return,
        }
        self.files.insert((call.file, false));
        let namespace = match self.code.method(object) {
            // The namespace is taken here, so the walk from there has its name.
            Some((_, "of")) => return,
            _ => Pattern::text(MAIN),
        };
        self.start(object, Start::Made(object), Part::Server, &namespace);
    }

    /// The namespaces the address of a connection may name.
    fn namespaces(&self, call: At) -> Vec<Pattern> {
        let main = || vec![Pattern::text(MAIN)];
        let Some(address) = self.code.argument(call, 0) else {
            return main();
        };
        if let Value::Code(at) = self.code.program.value(address) {
            if self.code.program.kind(at) == "object" {
                return main();
            }
        }
        let names = self.code.names(address);
        self.code.mark_read(&names);
        if is_by_callers(&names) {
            return vec![Pattern::open()];
        }
        let mut found: Vec<Pattern> = names
            .iter()
            .map(|name| namespace_in(&name.pattern))
            .collect();
        found.sort();
        found.dedup();
        found
    }

    /// Anything may be sent and received on this side.
    fn hide(&mut self, part: Part, at: At, why: &str) {
        let sends = self.code.gap(Some(Side::Sends), part.sends_on(), at, why);
        let receives = self
            .code
            .gap(Some(Side::Receives), part.receives_on(), at, why);
        self.lists.gaps.extend([sends, receives]);
    }

    fn handed_on(&mut self, part: Part, call: At) {
        if let Maker::Package(package, _) = self.code.maker(call) {
            let is_kept = keeps_values(&package) || self.is_kept_under_a_key(call);
            if !is_own(&package) && !is_kept && !self.is_a_method_of_ours(call) {
                self.hide(
                    part,
                    call,
                    "a connection is handed to a package that is not read",
                );
            }
        }
    }

    /// `app.set("io", io)`: whoever takes it out names the key.
    fn is_kept_under_a_key(&self, call: At) -> bool {
        let key = self.code.argument(call, 0);
        matches!(
            self.code.method(call),
            Some((_, "set" | "provide" | "decorate"))
        ) && self.code.arguments(call).len() == 2
            && key.is_some_and(|key| self.code.program.kind(key) == "string")
    }

    /// `monitor.start(io)` with a `start` in the repository: a package only gives the object.
    fn is_a_method_of_ours(&self, call: At) -> bool {
        let Some((_, method)) = self.code.method(call) else {
            return false;
        };
        let all = self.methods.get_or_init(|| {
            let files = self.code.program.files();
            let all = files.flat_map(|(_, module)| {
                let tree = &module.tree;
                let methods = tree.subtree(tree.root());
                let methods = methods.filter(|n| tree.is(*n, "method_definition"));
                methods.filter_map(|n| {
                    let parameters = tree.child(n, "parameters")?;
                    tree.children(parameters).next()?;
                    Some(tree.text(tree.child(n, "name")?))
                })
            });
            all.collect()
        });
        all.contains(method)
    }

    fn called(&mut self, part: Part, path: &[&'s str], call: At, namespace: &Pattern) {
        let (mut part, mut path) = (part, path);
        // What only says how or to whom a message goes.
        while let [first, rest @ ..] = path {
            part = match (part, *first) {
                (_, "volatile" | "json") if !rest.is_empty() => part,
                (Part::Server, "sockets" | "local" | "broadcast") if !rest.is_empty() => part,
                (Part::ServerSocket, "broadcast" | "local" | "nsp") if !rest.is_empty() => {
                    Part::Server
                }
                _ => break,
            };
            path = rest;
        }
        let [method] = path else {
            return;
        };
        let code = self.code;
        match (part, *method) {
            (_, "emit" | "emitWithAck") => {
                let names = code.argument(call, 0).map(|name| code.names(name));
                let names = names.unwrap_or_else(|| vec![Written::open()]);
                self.end(Side::Sends, part, namespace, &names, call);
            }
            (_, "send" | "write") => {
                let message = Written::of(Pattern::text("message"));
                self.end(Side::Sends, part, namespace, &[message], call);
            }
            (Part::Server, "on" | "once" | "addListener") => {
                self.connected(call, namespace);
                self.follow(call, part, namespace);
            }
            (_, "on" | "once" | "addListener" | "prependListener" | "prependOnceListener") => {
                let names = code.argument(call, 0).map(|name| code.names(name));
                let names = names.unwrap_or_else(|| vec![Written::open()]);
                self.end(Side::Receives, part, namespace, &names, call);
                self.follow(call, part, namespace);
            }
            (Part::ServerSocket | Part::AppSocket, "onAny" | "prependAny") => {
                // It gets the very values that the listeners get after it.
                let handler = code.argument(call, 0);
                if handler.is_some_and(|handler| sets_a_field(code, handler, 1)) {
                    self.lists.added_to.insert(part.receives_on().name);
                }
                let every = Written::of(Pattern::any());
                self.end(Side::Receives, part, namespace, &[every], call);
                self.follow(call, part, namespace);
            }
            (Part::Server | Part::ServerSocket, "to" | "in" | "except") => {
                self.follow(call, Part::Server, namespace);
            }
            // It only ends what `on` began.
            (_, method) if STOPS.contains(&method) => {
                self.stopped(call);
                self.follow(call, part, namespace);
            }
            (_, "timeout" | "compress") => self.follow(call, part, namespace),
            (Part::AppSocket, "connect" | "open") => self.follow(call, part, namespace),
            (Part::Server, "of") => {
                let names = code.argument(call, 0).map(|name| code.names(name));
                let mut names = names.unwrap_or_else(|| vec![Written::open()]);
                code.mark_read(&names);
                if is_by_callers(&names) {
                    names = vec![Written::open()];
                }
                for name in names {
                    self.follow(call, Part::Server, &with_slash(name.pattern));
                }
            }
            // `io.sockets.sockets` is a map of all sockets.
            (Part::Server, "get") => self.follow(call, Part::ServerSocket, namespace),
            (Part::Server, "forEach" | "use") => self.handler(call, 0, namespace),
            // It sees every message before the listeners do.
            (Part::ServerSocket, "use") => {
                let handler = code.argument(call, 0);
                let changes = handler.and_then(|handler| changes_first(code, handler));
                if changes.is_none_or(|(changes, _)| changes) {
                    self.lists.added_to.insert(TO_SERVER.name);
                }
                // One that only lets messages through or not handles none.
                if changes != Some((false, false)) {
                    let why = "a function that sees every message may handle it";
                    let gap = code.gap(Some(Side::Receives), TO_SERVER, call, why);
                    self.lists.gaps.push(gap);
                }
            }
            _ => {}
        }
    }

    /// Whether the app's side of the library made it.
    fn is_apps(&self, at: At) -> bool {
        let Value::Code(made) = self.code.program.value(at) else {
            return false;
        };
        self.code.called_from(made).is_some_and(|(package, path)| {
            package == "socket.io-client" || (package.is_empty() && path.first() == Some(&"io"))
        })
    }

    fn stopped(&self, call: At) {
        if let Some(name) = self.code.argument(call, 0) {
            self.code.mark_read(&self.code.names(name));
        }
    }

    /// `io.on("connection", (socket) => ...)`.
    fn connected(&mut self, call: At, namespace: &Pattern) {
        let names = self
            .code
            .argument(call, 0)
            .map(|name| self.code.names(name));
        let is_connection = names.is_some_and(|names| {
            names
                .iter()
                .any(|n| matches!(n.pattern.plain(), Some("connection" | "connect") | None))
        });
        if is_connection {
            self.handler(call, 1, namespace);
        }
    }

    /// The function at `index` gets a socket of the server.
    fn handler(&mut self, call: At, index: usize, namespace: &Pattern) {
        let handler = self.code.argument(call, index);
        match handler.and_then(|h| self.code.function(h)) {
            Some(function) => {
                let start = Start::Param(function, 0);
                self.start(function, start, Part::ServerSocket, namespace);
            }
            None => {
                let why = "the function that gets each connection is not followed";
                self.hide(Part::ServerSocket, call, why);
            }
        }
    }

    fn end(&mut self, side: Side, part: Part, namespace: &Pattern, names: &[Written], call: At) {
        self.files.insert((call.file, part.is_app()));
        let known = self.found.entry((call, part.is_app()));
        let known = known.or_insert_with(|| Found {
            side,
            part,
            names: names.to_vec(),
            namespaces: BTreeSet::new(),
        });
        known.namespaces.insert(namespace.clone());
    }

    /// Which event goes to which of several namespaces only the callers know.
    fn add_found(&mut self) {
        let found = std::mem::take(&mut self.found);
        for ((call, _), end) in &found {
            let mut namespaces = end.namespaces.iter();
            let namespace = match (namespaces.next(), namespaces.next()) {
                (Some(only), None) => only.clone(),
                _ => Pattern::open(),
            };
            self.add(end.side, end.part, &namespace, &end.names, *call, true);
        }
        self.found = found;
    }

    fn is_found(&self, call: At) -> bool {
        self.found.contains_key(&(call, true)) || self.found.contains_key(&(call, false))
    }

    fn add(
        &mut self,
        side: Side,
        part: Part,
        namespace: &Pattern,
        names: &[Written],
        call: At,
        proven: bool,
    ) {
        let road = match side {
            Side::Sends => part.sends_on(),
            Side::Receives => part.receives_on(),
        };
        let function = self.code.argument(call, 1);
        let handler = function.and_then(|h| self.code.handler(h));
        for name in names {
            let mut end = self.code.end(side, road, namespace, name, call);
            if side == Side::Receives {
                end.handler.clone_from(&handler);
                if let Some(beside) = name.beside {
                    end.handler = self.code.handler(beside);
                }
                end.body = self.taken(name, function);
                if let Some(name) = name.pattern.plain() {
                    let is_server = part == Part::ServerSocket && !proven && name == OWN_OF_SERVERS;
                    end.other_end = match is_server {
                        true => OtherEnd::TheLibrary,
                        false => self.sent_by_the_library(part, name, call),
                    };
                }
            }
            if side == Side::Sends {
                end.body = self.given(name, call);
            }
            end.proven &= proven;
            if side == Side::Receives {
                let gets = self
                    .listener(name, function)
                    .and_then(|f| gets(self.code, f, 0, &end));
                self.lists.gets.extend(gets);
            }
            self.by_type(&end, name, function, call);
            match side {
                _ if name.by.is_some_and(|by| !by.sure) => {}
                Side::Sends => self.answer_taken(&end, part, name, call),
                Side::Receives if part == Part::Server => {}
                Side::Receives => {
                    let listener = self.listener(name, function);
                    self.answers_of(&end, name, listener, call);
                }
            }
            match name.by {
                Some(by) if !by.sure => self.not_sure.push((by.call, end)),
                _ => self.lists.ends.push(end),
            }
        }
    }

    /// What a listener takes out of the message.
    fn taken(&self, name: &Written, function: Option<At>) -> Body {
        let function = self.listener(name, function);
        let taken =
            function.and_then(|function| taken(self.code, function, 0, Callers::of(name.by)));
        taken.map_or(Body::NotShown, Body::Taken)
    }

    /// The function that gets the messages of this name.
    fn listener(&self, name: &Written, function: Option<At>) -> Option<At> {
        name.beside.or_else(|| {
            let by = name.by.map(|by| by.call);
            let mut all = self.code.functions(function?).into_iter();
            all.find(|(given, _)| given.is_none_or(|given| Some(given.call) == by))?
                .1
        })
    }

    /// What the message says of itself.
    fn by_type(&mut self, of: &End, name: &Written, function: Option<At>, call: At) {
        let code = self.code;
        let listener = self.listener(name, function);
        let open = Written::open();
        if of.side == Side::Receives {
            let every = Written::of(Pattern::any());
            let Some(listener) = listener else {
                return self.add_type(of, Pattern::any(), &every, call, Body::NotShown);
            };
            for found in kinds_of_value(code, listener) {
                let key = found.key.as_deref();
                let key = key.map_or_else(Pattern::any, Pattern::text);
                for kind in found.all {
                    let body = Body::Taken(kind.taken);
                    self.add_type(of, key.clone(), &kind.name, kind.at, body);
                }
                let others = match found.others {
                    Others::Nothing => continue,
                    Others::NotKnown => &open,
                    Others::Every => &every,
                };
                self.add_type(of, key, others, call, Body::NotShown);
            }
            return;
        }
        let method = code.method(call).map(|(_, method)| method);
        let first = usize::from(matches!(method, Some("emit" | "emitWithAck")));
        let Some(message) = code.argument(call, first) else {
            return;
        };
        let texts = messages(code, message);
        let texts = match texts.is_empty() {
            true => vec![(message, None)],
            false => texts,
        };
        for (message, outer) in texts {
            for item in code.sent(message) {
                let (object, by) = match item {
                    Item::Object(object, by) => (object, both(by, outer)),
                    Item::NotShown => {
                        self.add_type(of, Pattern::open(), &open, call, Body::NotShown);
                        continue;
                    }
                    Item::Code(at, _) => {
                        // A text, a number and a list have no type.
                        let kind = code.program.kind(at);
                        let is_plain = ["string", "template_string", "number", "array", "true"];
                        if !is_plain.contains(&kind) && kind != "false" {
                            self.add_type(of, Pattern::open(), &open, call, Body::NotShown);
                        }
                        continue;
                    }
                };
                // Another call of the helper gives another name.
                let is_other = |by: By| name.by.is_some_and(|own| own.call != by.call);
                if by.is_some_and(is_other) {
                    continue;
                }
                let own = names_in(code, object, by).into_iter();
                let mut all: Vec<_> = own
                    .map(|(key, name)| (key.map(ToString::to_string), name))
                    .collect();
                all.extend(names_inside(code, object));
                for (key, mut kind) in all {
                    if kind.by.is_some_and(is_other) {
                        continue;
                    }
                    kind.by = both(kind.by, by);
                    let by = both(kind.by, name.by).map(|by| by.call);
                    let body = Body::Given(given(code, &[object], call, by));
                    let channel = key.map_or_else(Pattern::open, |key| Pattern::text(&key));
                    self.add_type(of, channel, &kind, call, body);
                }
            }
        }
    }

    fn add_type(&mut self, of: &End, channel: Pattern, name: &Written, at: At, body: Body) {
        let mut end = self.code.end(of.side, of.road, &channel, name, at);
        if of.side == Side::Sends && name.pattern.plain().is_some() {
            let calls = [Some(at), name.by.map(|by| by.call)];
            self.code.mark_message(calls.into_iter().flatten());
        }
        end.proven &= of.proven;
        end.body = body;
        self.lists.by_type.push(ByType {
            event: of.name.clone(),
            of: (of.repo.clone(), of.place.clone()),
            end,
        });
    }

    /// `emit(name, ...)` and `send(...)`.
    fn given(&self, name: &Written, call: At) -> Body {
        let method = self.code.method(call).map(|(_, method)| method);
        let first = usize::from(matches!(method, Some("emit" | "emitWithAck")));
        let values: Vec<At> = self.code.arguments(call).into_iter().skip(first).collect();
        let mut given = given(self.code, &values, call, name.by.map(|by| by.call));
        if method == Some("emitWithAck") && !given.open {
            let mut push = |given: &mut Given| given.values.push(Shape::One(What::Function));
            push(&mut given);
            given.each_way(&mut push);
        }
        Body::Given(given)
    }

    fn sent_by_the_library(&self, part: Part, name: &str, at: At) -> OtherEnd {
        if OWN.contains(&name) || (!part.is_app() && name == OWN_OF_SERVER) {
            return OtherEnd::TheLibrary;
        }
        if !part.is_app() || !OWN_UP_TO_2.contains(&name) {
            return OtherEnd::InTheCode;
        }
        // A page without a package for the client gets it from its server.
        let version = self
            .code
            .version(at.file, "socket.io-client")
            .or_else(|| self.code.version(at.file, "socket.io"));
        match version {
            Some(0..=2) => OtherEnd::TheLibrary,
            Some(_) => OtherEnd::InTheCode,
            None => OtherEnd::Outside(MAY_BE_OWN),
        }
    }
}

/// Whether several callers of a helper each give a namespace. Which of them an event is sent on
/// is not followed.
fn is_by_callers(names: &[Written]) -> bool {
    names.len() > 1 && names.iter().any(|name| name.by.is_some())
}

/// The names in an object of the message: `{ id: 1, data: { type: "paid" } }`.
fn names_inside(code: &Code<'_, '_>, object: At) -> Vec<(Option<String>, Written)> {
    let mut found = Vec::new();
    for holder in HOLDERS {
        let Some(inner) = code.member_in(object, holder) else {
            continue;
        };
        for item in code.sent(inner) {
            let Item::Object(object, by) = item else {
                if item == Item::NotShown {
                    found.push((Some(format!("{holder}.type")), Written::open()));
                }
                continue;
            };
            for (key, mut name) in names_in(code, object, by) {
                name.by = both(name.by, by);
                let key = key.unwrap_or("type");
                found.push((Some(format!("{holder}.{key}")), name));
            }
        }
    }
    found
}

/// `admin` and `/admin` are one namespace.
fn with_slash(name: Pattern) -> Pattern {
    match name.pieces().first() {
        Some(Piece::Text(text)) if !text.starts_with('/') => Pattern::new(
            std::iter::once(Piece::Text(MAIN.to_string())).chain(name.pieces().iter().cloned()),
        ),
        None => Pattern::text(MAIN),
        _ => name,
    }
}

/// The path of an address: `/admin` of `https://api.example.com/admin?x=1`.
fn namespace_in(address: &Pattern) -> Pattern {
    let is_path = |text: &str| text.starts_with('/') && !text.starts_with("//");
    let without_query = |text: &str| {
        let end = text.find(['?', '#']).unwrap_or(text.len());
        let path = text[..end].trim_end_matches('/');
        Pattern::text(if path.is_empty() { MAIN } else { path })
    };
    match address.pieces() {
        [Piece::Text(text)] => {
            if is_path(text) {
                return without_query(text);
            }
            let from_host = text
                .split_once("//")
                .map_or(text.as_str(), |(_, host)| host);
            match from_host.find('/') {
                Some(path) => without_query(&from_host[path..]),
                None => Pattern::text(MAIN),
            }
        }
        [] => Pattern::text(MAIN),
        // `/rooms/${id}`.
        [Piece::Text(start), ..] if is_path(start) => address.clone(),
        // `${URL}/admin`: what stands before is the server.
        [.., Piece::Open, Piece::Text(end)] if is_path(end) => without_query(end),
        _ => Pattern::open(),
    }
}

/// An address that only a setting holds may name a namespace. When the servers have no other than
/// the main one, it can only be that.
fn settle(lists: &mut Lists) {
    let mut has_server = false;
    for end in &lists.ends {
        let is_server = matches!(
            (end.road, end.side),
            (TO_SERVER, Side::Receives) | (TO_APP, Side::Sends)
        );
        if is_server && end.proven {
            has_server = true;
            if end.channel.plain() != Some(MAIN) {
                return;
            }
        }
    }
    if !has_server {
        return;
    }
    for end in &mut lists.ends {
        let is_ours = matches!(
            end.road,
            TO_APP | TO_SERVER | answers::TO_APP | answers::TO_SERVER
        );
        if is_ours && end.channel == Pattern::open() {
            end.channel = Pattern::text(MAIN);
        }
    }
}
