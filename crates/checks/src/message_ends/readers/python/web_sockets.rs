//! Web sockets in Python: what FastAPI, Starlette, aiohttp, Django Channels, Tornado and
//! `websockets` have in common. A message is a dictionary that says itself what it is, sent as
//! JSON. The roads and the rest of it are those of `readers::web_socket`.

use super::callers::In;
use super::changes::Runs;
use super::kinds::Told;
use super::look::{From, Look};
use super::*;
use crate::message_ends::fields::kinds::{Others, KEYS};
use crate::message_ends::fields::{Given, Shape};
use crate::message_ends::nameless::NAMELESS;
use crate::message_ends::readers::web_socket::{no_name, NOT_COMPARED, TO_APP, TO_SERVER};

/// Names for names, helpers around helpers.
const MAX_DEPTH: usize = 5;
/// The messages of one place that sends.
const MAX_MESSAGES: usize = 500;
/// How often the files are looked for that call what was found.
const MAX_ROUNDS: usize = 3;
const SEES_EVERY: &str = "a function that sees every message may handle it";

/// Which end of a connection it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum At {
    App,
    Server,
}

/// A message that is sent: the dictionary, the expression that stands for it, and the call of the
/// helper that gives it. Without a dictionary the code doesn't show it.
pub(super) struct Message<'t> {
    pub(super) object: Option<In<'t>>,
    pub(super) whole: In<'t>,
    pub(super) by: Option<In<'t>>,
    /// The names of it in the functions that hand it on. Each may add fields.
    on_the_way: Vec<In<'t>>,
}

fn has_one(text: &str) -> bool {
    [
        "ebsocket",
        "ebSocket",
        "ws_connect(",
        "WSMsgType",
        "flask_sock",
    ]
    .iter()
    .any(|sign| text.contains(sign))
}

/// Adds the ends of the Python files, and says which parts of them were read.
pub(super) fn read(
    source: &Source<'_>,
    files: &[&(String, String)],
    lists: &mut Lists,
) -> super::Read {
    let speaks = |text: &str| {
        has_one(text)
            && [
                "send",
                "broadcast(",
                "recv",
                "receive",
                "write_message",
                "on_message",
                "iter_json",
                "iter_text",
                "async for",
            ]
            .iter()
            .any(|word| text.contains(word))
    };
    let paths: HashSet<&str> = files.iter().map(|(path, _)| path.as_str()).collect();
    let mut chosen: BTreeSet<&str> = BTreeSet::new();
    let mut trees: Vec<(&str, &str, Tree)> = Vec::new();
    for (path, _) in files.iter().filter(|(_, text)| speaks(text)) {
        add(files, path, &mut chosen, &mut trees);
    }
    if trees.is_empty() {
        return super::Read::new();
    }
    // The files that call them, and those that hold their constants.
    let mut done = 0;
    let has_models = trees.iter().any(|(_, text, _)| {
        [".model_dump", "asdict(", ".dict("]
            .iter()
            .any(|word| text.contains(word))
    });
    let mut signs: BTreeSet<String> = SENDS.iter().map(ToString::to_string).collect();
    for round in 0..MAX_ROUNDS {
        let mut calls: BTreeSet<String> = BTreeSet::new();
        let mut modules: Vec<String> = Vec::new();
        for (path, text, tree) in &trees[done..] {
            around_a_send(tree, text, &signs, &mut calls);
            // The class of a message may stand beside the function that makes it.
            if round == 0 || has_models {
                modules.extend(imported_by(path, text, tree));
            }
        }
        let from = done;
        done = trees.len();
        for module in modules {
            if let Some(path) = resolve_python_module(&module, &paths) {
                add(files, &path, &mut chosen, &mut trees);
            }
        }
        for (path, text) in files_that_register(files, &trees[from..]) {
            if !chosen.contains(path.as_str()) && !text.is_empty() {
                add(files, path, &mut chosen, &mut trees);
            }
        }
        for (path, text) in files {
            if calls.iter().any(|call| text.contains(call.as_str())) {
                add(files, path, &mut chosen, &mut trees);
            }
        }
        if done == trees.len() {
            break;
        }
        signs = calls;
    }
    trees.sort_by_key(|(path, ..)| *path);
    let texts = files.iter().map(|(p, t)| (p.as_str(), t.as_str()));
    let mut walk = Walk::new(source, &trees, texts.collect());
    walk.look_around();
    walk.all_web_sockets();
    walk.done(lists)
}

/// Reads one more file.
fn add<'f>(
    files: &[&'f (String, String)],
    path: &str,
    chosen: &mut BTreeSet<&'f str>,
    trees: &mut Vec<(&'f str, &'f str, Tree)>,
) {
    let of = files.iter().find(|(known, _)| known == path);
    if let Some((path, text)) = of.filter(|(path, _)| !chosen.contains(path.as_str())) {
        chosen.insert(path);
        let tree = python::parse(text);
        trees.extend(tree.map(|tree| (path.as_str(), text.as_str(), tree)));
    }
}

/// The files that put something into a table of one of `trees`: `@on("paid")` after
/// `from app.table import on`, `ON["paid"] = on_paid` after `from app.table import ON`.
fn files_that_register<'f>(
    files: &[&'f (String, String)],
    trees: &[(&str, &str, Tree)],
) -> Vec<&'f (String, String)> {
    let mut signs: Vec<(&str, String)> = Vec::new();
    for (path, text, tree) in trees {
        let module = path.strip_suffix(".py").unwrap_or(path);
        let module = module.strip_suffix("/__init__").unwrap_or(module);
        let module = module.rsplit('/').next().unwrap_or(module);
        for name in fills_a_table(text, tree) {
            signs.push((module, format!("{name}(")));
            signs.push((module, format!("{name}[")));
            signs.push((module, format!("{name}.")));
        }
    }
    let registers = |text: &str| {
        let mut signs = signs.iter();
        signs.any(|(module, sign)| text.contains(module) && text.contains(sign.as_str()))
    };
    let files = files.iter().copied();
    files.filter(|(_, text)| registers(text)).collect()
}

/// The tables of a file that are asked with something that isn't written out, and the functions
/// that put what they get into one: `def on(kind): def keep(f): ON[kind] = f`.
fn fills_a_table<'t>(source: &'t str, tree: &Tree) -> BTreeSet<&'t str> {
    let mut found = BTreeSet::new();
    for node in descendants(tree.root_node()) {
        let key = node.child_by_field_name("subscript");
        let table = node.child_by_field_name("value");
        let (Some(key), Some(table)) = (key, table.filter(|_| node.kind() == "subscript")) else {
            continue;
        };
        if matches!(
            key.kind(),
            "string" | "integer" | "slice" | "unary_operator"
        ) || table.kind() != "identifier"
        {
            continue;
        }
        let (mut around, mut function) = (node.parent(), None);
        while let Some(up) = around {
            function = Some(up)
                .filter(|up| up.kind() == "function_definition")
                .or(function);
            around = up.parent();
        }
        let name = function.and_then(|function| function.child_by_field_name("name"));
        let mut is_put = node.parent();
        if is_put.is_some_and(|up| up.kind() == "attribute") {
            is_put = is_put.and_then(|up| up.parent());
        }
        let is_put = is_put.is_some_and(|up| match up.kind() {
            "assignment" => up.child_by_field_name("left") == Some(node),
            "call" => ["append(", "add("]
                .iter()
                .any(|m| text(up, source).contains(m)),
            _ => false,
        });
        found.extend(name.filter(|_| is_put).map(|name| text(name, source)));
        found.insert(text(table, source));
    }
    found
}

/// What sends a message.
const SENDS: &[&str] = &[
    ".send(",
    ".send_json(",
    ".send_text(",
    ".send_str(",
    "write_message(",
    ".put(",
    ".put_nowait(",
];

/// `broadcast(` for each function that calls one of these.
fn around_a_send(
    tree: &Tree,
    source: &str,
    signs: &BTreeSet<String>,
    found: &mut BTreeSet<String>,
) {
    for node in descendants(tree.root_node()) {
        if node.kind() != "function_definition" {
            continue;
        }
        let of = text(node, source);
        let name = node.child_by_field_name("name").map(|n| text(n, source));
        if let Some(name) = name.filter(|n| !n.starts_with("__") && n.len() > 3) {
            if signs.iter().any(|sign| of.contains(sign.as_str())) {
                found.insert(format!("{name}("));
            }
        }
    }
}

/// The modules that a file imports, from the top of the repository.
fn imported_by(path: &str, source: &str, tree: &Tree) -> Vec<String> {
    let folder: Vec<&str> = path.split('/').collect();
    let whole = |module: &str| {
        let dots = module.chars().take_while(|c| *c == '.').count();
        if dots == 0 {
            return module.to_string();
        }
        let mut parts = folder[..folder.len().saturating_sub(dots)].to_vec();
        parts.extend(module[dots..].split('.').filter(|p| !p.is_empty()));
        parts.join(".")
    };
    let mut found = Vec::new();
    for node in descendants(tree.root_node()) {
        if node.kind() != "import_from_statement" {
            continue;
        }
        let Some(module) = node.child_by_field_name("module_name") else {
            continue;
        };
        let base = whole(text(module, source));
        for part in named_children(node).into_iter().filter(|p| *p != module) {
            let name = part.child_by_field_name("name").unwrap_or(part);
            found.push(format!("{base}.{}", text(name, source)));
        }
        found.push(base);
    }
    found
}

impl<'t> Walk<'t> {
    pub(super) fn all_web_sockets(&mut self) {
        for at in 0..self.files.len() {
            if has_one(self.files[at].source) {
                self.web_sockets(at);
            }
        }
        self.without_own_ways();
    }

    fn web_sockets(&mut self, at: usize) {
        let nodes = self.files[at].nodes.clone();
        for node in nodes {
            match node.kind() {
                "call" => {
                    self.is_sent(at, node);
                    self.is_handed_on(at, node);
                    self.is_received(at, node);
                }
                "for_statement" => self.loops(at, node),
                "function_definition" => self.is_handler(at, node),
                _ => {}
            }
        }
    }

    pub(super) fn method(&self, at: usize, call: Node<'t>) -> Option<(Node<'t>, &'t str)> {
        let function = call.child_by_field_name("function")?;
        (function.kind() == "attribute").then_some(())?;
        let method = function.child_by_field_name("attribute")?;
        let object = function.child_by_field_name("object")?;
        Some((object, self.files[at].text(method)))
    }

    // ── which end it is ──────────────────────────────────────────────────────

    /// Whether an expression is called as a web socket is.
    pub(super) fn is_socket(&self, at: usize, object: Node<'t>) -> bool {
        let file = &self.files[at];
        let name = last_key(file.text(object)).trim_matches('_').to_lowercase();
        if name == "self" {
            return self.is_in_a_consumer(at, object);
        }
        let whole = ["ws", "sock", "client", "conn", "connection", "peer"];
        whole.contains(&name.as_str()) || name.contains("socket") || name.ends_with("_ws")
    }

    fn is_in_a_consumer(&self, at: usize, node: Node<'t>) -> bool {
        let file = &self.files[at];
        let class = file.above(node, &["class_definition"]);
        let bases = class.and_then(|class| class.child_by_field_name("superclasses"));
        let bases = bases.map_or("", |bases| file.text(bases));
        bases.contains("Consumer") || bases.contains("WebSocket")
    }

    /// The end that a connection is, and whether the code shows that.
    pub(super) fn end_of(&self, at: usize, object: Node<'t>) -> (At, bool) {
        if let Some(end) = self.made_as(at, object, MAX_DEPTH) {
            return (end, true);
        }
        let text = self.files[at].source;
        let has = |signs: &[&str]| signs.iter().any(|sign| text.contains(sign));
        let is_app = has(APP);
        match (is_app, has(SERVER)) {
            (true, false) => (At::App, true),
            (true, true) => (At::Server, false),
            _ => (At::Server, true),
        }
    }

    /// `WebSocketManager()`: a class of the app with a method that sends.
    fn is_made_of_the_app(&self, text: &str) -> bool {
        let name = text.split('(').next().unwrap_or(text).trim();
        let name = last_key(name);
        self.files.iter().any(|file| {
            let mut all = file.names.get(name).into_iter().flatten();
            all.any(|place| {
                let class = file.up(*place).filter(|up| up.kind() == "class_definition");
                class.is_some_and(|class| {
                    class.child_by_field_name("name") == Some(*place)
                        && ["def send", "def write_message"]
                            .iter()
                            .any(|sign| file.text(class).contains(sign))
                })
            })
        })
    }

    fn made_as(&self, at: usize, object: Node<'t>, left: usize) -> Option<At> {
        let left = left.checked_sub(1)?;
        let file = &self.files[at];
        let says = |text: &str| {
            if self.is_made_of_the_app(text) {
                return None;
            }
            let is_app = APP.iter().any(|sign| text.contains(sign));
            let is_server = SERVER.iter().any(|sign| text.contains(sign));
            match (is_app, is_server) {
                (true, false) => Some(At::App),
                (false, true) => Some(At::Server),
                _ => None,
            }
        };
        if object.kind() != "identifier" {
            let key = last_key(file.text(object));
            let all = file.names.get(key).into_iter().flatten();
            let values = all.filter_map(|name| {
                let up = file.up(*name).filter(|up| up.kind() == "attribute")?;
                let of = file.up(up).filter(|of| of.kind() == "assignment")?;
                (of.child_by_field_name("left") == Some(up)).then_some(of)?;
                of.child_by_field_name("right")
            });
            let mut found = values.filter_map(|value| match value.kind() {
                "identifier" => self.made_as(at, value, left),
                _ => says(file.text(value)),
            });
            return found.next();
        }
        let name = file.text(object);
        // `async with session.ws_connect(url) as ws:`
        let mut around = file.above(object, &["with_statement"]);
        while let Some(with) = around {
            let clause = named_children(with).into_iter();
            for clause in clause.filter(|c| c.kind() == "with_clause") {
                for item in named_children(clause) {
                    let item = file.text(item);
                    if item.ends_with(&format!("as {name}")) {
                        return says(item);
                    }
                }
            }
            around = file
                .up(with)
                .and_then(|up| file.above(up, &["with_statement"]));
        }
        if self.is_put_around(at, object) {
            return None;
        }
        if let Some(values) = self.local_values(at, object) {
            return values.iter().find_map(|value| says(file.text(*value)));
        }
        let function = file.scopes.around(object, name)?;
        let parameters = function.child_by_field_name("parameters")?;
        let parameters = named_children(parameters).into_iter();
        let mut parameters =
            parameters.filter(|parameter| file.name_of_parameter(*parameter) == Some(name));
        let kind = parameters.next()?.child_by_field_name("type");
        let kind = kind.map_or("", |kind| file.text(kind));
        if self.is_made_of_the_app(kind) {
            return None;
        }
        if kind.contains("ClientWebSocketResponse") || kind.contains("ClientConnection") {
            return Some(At::App);
        }
        if kind.contains("WebSocket") || kind.contains("ServerConnection") {
            return Some(At::Server);
        }
        let given = self.given_by_callers(at, object)?;
        let mut given = given.all.into_iter();
        given.find_map(|((at, value), _)| self.made_as(at, value, left))
    }

    // ── sending ──────────────────────────────────────────────────────────────

    /// `await safely(ws.send_json, message)`
    fn is_handed_on(&mut self, at: usize, call: Node<'t>) {
        let plain = Arguments::of(&self.files[at], call).plain;
        for pair in plain.windows(2) {
            let [send, value] = pair else {
                continue;
            };
            let file = &self.files[at];
            let method = send.child_by_field_name("attribute");
            let method = method.map_or("", |method| file.text(method));
            let object = send.child_by_field_name("object");
            let is_it = matches!(method, "send_json" | "send_text" | "send_str");
            if let Some(object) = object.filter(|_| is_it) {
                self.sends_value(at, call, (object, method), *value);
            }
        }
    }

    fn is_sent(&mut self, at: usize, call: Node<'t>) {
        let Some((object, method)) = self.method(at, call) else {
            return;
        };
        let arguments = Arguments::of(&self.files[at], call);
        let is_socket = self.is_socket(at, object);
        let is_self = self.files[at].text(object) == "self";
        let value = match method {
            "send_json" if is_socket || !is_self => {
                let name = if is_self { "content" } else { "data" };
                arguments.get(0, name)
            }
            "send_text" | "send_str" if is_socket || !is_self => arguments.get(0, "data"),
            "write_message" if is_socket || self.is_in_a_consumer(at, call) => {
                arguments.get(0, "message")
            }
            "send" if is_socket => arguments.get(0, "text_data"),
            // `websockets.broadcast(connections, text)`
            "broadcast" if self.files[at].text(object).starts_with("websockets") => {
                arguments.get(1, "message")
            }
            _ => return,
        };
        if let Some(value) = value {
            self.sends_value(at, call, (object, method), value);
        }
    }

    fn sends_value(
        &mut self,
        at: usize,
        call: Node<'t>,
        (object, method): (Node<'t>, &str),
        value: Node<'t>,
    ) {
        let mut messages = Vec::new();
        self.messages((at, value), None, MAX_DEPTH, &mut messages);
        let is_shown = messages.iter().any(|m| m.object.is_some());
        // Many things have a `send` and a `client`.
        if method == "send" && !is_shown {
            let name = self.files[at].text(object).to_lowercase();
            if !name.contains("ws") && !name.contains("websocket") {
                return;
            }
        }
        let not_shown = messages.iter().filter(|m| m.object.is_none());
        let not_shown = not_shown.filter(|m| !self.is_text(m.whole));
        let ways: Vec<Option<In<'t>>> = not_shown.map(|m| m.by).collect();
        // Several ways lead to the same message.
        let mut known = HashSet::new();
        messages.retain(|message| {
            let start = |(at, node): In<'t>| (at, node.start_byte());
            known.insert(match message.object {
                Some(object) => (Some(start(object)), message.by.map(start)),
                None => (None, self.is_text(message.whole).then_some((0, 0))),
            })
        });
        let (end, proven) = self.end_of(at, object);
        let road = match end {
            At::App => TO_SERVER,
            At::Server => TO_APP,
        };
        let is_own_way = self.is_own_way(at, object, method);
        let mut by_own_way = Vec::new();
        for message in messages {
            let Some(object) = message.object else {
                if self.is_text(message.whole) {
                    self.has_no_name(at, call);
                } else {
                    let name = Pattern::open();
                    self.add(
                        (Side::Sends, road),
                        Pattern::open(),
                        name,
                        (at, call),
                        proven,
                    );
                    self.hands_on((at, value), &ways, method != "send_json");
                }
                continue;
            };
            let mut names = self.names_in_message(&message, object);
            let is_nameless = names.is_empty();
            if is_nameless {
                self.has_no_name(at, call);
                names.push((Some(""), Pattern::text(NAMELESS), None));
            }
            for (key, name, by) in names {
                let by = by.or(message.by);
                let shape = self.shape(message.whole, by, fields::MAX_DEPTH);
                // The names of others hold it, or it is filled on the way.
                let shape = match shape {
                    Shape::Unknown => self.shape(object, by, fields::MAX_DEPTH),
                    shape => shape,
                };
                let shape = match shape {
                    Shape::Fields(fields) => {
                        let names = message.on_the_way.iter();
                        Shape::Fields(names.fold(fields, |mut fields, (at, name)| {
                            if name.kind() != "dictionary" {
                                return self.changed(*at, *name, *name, fields);
                            }
                            let more = self.shape((*at, *name), by, fields::MAX_DEPTH);
                            match more {
                                Shape::Fields(more) => fields.all.extend(more.all),
                                _ => fields.open = true,
                            }
                            fields
                        }))
                    }
                    shape => shape,
                };
                let channel = key.map_or_else(Pattern::open, Pattern::text);
                let place = by.unwrap_or((at, call));
                self.add((Side::Sends, road), channel, name, place, proven);
                self.stands_apart(at, place.0, end);
                if is_own_way {
                    self.carries(Body::NotShown);
                    by_own_way.extend(self.ends.len().checked_sub(1).filter(|_| self.is_added));
                    continue;
                }
                self.carries(Body::Given(Given {
                    values: vec![shape],
                    ..Given::default()
                }));
                if let Some(end) = self.ends.pop_if(|_| is_nameless) {
                    self.nameless.push(End {
                        other_end: OtherEnd::NotNeeded,
                        ..end
                    });
                }
            }
        }
        self.own_ways.extend(by_own_way);
    }

    /// Whether `manager.send_json(message)` runs a method of the app, which may add fields. Its own
    /// send is read too, and gives this place with what is really sent.
    fn is_own_way(&self, at: usize, object: Node<'t>, method: &str) -> bool {
        let is_method = |file: &File<'t>, name: Node<'t>| {
            let up = file
                .up(name)
                .filter(|up| up.kind() == "function_definition");
            up.is_some_and(|up| {
                up.child_by_field_name("name") == Some(name)
                    && file.above(up, &["class_definition"]).is_some()
            })
        };
        let has_own = self.files.iter().any(|file| {
            let mut all = file.names.get(method).into_iter().flatten();
            all.any(|name| is_method(file, *name))
        });
        // `self.ws.send_json(data)` in such a method is the one that sends.
        let file = &self.files[at];
        let around = file.above(object, &["function_definition"]);
        let around = around.and_then(|function| function.child_by_field_name("name"));
        let is_inside = around.is_some_and(|name| file.text(name) == method);
        has_own
            && !is_inside
            && self.made_as(at, object, MAX_DEPTH).is_none()
            && self.is_of_the_app(at, object, MAX_DEPTH) != Some(false)
    }

    /// `ws = Line(ws)`: from there on it is the app's own.
    fn is_put_around(&self, at: usize, object: Node<'t>) -> bool {
        let file = &self.files[at];
        let name = file.text(object);
        let scope = file.scopes.around(object, name);
        let mut all = file.names.get(name).into_iter().flatten();
        all.any(|place| {
            let up = file.up(*place).filter(|up| up.kind() == "assignment");
            let value = up.and_then(|up| up.child_by_field_name("right"));
            value.is_some_and(|value| self.is_made_of_the_app(file.text(value)))
                && file.scopes.around(*place, name) == scope
        })
    }

    /// Whether an object is one of a class of the app that sends. `None` when the code doesn't show
    /// it.
    fn is_of_the_app(&self, at: usize, object: Node<'t>, left: usize) -> Option<bool> {
        let left = left.checked_sub(1)?;
        let file = &self.files[at];
        let values: Vec<In<'t>> = if object.kind() == "identifier" {
            let name = file.text(object);
            if self.is_put_around(at, object) {
                return Some(true);
            }
            match self.local_values(at, object) {
                Some(values) => values.into_iter().map(|value| (at, value)).collect(),
                None => {
                    let function = file.scopes.around(object, name)?;
                    let parameters = function.child_by_field_name("parameters")?;
                    let mut parameters = named_children(parameters).into_iter();
                    let own = parameters.find(|p| file.name_of_parameter(*p) == Some(name))?;
                    if let Some(kind) = own.child_by_field_name("type") {
                        return Some(self.is_made_of_the_app(file.text(kind)));
                    }
                    let given = self.given_by_callers(at, object)?;
                    given.all.into_iter().map(|(value, _)| value).collect()
                }
            }
        } else {
            let all = file.names.get(last_key(file.text(object)));
            let values = all.into_iter().flatten().filter_map(|name| {
                let up = file.up(*name).filter(|up| up.kind() == "attribute")?;
                let of = file.up(up).filter(|of| of.kind() == "assignment")?;
                (of.child_by_field_name("left") == Some(up)).then_some(())?;
                of.child_by_field_name("right")
            });
            values.map(|value| (at, value)).collect()
        };
        let mut found = None;
        for (at, value) in values {
            let is_own = match value.kind() {
                "none" => continue,
                "identifier" => self.is_of_the_app(at, value, left),
                _ if self.is_made_of_the_app(self.files[at].text(value)) => Some(true),
                // `make_line(ws)` may give one back.
                "call" if self.is_called_here(at, value) => None,
                _ => Some(false),
            };
            match is_own {
                Some(false) => found = Some(false),
                other => return other,
            }
        }
        found
    }

    /// Whether the app has a function or a class of the name that is called.
    fn is_called_here(&self, at: usize, call: Node<'t>) -> bool {
        let called = call.child_by_field_name("function");
        let name = called.map_or("", |called| last_key(self.files[at].text(called)));
        self.files.iter().any(|file| {
            let mut all = file.names.get(name).into_iter().flatten();
            all.any(|place| {
                let up = file.up(*place);
                up.is_some_and(|up| {
                    matches!(up.kind(), "function_definition" | "class_definition")
                        && up.child_by_field_name("name") == Some(*place)
                })
            })
        })
    }

    /// Leaves out each end by a method of the app whose own send was found with this place.
    fn without_own_ways(&mut self) {
        let own: BTreeSet<usize> = std::mem::take(&mut self.own_ways).into_iter().collect();
        let is_same = |one: &End, other: &End| {
            one.place == other.place
                && one.road == other.road
                && one.name == other.name
                && one.channel == other.channel
        };
        let is_known = |at: &usize| {
            let mut others = self.ends.iter().enumerate();
            others.any(|(other, end)| !own.contains(&other) && is_same(end, &self.ends[*at]))
        };
        let gone: BTreeSet<usize> = own.iter().copied().filter(is_known).collect();
        let mut at = 0;
        self.ends.retain(|_| {
            at += 1;
            !gone.contains(&(at - 1))
        });
    }

    /// Everything a value that is sent may be.
    pub(super) fn messages(
        &self,
        (at, node): In<'t>,
        by: Option<In<'t>>,
        left: usize,
        found: &mut Vec<Message<'t>>,
    ) {
        let file = &self.files[at];
        let not_shown = Message {
            object: None,
            whole: (at, node),
            by,
            on_the_way: Vec::new(),
        };
        // Each helper on the way can multiply them. The last one says that there are more.
        if found.len() >= MAX_MESSAGES {
            if found.len() == MAX_MESSAGES {
                found.push(not_shown);
            }
            return;
        }
        let Some(left) = left.checked_sub(1) else {
            return found.push(not_shown);
        };
        match node.kind() {
            // `{**data, "at": now()}` says what it is where `data` is made.
            "dictionary" if self.spread_in(at, node).is_some() => {
                let from = found.len();
                let inner = self.spread_in(at, node).unwrap_or(node);
                self.messages((at, inner), by, left, found);
                for message in &mut found[from..] {
                    message.on_the_way.push((at, node));
                }
            }
            "dictionary" => found.push(Message {
                object: Some((at, node)),
                whole: (at, node),
                by,
                on_the_way: Vec::new(),
            }),
            "parenthesized_expression" | "await" => match named_children(node).as_slice() {
                [inner] => self.messages((at, *inner), by, left, found),
                _ => found.push(not_shown),
            },
            "binary_operator"
                if node
                    .child_by_field_name("operator")
                    .is_some_and(|o| file.text(o) == "|") =>
            {
                found.push(Message {
                    object: Some((at, node)),
                    whole: (at, node),
                    by,
                    on_the_way: Vec::new(),
                })
            }
            "conditional_expression" => match named_children(node).as_slice() {
                [yes, _, no] => {
                    self.messages((at, *yes), by, left, found);
                    self.messages((at, *no), by, left, found);
                }
                _ => found.push(not_shown),
            },
            "call" => {
                let called = node.child_by_field_name("function");
                let name = called.map_or("", |f| last_key(file.text(f)));
                if let Some((object, _)) = self.dumped((at, node)) {
                    let from = found.len();
                    self.messages((at, object), by, left, found);
                    // Another place may have made it, and its fields are looked for there.
                    let is_here = found.len() == from + 1;
                    for message in found[from..].iter_mut().filter(|_| is_here) {
                        let is_same = message.by.map(|(at, by)| (at, by.start_byte()))
                            == by.map(|(at, by)| (at, by.start_byte()));
                        if message.object.is_some() && is_same {
                            message.whole = (at, node);
                        }
                    }
                    return;
                }
                if self.is_a_model(at, node) {
                    return found.push(Message {
                        object: Some((at, node)),
                        whole: (at, node),
                        by,
                        on_the_way: Vec::new(),
                    });
                }
                if let Some((all, complete)) = self.put_in_queue(at, node) {
                    if !complete {
                        found.push(not_shown);
                    }
                    for (at, put, item) in all {
                        self.messages((at, item), Some((at, put)), left, found);
                    }
                    return;
                }
                let first = Arguments::of(file, node).plain.first().copied();
                match (name, first) {
                    ("dict", None) => found.push(Message {
                        object: Some((at, node)),
                        whole: (at, node),
                        by,
                        on_the_way: Vec::new(),
                    }),
                    ("dumps" | "to_json" | "json_encode" | "jsonable_encoder", Some(inner)) => {
                        self.messages((at, inner), by, left, found);
                    }
                    ("decode" | "encode", _) => match self.method(at, node) {
                        Some((object, _)) => self.messages((at, object), by, left, found),
                        None => found.push(not_shown),
                    },
                    _ => match called.and_then(|called| self.returned(at, called)) {
                        Some(values) => {
                            for value in values {
                                self.messages(value, Some((at, node)), left, found);
                            }
                        }
                        None => found.push(not_shown),
                    },
                }
            }
            "identifier" => {
                if let Some((values, call)) = self.yielded(at, node) {
                    let from = found.len();
                    for value in values {
                        self.messages(value, Some(call), left, found);
                    }
                    // `message["at"] = now()` in the loop.
                    for message in &mut found[from..] {
                        message.on_the_way.push((at, node));
                    }
                    return;
                }
                if let Some((all, complete)) = self.out_of_its_queue(at, node) {
                    if !complete {
                        found.push(not_shown);
                    }
                    let from = found.len();
                    for (at, put, item) in all {
                        self.messages((at, item), Some((at, put)), left, found);
                    }
                    for message in &mut found[from..] {
                        message.on_the_way.push((at, node));
                    }
                    return;
                }
                if let Some(values) = self.local_values(at, node) {
                    let is_one = values.len() == 1;
                    for value in values {
                        let from = found.len();
                        self.messages((at, value), by, left, found);
                        // `message["at"] = now()` comes after it.
                        let is_made = value.kind() == "dictionary"
                            || self.is_a_model(at, value)
                            || self.dumped((at, value)).is_some();
                        let is_it = is_made && is_one;
                        if self.sets_a_field(at, node, KEYS) {
                            found.truncate(from);
                            found.push(Message {
                                object: None,
                                whole: (at, node),
                                by,
                                on_the_way: Vec::new(),
                            });
                            continue;
                        }
                        for message in found[from..].iter_mut().filter(|_| is_it) {
                            message.whole = (at, node);
                        }
                    }
                    return;
                }
                // `**data`: what each caller names.
                if let Some(calls) = self
                    .takes_all_names((at, node))
                    .and_then(|(function, _)| self.calls_of(at, function))
                {
                    if !calls.complete || calls.all.is_empty() {
                        found.push(not_shown);
                    }
                    for call in calls.all {
                        found.push(Message {
                            object: Some((at, node)),
                            whole: (at, node),
                            by: Some(self.through(call, by)),
                            on_the_way: Vec::new(),
                        });
                    }
                    return;
                }
                let Some(given) = self.given_by_callers(at, node) else {
                    return found.push(not_shown);
                };
                if !given.complete {
                    found.push(not_shown);
                }
                let from = found.len();
                for (value, call) in given.all {
                    let by = Some(self.through(call, by));
                    self.messages(value, by, left, found);
                }
                for message in &mut found[from..] {
                    message.on_the_way.push((at, node));
                }
            }
            _ => found.push(not_shown),
        }
    }

    /// `data` of `{**data, "at": now()}`, when nothing beside it says what the message is.
    fn spread_in(&self, at: usize, object: Node<'t>) -> Option<Node<'t>> {
        let file = &self.files[at];
        let parts = named_children(object);
        let mut spread = parts
            .iter()
            .filter(|part| part.kind() == "dictionary_splat");
        let (only, None) = (spread.next()?, spread.next()) else {
            return None;
        };
        let says_it = parts.iter().any(|part| {
            let key = part.child_by_field_name("key");
            let key = key.and_then(|key| file.plain_text(key));
            key.is_some_and(|key| KEYS.contains(&key.as_str()))
        });
        let inner = named_children(*only).first().copied()?;
        (!says_it && inner.kind() == "identifier").then_some(inner)
    }

    /// The values that a function of the repository gives back. What gives nothing isn't sent.
    fn returned(&self, at: usize, called: Node<'t>) -> Option<Vec<In<'t>>> {
        matches!(called.kind(), "identifier" | "attribute").then_some(())?;
        let (target, function) = self.function_behind(at, called)?;
        self.values_of(target, function, "return_statement")
    }

    /// The values of each `return` or `yield` of a function.
    fn values_of(&self, target: usize, function: Node<'t>, kind: &str) -> Option<Vec<In<'t>>> {
        let of = &self.files[target];
        let all = descendants(function).into_iter().filter(|node| {
            node.kind() == kind
                && of.above(*node, &["function_definition", "lambda"]) == Some(function)
        });
        let all = all.filter_map(|node| match named_children(node).as_slice() {
            [value] if value.kind() != "none" => Some((target, *value)),
            _ => None,
        });
        let all: Vec<In<'t>> = all.collect();
        (!all.is_empty()).then_some(all)
    }

    /// `m` of `async for m in steps():` with a function of the repository that has `yield`, and
    /// the call of it.
    fn yielded(&self, at: usize, node: Node<'t>) -> Option<(Vec<In<'t>>, In<'t>)> {
        let over = self.looped_over(at, node)?;
        (over.kind() == "call").then_some(())?;
        let called = over.child_by_field_name("function")?;
        let (target, function) = self.function_behind(at, called)?;
        Some((self.values_of(target, function, "yield")?, (at, over)))
    }

    /// The names a message may have, each with the field that holds it.
    #[allow(clippy::type_complexity)]
    pub(super) fn names_in_message(
        &mut self,
        message: &Message<'t>,
        (at, object): In<'t>,
    ) -> Vec<(Option<&'static str>, Pattern, Option<In<'t>>)> {
        let mut found = Vec::new();
        for key in KEYS {
            let (later, is_set_again) = self.names_put_under(message, key);
            if !is_set_again {
                let own = self.names_written((at, object), key).into_iter();
                found.extend(own.map(|(name, by)| (Some(*key), name, by)));
            }
            found.extend(later);
        }
        if found.is_empty() {
            let is_open = match self.shape(message.whole, message.by, fields::MAX_DEPTH) {
                Shape::Fields(fields) => {
                    fields.open || KEYS.iter().any(|key| fields.all.contains_key(*key))
                }
                _ => true,
            };
            if is_open {
                found.push((None, Pattern::open(), None));
            }
        }
        found
    }

    /// The names that stand under `key` where the message is made.
    #[allow(clippy::type_complexity)]
    fn names_written(&mut self, (at, object): In<'t>, key: &str) -> Vec<(Pattern, Option<In<'t>>)> {
        if object.kind() == "identifier" {
            return Vec::new();
        }
        if let Some(value) = self.value_in_model((at, object), key) {
            return match value {
                Some((at, value)) => self.names_of(at, value),
                None => vec![(Pattern::open(), None)],
            };
        }
        let value = self.value_in((at, object), key);
        match value.filter(|v| !matches!(v.kind(), "integer" | "dictionary")) {
            Some(value) => self.names_of(at, value),
            None => Vec::new(),
        }
    }

    /// The names that a message gets after it was made, `data["type"] = type`, or from the caller of
    /// `def tell(ws, **data)`. And whether one of them always takes the place of the first name.
    #[allow(clippy::type_complexity)]
    fn names_put_under(
        &mut self,
        message: &Message<'t>,
        key: &'static str,
    ) -> (Vec<(Option<&'static str>, Pattern, Option<In<'t>>)>, bool) {
        let mut values: Vec<In<'t>> = Vec::new();
        let mut is_set_again = false;
        let is_all_names = message
            .object
            .is_some_and(|(_, object)| object.kind() == "identifier");
        if let Some((at, call)) = message.by.filter(|_| is_all_names) {
            let named = Arguments::of(&self.files[at], call).named;
            let is_taken = |name: &str| {
                let function = self.takes_all_names(message.whole);
                let mut all = function.into_iter().flat_map(|(_, all)| all);
                all.any(|p| self.files[message.whole.0].name_of_parameter(p) == Some(name))
            };
            let given = named.into_iter();
            let given = given.filter(|(name, _)| *name == key && !is_taken(name));
            values.extend(given.map(|(_, value)| (at, value)));
        }
        let mut places = vec![message.whole];
        places.extend(message.on_the_way.iter().copied());
        places.dedup();
        for place in places {
            for (value, when) in self.put_under(place, key) {
                match when {
                    Runs::After => {}
                    Runs::Maybe => values.push(value),
                    Runs::Always => {
                        is_set_again = true;
                        values = vec![value];
                    }
                }
            }
        }
        let mut found = Vec::new();
        for (at, value) in values {
            for (name, by) in self.names_of(at, value) {
                let is_it = match (by, message.by) {
                    (Some(by), Some(of)) => {
                        self.is_on_the_way(by, of) || self.is_on_the_way(of, by)
                    }
                    _ => true,
                };
                if is_it {
                    found.push((Some(key), name, by));
                }
            }
        }
        (found, is_set_again)
    }

    /// Whether what is sent is some text and no object.
    pub(super) fn is_text(&self, (_, node): In<'t>) -> bool {
        matches!(
            node.kind(),
            "string" | "concatenated_string" | "binary_operator" | "list" | "integer"
        )
    }

    // ── receiving ────────────────────────────────────────────────────────────

    /// `await ws.receive_json()`, `json.loads(await ws.receive_text())`, `message.json()`,
    /// `Paid.model_validate_json(await ws.receive_text())`
    fn is_received(&mut self, at: usize, call: Node<'t>) {
        self.gets_text((at, call));
        self.relays((at, call));
        let file = &self.files[at];
        let mut made_of = None;
        let object = match self.method(at, call) {
            Some((object, "receive_json")) => Some(object),
            Some((object, "json")) => self.gives_text(at, object, MAX_DEPTH),
            _ => {
                let name = call.child_by_field_name("function");
                let name = name.map_or("", |name| last_key(file.text(name)));
                let first = Arguments::of(file, call).plain.first().copied();
                let is_made = matches!(name, "validate_json" | "model_validate_json" | "parse_raw");
                made_of = first.filter(|_| is_made);
                let first = first.filter(|_| is_made || name == "loads");
                first.and_then(|text| self.gives_text(at, text, MAX_DEPTH))
            }
        };
        let Some(object) = object else {
            return;
        };
        let Some(function) = file.above(call, &["function_definition"]) else {
            return self.has_no_name(at, call);
        };
        let mut look = Look::new(self);
        if made_of.is_none() || !look.made_a_model((at, call), function, &From::start()) {
            look.place((at, call), function, &From::start());
        }
        let told = Told::of(look, Some((at, call)));
        self.takes(at, call, object, &told);
    }

    /// The connection that an expression is the text of a message from.
    fn gives_text(&self, at: usize, node: Node<'t>, left: usize) -> Option<Node<'t>> {
        let left = left.checked_sub(1)?;
        let file = &self.files[at];
        match node.kind() {
            "parenthesized_expression" | "await" => {
                self.gives_text(at, *named_children(node).first()?, left)
            }
            "call" => match self.method(at, node) {
                Some((object, "receive_text" | "receive_str" | "receive_bytes")) => Some(object),
                Some((object, "recv" | "receive")) if self.is_socket(at, object) => Some(object),
                Some((object, "decode")) => self.gives_text(at, object, left),
                // `asyncio.wait_for(ws.receive_text(), 10)`
                Some((_, "wait_for")) => {
                    self.gives_text(at, *Arguments::of(file, node).plain.first()?, left)
                }
                _ => None,
            },
            // `message.data`, `message["text"]`
            "attribute" => self.gives_text(at, node.child_by_field_name("object")?, left),
            "subscript" => self.gives_text(at, node.child_by_field_name("value")?, left),
            "identifier" => {
                if let Some(over) = self.looped_over(at, node) {
                    return match over.kind() {
                        "call" => match self.method(at, over) {
                            Some((object, "iter_text" | "iter_bytes")) => Some(object),
                            _ => None,
                        },
                        _ => self.is_socket(at, over).then_some(over),
                    };
                }
                if let Some(values) = self.local_values(at, node) {
                    let mut values = values.into_iter();
                    return values.find_map(|value| self.gives_text(at, value, left));
                }
                let name = file.text(node);
                let function = file.scopes.around(node, name)?;
                let method = function.child_by_field_name("name");
                let method = method.map_or("", |n| file.text(n));
                let is_handler = matches!(method, "receive" | "on_message")
                    && self.is_in_a_consumer(at, function);
                if is_handler {
                    return Some(function);
                }
                let given = self.given_by_callers(at, node)?;
                let mut given = given.all.into_iter();
                given.find_map(|((of, value), _)| {
                    let object = self.gives_text(of, value, left)?;
                    // Of another file only the function here can be named.
                    Some(if of == at { object } else { function })
                })
            }
            _ => None,
        }
    }

    /// What the loop goes over that gives this name its value.
    pub(super) fn looped_over(&self, at: usize, node: Node<'t>) -> Option<Node<'t>> {
        let file = &self.files[at];
        let mut around = file.above(node, &["for_statement"]);
        while let Some(loop_) = around {
            let left = loop_.child_by_field_name("left")?;
            if file.text(left) == file.text(node) {
                return loop_.child_by_field_name("right");
            }
            around = file
                .up(loop_)
                .and_then(|up| file.above(up, &["for_statement"]));
        }
        None
    }

    /// `async for message in ws.iter_json():`
    fn loops(&mut self, at: usize, node: Node<'t>) {
        if let Some(over) = node.child_by_field_name("right") {
            self.gets_text((at, over));
            self.relays((at, over));
        }
        let file = &self.files[at];
        let left = node.child_by_field_name("left");
        let right = node.child_by_field_name("right");
        let (Some(left), Some(right)) = (left, right) else {
            return;
        };
        let object = match self.method(at, right) {
            Some((object, "iter_json")) if right.kind() == "call" => object,
            _ => return,
        };
        let function = file.above(node, &["function_definition"]);
        let Some(function) = function.filter(|_| left.kind() == "identifier") else {
            return self.has_no_name(at, node);
        };
        self.of_a_name(at, function, left, object);
    }

    /// `async def receive_json(self, content)` of Django Channels.
    fn is_handler(&mut self, at: usize, function: Node<'t>) {
        let file = &self.files[at];
        let name = function.child_by_field_name("name");
        if name.map(|n| file.text(n)) != Some("receive_json")
            || !self.is_in_a_consumer(at, function)
        {
            return;
        }
        let parameters = function.child_by_field_name("parameters");
        let parameters = parameters.map(named_children).unwrap_or_default();
        if let Some(message) = parameters.get(1) {
            let message = match message.kind() {
                "identifier" => Some(*message),
                _ => named_children(*message).first().copied(),
            };
            if let Some(message) = message {
                self.of_a_name(at, function, message, function);
            }
        }
    }

    fn of_a_name(&mut self, at: usize, function: Node<'t>, name: Node<'t>, object: Node<'t>) {
        let text = self.files[at].text(name);
        let mut look = Look::new(self);
        look.name(at, function, text, &From::start());
        let told = Told::of(look, None);
        self.takes(at, name, object, &told);
    }

    /// The function that is done for a name, or the place that decides it. `on_paid` of
    /// `{"paid": on_paid}` is no other place of the name.
    fn reads_its_function(&mut self, (at, value): In<'t>) -> In<'t> {
        let known = match value.kind() {
            "function_definition" => Some((at, value)),
            "identifier" | "attribute" => {
                self.mark_read(at, value);
                self.function_behind(at, value)
            }
            _ => None,
        };
        let Some((at, function)) = known else {
            return (at, value);
        };
        if let Some(name) = function.child_by_field_name("name") {
            self.mark_read(at, name);
        }
        (at, function)
    }

    fn takes(&mut self, at: usize, node: Node<'t>, object: Node<'t>, told: &Told<'t>) {
        let (end, proven) = self.end_of(at, object);
        let road = match end {
            At::App => TO_APP,
            At::Server => TO_SERVER,
        };
        let found = self.kinds(told, false);
        let Some(key) = found.key else {
            if found.others != Others::Nothing {
                self.has_no_name(at, node);
                self.add(
                    (Side::Receives, road),
                    Pattern::any(),
                    Pattern::any(),
                    (at, node),
                    proven,
                );
                if let (Some(end), Some(taken)) = (self.ends.last_mut(), found.of_every) {
                    // Messages without names: that none fits says nothing.
                    end.other_end = OtherEnd::NotNeeded;
                    end.body = Body::Taken(taken);
                }
            }
            return;
        };
        for kind in found.all {
            let name = kind.pattern();
            let channel = Pattern::text(&key);
            self.add((Side::Receives, road), channel, name, kind.at, proven);
            self.stands_apart(at, kind.at.0, end);
            // Two names of a table in one line are two pieces of work.
            let (file, work) = self.reads_its_function(kind.leads_to);
            let handler = format!("{}:{}", self.files[file].path, work.start_byte());
            if let Some(end) = self.ends.last_mut() {
                end.handler = Some(handler);
                end.body = Body::Taken(kind.taken);
                if !kind.needs_a_sender {
                    end.other_end = OtherEnd::NotNeeded;
                }
            }
        }
        match found.others {
            Others::Nothing => {}
            Others::NotKnown => {
                let gap = self.gap((Side::Receives, road), (at, node), SEES_EVERY);
                self.gaps.push(gap);
            }
            Others::Every => self.add(
                (Side::Receives, road),
                Pattern::any(),
                Pattern::any(),
                (at, node),
                proven,
            ),
        }
    }

    // ── ends ─────────────────────────────────────────────────────────────────

    pub(super) fn add(
        &mut self,
        (side, road): (Side, Road),
        channel: Pattern,
        name: Pattern,
        (at, node): In<'t>,
        proven: bool,
    ) {
        self.is_added = true;
        self.ends.push(End {
            side,
            road,
            channel,
            name,
            other_end: OtherEnd::InTheCode,
            handler: None,
            proven: proven && !self.files[at].is_broken(),
            not_shown: None,
            body: Body::NotShown,
            repo: self.repo.to_string(),
            place: self.place(at, node),
        });
    }

    /// The connection is in one file and the message in another. A server is one program, and a
    /// client may get its address from elsewhere.
    fn stands_apart(&mut self, connection: usize, messages: usize, end: At) {
        if connection != messages {
            self.apart.insert(Apart {
                repo: self.repo.to_string(),
                connection: self.files[connection].path.to_string(),
                messages: self.files[messages].path.to_string(),
                is_app: matches!(end, At::App),
                is_one: matches!(end, At::Server),
            });
        }
    }

    fn gap(&self, (side, road): (Side, Road), (at, node): In<'t>, why: &str) -> Gap {
        Gap {
            repo: self.repo.to_string(),
            place: self.place(at, node),
            why: why.to_string(),
            side: Some(side),
            road: Some(road.name),
            channel: Pattern::any(),
            name: Pattern::any(),
            is_channel_in_text: false,
            is_built: false,
        }
    }

    fn has_no_name(&mut self, at: usize, node: Node<'t>) {
        let gap = no_name(self.gap((Side::Sends, TO_APP), (at, node), NOT_COMPARED));
        self.gaps.push(Gap { side: None, ..gap });
    }
}

/// What makes a connection to a server.
const APP: &[&str] = &[
    "ws_connect(",
    "websockets.connect(",
    "create_connection(",
    "WebSocketApp(",
    "websocket_connect(",
    "connect_ws(",
    "ClientConnection",
    "websockets.client",
    "websockets.asyncio.client",
    "websockets.sync.client",
];
/// What takes one.
const SERVER: &[&str] = &[
    ".websocket(",
    "WebSocketRoute(",
    "WebSocketResponse(",
    "WebSocketDisconnect",
    "WebsocketConsumer",
    "WebSocketHandler",
    "websockets.serve(",
    "flask_sock",
    "fastapi",
    "starlette",
];

/// `state` of `app.state`.
fn last_key(text: &str) -> &str {
    text.rsplit('.').next().unwrap_or(text)
}
