//! What a function does with a request before, around or instead of the handler.
//!
//! The rule is one way round: the function is harmless when every use it makes of the request
//! and of the answer is one of the forms below. Any other use says that the code does not show
//! it, so a form nobody thought of can never read as harmless.

use std::collections::HashSet;
use std::sync::Arc;

use super::known::{known_package, only_reads_requests, package_behind};
use super::Changes;
use crate::client_server::app::flow::{self, Act, Found, Reach, Start, ANY};
use crate::client_server::app::kept::only_reads;
use crate::client_server::limits::{MAX_FOLLOW, MAX_USES};
use crate::client_server::server::reply::{self, on_response, refuses, Said, Style};
use crate::client_server::server::OpenReason;
use crate::client_server::syntax::module::{is_function, Param};
use crate::client_server::syntax::{plain_key, At, Program, Value};
use crate::client_server::text::{plain, Reader};

/// What the function was seen to do.
#[derive(Debug, Default)]
pub(crate) struct Front {
    /// It does something the code does not show, so it may answer any address.
    pub(crate) hidden: Option<OpenReason>,
    /// It gives answers of its own that are no refusal.
    pub(crate) answers: bool,
    /// One of them is given by a helper.
    pub(crate) by_helper: bool,
    pub(crate) changes: Changes,
    /// It hands the request on.
    pub(crate) passes_on: bool,
}

const REACH: Reach = Reach {
    everywhere: false,
    copies: false,
    itself: false,
    steps: MAX_USES,
};

/// Every use of the parameter `index` of `function`.
pub(crate) fn uses_of_parameter<'s>(
    program: &Program<'s>,
    function: At,
    index: usize,
) -> Arc<Found<'s>> {
    const NAMES: [&str; 2] = ["#0", "#1"];
    let name = NAMES.get(index).copied().unwrap_or("#other");
    program.walked_once(function, name, || {
        flow::uses(program, &[Start::Param(function, index)], REACH)
    })
}

/// Read `function`. `hands_on` says of a call that it is the handler behind it.
pub(crate) fn front(
    program: &Program<'_>,
    function: At,
    style: Style,
    hands_on: &dyn Fn(At) -> bool,
) -> Front {
    let mut read = Reading {
        program,
        function,
        style,
        hands_on,
        said: HashSet::new(),
        front: Front {
            passes_on: calls_next(program, function, style),
            ..Front::default()
        },
    };
    match style {
        Style::Express | Style::Fastify => {
            read.request();
            read.response();
        }
        Style::Hono => read.context(),
        Style::Web => read.request(),
    }
    if matches!(style, Style::Hono | Style::Web) {
        read.returned(function, MAX_FOLLOW);
    }
    read.front
}

/// Whether the function uses its `next` or `done`.
fn calls_next(program: &Program<'_>, function: At, style: Style) -> bool {
    let index = match style {
        Style::Express => 2,
        Style::Hono => 1,
        // A hook of Fastify passes on when it returns.
        Style::Fastify => return true,
        Style::Web => return false,
    };
    let Some(module) = program.module(function.file) else {
        return false;
    };
    let tree = &module.tree;
    let parameter = tree
        .child(function.node, "parameters")
        .and_then(|list| tree.children(list).nth(index))
        .map(|p| tree.child(p, "pattern").unwrap_or(p));
    parameter.is_some_and(|name| {
        module
            .key_of(tree.text(name), name)
            .is_some_and(|key| module.places_of(key).len() > 1)
    })
}

struct Reading<'p, 's, 'h> {
    program: &'p Program<'s>,
    function: At,
    style: Style,
    hands_on: &'h dyn Fn(At) -> bool,
    /// Calls that are read by their use of the answer.
    said: HashSet<At>,
    front: Front,
}

impl<'s> Reading<'_, 's, '_> {
    fn hide(&mut self, why: OpenReason) {
        // A rewrite says more than "not read".
        if self.front.hidden != Some(OpenReason::Rewrites) {
            self.front.hidden = Some(why);
        }
    }

    /// The first parameter where it is the request.
    fn request(&mut self) {
        let found = uses_of_parameter(self.program, self.function, 0);
        for one in &found.uses {
            self.request_use(&one.path, one.act);
        }
    }

    fn request_use(&mut self, path: &[&str], act: Act) {
        let part = path.first().copied();
        match act {
            Act::Copied | Act::Replaced(_) => {}
            Act::Written(_) => match part {
                Some("url" | "originalUrl" | "path" | "baseUrl" | "_parsedUrl" | "nextUrl") => {
                    self.hide(OpenReason::Rewrites);
                }
                Some("method") => self.front.changes.methods = true,
                Some("body" | "_body" | "rawBody") => self.front.changes.needs = true,
                Some(ANY) | None => {
                    self.hide(OpenReason::Rewrites);
                    self.front.changes = Changes::ALL;
                }
                Some(_) => {}
            },
            Act::Called(call) => {
                if let ([first, .., method], Some(_)) = (path, part) {
                    let changes = !only_reads(method) && !self.is_check(call);
                    match *first {
                        "body" => self.front.changes.needs |= changes,
                        "nextUrl" if changes => self.hide(OpenReason::Rewrites),
                        _ => {}
                    }
                }
            }
            Act::Leaves(call) => {
                if call.is_some_and(|c| (self.hands_on)(c) || self.only_looks(c)) {
                    return;
                }
                if let Some(key) = call.and_then(|c| self.defined(c)) {
                    return self.request_use(&[key], Act::Written(None));
                }
                match part {
                    None => self.hide(OpenReason::NotRead),
                    Some("body") => {
                        self.front.changes.needs |= !call.is_some_and(|c| self.is_check(c));
                    }
                    Some(_) => {}
                }
            }
        }
    }

    /// The key in `Object.defineProperty(req, "query", ...)`.
    fn defined(&self, call: At) -> Option<&'s str> {
        let module = self.program.module(call.file)?;
        let function = module.tree.child(call.node, "function")?;
        let key = module.arguments(call.node).get(1).copied()?;
        (module.tree.text(function) == "Object.defineProperty" && module.tree.is(key, "string"))
            .then(|| plain_key(module.tree.text(key)))
    }

    /// `schema.parse(req.body)`: a check leaves what it looks at as it is.
    fn is_check(&self, call: At) -> bool {
        let name = self
            .program
            .module(call.file)
            .and_then(|m| {
                let function = m.tree.child(call.node, "function")?;
                Some(m.tree.text(function))
            })
            .and_then(|f| f.rsplit('.').next())
            .unwrap_or_default();
        [
            "parse",
            "safeParse",
            "parseAsync",
            "safeParseAsync",
            "validate",
            "validateAsync",
            "validateSync",
            "isValid",
            "check",
        ]
        .contains(&name)
    }

    /// Whether the call goes to code that is known to leave the request and the answer alone.
    fn only_looks(&self, call: At) -> bool {
        let known = package_behind(self.program, call)
            .is_some_and(|o| known_package(o.specifier) || only_reads_requests(o.specifier));
        known
            || self.program.module(call.file).is_some_and(|m| {
                let called = m
                    .tree
                    .child(call.node, "function")
                    .map_or("", |f| m.tree.text(f));
                let root = called.trim_start_matches("this.");
                let root = root.split(['.', '(', '?']).next().unwrap_or_default();
                matches!(root, "console" | "log" | "logger")
            })
    }

    /// The second parameter where it is the answer.
    fn response(&mut self) {
        let program = self.program;
        let found = uses_of_parameter(program, self.function, 1);
        // `res.json = (body) => old.call(res, { data: body })`: what runs in there runs when a
        // handler answers.
        let mut later: Vec<At> = Vec::new();
        for one in &found.uses {
            if let Act::Written(value) = one.act {
                match one.path.first().copied() {
                    Some("locals" | "statusCode" | "statusMessage") => {}
                    Some(
                        "json" | "jsonp" | "send" | "end" | "write" | "writeHead" | "render"
                        | "status" | "serialize",
                    ) => self.front.changes.gives = true,
                    // `res.success = ...`: a helper for the handlers.
                    Some(name) if name != ANY => {}
                    _ => self.hide(OpenReason::NotRead),
                }
                later.extend(value.and_then(|v| match program.value(v) {
                    Value::Code(f) if is_function(program.kind(f)) => Some(f),
                    _ => None,
                }));
            }
        }
        let runs_later = |call: At| later.iter().any(|f| holds(program, *f, call));
        for one in &found.uses {
            match one.act {
                Act::Written(_) | Act::Replaced(_) => {}
                Act::Copied => self.hide(OpenReason::NotRead),
                Act::Called(call) if runs_later(call) => {}
                Act::Called(call) => match one.path.as_slice() {
                    ["locals" | "log" | "raw", _, ..] => {}
                    // `const end = res.end.bind(res)`.
                    [_, "bind"] => {}
                    [_] => self.answer(call, on_response(program, call, self.style)),
                    _ => self.hide(OpenReason::NotRead),
                },
                Act::Leaves(Some(call))
                    if runs_later(call) || (self.hands_on)(call) || self.only_looks(call) => {}
                Act::Leaves(_) => match one.path.first().copied() {
                    Some("locals" | "statusCode" | "headersSent" | "log") => {}
                    _ => self.hide(OpenReason::NotRead),
                },
            }
        }
    }

    /// The first parameter of Hono, which is the request and the answer.
    fn context(&mut self) {
        let program = self.program;
        let found = uses_of_parameter(program, self.function, 0);
        for one in &found.uses {
            match (one.path.as_slice(), one.act) {
                (["req", rest @ ..], act) => match rest {
                    // The request of Hono reads the address and the body, and changes neither.
                    [] if matches!(act, Act::Leaves(Some(c)) if self.only_looks(c)) => {}
                    [_] if matches!(act, Act::Called(_)) => {}
                    ["raw"] if matches!(act, Act::Leaves(Some(c)) if self.only_looks(c)) => {}
                    ["raw", "headers", ..] => {}
                    [] | ["raw", ..] => self.request_use(rest.get(1..).unwrap_or(&[]), act),
                    _ if matches!(act, Act::Written(_)) => self.request_use(rest, act),
                    _ => {}
                },
                (["res"] | [ANY, ..] | [], Act::Written(_)) => self.hide(OpenReason::NotRead),
                (
                    ["env" | "var" | "executionCtx" | "event" | "error" | "finalized" | "res", ..],
                    _,
                ) => {}
                (_, Act::Written(_) | Act::Replaced(_)) => {}
                (_, Act::Copied) => self.hide(OpenReason::NotRead),
                ([_], Act::Called(call)) => {
                    self.said.insert(call);
                    self.answer(call, on_response(program, call, Style::Hono));
                }
                (_, Act::Called(_)) => self.hide(OpenReason::NotRead),
                (_, Act::Leaves(Some(call))) if (self.hands_on)(call) || self.only_looks(call) => {
                    self.said.insert(call);
                }
                (_, Act::Leaves(_)) => self.hide(OpenReason::NotRead),
            }
        }
    }

    fn answer(&mut self, call: At, said: Said) {
        match said {
            Said::Nothing | Said::Status(_) => {}
            Said::Answer(status, _) if refuses(self.program, call, status) => {}
            Said::Answer(..) => {
                self.front.answers = true;
                self.front.by_helper |= !holds(self.program, self.function, call);
            }
            Said::Redirect(target) => {
                if !self.sends_elsewhere(target) {
                    self.hide(OpenReason::Rewrites);
                }
            }
            Said::NotShown => self.hide(OpenReason::NotRead),
        }
    }

    /// Whether a redirect goes to one written address whatever was asked for, as the one to the
    /// sign-in does. One that depends on the address makes other addresses work.
    fn sends_elsewhere(&self, target: Option<At>) -> bool {
        let is_written = target.is_some_and(|at| {
            Reader::new(self.program)
                .read(at)
                .iter()
                .all(|text| plain(text).is_some())
        });
        is_written && !self.asks_address()
    }

    fn asks_address(&self) -> bool {
        self.program.module(self.function.file).is_some_and(|m| {
            m.tree.subtree(self.function.node).any(|n| {
                matches!(
                    m.tree.kind(n),
                    "property_identifier" | "shorthand_property_identifier_pattern"
                ) && matches!(
                    m.tree.text(n),
                    "path" | "url" | "originalUrl" | "pathname" | "baseUrl" | "nextUrl"
                )
            })
        })
    }

    /// What a function gives back where that is the answer.
    fn returned(&mut self, function: At, left: usize) {
        for at in self.program.returns(function) {
            self.given(function, at, left);
        }
    }

    fn given(&mut self, function: At, at: At, left: usize) {
        let program = self.program;
        let (Some(left), Some(module)) = (left.checked_sub(1), program.module(at.file)) else {
            return self.hide(OpenReason::NotRead);
        };
        let tree = &module.tree;
        let node = module.bare(at.node);
        let here = |node| At {
            file: at.file,
            node,
        };
        if matches!(tree.kind(node), "undefined" | "null") || tree.text(node) == "undefined" {
            return;
        }
        if tree.is(node, "ternary_expression") {
            for side in ["consequence", "alternative"] {
                if let Some(side) = tree.child(node, side) {
                    self.given(function, here(side), left);
                }
            }
            return;
        }
        // `next()`.
        let is_next = tree.child(node, "function").is_some_and(|f| {
            matches!(program.value(here(f)), Value::Param(file, p)
                if file == function.file && p.function == function.node && p.index == 1
                    && p.path.is_empty() && self.style == Style::Hono)
        });
        if is_next {
            return;
        }
        let Value::Code(made) = program.value(here(node)) else {
            return self.hide(OpenReason::NotRead);
        };
        if self.said.contains(&made) {
            return;
        }
        if (self.hands_on)(made) {
            self.front.passes_on = true;
            return;
        }
        if let Some(said) = reply::made(program, made) {
            return self.answer(made, said);
        }
        match program.callee(made) {
            Some(helper) if helper != function => self.returned(helper, left),
            _ if self.only_looks(made) => {}
            _ => self.hide(OpenReason::NotRead),
        }
    }
}

/// Whether `call` hands on the request as `function` got it.
pub(crate) fn hands_same_request(program: &Program<'_>, function: At, call: At) -> bool {
    owner_of_request(program, call) == Some(function)
}

/// The function whose request `call` hands on as it came: its first argument is the first
/// parameter of that function, by its name, in `...args` or in a copy with other headers.
pub(crate) fn owner_of_request(program: &Program<'_>, call: At) -> Option<At> {
    let module = program.module(call.file)?;
    let node = module.arguments(call.node).first().copied()?;
    let at = At {
        file: call.file,
        node,
    };
    let owner = |file, p: &Param<'_>| At {
        file,
        node: p.function,
    };
    if module.tree.is(node, "spread_element") {
        return program
            .rest_of(at)
            .filter(|p| p.index == 0)
            .map(|p| owner(call.file, p));
    }
    match program.value(at) {
        Value::Param(file, p) if p.index == 0 && p.path.is_empty() => Some(owner(file, &p)),
        Value::Code(copy) if is_plain_copy(program, copy) => owner_of_request(program, copy),
        _ => None,
    }
}

/// `new Request(request, { headers })`: the address, the method and the body stay.
fn is_plain_copy(program: &Program<'_>, at: At) -> bool {
    let Some(module) = program.module(at.file) else {
        return false;
    };
    let tree = &module.tree;
    let is_request = tree.is(at.node, "new_expression")
        && tree
            .child(at.node, "constructor")
            .is_some_and(|c| tree.text(c) == "Request");
    is_request
        && match module.arguments(at.node).as_slice() {
            [_] => true,
            [_, options] => {
                tree.is(*options, "object")
                    && tree.children(*options).all(|part| {
                        let key = tree.child(part, "key").unwrap_or(part);
                        tree.text(key) == "headers"
                    })
            }
            _ => false,
        }
}

/// The calls in `inner` of what `wrapper` was given, each with the position it was given at:
/// `handler(req, res, next)` in `const wrap = (handler) => (req, res, next) => ...`.
pub(crate) fn calls_of_given(program: &Program<'_>, wrapper: At, inner: At) -> Vec<(At, usize)> {
    let Some(module) = program.module(inner.file) else {
        return Vec::new();
    };
    module
        .tree
        .subtree(inner.node)
        .filter(|n| module.tree.is(*n, "call_expression"))
        .filter_map(|node| {
            let here = |node| At {
                file: inner.file,
                node,
            };
            match program.value(here(module.tree.child(node, "function")?)) {
                Value::Param(file, p)
                    if file == wrapper.file && p.function == wrapper.node && p.path.is_empty() =>
                {
                    Some((here(node), p.index))
                }
                _ => None,
            }
        })
        .collect()
}

/// Whether `inner` is written inside `outer`.
pub(crate) fn holds(program: &Program<'_>, outer: At, inner: At) -> bool {
    outer.file == inner.file
        && program.module(outer.file).is_some_and(|m| {
            let (start, end) = m.tree.span(outer.node);
            let (from, to) = m.tree.span(inner.node);
            start <= from && to <= end
        })
}
