//! Whether a middleware of Python only hands a request on. It is harmless when every use it makes
//! of the request, of `call_next` and of the answer is one of the forms below (read 2026-12-22 on
//! https://github.com/encode/starlette/blob/master/docs/middleware.md).

use std::collections::HashSet;

use super::python::{Found, PyAt, PyModule, Python};
use crate::client_server::server::middleware::Changes;
use crate::client_server::syntax::tree::NodeId;

/// What a middleware changes, or `None` when it may answer or change an address.
pub(super) fn judge(python: &Python<'_>, given: Middleware) -> Option<Changes> {
    match given {
        Middleware::Function(function) => of_function(python, function, 0),
        Middleware::Class(class) => match python.value(class) {
            Found::Package(package, path) => {
                let name = path.last().copied().unwrap_or_default();
                only_hands_on(package, name).then(Changes::default)
            }
            Found::Code(class) if python.kind(class) == "class_definition" => {
                let bases = python.bases(class);
                let [base] = bases.as_slice() else {
                    return None;
                };
                let is_base = matches!(python.value(*base), Found::Package(p, path)
                    if p.starts_with("starlette") && path.last() == Some(&"BaseHTTPMiddleware"));
                let dispatch = method(python, class, "dispatch").filter(|_| is_base)?;
                of_function(python, dispatch, 1)
            }
            _ => None,
        },
    }
}

/// What the app was given.
#[derive(Debug, Clone, Copy)]
pub(super) enum Middleware {
    /// `@app.middleware("http")`.
    Function(PyAt),
    /// `app.add_middleware(Class)`.
    Class(PyAt),
}

/// The middleware of packages that add no address and change no field.
fn only_hands_on(package: &str, name: &str) -> bool {
    let top = package.split('.').next().unwrap_or(package);
    match top {
        "fastapi" | "starlette" => matches!(
            name,
            "CORSMiddleware"
                | "GZipMiddleware"
                | "TrustedHostMiddleware"
                | "HTTPSRedirectMiddleware"
                | "SessionMiddleware"
                | "AuthenticationMiddleware"
        ),
        "slowapi" => name.starts_with("SlowAPI"),
        "asgi_correlation_id" => name == "CorrelationIdMiddleware",
        _ => false,
    }
}

fn method(python: &Python<'_>, class: PyAt, name: &str) -> Option<PyAt> {
    let tree = &python.module(class.file)?.tree;
    let body = tree.child(class.node, "body")?;
    let found = tree.children(body).find(|n| {
        tree.is(*n, "function_definition")
            && tree.child(*n, "name").is_some_and(|n| tree.text(n) == name)
    })?;
    Some(PyAt {
        file: class.file,
        node: found,
    })
}

struct Reading<'m, 's> {
    module: &'m PyModule<'s>,
    /// The names of the request and of `call_next`.
    request: &'s str,
    next: &'s str,
    /// Names that hold what the handler answered.
    answers: HashSet<&'s str>,
    changes: Changes,
}

/// `first` is the position of the request among the parameters.
fn of_function(python: &Python<'_>, function: PyAt, first: usize) -> Option<Changes> {
    let module = python.module(function.file)?;
    let tree = &module.tree;
    let parameters: Vec<NodeId> = tree
        .children(tree.child(function.node, "parameters")?)
        .collect();
    let name = |index: usize| {
        let name = module.name_of_parameter(*parameters.get(index)?)?;
        Some(tree.text(name))
    };
    let mut read = Reading {
        module,
        request: name(first)?,
        next: name(first + 1)?,
        answers: HashSet::new(),
        changes: Changes::default(),
    };
    let body = tree.child(function.node, "body")?;
    let names: Vec<NodeId> = tree
        .subtree(body)
        .filter(|n| tree.is(*n, "identifier"))
        .filter(|n| {
            let is_key = tree.field(*n) == "attribute"
                || tree.field(*n) == "name" && tree.is(tree.parent(*n), "keyword_argument");
            !is_key
        })
        .collect();
    // The names of the answer are needed before their uses.
    for node in &names {
        if tree.text(*node) == read.next {
            read.next_used(*node)?;
        }
    }
    for node in &names {
        let text = tree.text(*node);
        if text == read.request {
            read.request_used(*node)?;
        } else if read.answers.contains(text) {
            read.answer_used(*node)?;
        }
    }
    let returns = python.returns(function);
    let all_known = returns.iter().all(|r| read.is_known_answer(r.node));
    (!returns.is_empty() && all_known).then_some(read.changes)
}

impl<'s> Reading<'_, 's> {
    /// `await call_next(request)`.
    fn is_handed_on(&self, node: NodeId) -> bool {
        let tree = &self.module.tree;
        let call = tree
            .is(node, "await")
            .then(|| tree.children(node).next())
            .flatten();
        call.is_some_and(|call| {
            let calls_next = tree
                .child(call, "function")
                .is_some_and(|f| tree.text(f) == self.next);
            let given = self.module.arguments(call);
            let same = matches!(given.as_slice(), [only] if tree.text(*only) == self.request);
            calls_next && same && !self.module.takes_more(call)
        })
    }

    fn is_known_answer(&self, node: NodeId) -> bool {
        let tree = &self.module.tree;
        self.is_handed_on(node)
            || tree.is(node, "identifier") && self.answers.contains(tree.text(node))
            || self.is_refusal(node)
    }

    /// `JSONResponse({...}, status_code=401)`.
    fn is_refusal(&self, node: NodeId) -> bool {
        let tree = &self.module.tree;
        if !tree.is(node, "call") {
            return false;
        }
        let is_answer = tree.child(node, "function").is_some_and(|f| {
            let name = tree.text(f).rsplit('.').next().unwrap_or_default();
            matches!(
                name,
                "JSONResponse"
                    | "Response"
                    | "PlainTextResponse"
                    | "HTMLResponse"
                    | "ORJSONResponse"
            )
        });
        let status = self
            .module
            .keyword(node, "status_code")
            .or_else(|| self.module.arguments(node).get(1).copied());
        is_answer
            && status.is_some_and(|s| {
                let text = tree.text(s);
                // `401` and `status.HTTP_401_UNAUTHORIZED`.
                let number = text.strip_prefix("status.HTTP_").unwrap_or(text);
                let number = number.split('_').next().unwrap_or(number);
                number.len() == 3 && matches!(number.as_bytes().first(), Some(b'4' | b'5'))
            })
    }

    fn next_used(&mut self, node: NodeId) -> Option<()> {
        let tree = &self.module.tree;
        let call = tree.parent(node);
        let wait = tree.parent(call);
        if tree.field(node) != "function" || !self.is_handed_on(wait) {
            return None;
        }
        let up = tree.parent(wait);
        match tree.kind(up) {
            "return_statement" => Some(()),
            "assignment" => {
                let left = tree.child(up, "left")?;
                tree.is(left, "identifier").then(|| {
                    self.answers.insert(tree.text(left));
                })
            }
            _ => None,
        }
    }

    /// The keys read from the value at `node`, and the outermost expression they make.
    fn keys(&self, node: NodeId) -> (Vec<&'s str>, NodeId) {
        let tree = &self.module.tree;
        let mut keys = Vec::new();
        let mut at = node;
        loop {
            let up = tree.parent(at);
            if up == at || !tree.is(up, "attribute") || tree.field(at) != "object" {
                return (keys, at);
            }
            keys.extend(tree.child(up, "attribute").map(|a| tree.text(a)));
            at = up;
        }
    }

    /// Whether the expression at `node`, or an item of it, is given a value.
    fn is_written(&self, node: NodeId) -> bool {
        let tree = &self.module.tree;
        let up = tree.parent(node);
        let whole = if tree.is(up, "subscript") && tree.field(node) == "value" {
            up
        } else {
            node
        };
        let holder = tree.parent(whole);
        tree.field(whole) == "left"
            && matches!(tree.kind(holder), "assignment" | "augmented_assignment")
            || tree.is(holder, "delete_statement")
    }

    /// `logger.info(...)`, `print(...)` and a text with the value in it.
    fn is_printed(&self, node: NodeId) -> bool {
        let tree = &self.module.tree;
        let up = tree.parent(node);
        if tree.is(up, "interpolation") {
            return true;
        }
        let called = tree
            .is(up, "argument_list")
            .then(|| tree.child(tree.parent(up), "function"))
            .flatten()
            .map_or("", |f| tree.text(f));
        matches!(
            called.split_once('.'),
            Some((
                "log" | "logger" | "logging",
                "debug" | "info" | "warning" | "error" | "exception"
            ))
        ) || called == "print"
    }

    fn request_used(&mut self, node: NodeId) -> Option<()> {
        let tree = &self.module.tree;
        let (keys, outer) = self.keys(node);
        let Some(first) = keys.first() else {
            let is_next = tree.is(tree.parent(node), "argument_list")
                && self.is_handed_on(tree.parent(tree.parent(tree.parent(node))));
            return (is_next || self.is_printed(node)).then_some(());
        };
        match *first {
            "state" => Some(()),
            "headers" | "url" | "method" | "client" | "cookies" | "query_params"
            | "path_params" | "base_url" | "user" | "auth" => {
                let only_read = !self.is_written(outer)
                    && keys.iter().all(|k| !k.starts_with('_') && *k != "scope");
                only_read.then_some(())
            }
            // What was read once is kept for the handler.
            "body" | "json" => Some(()),
            "form" | "stream" => {
                self.changes.needs = true;
                Some(())
            }
            "app" => (keys.get(1) == Some(&"state")).then_some(()),
            // `scope`, `_receive` and whatever else changes the request itself.
            _ => None,
        }
    }

    fn answer_used(&mut self, node: NodeId) -> Option<()> {
        let tree = &self.module.tree;
        let (keys, _) = self.keys(node);
        let up = tree.parent(node);
        if let Some(first) = keys.first() {
            let is_beside = matches!(
                *first,
                "headers"
                    | "status_code"
                    | "set_cookie"
                    | "delete_cookie"
                    | "background"
                    | "media_type"
            );
            self.changes.gives |= !is_beside;
            return Some(());
        }
        // Another value takes the place of the answer.
        if tree.is(up, "assignment") && tree.field(node) == "left" {
            let right = tree.child(up, "right")?;
            return self.is_known_answer(right).then_some(());
        }
        if !tree.is(up, "return_statement") && !self.is_printed(node) {
            self.changes.gives = true;
        }
        Some(())
    }
}
