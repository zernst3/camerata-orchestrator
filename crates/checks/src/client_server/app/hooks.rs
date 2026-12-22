//! What a client does to each of its requests on the way: interceptors of axios, the hooks of ky,
//! got and ofetch, and transforms. A part they may change is not shown at the calls, so the map
//! never states what the call alone says about it.

use super::flow::{self, Act, Found, Reach, Start, ANY};
use super::kept::only_reads;
use super::library::Library;
use super::request::is_fetch;
use super::slot::{setting, slot, Slot};
use crate::client_server::limits::{MAX_FOLLOW, MAX_USES};
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::{At, Program, Value};

/// What happens to an answer before the call gets it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum AnswerChange {
    #[default]
    None,
    /// The call gets `response.data`, not the response.
    Unwrapped,
    Changed,
}

/// The parts of a request that may be changed on the way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Changes {
    pub(crate) address: bool,
    pub(crate) method: bool,
    pub(crate) body: bool,
    pub(crate) query: bool,
    pub(crate) answer: AnswerChange,
}

impl Changes {
    /// Everything about the request, for code that is not shown.
    pub(crate) const REQUEST: Changes = Changes {
        address: true,
        method: true,
        body: true,
        query: true,
        answer: AnswerChange::None,
    };

    pub(crate) const ANSWER: Changes = Changes {
        address: false,
        method: false,
        body: false,
        query: false,
        answer: AnswerChange::Changed,
    };

    /// The request and its answer.
    pub(crate) const ALL: Changes = Changes {
        answer: AnswerChange::Changed,
        ..Changes::REQUEST
    };

    pub(crate) fn and(self, other: Changes) -> Changes {
        Changes {
            address: self.address || other.address,
            method: self.method || other.method,
            body: self.body || other.body,
            query: self.query || other.query,
            answer: match (self.answer, other.answer) {
                (AnswerChange::None, other) => other,
                (one, AnswerChange::None) => one,
                _ => AnswerChange::Changed,
            },
        }
    }

    /// The part of a request a key of its settings names. A key that is not shown may be each.
    pub(crate) fn of_key(key: &str) -> Changes {
        let mut changes = Changes::default();
        match key {
            ANY => return Changes::REQUEST,
            "url" | "baseURL" | "baseUrl" | "prefixUrl" | "prefix" | "allowAbsoluteUrls" => {
                changes.address = true;
            }
            "method" => changes.method = true,
            "data" | "body" | "json" | "form" | "transformRequest" | "stringifyJson" => {
                changes.body = true;
            }
            "params" | "query" | "searchParams" | "paramsSerializer" => changes.query = true,
            "transformResponse" | "parseJson" | "parseResponse" => {
                changes.answer = AnswerChange::Changed;
            }
            // Code that sends the request itself.
            "adapter" | "transport" | "socketPath" | "env" | "fetch" | "request" | "handlers"
            | "hooks" => {
                return Changes::ALL;
            }
            "onRequest" => return Changes::REQUEST,
            "onResponse" => return Changes::ANSWER,
            // The libraries send no other key of the settings on. An app that writes one of its
            // own reads it in a function that is looked at itself.
            _ => {}
        }
        changes
    }
}

/// The options that change something on the way, for each library (section 2.4 of the design).
pub(crate) fn option_keys(library: Library) -> &'static [&'static str] {
    match library {
        Library::Axios => &[
            "transformRequest",
            "transformResponse",
            "adapter",
            "transport",
            "socketPath",
            "env",
            "allowAbsoluteUrls",
            "paramsSerializer",
        ],
        Library::Ky => &["hooks", "fetch", "parseJson", "stringifyJson"],
        Library::Got => &["hooks", "request", "handlers", "parseJson", "stringifyJson"],
        Library::Ofetch => &["onRequest", "onResponse", "parseResponse"],
        Library::Fetch | Library::SupabaseFunctions => &[],
    }
}

/// What the options of a client or of one call change on the way. What comes in through a
/// parameter is told by [`by_option`] once a caller fills it.
pub(crate) fn in_options(program: &Program<'_>, library: Library, options: At) -> Changes {
    option_keys(library)
        .iter()
        .fold(Changes::default(), |changes, key| {
            changes.and(by_option(
                program,
                library,
                key,
                &slot(program, options, key),
            ))
        })
}

/// What the option `key` changes.
pub(crate) fn by_option<'s>(
    program: &Program<'s>,
    library: Library,
    key: &'static str,
    given: &Slot<'s>,
) -> Changes {
    let value = match given {
        Slot::Absent | Slot::Param(..) => return Changes::default(),
        Slot::Code(at) => program.value(*at),
        // The options are not shown, and with them the base address: what the call itself says
        // about its method still holds.
        Slot::Fixed(_) | Slot::Unknown => {
            return Changes {
                address: false,
                method: false,
                ..Changes::of_key(key)
            }
            .and(match key {
                "hooks" | "onRequest" => Changes::REQUEST,
                "onResponse" => Changes::ANSWER,
                _ => Changes::default(),
            });
        }
    };
    if is_nothing(program, &value) {
        return Changes::default();
    }
    let changes = match key {
        "hooks" => hooks(program, &value),
        "onRequest" => each(program, value, |p, h| in_request(p, h, false)),
        "onResponse" => each(program, value, in_answer),
        "fetch" if is_fetch(&value) => Changes::default(),
        // `'xhr'` and `['http', 'fetch']` name one of the library's own.
        "adapter" if is_named(program, &value) => Changes::default(),
        "paramsSerializer" if keeps_names(program, &value) => Changes::default(),
        "parseJson" | "parseResponse" if matches!(&value, Value::Global(path) if path.as_slice() == ["JSON", "parse"]) => {
            Changes::default()
        }
        key => Changes::of_key(key),
    };
    if library != Library::Axios && changes.answer == AnswerChange::Unwrapped {
        return changes.and(Changes::ANSWER);
    }
    changes
}

/// The `hooks` of ky and got.
fn hooks<'s>(program: &Program<'s>, value: &Value<'s>) -> Changes {
    let hooks = match value {
        Value::Code(at) if program.kind(*at) == "object" => *at,
        _ => return Changes::ALL,
    };
    let mut changes = Changes::default();
    for key in ["init", "beforeRequest", "beforeRetry", "afterResponse"] {
        let value = match slot(program, hooks, key) {
            Slot::Absent => continue,
            Slot::Code(at) => program.value(at),
            _ => Value::Unknown,
        };
        changes = changes.and(if key == "afterResponse" {
            each(program, value, in_answer)
        } else {
            each(program, value, before_request)
        });
    }
    changes
}

fn is_named(program: &Program<'_>, value: &Value<'_>) -> bool {
    let Value::Code(at) = value else {
        return false;
    };
    let Some(module) = program.module(at.file) else {
        return false;
    };
    let tree = &module.tree;
    tree.is(at.node, "string")
        || (tree.is(at.node, "array") && tree.children(at.node).all(|n| tree.is(n, "string")))
}

/// Whether a serializer only decides how values are written: `{ indexes: null }`, or a function
/// that hands what it gets to one that puts a query together.
fn keeps_names(program: &Program<'_>, value: &Value<'_>) -> bool {
    let Value::Code(at) = value else {
        return false;
    };
    let Some(module) = program.module(at.file) else {
        return false;
    };
    let tree = &module.tree;
    if tree.is(at.node, "object") {
        let serialize = match setting(program, *at, "serialize") {
            Slot::Absent => return matches!(setting(program, *at, "encode"), Slot::Absent),
            Slot::Code(at) => program.value(at),
            _ => return false,
        };
        return matches!(serialize, Value::Code(f) if is_function(program.kind(f)))
            && keeps_names(program, &serialize);
    }
    if !is_function(tree.kind(at.node)) {
        return false;
    }
    let first = tree.child(at.node, "parameter").or_else(|| {
        let list = tree.child(at.node, "parameters")?;
        let first = tree.children(list).next()?;
        Some(tree.child(first, "pattern").unwrap_or(first))
    });
    let returns = program.returns(*at);
    !returns.is_empty()
        && returns.iter().all(|r| {
            let mut node = module.bare(r.node);
            let on = tree
                .child(node, "function")
                .filter(|f| {
                    tree.child(*f, "property")
                        .is_some_and(|p| tree.text(p) == "toString")
                })
                .and_then(|f| tree.child(f, "object"));
            node = on.map_or(node, |o| module.bare(o));
            let called = tree
                .child(node, "function")
                .or_else(|| tree.child(node, "constructor"))
                .map_or("", |f| tree.text(f));
            let puts_together = called == "URLSearchParams"
                || called.rsplit('.').next().is_some_and(|m| m == "stringify");
            let whole = module.arguments(node).first().copied().zip(first);
            puts_together
                && called != "JSON.stringify"
                && whole.is_some_and(|(a, p)| tree.text(a) == tree.text(p))
        })
}

/// `read` over one function or a list of them.
fn each<'s>(
    program: &Program<'s>,
    value: Value<'s>,
    read: impl Fn(&Program<'s>, &Value<'s>) -> Changes,
) -> Changes {
    if let Value::Code(list) = value {
        if program.kind(list) == "array" {
            if let Some(module) = program.module(list.file) {
                return module
                    .tree
                    .children(list.node)
                    .map(|node| {
                        let at = At {
                            file: list.file,
                            node,
                        };
                        read(program, &program.value(at))
                    })
                    .fold(Changes::default(), Changes::and);
            }
        }
    }
    read(program, &value)
}

fn is_nothing(program: &Program<'_>, value: &Value<'_>) -> bool {
    match value {
        Value::Absent => true,
        Value::Code(at) => matches!(program.kind(*at), "null" | "undefined"),
        Value::Global(path) => path.as_slice() == ["undefined"],
        _ => false,
    }
}

/// Keys a hook finds the request or the answer under: `({ options }) => ...`.
const WRAPPERS: [&str; 6] = ["config", "options", "request", "req", "response", "context"];

/// The keys behind the request or the answer itself.
fn inner<'a, 's>(path: &'a [&'s str]) -> &'a [&'s str] {
    let outer = path.iter().take_while(|k| WRAPPERS.contains(k)).count();
    &path[outer..]
}

/// Every use of what a hook gets.
fn uses_in<'s>(program: &Program<'s>, handler: At) -> Found<'s> {
    let reach = Reach {
        everywhere: false,
        copies: true,
        steps: MAX_USES,
    };
    flow::uses(program, &[Start::Param(handler, 0)], reach)
}

/// What a function may give back.
pub(super) fn results(program: &Program<'_>, function: At) -> Vec<At> {
    values(program, program.returns(function))
}

/// What one of `given` may stand for: the sides of a choice, what a function of the repository
/// returns, what a `then` goes on with. `Promise.reject` gives nothing back.
fn values(program: &Program<'_>, given: Vec<At>) -> Vec<At> {
    let mut open: Vec<(At, usize)> = given.into_iter().map(|r| (r, MAX_FOLLOW)).collect();
    let mut out = Vec::new();
    while let Some((at, left)) = open.pop() {
        let Some(module) = program.module(at.file) else {
            out.push(at);
            continue;
        };
        let tree = &module.tree;
        let here = |node| At {
            file: at.file,
            node,
        };
        let node = module.bare(at.node);
        let Some(left) = left
            .checked_sub(1)
            .filter(|_| out.len() + open.len() < MAX_USES)
        else {
            out.push(here(tree.root()));
            continue;
        };
        let fields: &[&str] = match tree.kind(node) {
            "ternary_expression" => &["consequence", "alternative"],
            "binary_expression" => &["left", "right"],
            _ => &[],
        };
        if !fields.is_empty() {
            open.extend(
                fields
                    .iter()
                    .filter_map(|f| tree.child(node, f))
                    .map(|n| (here(n), left)),
            );
            continue;
        }
        if tree.is(node, "sequence_expression") {
            open.extend(tree.children(node).last().map(|n| (here(n), left)));
            continue;
        }
        if !tree.is(node, "call_expression") {
            out.push(here(node));
            continue;
        }
        let first = module.arguments(node).first().copied().map(here);
        let callee = tree.child(node, "function");
        let name = callee.map_or("", |f| tree.text(f));
        let on = callee.and_then(|f| tree.child(f, "object")).map(here);
        let method = callee
            .and_then(|f| tree.child(f, "property"))
            .map_or("", |p| tree.text(p));
        match (name, method, first, on) {
            ("Promise.reject", ..) => {}
            ("Promise.resolve", _, Some(first), _) => open.push((first, left)),
            (_, "then", Some(then), _) => match program.value(then) {
                Value::Code(f) if is_function(program.kind(f)) => {
                    open.extend(program.returns(f).into_iter().map(|r| (r, left)));
                }
                _ => out.push(here(node)),
            },
            (_, "catch" | "finally", _, Some(on)) => open.push((on, left)),
            _ => match program.callee(here(node)) {
                Some(own) => open.extend(program.returns(own).into_iter().map(|r| (r, left))),
                None => out.push(here(node)),
            },
        }
    }
    out
}

/// What a function that gets the settings of a request may change about it. With `gives_back`
/// the request goes on with what the function gives back.
pub(crate) fn in_request<'s>(
    program: &Program<'s>,
    handler: &Value<'s>,
    gives_back: bool,
) -> Changes {
    if is_nothing(program, handler) {
        return Changes::default();
    }
    let function = match handler {
        Value::Code(at) if is_function(program.kind(*at)) => *at,
        _ => return Changes::REQUEST,
    };
    let found = uses_in(program, function);
    let whole = |at: &At| {
        let path = found.places.get(at).map(Vec::as_slice);
        path.is_some_and(|p| inner(p).is_empty())
    };
    if !keeps_the_request(program, &found)
        || (gives_back && !results(program, function).iter().all(whole))
    {
        return Changes::REQUEST;
    }
    changes_of_request(&found)
}

/// A hook of ky or got: it works on what it gets, and a request or an answer it gives back is
/// used in its place.
fn before_request<'s>(program: &Program<'s>, handler: &Value<'s>) -> Changes {
    let changes = in_request(program, handler, false);
    let Value::Code(function) = handler else {
        return changes;
    };
    let found = uses_in(program, *function);
    let works_on_it = |at: &At| {
        found.places.contains_key(at)
            || program.module(at.file).is_some_and(|module| {
                let tree = &module.tree;
                // `(request) => request.headers.set(...)` gives nothing back.
                let target = match tree.kind(at.node) {
                    "call_expression" => tree
                        .child(at.node, "function")
                        .and_then(|f| tree.child(f, "object")),
                    "assignment_expression" => tree.child(at.node, "left"),
                    "undefined" | "null" => return true,
                    _ => None,
                };
                target.is_some_and(|node| {
                    let at = At {
                        file: at.file,
                        node: module.bare(node),
                    };
                    let path = found.places.get(&at).map(|p| inner(p));
                    path.is_some_and(|p| p.first() == Some(&"headers"))
                })
            })
    };
    if !is_function(program.kind(*function)) {
        return Changes::ALL;
    }
    results(program, *function)
        .iter()
        .filter(|at| !works_on_it(at))
        .map(|at| {
            let is_request = program.text(*at).starts_with("new Request(");
            if is_request {
                Changes::REQUEST
            } else {
                Changes::ALL
            }
        })
        .fold(changes, Changes::and)
}

/// Whether the request is still the one that came in: `config = build()` makes another.
pub(super) fn keeps_the_request<'s>(program: &Program<'s>, found: &Found<'s>) -> bool {
    found.uses.iter().all(|one| match one.act {
        Act::Replaced(value) if inner(&one.path).is_empty() => {
            values(program, vec![value]).iter().all(|at| {
                let path = found.places.get(at);
                path.is_some_and(|p| inner(p).is_empty())
            })
        }
        _ => true,
    })
}

pub(super) fn changes_of_request(found: &Found<'_>) -> Changes {
    found.uses.iter().fold(Changes::default(), |changes, one| {
        changes.and(match one.act {
            Act::Copied | Act::Replaced(_) => Changes::default(),
            Act::Written(_) => match inner(&one.path) {
                [] => Changes::REQUEST,
                [first, ..] => Changes::of_key(first),
            },
            Act::Called(_) => match one.path.split_last() {
                Some((method, on)) if !only_reads(method) => in_its_place(inner(on)),
                _ => Changes::default(),
            },
            Act::Leaves(_) => in_its_place(inner(&one.path)),
        })
    })
}

/// What code that gets a part of a request may change there. An address and a method are texts,
/// which no code can change in their place, and what lies deeper is no name of its own.
fn in_its_place(part: &[&str]) -> Changes {
    match part {
        [] => Changes::REQUEST,
        [part, ..] => {
            let part = Changes::of_key(part);
            Changes {
                body: part.body,
                query: part.query,
                ..Changes::default()
            }
        }
    }
}

/// What a function that gets the answer may change about it.
pub(crate) fn in_answer<'s>(program: &Program<'s>, handler: &Value<'s>) -> Changes {
    if is_nothing(program, handler) {
        return Changes::default();
    }
    let function = match handler {
        Value::Code(at) if is_function(program.kind(*at)) => *at,
        _ => return Changes::ANSWER,
    };
    let found = uses_in(program, function);
    // What the app reads the fields from: the data, and the methods of a response that give it.
    // Its status, its headers and what the app adds to it are none of them.
    let is_data = |path: &[&str], deep: bool| match inner(path) {
        [] => true,
        ["data" | "_data" | "body" | ANY, below @ ..] => deep || below.is_empty(),
        ["json" | "text" | "clone" | "blob" | "bytes" | "arrayBuffer" | "formData", ..] => true,
        _ => false,
    };
    let changed = found.uses.iter().any(|one| match one.act {
        Act::Copied => false,
        // `data = camel(data)`: the name holds something else from here on.
        Act::Replaced(value) => {
            is_data(&one.path, true)
                && !values(program, vec![value])
                    .iter()
                    .all(|at| found.places.get(at) == Some(&one.path))
        }
        Act::Written(_) => is_data(&one.path, true),
        Act::Called(_) => one
            .path
            .split_last()
            .is_none_or(|(method, on)| !only_reads(method) && is_data(on, false)),
        Act::Leaves(_) => is_data(&one.path, false),
    });
    if changed {
        return Changes::ANSWER;
    }
    let mut given: Vec<AnswerChange> = results(program, function)
        .iter()
        .map(|at| match found.places.get(at).map(|p| inner(p)) {
            Some([]) => AnswerChange::None,
            Some(["data"]) => AnswerChange::Unwrapped,
            _ => AnswerChange::Changed,
        })
        .collect();
    given.dedup();
    let answer = match given.as_slice() {
        [] => AnswerChange::None,
        [only] => *only,
        _ => AnswerChange::Changed,
    };
    Changes {
        answer,
        ..Changes::default()
    }
}
