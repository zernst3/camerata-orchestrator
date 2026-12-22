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
        asks_address: None,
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

/// What a guard of Nest changes, whose parameter `index` is the `ExecutionContext`. It runs behind
/// the choice of the route, so the address and the method are decided. `None` when a use of the
/// request is not one that is known.
pub(crate) fn of_context(program: &Program<'_>, function: At, index: usize) -> Option<Changes> {
    let mut read = Reading {
        program,
        function,
        style: Style::Express,
        hands_on: &|_| false,
        said: HashSet::new(),
        asks_address: None,
        front: Front {
            passes_on: true,
            ..Front::default()
        },
    };
    let made = |call: At| flow::uses(program, &[Start::Made(call)], REACH);
    for one in &uses_of_parameter(program, function, index).uses {
        match (one.path.as_slice(), one.act) {
            (["getHandler" | "getClass" | "getType"], Act::Called(_)) => {}
            (["switchToHttp"], Act::Called(http)) => {
                for one in &made(http).uses {
                    match (one.path.as_slice(), one.act) {
                        (["getRequest"], Act::Called(request)) => {
                            for one in &made(request).uses {
                                read.request_use(&one.path, one.act);
                            }
                        }
                        _ => return None,
                    }
                }
            }
            // `super.canActivate(context)`.
            ([], Act::Leaves(Some(call))) if is_call_of_super(program, call) => {}
            _ => return None,
        }
    }
    read.front.hidden.is_none().then_some(read.front.changes)
}

fn is_call_of_super(program: &Program<'_>, call: At) -> bool {
    program.module(call.file).is_some_and(|m| {
        let object = m
            .tree
            .child(call.node, "function")
            .and_then(|f| m.tree.child(f, "object"));
        object.is_some_and(|o| m.tree.is(o, "super"))
    })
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
    /// Whether it reads the address asked for, once that was looked up.
    asks_address: Option<bool>,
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
            Act::Written(_) => match part.map(part_of_request) {
                Some(PartOfRequest::Address) => self.hide(OpenReason::Rewrites),
                Some(PartOfRequest::Method) => self.front.changes.methods = true,
                Some(PartOfRequest::Fields | PartOfRequest::Reads) => {
                    self.front.changes.needs = true;
                }
                Some(PartOfRequest::Headers) => self.header_written(path.get(1).copied()),
                Some(PartOfRequest::Answers | PartOfRequest::App) | None => {
                    self.hide(OpenReason::Rewrites);
                    self.front.changes = Changes::ALL;
                }
                // `req.user = ...`: a key the framework does not read.
                Some(PartOfRequest::Own) => {}
            },
            Act::Called(call) => self.request_called(path, call),
            Act::Leaves(call) => {
                if call.is_some_and(|c| (self.hands_on)(c) || self.only_looks(c)) {
                    return;
                }
                if let Some(key) = call.and_then(|c| self.defined(c)) {
                    return self.request_use(&[key], Act::Written(None));
                }
                match part.map(part_of_request) {
                    None | Some(PartOfRequest::Answers | PartOfRequest::App) => {
                        self.hide(OpenReason::NotRead);
                    }
                    // The value of one field: whatever is done to it, the field is there.
                    Some(PartOfRequest::Fields) if matches!(path, [_, key, ..] if *key != ANY) => {}
                    Some(PartOfRequest::Fields) => {
                        self.front.changes.needs |=
                            !call.is_some_and(|c| is_check(self.program, c));
                    }
                    // The address and the method are texts, which nobody can change in place.
                    // The headers go to code that asks for the sign-in, and name no field.
                    Some(
                        PartOfRequest::Address
                        | PartOfRequest::Method
                        | PartOfRequest::Headers
                        | PartOfRequest::Reads
                        | PartOfRequest::Own,
                    ) => {}
                }
            }
        }
    }

    fn request_called(&mut self, path: &[&str], call: At) {
        let [first, rest @ ..] = path else {
            // `req()` is no request.
            return self.hide(OpenReason::NotRead);
        };
        let Some(method) = rest.last() else {
            // `req.get("x")`, and `req.pipe(target)`, which sends the request on when nothing
            // here hands it to the handler.
            let is_read = match part_of_request(first) {
                PartOfRequest::Reads => *first != "pipe" || self.front.passes_on,
                _ => false,
            };
            if !is_read {
                self.hide(OpenReason::NotRead);
            }
            return;
        };
        let changes = !only_reads(method) && !is_check(self.program, call);
        match part_of_request(first) {
            PartOfRequest::Fields => self.front.changes.needs |= changes,
            // `req.url.replace(...)` gives a new text, `nextUrl.searchParams.set(...)` does not.
            PartOfRequest::Address if *first == "nextUrl" && changes => {
                self.hide(OpenReason::Rewrites);
            }
            PartOfRequest::Answers => self.hide(OpenReason::NotRead),
            // `req.app.get("db")` and `request.server.mailer.send(...)`: a part the app put there.
            PartOfRequest::App if rest.first().is_some_and(|p| takes_requests(p)) => {
                self.hide(OpenReason::NotRead);
            }
            _ => {}
        }
    }

    /// `req.headers["x-user"] = id` tells the handler something. Two headers say how the body is
    /// read and which method is meant.
    fn header_written(&mut self, name: Option<&str>) {
        let name = name.map(str::to_ascii_lowercase);
        match name.as_deref() {
            None | Some(ANY | "x-http-method-override") => {
                self.front.changes.methods = true;
                self.front.changes.needs = true;
            }
            Some("content-type" | "content-encoding" | "content-length" | "transfer-encoding") => {
                self.front.changes.needs = true;
            }
            Some(_) => {}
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

    /// Whether the call goes to code that is known to leave the request and the answer alone.
    fn only_looks(&self, call: At) -> bool {
        only_looks(self.program, call)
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
                    Some(name) if reply::gives_answer(name) => self.front.changes.gives = true,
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
        let is_wrapped = |name: &str| {
            found
                .uses
                .iter()
                .any(|one| one.path == [name] && matches!(one.act, Act::Written(_)))
        };
        for one in &found.uses {
            match one.act {
                Act::Written(_) | Act::Replaced(_) => {}
                Act::Copied => self.hide(OpenReason::NotRead),
                Act::Called(call) if runs_later(call) => {}
                Act::Called(call) => match one.path.as_slice() {
                    ["locals" | "log", _, ..] => {}
                    // `const end = res.end.bind(res)`, to be called by the `res.end` put there.
                    [name, "bind"] if is_wrapped(name) => {}
                    [_] | ["raw", _] => self.answer(call, on_response(program, call, self.style)),
                    _ => self.hide(OpenReason::NotRead),
                },
                // The call of `bind` above decides.
                Act::Leaves(Some(call)) if binds_to_itself(program, call) => {}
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
                    ["env", "incoming" | "outgoing", ..] | ["event", "respondWith", ..],
                    Act::Called(_) | Act::Leaves(_),
                ) => self.hide(OpenReason::NotRead),
                (
                    ["env" | "var" | "executionCtx" | "event" | "error" | "finalized" | "res", ..],
                    _,
                ) => {}
                ([name], Act::Written(_)) if reply::gives_answer(name) => {
                    self.front.changes.gives = true;
                }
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
    fn sends_elsewhere(&mut self, target: Option<At>) -> bool {
        let is_written = target.is_some_and(|at| {
            Reader::new(self.program)
                .read(at)
                .iter()
                .all(|text| plain(text).is_some())
        });
        if !is_written || !self.front.passes_on {
            return false;
        }
        let asks = match self.asks_address {
            Some(known) => known,
            None => self.asks_address(),
        };
        self.asks_address = Some(asks);
        !asks
    }

    /// Whether the function, or one of the repository it calls, reads the address asked for.
    fn asks_address(&self) -> bool {
        let program = self.program;
        let mut seen = HashSet::from([self.function]);
        let mut open = vec![self.function];
        while let Some(function) = open.pop() {
            let Some(module) = program.module(function.file) else {
                return true;
            };
            let tree = &module.tree;
            for node in tree.subtree(function.node) {
                program.work.add(1);
                let is_key = match tree.kind(node) {
                    "property_identifier" | "shorthand_property_identifier_pattern" => true,
                    "string" => tree.is(tree.parent(node), "subscript_expression"),
                    "call_expression" => {
                        let at = At {
                            file: function.file,
                            node,
                        };
                        open.extend(program.callee(at).filter(|f| seen.insert(*f)));
                        false
                    }
                    _ => false,
                };
                let is_address = is_key
                    && matches!(
                        part_of_request(plain_key(tree.text(node))),
                        PartOfRequest::Address
                    );
                if is_address || seen.len() > MAX_USES {
                    return true;
                }
            }
        }
        false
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

fn only_looks(program: &Program<'_>, call: At) -> bool {
    let known =
        package_behind(program, call).is_some_and(|o| known_package(&o) || only_reads_requests(&o));
    known || is_logged(program, call)
}

/// Whether what is given to `call` is the same afterwards: a check, a log and `JSON.stringify`.
pub(crate) fn leaves_requests_alone(program: &Program<'_>, call: At) -> bool {
    let is_text = program
        .module(call.file)
        .and_then(|m| m.tree.child(call.node, "function").map(|f| m.tree.text(f)))
        .is_some_and(|f| f.starts_with("JSON.") || f.starts_with("Object.keys"));
    is_text || only_looks(program, call) || is_check(program, call)
}

/// `schema.parse(req.body)`: a check of a schema leaves what it looks at as it is. One of
/// Ajv may fill in what is missing, and a function of the repository is followed instead.
fn is_check(program: &Program<'_>, call: At) -> bool {
    let Some(module) = program.module(call.file) else {
        return false;
    };
    let member = module
        .tree
        .child(call.node, "function")
        .and_then(|f| module.tree.child(module.bare(f), "property"))
        .map_or("", |p| module.tree.text(p));
    let is_named = matches!(
        member,
        "parse"
            | "safeParse"
            | "parseAsync"
            | "safeParseAsync"
            | "validate"
            | "validateAsync"
            | "validateSync"
            | "isValid"
            | "isValidSync"
    );
    is_named
        && program.callee(call).is_none()
        && !package_behind(program, call).is_some_and(|o| o.specifier.starts_with("ajv"))
}

/// `res.end.bind(res)`.
fn binds_to_itself(program: &Program<'_>, call: At) -> bool {
    let object = || {
        let module = program.module(call.file)?;
        let tree = &module.tree;
        let function = module.bare(tree.child(call.node, "function")?);
        let is_bind = tree.text(tree.child(function, "property")?) == "bind";
        let method = module.bare(tree.child(function, "object")?);
        let object = tree.child(method, "object").filter(|_| is_bind)?;
        let given = module.arguments(call.node).first().copied()?;
        Some(tree.text(object) == tree.text(given))
    };
    object().unwrap_or(false)
}

/// The parts of a request, by what a change to one means for the handler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PartOfRequest {
    Address,
    Method,
    /// The body, the query and the parameters of the address.
    Fields,
    Headers,
    /// A function that reads the request.
    Reads,
    /// The server the request came to.
    App,
    /// It leads to the answer, or the code does not show which part it is.
    Answers,
    /// A key that is not the framework's: the app put it there.
    Own,
}

/// What the key of a request is, in Node, Express, Fastify, Hono and the web's `Request`. Read
/// 2026-12-22 in the publishers' repositories on github.com: `expressjs/express` (`lib/request.js`),
/// `nodejs/node` (`doc/api/http.md`), `fastify/fastify` (`docs/Reference/Request.md`), `honojs/hono`
/// (`src/request.ts`) and `vercel/next.js` (the page `next-request`).
pub(crate) fn part_of_request(key: &str) -> PartOfRequest {
    match key {
        "url" | "originalUrl" | "path" | "baseUrl" | "_parsedUrl" | "nextUrl" | "pathname"
        | "routePath" | "href" => PartOfRequest::Address,
        "method" => PartOfRequest::Method,
        "body" | "_body" | "rawBody" | "query" | "queries" | "params" | "bodyCache" => {
            PartOfRequest::Fields
        }
        "headers" | "rawHeaders" => PartOfRequest::Headers,
        "get" | "header" | "param" | "is" | "accepts" | "acceptsCharsets" | "acceptsEncodings"
        | "acceptsLanguages" | "range" | "json" | "text" | "formData" | "parseBody" | "blob"
        | "arrayBuffer" | "bytes" | "clone" | "valid" | "on" | "once" | "off" | "addListener"
        | "removeListener" | "removeAllListeners" | "read" | "pipe" | "unpipe" | "resume"
        | "pause" | "setEncoding" | "setTimeout" | "file" | "files" | "saveRequestFiles"
        // Passport, connect-flash, csurf, i18next and Fastify's own plugins.
        | "jwtVerify" | "jwtDecode" | "signCookie" | "unsignCookie" | "isMultipart" | "parts"
        | "isAuthenticated" | "isUnauthenticated" | "logIn" | "login" | "logOut" | "logout"
        | "flash" | "csrfToken" | "t" => PartOfRequest::Reads,
        "app" | "server" => PartOfRequest::App,
        "res" | "next" | "socket" | "connection" | "client" | ANY => {
            PartOfRequest::Answers
        }
        _ => PartOfRequest::Own,
    }
}

/// Members of a server that answer a request or change how the next ones are answered.
fn takes_requests(member: &str) -> bool {
    matches!(
        member,
        ANY | "handle"
            | "use"
            | "route"
            | "all"
            | "post"
            | "put"
            | "patch"
            | "delete"
            | "router"
            | "_router"
            | "register"
            | "addHook"
            | "on"
            | "routing"
            | "emit"
    )
}

/// `console.log(req)` and `logger.info(req)`: a method that is a level, on something called a
/// log.
fn is_logged(program: &Program<'_>, call: At) -> bool {
    let Some(module) = program.module(call.file) else {
        return false;
    };
    let tree = &module.tree;
    let Some(function) = tree.child(call.node, "function").map(|f| module.bare(f)) else {
        return false;
    };
    let (Some(object), Some(level)) = (
        tree.child(function, "object"),
        tree.child(function, "property"),
    ) else {
        return false;
    };
    let is_level = matches!(
        tree.text(level),
        "log"
            | "info"
            | "warn"
            | "error"
            | "debug"
            | "trace"
            | "verbose"
            | "silly"
            | "http"
            | "fatal"
            | "dir"
            | "table"
    );
    let object = module.bare(object);
    let name = tree.child(object, "property").unwrap_or(object);
    is_level
        && matches!(tree.text(name), "console" | "log" | "logger")
        && program.callee(call).is_none()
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
