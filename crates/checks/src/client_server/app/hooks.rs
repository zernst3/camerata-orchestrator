//! What a client does to each of its requests on the way: interceptors of axios, the hooks of ky,
//! got and ofetch, and transforms. A part they may change is not shown at the calls, so the map
//! never states what the call alone says about it.

use std::collections::{HashMap, HashSet};

use super::kept::{is_harmless, may_change};
use super::library::Library;
use super::slot::{slot, Slot};
use crate::client_server::limits::{MAX_FOLLOW, MAX_SCOPES};
use crate::client_server::syntax::module::{is_function, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Program, Value};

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
    const REQUEST: Changes = Changes {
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

    /// The part of a request a key of its settings names.
    pub(crate) fn of_key(key: &str) -> Changes {
        let mut changes = Changes::default();
        match key {
            "url" | "baseURL" | "baseUrl" | "prefixUrl" | "prefix" => changes.address = true,
            "method" => changes.method = true,
            "data" | "body" | "json" | "transformRequest" => changes.body = true,
            "params" | "query" | "searchParams" => changes.query = true,
            "transformResponse" => changes.answer = AnswerChange::Changed,
            _ => {}
        }
        changes
    }
}

/// What the options of a client or of one call change on the way.
pub(crate) fn in_options(program: &Program<'_>, library: Library, options: At) -> Changes {
    let mut changes = Changes::default();
    let given = |options: At, key: &'static str| match slot(program, options, key) {
        // What a caller hands in is not known to hold a hook, and mostly holds a header.
        Slot::Absent | Slot::Param(..) => None,
        _ => Some(program.member_of(program.value(options), key)),
    };
    match library {
        Library::Axios => {
            for key in ["transformRequest", "transformResponse"] {
                if given(options, key).is_some() {
                    changes = changes.and(Changes::of_key(key));
                }
            }
        }
        Library::Ky | Library::Got => match given(options, "hooks") {
            None => {}
            Some(Value::Code(hooks)) if program.kind(hooks) == "object" => {
                for key in ["init", "beforeRequest", "beforeRetry"] {
                    if let Some(value) = given(hooks, key) {
                        changes = changes.and(each(program, value, hook));
                    }
                }
                if let Some(value) = given(hooks, "afterResponse") {
                    changes = changes.and(each(program, value, in_answer));
                }
            }
            Some(_) => changes = Changes::REQUEST.and(Changes::ANSWER),
        },
        Library::Ofetch => {
            if let Some(value) = given(options, "onRequest") {
                changes = changes.and(each(program, value, hook));
            }
            if let Some(value) = given(options, "onResponse") {
                changes = changes.and(each(program, value, in_answer));
            }
        }
        Library::Fetch | Library::SupabaseFunctions => {}
    }
    if library != Library::Axios && changes.answer == AnswerChange::Unwrapped {
        changes.answer = AnswerChange::Changed;
    }
    changes
}

/// A hook of ky, got or ofetch: it works on what it gets, and what it gives back is only looked
/// at when that is a request.
fn hook<'s>(program: &Program<'s>, handler: &Value<'s>) -> Changes {
    in_request(program, handler, false)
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

/// One function that gets a request or an answer.
struct Handler<'p, 's> {
    program: &'p Program<'s>,
    module: &'p Module<'s>,
    function: At,
    /// Its names for what it gets, each with the keys that lead to it: `({ data })` and
    /// `const d = response.data` are both `data`.
    names: HashMap<&'s str, Vec<&'s str>>,
}

impl<'p, 's> Handler<'p, 's> {
    fn new(program: &'p Program<'s>, module: &'p Module<'s>, function: At) -> Self {
        let mut one = Handler {
            program,
            module,
            function,
            names: HashMap::new(),
        };
        let tree = &module.tree;
        let list = tree
            .child(function.node, "parameters")
            .or_else(|| tree.child(function.node, "parameter"));
        if let Some(list) = list {
            one.take(list, &[]);
        }
        for node in tree.subtree(function.node) {
            if !tree.is(node, "variable_declarator") {
                continue;
            }
            let (Some(name), Some(value)) = (tree.child(node, "name"), tree.child(node, "value"))
            else {
                continue;
            };
            if let Some(path) = one.path(value).or_else(|| one.copy(value)) {
                one.take(name, &path);
            }
        }
        one
    }

    /// Declare the names of a pattern that takes what `path` leads to.
    fn take(&mut self, pattern: NodeId, path: &[&'s str]) {
        let tree = &self.module.tree;
        for node in tree.subtree(pattern) {
            let key = match tree.kind(node) {
                "identifier" if tree.field(node) != "right" => None,
                "shorthand_property_identifier_pattern" => Some(tree.text(node)),
                _ => continue,
            };
            let pair = tree.parent(node);
            let key = key.or_else(|| {
                tree.is(pair, "pair_pattern")
                    .then(|| tree.child(pair, "key"))
                    .flatten()
                    .map(|k| plain_key(tree.text(k)))
            });
            let mut to = path.to_vec();
            to.extend(key);
            self.names.insert(tree.text(node), to);
        }
    }

    /// `{ ...config }`: a copy that is worked on in its place.
    fn copy(&self, value: NodeId) -> Option<Vec<&'s str>> {
        let tree = &self.module.tree;
        let value = self.module.bare(value);
        if !tree.is(value, "object") {
            return None;
        }
        tree.children(value)
            .filter(|m| tree.is(*m, "spread_element"))
            .filter_map(|m| tree.children(m).next())
            .find_map(|from| self.path(from))
            .filter(|path| path.is_empty())
    }

    /// The keys that lead from what the function gets to the expression at `node`. `None` for
    /// anything else.
    fn path(&self, node: NodeId) -> Option<Vec<&'s str>> {
        let (root, keys) = chain(self.module, node)?;
        let mut path = self.names.get(root)?.clone();
        path.extend(keys);
        let inside = path.iter().take_while(|k| WRAPPERS.contains(k)).count();
        path.drain(..inside);
        Some(path)
    }

    /// Whether the expression is what the function gets, whole.
    fn is_whole(&self, node: NodeId) -> bool {
        self.path(node).is_some_and(|p| p.is_empty())
    }

    /// The target of an assignment or a `delete`.
    fn written(&self, node: NodeId) -> Option<NodeId> {
        let tree = &self.module.tree;
        match tree.kind(node) {
            "assignment_expression" | "augmented_assignment_expression" => tree.child(node, "left"),
            "unary_expression" if tree.text(node).starts_with("delete") => {
                tree.child(node, "argument")
            }
            _ => None,
        }
    }

    /// The name a call is written with.
    fn called(&self, call: NodeId) -> &'s str {
        let tree = &self.module.tree;
        tree.child(call, "function").map_or("", |f| tree.text(f))
    }

    /// What one expression of the function may change about the request. Functions that get the
    /// whole request are added to `open`.
    fn request_step(&self, node: NodeId, open: &mut Vec<At>) -> Changes {
        let tree = &self.module.tree;
        if let Some(target) = self.written(node) {
            // The name alone is given another value, and that value is looked at where it is made.
            let path = self.path(target).unwrap_or_default();
            return path
                .first()
                .map_or(Changes::default(), |k| Changes::of_key(k));
        }
        match tree.kind(node) {
            "object" => self.built(node),
            "new_expression"
                if tree
                    .child(node, "constructor")
                    .is_some_and(|c| tree.text(c) == "Request") =>
            {
                Changes::REQUEST
            }
            "call_expression" => self.hands_on(node, open),
            _ => Changes::default(),
        }
    }

    /// `{ ...config, url }` and `Object.assign(config, { url })`.
    fn built(&self, object: NodeId) -> Changes {
        let tree = &self.module.tree;
        let copies = self.copy(object).is_some();
        let list = tree.parent(object);
        let assigned = tree.is(list, "arguments")
            && self.called(tree.parent(list)) == "Object.assign"
            && self
                .module
                .arguments(tree.parent(list))
                .iter()
                .any(|a| self.is_whole(*a));
        if !copies && !assigned {
            return Changes::default();
        }
        tree.children(object)
            .fold(Changes::default(), |changes, member| {
                if tree.is(member, "spread_element") {
                    let own = tree
                        .children(member)
                        .next()
                        .is_some_and(|m| self.is_whole(m));
                    return if own { changes } else { Changes::REQUEST };
                }
                let key = tree
                    .child(member, "key")
                    .or_else(|| tree.child(member, "name"))
                    .unwrap_or(member);
                if tree.is(key, "computed_property_name") {
                    return Changes::REQUEST;
                }
                changes.and(Changes::of_key(plain_key(tree.text(key))))
            })
    }

    fn hands_on(&self, call: NodeId, open: &mut Vec<At>) -> Changes {
        let tree = &self.module.tree;
        let name = self.called(call);
        let at = At {
            file: self.function.file,
            node: call,
        };
        let arguments = self.module.arguments(call);
        let mut changes = Changes::default();
        for (index, argument) in arguments.iter().copied().enumerate() {
            let Some(path) = self.path(argument) else {
                continue;
            };
            match path.as_slice() {
                [] if name == "Object.assign" => {
                    // The keys of an object written on the spot are read by `built`.
                    let shown = |a: &NodeId| tree.is(*a, "object") || self.is_whole(*a);
                    if !arguments.iter().all(shown) {
                        changes = Changes::REQUEST;
                    }
                }
                [] if is_harmless(name) || is_promise(name) => {}
                [] => match self.program.callee(at) {
                    Some(next) => open.push(next),
                    None => changes = Changes::REQUEST,
                },
                // An address is a text, which no function can change in its place.
                [part] => {
                    let part = Changes::of_key(part);
                    if (part.body || part.query) && may_change(self.program, at, index) {
                        changes = changes.and(part);
                    }
                }
                _ => {}
            }
        }
        changes
    }

    /// Whether the function gives back the request it got, a copy that [`Self::built`] reads, or
    /// what a function gives that gets the whole of it.
    fn gives_request_back(&self, returned: NodeId, left: usize) -> bool {
        let tree = &self.module.tree;
        let node = self.module.bare(returned);
        let Some(left) = left.checked_sub(1) else {
            return false;
        };
        let inner = |field| {
            tree.child(node, field)
                .is_some_and(|n| self.gives_request_back(n, left))
        };
        if self.is_whole(node) || self.copy(node).is_some() {
            return true;
        }
        match tree.kind(node) {
            "ternary_expression" => inner("consequence") && inner("alternative"),
            "sequence_expression" => tree
                .children(node)
                .last()
                .is_some_and(|n| self.gives_request_back(n, left)),
            "call_expression" => {
                let name = self.called(node);
                let continues = tree.child(node, "function").is_some_and(|f| {
                    tree.child(f, "property")
                        .is_some_and(|p| matches!(tree.text(p), "then" | "catch" | "finally"))
                });
                name == "Promise.reject"
                    || continues
                    || self
                        .module
                        .arguments(node)
                        .iter()
                        .any(|a| self.is_whole(*a))
            }
            _ => false,
        }
    }

    /// Whether the function may change what the data of the answer holds.
    fn changes_data(&self, node: NodeId) -> bool {
        let is_data = |keys: &[&str]| matches!(keys, [] | ["data" | "_data" | "body"]);
        if let Some(target) = self.written(node) {
            let path = self.path(target).unwrap_or_default();
            return path.first().is_some_and(|k| is_data(&[*k]));
        }
        if !self.module.tree.is(node, "call_expression") || is_promise(self.called(node)) {
            return false;
        }
        let call = At {
            file: self.function.file,
            node,
        };
        self.module
            .arguments(node)
            .into_iter()
            .enumerate()
            .any(|(index, argument)| {
                self.path(argument).is_some_and(|p| is_data(&p))
                    && may_change(self.program, call, index)
            })
    }

    /// What one `return` of an answer's handler gives. `None` when it gives no answer at all.
    fn gives_answer_back(&self, returned: NodeId) -> Option<AnswerChange> {
        let tree = &self.module.tree;
        let mut node = self.module.bare(returned);
        if tree.is(node, "call_expression") {
            match self.called(node) {
                "Promise.reject" => return None,
                "Promise.resolve" => {
                    node = self.module.bare(*self.module.arguments(node).first()?);
                }
                _ => {}
            }
        }
        Some(match self.path(node).as_deref() {
            Some([]) => AnswerChange::None,
            Some(["data"]) => AnswerChange::Unwrapped,
            _ => AnswerChange::Changed,
        })
    }
}

fn is_promise(name: &str) -> bool {
    matches!(
        name,
        "Promise.resolve" | "Promise.reject" | "resolve" | "reject"
    )
}

/// The name a chain of members starts with and its keys: `c.data.id` is `c` with `data` and `id`.
pub(super) fn chain<'s>(module: &Module<'s>, node: NodeId) -> Option<(&'s str, Vec<&'s str>)> {
    let tree = &module.tree;
    let mut node = module.bare(node);
    let mut keys = Vec::new();
    for _ in 0..MAX_SCOPES {
        let key = match tree.kind(node) {
            "member_expression" => tree.text(tree.child(node, "property")?),
            "subscript_expression" => plain_key(tree.text(tree.child(node, "index")?)),
            "identifier" => {
                keys.reverse();
                return Some((tree.text(node), keys));
            }
            _ => return None,
        };
        keys.push(key);
        node = module.bare(tree.child(node, "object")?);
    }
    None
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
    let Value::Code(first) = handler else {
        return Changes::REQUEST;
    };
    let mut open = vec![*first];
    let mut seen: HashSet<At> = HashSet::new();
    let mut changes = Changes::default();
    while let Some(function) = open.pop() {
        if !seen.insert(function) {
            continue;
        }
        let Some(module) = program
            .module(function.file)
            .filter(|_| is_function(program.kind(function)) && seen.len() <= MAX_FOLLOW)
        else {
            return Changes::REQUEST;
        };
        let one = Handler::new(program, module, function);
        for node in module.tree.subtree(function.node) {
            changes = changes.and(one.request_step(node, &mut open));
        }
        let goes_on = |r: &At| one.gives_request_back(r.node, MAX_FOLLOW);
        if gives_back && function == *first && !program.returns(function).iter().all(goes_on) {
            return Changes::REQUEST;
        }
    }
    changes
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
    let Some(module) = program.module(function.file) else {
        return Changes::ANSWER;
    };
    let one = Handler::new(program, module, function);
    if module
        .tree
        .subtree(function.node)
        .any(|n| one.changes_data(n))
    {
        return Changes::ANSWER;
    }
    let mut given: Vec<AnswerChange> = program
        .returns(function)
        .into_iter()
        .filter_map(|r| one.gives_answer_back(r.node))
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
