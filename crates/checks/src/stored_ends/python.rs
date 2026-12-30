//! Cookies in Python. Read on 2026-12-24 in the packages: `starlette` 1.11.2, `fastapi` 0.168.4,
//! `django` 6.1.4, `werkzeug` 3.1.9 (Flask) and `aiohttp` 3.14.5.

use super::form::{Act, Hides, Inside, NotCounted, Store, StoredEnds, StoredUse};
use super::packages::{not_read, reason};
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::{At, FileId};
use crate::client_server::Place;
use crate::extract::python_program::{is_function, PythonProgram, Star, Value};
use crate::model_calls::skipped;

/// Expressions and functions followed for one key.
const MAX_STEPS: usize = 12;
/// The keys one place may use.
const MAX_KEYS: usize = 40;

/// What the object that holds the cookies of a request is called. Those of a client
/// (`session.cookies`) belong to another server.
const REQUESTS: &[&str] = &["request", "req", "websocket", "ws", "connection", "conn"];

const ALL: &str = "all cookies are read at once";

pub(super) fn read(files: &[(String, String)]) -> StoredEnds {
    let (program, unread) = PythonProgram::read(files, |path| !skipped(path));
    let mut ends = StoredEnds::default();
    for (file, tree) in program.files() {
        for (at, name, from) in program.imports(file) {
            if let Some((package, hides)) = not_read(&name).filter(|_| from.is_none()) {
                ends.not_counted.push(NotCounted {
                    place: program.place(at),
                    reason: reason(package),
                    hides,
                });
            }
        }
        let mut finder = Finder {
            program: &program,
            tree,
            file,
            ends: &mut ends,
        };
        for node in tree.subtree(tree.root()) {
            match tree.kind(node) {
                "call" => finder.call(node),
                "assignment" => finder.header(node),
                kind if is_function(kind) => finder.parameters(node),
                "attribute" => finder.cookies(node),
                _ => {}
            }
        }
    }
    ends.not_counted
        .extend(unread.into_iter().map(|(file, reason)| NotCounted {
            place: Place::top(&file),
            reason: reason.to_string(),
            hides: Hides::File,
        }));
    ends
}

struct Finder<'a, 'p, 's> {
    program: &'p PythonProgram<'s>,
    tree: &'p Syntax<'s>,
    file: FileId,
    ends: &'a mut StoredEnds,
}

impl Finder<'_, '_, '_> {
    fn here(&self, node: NodeId) -> At {
        At {
            file: self.file,
            node,
        }
    }

    /// `response.set_cookie("theme", value)` and its kind.
    fn call(&mut self, call: NodeId) {
        let tree = self.tree;
        let method = tree
            .child(call, "function")
            .and_then(|callee| tree.child(callee, "attribute"));
        let act = match method.map(|m| tree.text(m)) {
            Some("set_cookie" | "set_signed_cookie") => Act::Write,
            Some("delete_cookie" | "del_cookie") => Act::Remove,
            Some("get_signed_cookie") => Act::Read,
            _ => return,
        };
        let arguments = self.program.arguments(self.here(call));
        // One argument alone is a cookie of another library.
        if act == Act::Write && arguments.len() < 2 {
            return;
        }
        let named = arguments
            .iter()
            .find(|a| matches!(a.name, Some("key" | "name")));
        let first = arguments
            .first()
            .filter(|a| a.name.is_none() && a.star == Star::None);
        match named.or(first) {
            Some(key) => self.used(act, key.value),
            None => self.add(act, "{}".to_string(), call),
        }
    }

    /// `response.headers["Set-Cookie"] = "theme=dark; Path=/"`.
    fn header(&mut self, node: NodeId) {
        let tree = self.tree;
        let (Some(left), Some(right)) = (tree.child(node, "left"), tree.child(node, "right"))
        else {
            return;
        };
        let name = tree
            .child(left, "subscript")
            .and_then(|key| self.program.text(self.here(key)));
        if name.is_some_and(|name| name.eq_ignore_ascii_case("set-cookie")) {
            for text in self.keys(self.here(right), MAX_STEPS) {
                let key = text.split_once('=').map_or("{}", |(key, _)| key);
                self.add(Act::Write, key.trim().to_string(), right);
            }
        }
    }

    /// `theme: str = Cookie()` of FastAPI: the name of the parameter is the key.
    fn parameters(&mut self, function: NodeId) {
        for parameter in self.program.parameters(self.here(function)) {
            let given = [parameter.default, parameter.annotation];
            let calls = given.into_iter().flatten().flat_map(|node| {
                let inner = self.tree.subtree(node);
                inner.filter(|n| self.tree.is(*n, "call"))
            });
            let cookie = calls.map(|node| self.here(node)).find(|call| {
                let callee = self.program.child(*call, "function");
                callee.is_some_and(|callee| {
                    matches!(self.program.value(callee), Value::Outside(name)
                        if name.starts_with("fastapi.") && name.ends_with(".Cookie"))
                })
            });
            let Some(cookie) = cookie else {
                continue;
            };
            let arguments = self.program.arguments(cookie);
            match arguments.iter().find(|a| a.name == Some("alias")) {
                Some(alias) => self.used(Act::Read, alias.value),
                None => self.add(Act::Read, parameter.name.to_string(), parameter.node),
            }
        }
    }

    /// `request.cookies`, and what is done with it.
    fn cookies(&mut self, node: NodeId) {
        let tree = self.tree;
        let is_cookies = tree
            .child(node, "attribute")
            .is_some_and(|key| matches!(tree.text(key), "cookies" | "COOKIES"));
        let is_request = tree.child(node, "object").is_some_and(|on| {
            let last = tree.text(on).rsplit('.').next().unwrap_or_default();
            REQUESTS.contains(&last)
        });
        if !is_cookies || !is_request {
            return;
        }
        let up = tree.parent(node);
        let field = tree.field(node);
        match tree.kind(up) {
            "subscript" if field == "value" => {
                if let Some(key) = tree.child(up, "subscript") {
                    self.used(Act::Read, key);
                }
            }
            "attribute" => {
                let call = tree.parent(up);
                let method = tree.child(up, "attribute").map(|m| tree.text(m));
                let first = self.program.arguments(self.here(call)).first().copied();
                match (method, first) {
                    (Some("get"), Some(key)) => self.used(Act::Read, key.value),
                    _ => self.all(node),
                }
            }
            "comparison_operator" => {
                let first = tree.children(up).next().filter(|first| *first != node);
                if let Some(key) = first {
                    self.used(Act::Read, key);
                }
            }
            _ => self.all(node),
        }
    }

    fn all(&mut self, node: NodeId) {
        self.ends.not_counted.push(NotCounted {
            place: self.program.place(self.here(node)),
            reason: ALL.to_string(),
            hides: Hides::Store(Store::Cookie),
        });
    }

    fn used(&mut self, act: Act, key: NodeId) {
        let mut found: Vec<String> = Vec::new();
        for one in self.keys(self.here(key), MAX_STEPS) {
            if !found.contains(&one) {
                found.push(one);
            }
        }
        for one in found {
            self.add(act, one, key);
        }
    }

    fn add(&mut self, act: Act, key: String, node: NodeId) {
        let place = self.program.place(self.here(node));
        if key.replace("{}", "").is_empty() {
            self.ends.not_counted.push(NotCounted {
                place,
                reason: "a key of a cookie that the code does not show".to_string(),
                hides: Hides::Store(Store::Cookie),
            });
            return;
        }
        self.ends.uses.push(StoredUse {
            store: Store::Cookie,
            act,
            key,
            named: vec![place.clone()],
            place,
            within: None,
            held: Default::default(),
            inside: Inside::unknown(),
            moves: false,
        });
    }

    /// The texts an expression may be, with `{}` for a part the code does not show.
    fn keys(&self, at: At, left: usize) -> Vec<String> {
        let program = self.program;
        let open = || vec!["{}".to_string()];
        let Some(left) = left.checked_sub(1) else {
            return open();
        };
        if let Some(text) = program.text(at) {
            return vec![text];
        }
        let at = match program.value(at) {
            Value::Code(code) => code,
            Value::Param { function, index } => return self.given(function, index, left),
            _ => return open(),
        };
        let Some(tree) = program.tree(at.file) else {
            return open();
        };
        let here = |node| At { node, ..at };
        match tree.kind(at.node) {
            "string" => {
                let parts = tree
                    .children(at.node)
                    .filter_map(|part| match tree.kind(part) {
                        "string_content" => Some(vec![tree.text(part).to_string()]),
                        "interpolation" => Some(match tree.child(part, "expression") {
                            Some(inner) => self.keys(here(inner), left),
                            None => open(),
                        }),
                        _ => None,
                    });
                joined(parts)
            }
            "concatenated_string" => joined(
                tree.children(at.node)
                    .map(|part| self.keys(here(part), left)),
            ),
            "binary_operator"
                if tree.child(at.node, "operator").map(|o| tree.text(o)) == Some("+") =>
            {
                let sides = ["left", "right"].into_iter();
                joined(sides.map(|side| match tree.child(at.node, side) {
                    Some(part) => self.keys(here(part), left),
                    None => open(),
                }))
            }
            // `key(shop)` of the repository.
            "call" => match program.callee(at) {
                Some(function) => {
                    let found: Vec<String> = program
                        .returns(function)
                        .into_iter()
                        .flat_map(|given| self.keys(given, left))
                        .take(MAX_KEYS)
                        .collect();
                    if found.is_empty() {
                        open()
                    } else {
                        found
                    }
                }
                None => open(),
            },
            _ => open(),
        }
    }

    /// What the callers give for a parameter.
    fn given(&self, function: At, index: usize, left: usize) -> Vec<String> {
        let program = self.program;
        let calls = program.callers(function).iter();
        let found: Vec<String> = calls
            .flat_map(|call| {
                let given = program.given(*call, function);
                let own = given.into_iter().find(|(i, _)| *i == index);
                let default = program
                    .parameters(function)
                    .get(index)
                    .and_then(|p| p.default);
                let default = default.map(|node| At { node, ..function });
                match own.map(|(_, at)| at).or(default) {
                    Some(at) => self.keys(at, left),
                    None => vec!["{}".to_string()],
                }
            })
            .take(MAX_KEYS)
            .collect();
        if found.is_empty() {
            vec!["{}".to_string()]
        } else {
            found
        }
    }
}

/// Every way to write the parts one after the other. Too many are one that shows nothing.
fn joined(parts: impl Iterator<Item = Vec<String>>) -> Vec<String> {
    let mut all = vec![String::new()];
    for part in parts {
        if all.len() * part.len() > MAX_KEYS {
            return vec!["{}".to_string()];
        }
        let before = std::mem::take(&mut all);
        for one in &before {
            all.extend(part.iter().map(|more| format!("{one}{more}")));
        }
    }
    all
}
