//! Socket.IO. Each direction is a road of its own, and a namespace is a channel. A room only
//! says who gets a message, so it is no part of what must agree.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::{Library, Trace};
use crate::client_server::app::flow::{Act, Start};
use crate::client_server::syntax::{At, FileId, Value};
use crate::message_ends::code::{Code, Maker, Written};
use crate::message_ends::form::{End, Lists, OtherEnd, Road, Side};
use crate::message_ends::pattern::{Pattern, Piece};

const TO_APP: Road = Road {
    name: "Socket.IO, server to app",
    back: Some("Socket.IO, app to server"),
};
const TO_SERVER: Road = Road {
    name: "Socket.IO, app to server",
    back: Some("Socket.IO, server to app"),
};
/// The namespace of a connection that names none.
const MAIN: &str = "/";
/// What the library tells a socket itself (`RESERVED_EVENTS` in its code), with the names of
/// version 2.
const OWN: &[&str] = &[
    "connect",
    "connect_error",
    "connect_timeout",
    "disconnect",
    "disconnecting",
    "error",
    "newListener",
    "removeListener",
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
    traces: &[
        // A component or a page with code in it. The end of the word, for `useSocket` too.
        trace(&[".emit(", "ocket"], Some(Side::Sends), TO_SERVER, false),
        trace(&[".on(", "ocket"], Some(Side::Receives), TO_APP, false),
        // Other languages have packages with these names.
        trace(&["socketio"], None, TO_APP, false),
        trace(&["socketio"], None, TO_SERVER, false),
        trace(&["socket_io"], None, TO_APP, false),
        trace(&["socket_io"], None, TO_SERVER, false),
        trace(&["go-socket.io"], None, TO_APP, false),
        trace(&["go-socket.io"], None, TO_SERVER, false),
        // The name that Python gives its server, in a file that only imports it.
        trace(&["sio."], None, TO_APP, false),
        trace(&["sio."], None, TO_SERVER, false),
        // Its handlers are methods with a decorator.
        trace(&["@nestjs/websockets"], None, TO_APP, true),
        trace(&["@nestjs/websockets"], None, TO_SERVER, true),
    ],
};

const fn trace(
    words: &'static [&'static str],
    side: Option<Side>,
    road: Road,
    also_in_code: bool,
) -> Trace {
    Trace {
        words,
        side,
        road,
        also_in_code,
    }
}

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
    };
    for call in code.calls() {
        walk.made_by(call);
    }
    while let Some((start, part, namespace)) = walk.open.pop() {
        for (path, act) in code.uses(start) {
            match act {
                Act::Called(call) => walk.called(part, &path, call, &namespace),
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
    package.starts_with("socket.io") || package.starts_with("@socket.io/")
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
            if !is_own(&package) {
                self.hide(
                    part,
                    call,
                    "a connection is handed to a package that is not read",
                );
            }
        }
    }

    fn called(&mut self, part: Part, path: &[&'s str], call: At, namespace: &Pattern) {
        let (mut part, mut path) = (part, path);
        // What only says how or to whom a message goes.
        while let [first, rest @ ..] = path {
            part = match (part, *first) {
                (_, "volatile") if !rest.is_empty() => part,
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
                let message = Written {
                    pattern: Pattern::text("message"),
                    by: None,
                };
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
                let every = Written {
                    pattern: Pattern::any(),
                    by: None,
                };
                self.end(Side::Receives, part, namespace, &[every], call);
                self.follow(call, part, namespace);
            }
            (Part::Server | Part::ServerSocket, "to" | "in" | "except") => {
                self.follow(call, Part::Server, namespace);
            }
            (_, "timeout" | "compress") => self.follow(call, part, namespace),
            (Part::AppSocket, "connect" | "open" | "off") => self.follow(call, part, namespace),
            (Part::Server, "of") => {
                let names = code.argument(call, 0).map(|name| code.names(name));
                let mut names = names.unwrap_or_else(|| vec![Written::open()]);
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
                let why = "a function that sees every message may handle it";
                let gap = code.gap(Some(Side::Receives), TO_SERVER, call, why);
                self.lists.gaps.push(gap);
            }
            _ => {}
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
        let handler = self.code.argument(call, 1);
        let handler = handler.and_then(|h| self.code.handler(h));
        for name in names {
            let mut end = self.code.end(side, road, namespace, name, call);
            if side == Side::Receives {
                end.handler.clone_from(&handler);
                if name.pattern.plain().is_some_and(|n| OWN.contains(&n)) {
                    end.other_end = OtherEnd::TheLibrary;
                }
            }
            end.proven &= proven;
            match name.by {
                Some(by) if !by.sure => self.not_sure.push((by.call, end)),
                _ => self.lists.ends.push(end),
            }
        }
    }

    /// `x.on(name)` and `x.emit(name)` where the code doesn't show what `x` is: a socket out of a
    /// context, a state or a map. It may be the other end of something and is no fault itself.
    fn not_proven(&mut self) {
        let has = |is_app: bool| self.files.iter().any(|(_, app)| *app == is_app);
        let (has_app, has_server) = (has(true), has(false));
        for call in self.code.calls() {
            let Some((object, method)) = self.code.method(call) else {
                continue;
            };
            let side = match method {
                "emit" | "emitWithAck" => Side::Sends,
                "on" | "once" => Side::Receives,
                _ => continue,
            };
            if self.is_found(call) {
                continue;
            }
            let is_hidden = match self.code.maker(object) {
                Maker::Hidden => true,
                Maker::NotShown => false,
                Maker::Package(..) | Maker::Other => continue,
            };
            let Some(name) = self.code.argument(call, 0) else {
                continue;
            };
            let names = self.code.names(name);
            let (app, server) = self.sides_of(call.file);
            for (part, stands_there) in [
                (Part::AppSocket, app && (has_app || is_hidden)),
                (Part::ServerSocket, server && (has_server || is_hidden)),
            ] {
                if stands_there {
                    self.add(side, part, &Pattern::open(), &names, call, false);
                }
            }
        }
        // A call that is an end itself runs the library and no helper of the repository.
        let not_sure = std::mem::take(&mut self.not_sure).into_iter();
        let ends = not_sure.filter(|(by, _)| !self.is_found(*by));
        let ends: Vec<End> = ends.map(|(_, end)| end).collect();
        self.lists.ends.extend(ends);
    }

    /// Whether a file may run in the app and on the server.
    fn sides_of(&self, file: FileId) -> (bool, bool) {
        let program = self.code.program;
        let known = |is_app: bool| self.files.contains(&(file, is_app));
        if known(true) != known(false) {
            return (known(true), known(false));
        }
        let path = program.path(file);
        if path.ends_with(".tsx") || path.ends_with(".jsx") {
            return (true, false);
        }
        let meets = |is_app: bool| {
            self.files
                .iter()
                .any(|(other, app)| *app == is_app && program.programs().meet(file, *other))
        };
        match (meets(true), meets(false)) {
            (false, false) => (true, true),
            sides => sides,
        }
    }
}

/// Whether several callers of a helper each give a namespace. Which of them an event is sent on
/// is not followed.
fn is_by_callers(names: &[Written]) -> bool {
    names.len() > 1 && names.iter().any(|name| name.by.is_some())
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
        if matches!(end.road, TO_APP | TO_SERVER) && end.channel == Pattern::open() {
            end.channel = Pattern::text(MAIN);
        }
    }
}
