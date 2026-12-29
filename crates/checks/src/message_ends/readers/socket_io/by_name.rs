//! Sockets that nothing but their name shows, and the side of the connection that a file stands
//! on.

use super::*;

impl Walk<'_, '_, '_> {
    /// `x.on(name)` and `x.emit(name)` where the code doesn't show what `x` is: a socket out of a
    /// context, a state or a map. It may be the other end of something and is no fault itself.
    pub(super) fn not_proven(&mut self) {
        let has = |is_app: bool| self.files.iter().any(|(_, app)| *app == is_app);
        let (has_app, has_server) = (has(true), has(false));
        for call in self.code.calls() {
            let Some((object, method)) = self.code.method(call) else {
                continue;
            };
            let side = match method {
                "emit" | "emitWithAck" => Some(Side::Sends),
                "on" | "once" => Some(Side::Receives),
                "send" if self.is_sent_as_an_object(object) => Some(Side::Sends),
                method if STOPS.contains(&method) => None,
                _ => continue,
            };
            if self.is_found(call) {
                continue;
            }
            let is_socket = self.is_a_socket_by_name(object);
            let is_hidden = match self.code.maker(object) {
                Maker::Hidden => true,
                Maker::NotShown => false,
                // `$socket` of a store, or a socket that another script of the page made.
                Maker::Other
                    if self.code.is_global(object)
                        && (is_socket
                            || self
                                .code
                                .last_name(object)
                                .is_some_and(|n| n.starts_with('$'))) =>
                {
                    false
                }
                // `page.on("load")` belongs to something else.
                // `get(socket)` gives what a store holds.
                Maker::Package(..) if is_socket || self.is_taken_out(object) => false,
                Maker::Package(..) => {
                    self.stopped(call);
                    continue;
                }
                Maker::Other => continue,
            };
            // `socket.io.on("reconnect", ...)`: what holds the connection has only events of the
            // library. `this.io` may be the server.
            let is_manager = self.code.member(object).is_some_and(|(of, key)| {
                let holds = self.code.last_name(of).is_some_and(is_called_a_socket);
                key == "io" && (holds || self.is_apps(of))
            });
            let Some(side) = side.filter(|_| !is_manager) else {
                self.stopped(call);
                continue;
            };
            let Some(name) = self.code.argument(call, 0) else {
                continue;
            };
            let is_send = method == "send";
            let names = match is_send {
                true => vec![Written::of(Pattern::text("message"))],
                false => self.code.names(name),
            };
            // What a server is told itself, on something that may be another server.
            if side == Side::Receives
                && names
                    .iter()
                    .all(|n| n.pattern.plain() == Some(OWN_OF_SERVERS))
            {
                self.stopped(call);
                continue;
            }
            let (app, server) = self.sides_of(call.file);
            // A socket that a store, a class or the page keeps: its name says what it is, and the
            // code around it on which side it stands.
            let is_a_socket = is_socket;
            let is_socket = app != server
                && is_socket
                && (is_send || !names.iter().any(|name| may_be_plain(&name.pattern)));
            for (part, stands_there) in [
                (Part::AppSocket, app && (has_app || is_hidden)),
                (Part::ServerSocket, server && (has_server || is_hidden)),
            ] {
                if stands_there {
                    let from = self.lists.ends.len();
                    self.add(side, part, &Pattern::open(), &names, call, is_socket);
                    if !is_a_socket {
                        for end in &mut self.lists.ends[from..] {
                            if end.name == Pattern::open() {
                                end.not_shown = Some(NOBODY_KNOWS);
                            }
                        }
                    }
                }
            }
        }
        // A call that is an end itself runs the library and no helper of the repository.
        let not_sure = std::mem::take(&mut self.not_sure).into_iter();
        let ends = not_sure.filter(|(by, _)| !self.is_found(*by));
        let ends: Vec<End> = ends.map(|(_, end)| end).collect();
        self.lists.ends.extend(ends);
    }

    /// `socket.json.send(message)`: no other socket has this.
    fn is_sent_as_an_object(&self, object: At) -> bool {
        self.code
            .member(object)
            .is_some_and(|(_, key)| key == "json")
            && self.is_a_socket_by_name(object)
    }

    /// `get(live)`, `app.get("live")`: what somebody put there.
    fn is_taken_out(&self, object: At) -> bool {
        let Value::Code(made) = self.code.program.value(object) else {
            return false;
        };
        let is_get = |name: Option<&str>| matches!(name, Some("get" | "inject"));
        self.code.program.kind(made) == "call_expression" && is_get(self.code.last_name(made))
    }

    /// Whether the name of an object says that it is a socket: `socket.volatile`, `get(socket)`,
    /// and `connection` when that is what it was given.
    fn is_a_socket_by_name(&self, object: At) -> bool {
        const ONLY_HOW: &[&str] = &[
            "volatile",
            "json",
            "local",
            "broadcast",
            "timeout",
            "compress",
            "to",
            "in",
            "except",
            "sockets",
        ];
        let code = self.code;
        let mut object = object;
        for _ in 0..MAX_STEPS {
            if code.last_name(object).is_some_and(is_called_a_socket) {
                return true;
            }
            let before = code
                .member(object)
                .or_else(|| code.method(object))
                .filter(|(_, key)| ONLY_HOW.contains(key));
            if let Some((of, _)) = before {
                object = of;
                continue;
            }
            let value = code.program.value(object);
            match value {
                Value::Code(made) if made != object => object = made,
                Value::Code(made) => {
                    // `get(socket)`, `useContext(SocketContext)`
                    let first = code.argument(made, 0).and_then(|a| {
                        let is_text = code.program.kind(a) == "string";
                        let text = is_text.then(|| code.program.text(a).trim_matches(['"', '\'']));
                        text.or_else(|| code.last_name(a))
                    });
                    return first.is_some_and(|name| {
                        is_called_a_socket(name)
                            || is_called_a_socket(name.trim_end_matches("Context"))
                    });
                }
                _ => return false,
            }
        }
        false
    }

    /// Whether a file shows by itself that it runs in a browser, or that it runs on a server:
    /// `document`, a component; `node:fs`, `client/` or `server/` in its path.
    fn looks_like_the_app(&self, file: FileId) -> Option<bool> {
        const OF_PAGES: &[&str] = &[
            "window",
            "document",
            "location",
            "localStorage",
            "sessionStorage",
            "navigator",
        ];
        const OF_SERVERS: &[&str] = &[
            "fs",
            "path",
            "http",
            "https",
            "crypto",
            "express",
            "koa",
            "fastify",
            "os",
            "net",
            "socket.io",
            "child_process",
        ];
        const OF_APPS: &[&str] = &[
            "react",
            "vue",
            "svelte",
            "socket.io-client",
            "@angular/core",
        ];
        let program = self.code.program;
        let path = program.path(file);
        if [".tsx", ".jsx"].iter().any(|end| path.ends_with(end)) {
            return Some(true);
        }
        let module = program.module(file)?;
        let mut packages = module.specifiers();
        packages.retain(|name| !name.starts_with('.'));
        let uses = |all: &[&str]| {
            let mut names = packages.iter().map(|name| name.trim_start_matches("node:"));
            names.any(|name| all.contains(&name))
        };
        let is_page = uses(OF_APPS)
            || apart::is_component_code(path)
            || OF_PAGES
                .iter()
                .any(|name| !module.undeclared(name).is_empty());
        let is_server = uses(OF_SERVERS) || !module.undeclared("process").is_empty();
        if is_page != is_server {
            return Some(is_page);
        }
        let folders: Vec<&str> = path.split('/').rev().skip(1).collect();
        let stands_in = |all: &[&str]| folders.iter().position(|folder| all.contains(folder));
        let app = stands_in(&[
            "client", "frontend", "web", "browser", "public", "static", "webapp",
        ]);
        let server = stands_in(&["server", "backend", "api", "node"]);
        match (app, server) {
            (None, None) => None,
            (Some(app), Some(server)) => Some(app < server),
            (app, _) => Some(app.is_some()),
        }
    }

    /// Whether a file may run in the app and on the server.
    fn sides_of(&mut self, file: FileId) -> (bool, bool) {
        if let Some(known) = self.sides.get(&file) {
            return *known;
        }
        let found = self.find_sides_of(file);
        self.sides.insert(file, found);
        found
    }

    fn find_sides_of(&self, file: FileId) -> (bool, bool) {
        let program = self.code.program;
        let known = |is_app: bool| self.files.contains(&(file, is_app));
        if known(true) != known(false) {
            return (known(true), known(false));
        }
        if let Some(is_app) = self.looks_like_the_app(file) {
            return (is_app, !is_app);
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

pub(super) fn is_called_a_server(name: &str) -> bool {
    let name = name.trim_matches(['_', '$', '#']).to_lowercase();
    matches!(
        name.as_str(),
        "io" | "sio" | "socketio" | "getio" | "ioserver" | "socketserver"
    )
}

/// Whether something is called `socket`, `_socket`, `$socket`, `chatSocket`, `getSocket()` or `io`.
fn is_called_a_socket(name: &str) -> bool {
    let name = name.trim_matches(['_', '$', '#']).to_lowercase();
    matches!(name.as_str(), "io" | "sio" | "socketio" | "getio" | "useio")
        || name.ends_with("socket")
}

/// Whether a socket of the platform or of another library tells this about itself too.
fn may_be_plain(name: &Pattern) -> bool {
    const PLAIN: &[&str] = &[
        "message",
        "data",
        "close",
        "end",
        "error",
        "open",
        "upgrade",
        "timeout",
        "drain",
        "ready",
        "finish",
        "lookup",
        "connect",
        "listening",
        "ping",
        "pong",
    ];
    name.plain().is_none_or(|name| PLAIN.contains(&name))
}
