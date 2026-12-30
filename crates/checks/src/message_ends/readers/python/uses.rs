//! Every use of a server or a client in Python.

use super::callers::In;
use super::*;
use crate::message_ends::readers::socket_io::answers;

/// What a server or a client does that sends and receives no message of the app.
const HARMLESS: &[&str] = &[
    "enter_room",
    "leave_room",
    "close_room",
    "rooms",
    "disconnect",
    "save_session",
    "get_session",
    "session",
    "run",
    "sleep",
    "init_app",
    "attach",
    "connect",
    "wait",
    "shutdown",
    "stop",
    "async_mode",
    "manager",
    "eio",
    "sid",
    "connected",
    "transport",
    "get_environ",
    "start_background_task",
    "on_error",
    "on_error_default",
    "instrument",
    "test_client",
    "get_sid",
];
/// What a server or a client sends and receives with. Anything else that isn't called is a field
/// that the app put there itself, or tells something of the library.
const SENDS_OR_RECEIVES: &[&str] = &[
    "emit",
    "send",
    "call",
    "on",
    "event",
    "on_event",
    "register_namespace",
    "on_namespace",
    "server",
    // Whoever changes these adds receivers.
    "handlers",
    "namespace_handlers",
];
/// Functions that only look at what they are given.
const LOOKS: &[&str] = &[
    "hasattr",
    "isinstance",
    "callable",
    "print",
    "len",
    "bool",
    "id",
    "repr",
    "str",
    "type",
];
/// The functions of Flask-SocketIO that work for the connection at hand.
const OF_FLASK: &[&str] = &[
    "join_room",
    "leave_room",
    "close_room",
    "rooms",
    "disconnect",
    "ConnectionRefusedError",
];

impl<'t> Walk<'t> {
    /// Everything of the library that a file names.
    pub(super) fn start(&mut self) {
        for at in 0..self.files.len() {
            for index in 0..self.files[at].nodes.len() {
                let node = self.files[at].nodes[index];
                if !matches!(node.kind(), "identifier" | "attribute") {
                    continue;
                }
                let Some(up) = self.files[at].up(node) else {
                    continue;
                };
                let is_part = up.kind() == "attribute" && node.kind() == "identifier";
                if is_part || self.files[at].scopes.upward.is_in_import(node) {
                    continue;
                }
                let of = self.files[at].outside(node);
                let of = of.filter(|(module, ..)| is_library(module));
                if let Some((module, name, is_sure)) = of {
                    let is_flask = module == "flask_socketio";
                    self.library(at, node, name, is_flask, !is_sure);
                }
            }
        }
    }

    fn library(
        &mut self,
        at: usize,
        node: Node<'t>,
        name: &'t str,
        is_flask: bool,
        is_hidden: bool,
    ) {
        let Some(up) = self.files[at].up(node) else {
            return;
        };
        let is_called = up.kind() == "call" && up.child_by_field_name("function") == Some(node);
        if is_flask && matches!(name, "emit" | "send") {
            let conn = Conn::sure(Part::Server).hidden_if(is_hidden);
            if !is_called {
                return self.lost(at, node, conn);
            }
            let namespace = self.answered_in(at, node);
            return self.sends(at, up, name, conn, Some(&namespace));
        }
        if is_flask && OF_FLASK.contains(&name) {
            return;
        }
        let Some(conn) = made_by(name).map(Conn::sure) else {
            return;
        };
        let conn = conn.hidden_if(is_hidden);
        if self.files[at].is_broken() {
            self.lost(at, node, conn);
        }
        if is_called {
            return self.goes_to(at, up, conn);
        }
        // `def register(sio: AsyncServer)`: whoever calls it, it gets a server.
        if let Some(parameter) =
            self.files[at].above(node, &["typed_parameter", "typed_default_parameter"])
        {
            let name = parameter.child_by_field_name("name");
            let name = name.or_else(|| named_children(parameter).first().copied());
            let function = self.files[at].above(parameter, &["function_definition"]);
            if let (Some(name), Some(function)) = (name, function) {
                let name = self.files[at].text(name).to_string();
                self.hold(conn, By::Name(at, Some(function.start_byte()), name));
            }
        } else if self.files[at].above(node, &["type"]).is_none()
            && !self.is_asked_for(at, node)
            // What stands between the library's own servers sends nothing by itself, unless it is
            // made for that.
            && (!name.ends_with("Manager") || self.sends_without_a_server())
        {
            self.lost(at, node, conn);
        }
    }

    /// `isinstance(server, SocketIO)`, also with a tuple of classes.
    fn is_asked_for(&self, at: usize, class: Node<'t>) -> bool {
        let call = self.files[at].above(class, &["call"]);
        let called = call.and_then(|call| call.child_by_field_name("function"));
        called.is_some_and(|f| matches!(self.files[at].text(f), "isinstance" | "issubclass"))
    }

    /// Whether the code makes a manager that only sends: `RedisManager(url, write_only=True)`.
    fn sends_without_a_server(&self) -> bool {
        self.files
            .iter()
            .any(|f| f.names.contains_key("write_only"))
    }

    /// Where an expression goes that stands for the server or the client.
    pub(super) fn goes_to(&mut self, at: usize, node: Node<'t>, conn: Conn) {
        let Some(up) = self.files[at].up(node) else {
            return;
        };
        match up.kind() {
            "assignment" if up.child_by_field_name("right") == Some(node) => {
                match up.child_by_field_name("left") {
                    Some(left) => self.kept_in(at, up, left, node, conn),
                    None => self.lost(at, node, conn),
                }
                // `core.sio = sio = AsyncServer()`
                if self.files[at]
                    .up(up)
                    .is_some_and(|u| u.kind() == "assignment")
                {
                    self.goes_to(at, up, conn);
                }
            }
            // `def get_server(): return sio`
            "return_statement" => {
                let function = self.files[at].above(up, &["function_definition", "lambda"]);
                let calls = function
                    .filter(|f| f.kind() == "function_definition")
                    .and_then(|function| self.calls_of(at, function))
                    .filter(|calls| calls.complete && !calls.all.is_empty());
                match calls {
                    Some(calls) => {
                        for (file, call) in calls.all {
                            if self.given_back.insert((file, call.start_byte(), conn)) {
                                self.goes_to(file, call, conn);
                            }
                        }
                    }
                    None => self.lost(at, node, conn),
                }
            }
            // `self.sio, self.redis = sio, redis`
            "expression_list" => {
                let index = named_children(up).iter().position(|part| *part == node);
                let given = self.files[at].up(up).filter(|a| a.kind() == "assignment");
                let left = given.and_then(|a| a.child_by_field_name("left"));
                let left = left.map(named_children);
                match left.zip(index).and_then(|(left, n)| left.get(n).copied()) {
                    Some(left) => self.kept_in(at, up, left, node, conn),
                    None => self.lost(at, node, conn),
                }
            }
            "attribute" if up.child_by_field_name("object") == Some(node) => {
                // `sio.started = True` changes nothing of what it sends.
                let is_set = self.files[at].up(up).is_some_and(|given| {
                    given.kind() == "assignment" && given.child_by_field_name("left") == Some(up)
                });
                if !is_set {
                    self.member(at, up, conn);
                }
            }
            "argument_list" | "keyword_argument" => self.handed_to(at, node, conn),
            "assignment"
            | "expression_statement"
            | "comparison_operator"
            | "not_operator"
            | "global_statement"
            | "import_from_statement"
            | "pattern_list"
            | "tuple_pattern"
            | "aliased_import"
            | "dotted_name" => {}
            "if_statement" | "elif_clause" => {}
            // `boto3.client("sqs")`
            "call" if !conn.proven => {}
            _ => self.lost(at, node, conn),
        }
    }

    /// `left` is given the server or the client in the assignment `up`.
    fn kept_in(&mut self, at: usize, up: Node<'t>, left: Node<'t>, node: Node<'t>, conn: Conn) {
        match left.kind() {
            "identifier" => {
                let name = self.files[at].text(left).to_string();
                let scope = self.files[at].scopes.around(left, &name);
                let start = scope.map(|scope| scope.start_byte());
                let class = scope.filter(|scope| scope.kind() == "class_definition");
                let by = match class {
                    Some(class) => By::Key(Owner::Class(at, class.start_byte()), name),
                    None => By::Name(at, start, name),
                };
                self.hold(conn, by);
            }
            "attribute" => {
                let key = left.child_by_field_name("attribute");
                let key = key.map_or("", |k| self.files[at].text(k)).to_string();
                let object = left.child_by_field_name("object");
                let object = object.map_or("", |o| last_key(self.files[at].text(o)));
                let class = self.files[at].above(up, &["class_definition"]);
                let owner = match class.filter(|_| object == "self") {
                    Some(class) => Owner::Class(at, class.start_byte()),
                    None => Owner::Named(object.to_string()),
                };
                self.hold(conn, By::Key(owner, key));
            }
            _ => self.lost(at, node, conn),
        }
    }

    /// The server is an argument.
    fn handed_to(&mut self, at: usize, node: Node<'t>, conn: Conn) {
        let up = self.files[at].up(node);
        let keyword = up.filter(|up| up.kind() == "keyword_argument");
        let keyword = keyword.and_then(|k| k.child_by_field_name("name"));
        let keyword = keyword.map(|k| self.files[at].text(k));
        let Some(call) = self.files[at].above(up.unwrap_or(node), &["call"]) else {
            return self.lost(at, node, conn);
        };
        let Some(function) = call.child_by_field_name("function") else {
            return self.lost(at, node, conn);
        };
        if LOOKS.contains(&self.files[at].text(function)) {
            return;
        }
        // `ASGIApp(sio)`, `AsyncServer(client_manager=manager)`
        if self.files[at].is_of_library(function, |_| true) {
            return;
        }
        if self.is_app_around(at, function) {
            return;
        }
        let index = Arguments::of(&self.files[at], call);
        let index = index.plain.iter().position(|a| *a == node);
        let parameter = self
            .names_in(at, function)
            .and_then(|(file, name)| self.parameter(file, name, index, keyword));
        match parameter {
            Some(by) => self.hold(conn, by),
            None => self.lost(at, node, conn),
        }
    }

    /// `class SocketApp(socketio.ASGIApp)` that makes nothing of what it is given.
    fn is_app_around(&self, at: usize, function: Node<'t>) -> bool {
        let Some((file, name)) = self.names_in(at, function) else {
            return false;
        };
        let of = &self.files[file];
        let mut classes = of.nodes.iter().filter(|n| {
            n.kind() == "class_definition"
                && n.child_by_field_name("name").map(|n| of.text(n)) == Some(name)
        });
        let (Some(class), None) = (classes.next(), classes.next()) else {
            return false;
        };
        let bases = class
            .child_by_field_name("superclasses")
            .map(named_children)
            .unwrap_or_default();
        let is_app = |name: &str| name.ends_with("App") || name == "Middleware";
        bases.iter().any(|base| of.is_of_library(*base, is_app))
            && !descendants(*class).into_iter().any(|n| {
                matches!(
                    of.text(n),
                    "__init__" | "engineio_server" | "socketio_server"
                )
            })
    }

    /// The parameter that gets an argument: of a function, or of what makes an object.
    fn parameter(
        &self,
        at: usize,
        name: &str,
        index: Option<usize>,
        keyword: Option<&str>,
    ) -> Option<By> {
        let file = &self.files[at];
        let named = |node: Node<'t>, wanted: &str| {
            node.child_by_field_name("name").map(|n| file.text(n)) == Some(wanted)
        };
        let is_of_file = |node: &Node<'t>| {
            let up = file.up(*node);
            file.above(up?, &["class_definition", "function_definition"])
                .is_none()
                .then_some(())
        };
        let kinds = ["function_definition", "class_definition"];
        let mut all = file
            .nodes
            .iter()
            .filter(|n| kinds.contains(&n.kind()) && named(**n, name) && is_of_file(n).is_some());
        let (found, None) = (*all.next()?, all.next()) else {
            return None;
        };
        let (function, first) = if found.kind() == "class_definition" {
            let inner = descendants(found).into_iter();
            let mut inner = inner.filter(|n| n.kind() == "function_definition");
            (inner.find(|n| named(*n, "__init__"))?, 1)
        } else {
            (found, 0)
        };
        let parameters = named_children(function.child_by_field_name("parameters")?);
        let name_of = |node: Node<'t>| file.name_of_parameter(node);
        let name = match (index, keyword) {
            (_, Some(keyword)) => {
                let mut all = parameters.iter().filter_map(|p| name_of(*p));
                all.find(|name| *name == keyword)?
            }
            (Some(index), None) => name_of(*parameters.get(index + first)?)?,
            _ => return None,
        };
        let is_star = |p: &Node<'t>| p.kind().ends_with("splat_pattern");
        if parameters
            .iter()
            .take(index.map_or(0, |i| i + first))
            .any(is_star)
        {
            return None;
        }
        Some(By::Name(at, Some(function.start_byte()), name.to_string()))
    }

    /// Every place in the repository that a holder is named at.
    pub(super) fn follow(&mut self, holder: &Holder) {
        let conn = holder.conn;
        match &holder.by {
            By::Key(owner, key) => {
                for at in 0..self.files.len() {
                    let file = &self.files[at];
                    let named = file.names.get(key.as_str()).into_iter().flatten();
                    let members = named.filter_map(|name| {
                        let up = file.up(*name)?;
                        (up.child_by_field_name("attribute") == Some(*name)).then_some(up)
                    });
                    let all: Vec<(Node<'t>, bool)> = members
                        .filter_map(|m| Some((m, keeps(&self.files, at, m, owner)?)))
                        .collect();
                    self.each(at, conn, all);
                }
            }
            By::Name(at, scope, name) => {
                let file = &self.files[*at];
                let named = file.names.get(name.as_str()).into_iter().flatten();
                let named = named.filter(|n| file.is_name(**n)).map(|node| {
                    let around = file.scopes.around(*node, name);
                    (*node, around.map(|around| around.start_byte()))
                });
                let (own, others): (Vec<_>, Vec<_>) = named.partition(|(_, of)| of == scope);
                self.each(*at, conn, own.into_iter().map(|(n, _)| (n, true)).collect());
                if scope.is_some() {
                    return;
                }
                let hidden = others.into_iter().map(|(node, around)| {
                    let by = By::Name(*at, around, name.clone());
                    (by, node, conn)
                });
                self.hidden.extend(hidden);
                // Who imports it.
                let importers = self.importers.get(at).cloned().unwrap_or_default();
                for from in importers {
                    let file = &self.files[from];
                    let stars = file
                        .stars
                        .iter()
                        .any(|m| self.file_of(from, m) == Some(*at));
                    let aliases = file.scopes.imports().filter(|(_, _, (module, of))| {
                        *of == Some(name.as_str())
                            && self.imported(from, module, name) == Some((*at, false))
                    });
                    let mut names: Vec<(Scope, String)> = aliases
                        .map(|(scope, local, _)| (scope, local.to_string()))
                        .collect();
                    names.extend(stars.then(|| (None, name.clone())));
                    names.sort();
                    for (scope, local) in names {
                        self.hold(conn, By::Name(from, scope, local));
                    }
                    // `core.sio`
                    let named = self.files[from].names.get(name.as_str());
                    let members = named.into_iter().flatten().filter_map(|key| {
                        let up = self.files[from].up(*key)?;
                        (up.child_by_field_name("attribute") == Some(*key)).then_some(())?;
                        let (file, of, is_sure) = self.may_be_in(from, up)?;
                        ((file, of) == (*at, name.as_str())).then_some((up, is_sure))
                    });
                    let members: Vec<(Node<'t>, bool)> = members.collect();
                    for (member, is_sure) in members {
                        let conn = conn.hidden_if(!is_sure);
                        self.each(from, conn, vec![(member, true)]);
                    }
                }
            }
        }
    }

    /// These places have it, each with whether the code shows that.
    fn each(&mut self, at: usize, conn: Conn, found: Vec<(Node<'t>, bool)>) {
        if let (Some((first, _)), true) = (found.first(), self.files[at].is_broken()) {
            self.lost(at, *first, conn);
        }
        for (node, proven) in found {
            let proven = conn.proven && proven;
            self.goes_to(at, node, Conn { proven, ..conn });
        }
    }

    /// The namespace that `emit` of Flask-SocketIO answers in: that of the message at hand.
    fn answered_in(&mut self, at: usize, node: Node<'t>) -> Pattern {
        let around = self.files[at].above(node, &["decorated_definition"]);
        for decorator in around.into_iter().flat_map(named_children) {
            let call = named_children(decorator).first().copied();
            let call = call.filter(|c| decorator.kind() == "decorator" && c.kind() == "call");
            let Some(call) = call else {
                continue;
            };
            let method = call.child_by_field_name("function");
            let method = method.map_or("", |m| last_key(self.files[at].text(m)));
            if matches!(method, "on" | "event") {
                let arguments = Arguments::of(&self.files[at], call);
                return self.namespace(at, &arguments, None);
            }
        }
        match self.has_namespaces {
            true => Pattern::open(),
            false => self.main(),
        }
    }

    /// `sio.on`, `sio.emit` and everything else a server can do.
    fn member(&mut self, at: usize, member: Node<'t>, conn: Conn) {
        let key = member.child_by_field_name("attribute");
        let key = key.map_or("", |k| self.files[at].text(k));
        let up = self.files[at].up(member);
        let call = up.filter(|up| up.child_by_field_name("function") == Some(member));
        let from = self.ends.len();
        self.used(at, member, (key, call), conn);
        let is_listener = matches!(key, "on" | "on_event" | "event");
        if is_listener && self.ends.len() > from {
            let handler = self.handler_of(at, member, call);
            let skip = self.values_before(conn.part);
            let body = handler.map_or(Body::NotShown, |(file, f)| self.taken(file, f, skip));
            let about = self.about.take();
            for end in &mut self.ends[from..] {
                end.body = body.clone();
            }
            let added = self.ends[from..].to_vec();
            for end in &added {
                if let Some(handler) = handler {
                    self.gets(handler, skip, end);
                }
                self.types_of(end, about);
                self.answers(end, handler);
            }
        }
    }

    fn used(
        &mut self,
        at: usize,
        member: Node<'t>,
        (key, call): (&'t str, Option<Node<'t>>),
        conn: Conn,
    ) {
        match (key, call) {
            ("emit" | "send" | "call", Some(call)) => self.sends(at, call, key, conn, None),
            ("on", Some(call)) => {
                let arguments = Arguments::of(&self.files[at], call);
                let channel = self.namespace(at, &arguments, None);
                let name = arguments.get(0, "event").or(arguments.get(0, "message"));
                let name = name.filter(|_| !arguments.is_open);
                self.ends_of((Side::Receives, conn), &channel, name, at, member);
            }
            ("on_event", Some(call)) => {
                let arguments = Arguments::of(&self.files[at], call);
                let channel = self.namespace(at, &arguments, None);
                let name = arguments.get(0, "message");
                self.ends_of((Side::Receives, conn), &channel, name, at, member);
            }
            // The name of the function is the name of the message.
            ("event", call) => {
                let file = &self.files[at];
                let outer = file.up(call.unwrap_or(member));
                let function = outer
                    .filter(|d| d.kind() == "decorator")
                    .and_then(|d| file.up(d)?.child_by_field_name("definition"));
                let Some(name) = function.and_then(|f| f.child_by_field_name("name")) else {
                    return self.lost(at, member, conn);
                };
                let channel = match call {
                    Some(call) => {
                        let arguments = Arguments::of(&self.files[at], call);
                        self.namespace(at, &arguments, None)
                    }
                    None => self.main(),
                };
                self.mark_read(at, name);
                let name = Pattern::text(self.files[at].text(name));
                self.end((Side::Receives, conn), channel, name, at, member);
            }
            ("register_namespace" | "on_namespace", Some(call)) => {
                self.class_for(at, call, conn);
            }
            // `socketio.server.manager.rooms` counts who is there, `socketio.server.emit(...)` sends.
            ("server", None) if self.only_looks_at(at, member) => {}
            (key, None) if !SENDS_OR_RECEIVES.contains(&key) => {}
            (key, _) if HARMLESS.contains(&key) || !conn.proven => {}
            _ => self.lost(at, member, conn),
        }
    }

    /// Whether a use of the server inside takes something out of it that sends nothing.
    fn only_looks_at(&self, at: usize, server: Node<'t>) -> bool {
        let file = &self.files[at];
        let up = file.up(server).filter(|up| up.kind() == "attribute");
        let key = up.and_then(|up| up.child_by_field_name("attribute"));
        key.is_some_and(|key| !SENDS_OR_RECEIVES.contains(&file.text(key)))
    }

    /// The namespace a call names, or `other`, or the main one.
    fn namespace(&mut self, at: usize, of: &Arguments<'t>, other: Option<&Pattern>) -> Pattern {
        let named = of.named.iter().find(|(key, _)| *key == "namespace");
        match named.map(|(_, node)| *node) {
            Some(node) if self.files[at].text(node) == "None" => self.main(),
            Some(node) => every(self.name_of(at, node)),
            None if of.is_open => Pattern::open(),
            None => other.cloned().unwrap_or_else(|| self.main()),
        }
    }

    /// `sio.emit("paid", data)`, `sio.send(data)`.
    fn sends(
        &mut self,
        at: usize,
        call: Node<'t>,
        method: &str,
        conn: Conn,
        namespace: Option<&Pattern>,
    ) {
        let arguments = Arguments::of(&self.files[at], call);
        let channel = self.namespace(at, &arguments, namespace);
        let name = match (method, arguments.get(0, "event")) {
            ("send", _) if arguments.named.iter().any(|(key, _)| *key == "json") => Pattern::open(),
            ("send", _) => Pattern::text("message"),
            (_, name) => {
                return self.ends_of((Side::Sends, conn), &channel, name, at, call);
            }
        };
        self.end((Side::Sends, conn), channel, name, at, call);
        self.carries(self.given(at, call, method, None));
    }

    /// The app may wait for what a handler returns.
    fn answers(&mut self, of: &End, handler: Option<In<'t>>) {
        if of.side != Side::Receives || of.name.plain().is_none() {
            return;
        }
        let bodies = self.answers_in(handler).into_iter();
        self.ends.extend(bodies.map(|body| End {
            side: Side::Sends,
            road: answers::road_of(of.road),
            other_end: OtherEnd::NotNeeded,
            handler: None,
            body,
            ..of.clone()
        }));
    }

    /// One end for each name that the expression `name` may be, where the name is given.
    fn ends_of(
        &mut self,
        of: (Side, Conn),
        channel: &Pattern,
        name: Option<Node<'t>>,
        at: usize,
        node: Node<'t>,
    ) {
        let names = name.map(|name| self.names_of(at, name));
        for (name, by) in names.unwrap_or_else(|| vec![(Pattern::open(), None)]) {
            let name = match of.0 {
                Side::Receives => every(name),
                Side::Sends => name,
            };
            let body = match of.0 {
                Side::Sends => self.given(at, node, "emit", by),
                Side::Receives => Body::NotShown,
            };
            let (at, node) = by.unwrap_or((at, node));
            self.end(of, channel.clone(), name, at, node);
            if of.0 == Side::Sends {
                self.carries(body);
            }
        }
    }

    /// `sio.register_namespace(Game("/game"))`: each method `on_...` of the class gets a message.
    fn class_for(&mut self, at: usize, call: Node<'t>, conn: Conn) {
        let arguments = Arguments::of(&self.files[at], call);
        let made = arguments.get(0, "namespace_handler");
        let made = made.filter(|made| made.kind() == "call");
        let class = made.and_then(|made| {
            let (file, name) = self.names_in(at, made.child_by_field_name("function")?)?;
            let of = &self.files[file];
            let class = of.nodes.iter().find(|n| {
                n.kind() == "class_definition"
                    && n.child_by_field_name("name").map(|n| of.text(n)) == Some(name)
            })?;
            let mut bases = class
                .child_by_field_name("superclasses")
                .map(named_children)?
                .into_iter();
            // A class of our own in between may do anything.
            let is_plain =
                bases.all(|base| of.is_of_library(base, |name| name.ends_with("Namespace")));
            is_plain.then_some((made, file, *class))
        });
        let Some((made, file, class)) = class else {
            return self.lost(at, call, conn);
        };
        if self.files[file].is_broken() {
            return self.lost(file, class, conn);
        }
        let given = Arguments::of(&self.files[at], made);
        let namespace = match given.get(0, "namespace") {
            Some(node) => self.name_of(at, node),
            None => self.main(),
        };
        for node in descendants(class) {
            if node.kind() == "function_definition" {
                let name = node.child_by_field_name("name");
                let of = &self.files[file];
                let kinds = ["class_definition", "function_definition"];
                let owner = of.up(node).and_then(|up| of.above(up, &kinds));
                let Some(name) = name.filter(|_| owner == Some(class)) else {
                    continue;
                };
                let method = self.files[file].text(name);
                if method == "trigger_event" {
                    self.end(
                        (Side::Receives, conn),
                        namespace.clone(),
                        Pattern::open(),
                        file,
                        name,
                    );
                } else if let Some(event) = method.strip_prefix("on_") {
                    self.mark_read(file, name);
                    self.end(
                        (Side::Receives, conn),
                        namespace.clone(),
                        Pattern::text(event),
                        file,
                        name,
                    );
                    let skip = self.values_before(conn.part);
                    self.carries(self.taken(file, node, skip));
                    if let Some(end) = self.ends.last().filter(|_| self.is_added).cloned() {
                        self.gets((file, node), skip, &end);
                        self.answers(&end, Some((file, node)));
                    }
                }
                continue;
            }
            let is_self = node.kind() == "attribute"
                && node
                    .child_by_field_name("object")
                    .map(|o| self.files[file].text(o))
                    == Some("self");
            if !is_self {
                continue;
            }
            let key = node.child_by_field_name("attribute");
            let key = key.map_or("", |k| self.files[file].text(k));
            let call = self.files[file]
                .up(node)
                .filter(|up| up.child_by_field_name("function") == Some(node));
            match (key, call) {
                ("emit" | "send" | "call", Some(call)) => {
                    self.sends(file, call, key, conn, Some(&namespace));
                }
                ("emit" | "send" | "call" | "trigger_event", None) => self.lost(file, node, conn),
                _ => {}
            }
        }
    }
}

/// `state` of `app.state`.
pub(super) fn last_key(text: &str) -> &str {
    text.rsplit('.').next().unwrap_or(text)
}

/// Whether an object keeps under its key what `owner` keeps there: for sure, perhaps, or not.
fn keeps<'t>(files: &[File<'t>], at: usize, member: Node<'t>, owner: &Owner) -> Option<bool> {
    let object = files[at].text(member.child_by_field_name("object")?);
    let is_own = matches!(object, "self" | "cls");
    let class = is_own.then(|| files[at].above(member, &["class_definition"]));
    let Some(class) = class.flatten() else {
        return Some(*owner == Owner::Named(last_key(object).to_string()));
    };
    let Owner::Class(file, start) = owner else {
        return None;
    };
    let mut all = files[*file].nodes.iter();
    let name = all
        .find(|n| n.kind() == "class_definition" && n.start_byte() == *start)
        .and_then(|class| class.child_by_field_name("name"))
        .map(|name| files[*file].text(name))?;
    let bases = class.child_by_field_name("superclasses");
    let mut bases = bases.into_iter().flat_map(named_children);
    let is_it = (at, class.start_byte()) == (*file, *start);
    (is_it || bases.any(|base| last_key(files[at].text(base)) == name)).then_some(true)
}

/// `*` takes every message, and every namespace.
fn every(name: Pattern) -> Pattern {
    match name.plain() {
        Some("*") => Pattern::any(),
        _ => name,
    }
}

impl<'t> File<'t> {
    /// Whether an identifier stands for a value, and is no key of something else.
    pub(super) fn is_name(&self, node: Node<'t>) -> bool {
        let Some(up) = self.up(node).filter(|_| node.kind() == "identifier") else {
            return false;
        };
        let is_field = |field: &str| up.child_by_field_name(field) == Some(node);
        match up.kind() {
            "attribute" => is_field("object"),
            "keyword_argument" => is_field("value"),
            "parameters" | "lambda_parameters" | "typed_parameter" => false,
            "default_parameter" | "typed_default_parameter" => is_field("value"),
            _ => !self.scopes.upward.is_in_import(node),
        }
    }
}
