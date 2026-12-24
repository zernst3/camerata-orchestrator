//! Every use of a server or a client in Python.

use super::names::is_global;
use super::*;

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
    "server",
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
                let Some(up) = node.parent() else {
                    continue;
                };
                let is_part = up.kind() == "attribute" && node.kind() == "identifier";
                let is_import = above(node, &["import_from_statement", "import_statement"]);
                if is_part || is_import.is_some() {
                    continue;
                }
                let of = self.files[at].outside(node);
                let Some((module, name)) = of.filter(|(module, _)| is_library(module)) else {
                    continue;
                };
                let is_flask = module == "flask_socketio";
                self.library(at, node, name, is_flask);
            }
        }
    }

    fn library(&mut self, at: usize, node: Node<'t>, name: &'t str, is_flask: bool) {
        let Some(up) = node.parent() else {
            return;
        };
        let is_called = up.kind() == "call" && up.child_by_field_name("function") == Some(node);
        if is_flask && matches!(name, "emit" | "send") {
            let conn = Conn::sure(Part::Server);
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
        if self.files[at].is_broken() {
            self.lost(at, node, conn);
        }
        if is_called {
            return self.goes_to(at, up, conn);
        }
        // `def register(sio: AsyncServer)`: whoever calls it, it gets a server.
        if let Some(parameter) = above(node, &["typed_parameter", "typed_default_parameter"]) {
            let name = parameter.child_by_field_name("name");
            let name = name.or_else(|| named_children(parameter).first().copied());
            let function = above(parameter, &["function_definition"]);
            if let (Some(name), Some(function)) = (name, function) {
                let name = self.files[at].text(name).to_string();
                self.hold(conn, By::Name(at, Some(function.start_byte()), name));
            }
        } else if above(node, &["type"]).is_none() {
            self.lost(at, node, conn);
        }
    }

    /// Where an expression goes that stands for the server or the client.
    fn goes_to(&mut self, at: usize, node: Node<'t>, conn: Conn) {
        let Some(up) = node.parent() else {
            return;
        };
        match up.kind() {
            "assignment" if up.child_by_field_name("right") == Some(node) => {
                let left = up.child_by_field_name("left");
                match left.map(|l| (l.kind(), l)) {
                    Some(("identifier", left)) => {
                        let name = self.files[at].text(left).to_string();
                        let function = above(up, &["function_definition"]);
                        let function = function
                            .filter(|f| !is_global(&self.files[at], *f, &name))
                            .map(|f| f.start_byte());
                        let class = above(up, &["class_definition", "function_definition"]);
                        let class = class.filter(|c| c.kind() == "class_definition");
                        self.hold(
                            conn,
                            match class {
                                Some(class) => By::Key(Owner::Class(at, class.start_byte()), name),
                                None => By::Name(at, function, name),
                            },
                        );
                    }
                    Some(("attribute", left)) => {
                        let key = left.child_by_field_name("attribute");
                        let key = key.map_or("", |k| self.files[at].text(k)).to_string();
                        let object = left.child_by_field_name("object");
                        let object = object.map_or("", |o| last_key(self.files[at].text(o)));
                        let class = above(up, &["class_definition"]);
                        let owner = match class.filter(|_| object == "self") {
                            Some(class) => Owner::Class(at, class.start_byte()),
                            None => Owner::Named(object.to_string()),
                        };
                        self.hold(conn, By::Key(owner, key));
                    }
                    _ => self.lost(at, node, conn),
                }
            }
            "attribute" if up.child_by_field_name("object") == Some(node) => {
                self.member(at, up, conn);
            }
            "argument_list" | "keyword_argument" => self.handed_to(at, node, conn),
            "assignment"
            | "expression_statement"
            | "comparison_operator"
            | "not_operator"
            | "global_statement"
            | "import_from_statement"
            | "aliased_import"
            | "dotted_name" => {}
            "if_statement" | "elif_clause" => {}
            // `boto3.client("sqs")`
            "call" if !conn.proven => {}
            _ => self.lost(at, node, conn),
        }
    }

    /// The server is an argument.
    fn handed_to(&mut self, at: usize, node: Node<'t>, conn: Conn) {
        let keyword = node.parent().filter(|up| up.kind() == "keyword_argument");
        let keyword = keyword.and_then(|k| k.child_by_field_name("name"));
        let keyword = keyword.map(|k| self.files[at].text(k));
        let Some(call) = above(node.parent().unwrap_or(node), &["call"]) else {
            return self.lost(at, node, conn);
        };
        let Some(function) = call.child_by_field_name("function") else {
            return self.lost(at, node, conn);
        };
        // `ASGIApp(sio)`, `AsyncServer(client_manager=manager)`
        let of = self.files[at].outside(function);
        if of.is_some_and(|(module, _)| is_library(module)) {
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
            let up = node.parent();
            above(up?, &["class_definition", "function_definition"])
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
        let name_of = |node: Node<'t>| match node.kind() {
            "identifier" => Some(file.text(node)),
            "typed_parameter" => named_children(node).first().map(|n| file.text(*n)),
            "default_parameter" | "typed_default_parameter" => {
                node.child_by_field_name("name").map(|n| file.text(n))
            }
            _ => None,
        };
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
                    let named = self.files[at].names.get(key.as_str()).into_iter().flatten();
                    let members = named.filter_map(|name| {
                        let up = name.parent()?;
                        (up.child_by_field_name("attribute") == Some(*name)).then_some(up)
                    });
                    let all: Vec<(Node<'t>, bool)> = members
                        .filter_map(|m| Some((m, keeps(&self.files, at, m, owner)?)))
                        .collect();
                    self.each(at, conn, all);
                }
            }
            By::Name(at, function, name) => {
                let file = &self.files[*at];
                let named = file.names.get(name.as_str()).into_iter().flatten();
                let named = named.filter(|n| is_name(**n) && is_in(file, **n, *function, name));
                let named = named.map(|node| (*node, true)).collect();
                self.each(*at, conn, named);
                if function.is_some() {
                    return;
                }
                // Who imports it.
                let importers = self.importers.get(at).cloned().unwrap_or_default();
                for from in importers {
                    let file = &self.files[from];
                    let stars = file
                        .stars
                        .iter()
                        .any(|m| self.file_of(from, m) == Some(*at));
                    let aliases = file.imports.iter().filter(|(_, (module, of))| {
                        *of == Some(name.as_str())
                            && self.imported(from, module, name) == Some((*at, false))
                    });
                    let mut names: Vec<String> =
                        aliases.map(|(local, _)| (*local).to_string()).collect();
                    names.extend(stars.then(|| name.clone()));
                    names.sort();
                    for local in names {
                        self.hold(conn, By::Name(from, None, local));
                    }
                    // `core.sio`
                    let named = self.files[from].names.get(name.as_str());
                    let members = named.into_iter().flatten().filter_map(|key| {
                        let up = key.parent()?;
                        let is_it = up.child_by_field_name("attribute") == Some(*key)
                            && self.names_in(from, up) == Some((*at, name.as_str()));
                        is_it.then_some((up, true))
                    });
                    let members = members.collect();
                    self.each(from, conn, members);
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
        let around = above(node, &["decorated_definition"]);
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
        let up = member.parent();
        let call = up.filter(|up| up.child_by_field_name("function") == Some(member));
        match (key, call) {
            ("emit" | "send" | "call", Some(call)) => self.sends(at, call, key, conn, None),
            ("on", Some(call)) => {
                let arguments = Arguments::of(&self.files[at], call);
                let channel = self.namespace(at, &arguments, None);
                let name = match arguments.get(0, "event").or(arguments.get(0, "message")) {
                    Some(name) if !arguments.is_open => self.name_of(at, name),
                    _ => Pattern::open(),
                };
                let name = every(name);
                self.end((Side::Receives, conn), channel, name, at, member);
            }
            ("on_event", Some(call)) => {
                let arguments = Arguments::of(&self.files[at], call);
                let channel = self.namespace(at, &arguments, None);
                let name = arguments
                    .get(0, "message")
                    .map(|name| self.name_of(at, name));
                let name = every(name.unwrap_or_else(Pattern::open));
                self.end((Side::Receives, conn), channel, name, at, member);
            }
            // The name of the function is the name of the message.
            ("event", call) => {
                let outer = call.unwrap_or(member).parent();
                let function = outer
                    .filter(|d| d.kind() == "decorator")
                    .and_then(|d| d.parent()?.child_by_field_name("definition"));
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
            (key, _) if HARMLESS.contains(&key) || !conn.proven => {}
            _ => self.lost(at, member, conn),
        }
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
            (_, Some(name)) => self.name_of(at, name),
            (_, None) => Pattern::open(),
        };
        self.end((Side::Sends, conn), channel, name, at, call);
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
            let is_plain = bases.all(|base| {
                let base = of.outside(base);
                base.is_some_and(|(module, name)| is_library(module) && name.ends_with("Namespace"))
            });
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
                let owner = node
                    .parent()
                    .and_then(|up| above(up, &["class_definition", "function_definition"]));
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
            let call = node
                .parent()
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
fn last_key(text: &str) -> &str {
    text.rsplit('.').next().unwrap_or(text)
}

/// Whether an object keeps under its key what `owner` keeps there: for sure, perhaps, or not.
fn keeps(files: &[File<'_>], at: usize, member: Node<'_>, owner: &Owner) -> Option<bool> {
    let object = files[at].text(member.child_by_field_name("object")?);
    let class = above(member, &["class_definition"]).filter(|_| matches!(object, "self" | "cls"));
    let Some(class) = class else {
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

/// Whether an identifier stands for a value, and is no key of something else.
fn is_name(node: Node<'_>) -> bool {
    let Some(up) = node.parent().filter(|_| node.kind() == "identifier") else {
        return false;
    };
    let is_field = |field: &str| up.child_by_field_name(field) == Some(node);
    match up.kind() {
        "attribute" => is_field("object"),
        "keyword_argument" => is_field("value"),
        "parameters" | "lambda_parameters" | "typed_parameter" => false,
        "default_parameter" | "typed_default_parameter" => is_field("value"),
        _ => above(node, &["import_from_statement", "import_statement"]).is_none(),
    }
}

/// Whether a name at a place is the one of `function`, or that of the whole file.
fn is_in(file: &File<'_>, node: Node<'_>, function: Option<usize>, name: &str) -> bool {
    let mut at = above(node, &["function_definition"]);
    while let Some(around) = at {
        if Some(around.start_byte()) == function {
            return true;
        }
        if function.is_none() && !is_global(file, around, name) && gets(file, around, name) {
            return false;
        }
        at = around
            .parent()
            .and_then(|up| above(up, &["function_definition"]));
    }
    function.is_none()
}

/// Whether a function has a parameter of this name.
fn gets(file: &File<'_>, function: Node<'_>, name: &str) -> bool {
    let all = function.child_by_field_name("parameters");
    let mut all = all.into_iter().flat_map(named_children);
    all.any(|p| {
        let of = p.child_by_field_name("name");
        let of = of
            .or_else(|| named_children(p).first().copied())
            .unwrap_or(p);
        file.text(of) == name
    })
}
