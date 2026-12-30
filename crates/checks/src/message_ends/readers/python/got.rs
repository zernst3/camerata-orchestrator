//! A message that a function of Python gets and sends on: `sio.emit("said", data)` in the handler
//! of `say`.

use tree_sitter::Node;

use super::callers::In;
use super::fields::MAX_DEPTH;
use super::web_sockets::At;
use super::{Arguments, Walk};
use crate::message_ends::fields::got::{Form, Gets, Got, Wired};
use crate::message_ends::fields::{Body, Fields, Given, Shape};
use crate::message_ends::form::End;
use crate::message_ends::readers::web_socket::address::{Address, Socket};
use crate::message_ends::readers::web_socket::{TO_APP, TO_SERVER};

impl<'t> Walk<'t> {
    /// A function by its file and where it starts there.
    fn function_name(&self, (at, function): In<'t>) -> String {
        format!("{}:{}", self.files[at].path, function.start_byte())
    }

    /// The value of a parameter that no caller gives, after what the function does with it.
    pub(super) fn got(&self, (at, node): In<'t>) -> Option<Shape> {
        let file = &self.files[at];
        let name = file.text(node);
        let function = file.scopes.around(node, name)?;
        (function.kind() == "function_definition").then_some(())?;
        let index = self.parameter_called(at, function, name)?;
        let is_called = self.calls_of(at, function);
        if is_called.is_some_and(|calls| !calls.all.is_empty()) || self.is_set_before(at, node) {
            return None;
        }
        let got = Got {
            function: self.function_name((at, function)),
            parameter: index,
            fields: Vec::new(),
            form: Form::AsItCame,
            is_open: false,
            runs: 1,
        };
        Some(self.after((at, node), function, got))
    }

    /// The same after what is done to it under its name: `data["at"] = now()`.
    pub(super) fn after(&self, (at, node): In<'t>, made: Node<'t>, got: Got) -> Shape {
        let whole = Fields {
            from: vec![got.clone()],
            ..Fields::default()
        };
        let after = self.changed(at, node, made, whole.clone());
        match after == whole {
            true => Shape::Got(got),
            false => Shape::Fields(after),
        }
    }

    fn parameter_called(&self, at: usize, function: Node<'t>, name: &str) -> Option<usize> {
        let file = &self.files[at];
        let mut cursor = function.walk();
        let parameters = function.child_by_field_name("parameters")?;
        let all = parameters.named_children(&mut cursor);
        let mut all = all.filter(|p| p.kind() != "comment").enumerate();
        let (index, parameter) = all.find(|(_, p)| file.name_of_parameter(*p) == Some(name))?;
        let is_plain = parameter.child_by_field_name("value").is_none();
        is_plain.then_some(index)
    }

    /// That a function gets the message that the end `of` receives, after `skip` values that are
    /// none of the message.
    pub(super) fn gets(&mut self, (at, function): In<'t>, skip: usize, of: &End) {
        let first = function.child_by_field_name("parameters");
        let first = first.and_then(|all| all.named_child(0));
        let first = first.and_then(|p| self.files[at].name_of_parameter(p));
        let own = skip + usize::from(matches!(first, Some("self" | "cls")));
        let gets = Gets {
            function: self.function_name((at, function)),
            of: (of.repo.clone(), of.road.name, of.place.clone()),
            own,
            text: None,
        };
        self.gets.push(gets);
    }

    // ── web sockets ──────────────────────────────────────────────────────────

    /// The connection that a call takes a message from, and how the message comes.
    fn takes_from(&self, (at, call): In<'t>) -> Option<(Node<'t>, Form)> {
        if call.kind() != "call" {
            // `async for text in ws:`
            let is_it = matches!(call.kind(), "identifier" | "attribute");
            return (is_it && self.is_socket(at, call)).then_some((call, Form::Text));
        }
        let (object, method) = self.method(at, call)?;
        let form = match method {
            "receive_json" | "iter_json" => Form::Parsed,
            "receive_text" | "receive_str" | "receive_bytes" | "iter_text" | "iter_bytes" => {
                Form::Text
            }
            "recv" if self.is_socket(at, object) => Form::Text,
            _ => return None,
        };
        Some((object, form))
    }

    /// The connection that a call takes a text from.
    pub(super) fn takes_text(&self, of: In<'t>) -> Option<Node<'t>> {
        let (object, form) = self.takes_from(of)?;
        (form == Form::Text).then_some(object)
    }

    /// A message that is received here, or taken apart: `json.loads(await ws.receive_text())`.
    pub(super) fn received(&self, (at, call): In<'t>, left: usize) -> Option<Shape> {
        if let Some((_, form)) = self.takes_from((at, call)) {
            return Some(Shape::Got(Got {
                function: self.function_name((at, call)),
                parameter: 0,
                fields: Vec::new(),
                form,
                is_open: false,
                runs: 1,
            }));
        }
        let file = &self.files[at];
        let called = call.child_by_field_name("function")?;
        let name = file.text(called).rsplit('.').next().unwrap_or_default();
        let (of, form) = match name {
            "loads" => (*Arguments::of(file, call).plain.first()?, Form::Parsed),
            "decode" => (called.child_by_field_name("object")?, Form::Text),
            _ => return None,
        };
        match self.shape((at, of), None, left) {
            Shape::Got(got) if got.form == Form::Text => Some(Shape::Got(Got { form, ..got })),
            _ => None,
        }
    }

    /// That a message is received at `call`, whatever is done with it.
    pub(super) fn gets_text(&mut self, (at, call): In<'t>) {
        let Some((object, _)) = self.takes_from((at, call)) else {
            return;
        };
        let road = match self.end_of(at, object).0 {
            At::App => TO_APP,
            At::Server => TO_SERVER,
        };
        self.gets.push(Gets {
            function: self.function_name((at, call)),
            of: (self.repo.to_string(), road.name, self.place(at, call)),
            own: 0,
            text: Some(Wired { fields: Vec::new() }),
        });
    }

    /// The last end sends on what came in, or its text. `ways` are the calls that lead to it.
    pub(super) fn hands_on(&mut self, value: In<'t>, ways: &[Option<In<'t>>], is_text: bool) {
        let given = ways.iter().map(|by| {
            let shape = match is_text {
                true => self.of_a_text(value, *by, MAX_DEPTH),
                false => self.shape(value, *by, MAX_DEPTH),
            };
            Given {
                values: vec![shape],
                ..Given::default()
            }
        });
        let mut given: Vec<Given> = given.collect();
        let mut body = given.first().cloned().unwrap_or_default();
        if given.len() > 1 {
            body.either = given.drain(..).map(Body::Given).collect();
        }
        self.carries(Body::Given(body));
    }

    /// What an object has whose text is sent.
    fn of_a_text(&self, (at, node): In<'t>, by: Option<In<'t>>, left: usize) -> Shape {
        let Some(left) = left.checked_sub(1) else {
            return Shape::Unknown;
        };
        if let Some((object, _)) = self.dumped((at, node)) {
            return self.shape((at, object), by, left);
        }
        if node.kind() == "call" {
            let called = node.child_by_field_name("function");
            let called = called.map_or("", |called| self.files[at].text(called));
            let plain = Arguments::of(&self.files[at], node).plain;
            match (called.rsplit('.').next(), plain.as_slice()) {
                (Some("dumps" | "to_json" | "json_encode"), [object]) => {
                    return self.shape((at, *object), by, left);
                }
                (Some("encode" | "decode"), _) => {
                    let object = self.method(at, node).map(|(object, _)| object);
                    return object
                        .map_or(Shape::Unknown, |text| self.of_a_text((at, text), by, left));
                }
                _ => {}
            }
        }
        if node.kind() == "identifier" {
            let file = &self.files[at];
            if let Some(values) = self.local_values(at, node) {
                return match values.as_slice() {
                    [only] => self.of_a_text((at, *only), by, left),
                    _ => Shape::Unknown,
                };
            }
            let given = by.and_then(|by| {
                let given = self.given_by_callers(at, node)?;
                let mut all = given.all.into_iter();
                let (value, call) = all.find(|(_, call)| self.is_on_the_way(*call, by))?;
                Some((value, call, by))
            });
            if let Some((value, call, by)) = given {
                let is_new = file.scopes.around(node, file.text(node)).is_some()
                    && self.is_set_before(at, node);
                return match is_new {
                    true => Shape::Unknown,
                    false => self.of_a_text(value, Some(by).filter(|by| *by != call), left),
                };
            }
        }
        let mut shape = self.shape((at, node), by, left);
        shape.is_sent_as_text();
        shape
    }

    /// The connections without a library that the code makes or takes, each with whether it is
    /// the end of the app.
    pub(super) fn sockets(&self) -> Vec<Socket> {
        const MAKES: &[&str] = &[
            "ws_connect(",
            "websockets.connect(",
            "create_connection(",
            "WebSocketApp(",
            "websocket_connect(",
            "connect_ws(",
        ];
        const TAKES: &[&str] = &[
            ".websocket(",
            "WebSocketRoute(",
            "WebSocketResponse(",
            "WebsocketConsumer)",
            "WebSocketHandler)",
            "serve(",
        ];
        let mut found = Vec::new();
        for file in &self.files {
            for (signs, is_app) in [(MAKES, true), (TAKES, false)] {
                for sign in signs {
                    for (start, _) in file.source.match_indices(sign) {
                        let given = &file.source[start + sign.len()..];
                        found.push(Socket {
                            repo: self.repo.to_string(),
                            is_app,
                            address: address(given, is_app),
                        });
                    }
                }
            }
        }
        found
    }
}

/// The address in the arguments of a call: `"/live")`, `handler, "localhost", 8765)`.
fn address(given: &str, is_app: bool) -> Address {
    let line = given.trim_start().lines().next().unwrap_or_default();
    let first = line.trim_start_matches('f');
    let quote = first.chars().next().filter(|c| matches!(c, '"' | '\''));
    let text = quote.and_then(|quote| first[1..].split(quote).next());
    match (is_app, text) {
        (true, Some(text)) => Address::of_page(text),
        (true, None) => Address::default(),
        (false, Some(path)) => Address::of_server(None, Some(path)),
        (false, None) => {
            let mut all = line.split([',', '=', ')']).map(str::trim);
            let port = all.find(|one| one.len() > 1 && one.chars().all(|c| c.is_ascii_digit()));
            Address::of_server(port, None)
        }
    }
}
