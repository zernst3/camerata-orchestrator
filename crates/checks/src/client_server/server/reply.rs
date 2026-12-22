//! What one call says to the client: the status and what stands in the body.
//!
//! Middleware, wrappers, handlers and the front of a Next.js app are all read with it, so an
//! answer that refuses a request means the same everywhere.

use crate::client_server::app::slot::{slot, Slot};
use crate::client_server::limits::{MAX_SCOPES, MAX_USES};
use crate::client_server::syntax::module::{is_function, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Program, Value};

/// How a framework hands a request to a function and takes the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Style {
    /// `(req, res, next)`: Express, the API routes of Next.js and the servers of Node.js.
    Express,
    /// `(request, reply)`.
    Fastify,
    /// `(c, next)`.
    Hono,
    /// `(request) => new Response(...)`: route handlers of Next.js and edge functions.
    Web,
}

impl Style {
    /// The position of the object the answer is given with.
    pub(crate) fn response(self) -> Option<usize> {
        match self {
            Style::Express | Style::Fastify => Some(1),
            Style::Hono => Some(0),
            Style::Web => None,
        }
    }
}

/// The status of an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Status {
    Plain(u16),
    /// Not one plain number: it may be any.
    NotShown,
}

impl Status {
    /// Whether the client gets an error whatever it asked for.
    pub(crate) fn is_error(self) -> bool {
        matches!(self, Status::Plain(400..=599))
    }
}

/// What stands in an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Content {
    /// Nothing, or a text with no fields.
    None,
    Object(At),
    NotShown,
}

/// What one call says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Said {
    /// A header or a cookie.
    Nothing,
    /// The status of an answer that is given later.
    Status(Status),
    Answer(Status, Content),
    /// The client is sent to another address.
    Redirect(Option<At>),
    /// The code does not show what it does.
    NotShown,
}

/// What a call on the response object says. `call` is the first one of its chain:
/// `res.status(400)` in `res.status(400).json({ ... })`.
pub(crate) fn on_response(program: &Program<'_>, call: At, style: Style) -> Said {
    let Some(module) = program.module(call.file) else {
        return Said::NotShown;
    };
    if style == Style::Hono {
        return on_context(program, module, call);
    }
    let tree = &module.tree;
    let mut status = None;
    let mut node = call.node;
    for _ in 0..MAX_SCOPES {
        let name = tree
            .child(node, "function")
            .map(|f| module.bare(f))
            .and_then(|f| tree.child(f, "property"))
            .map_or("", |p| tree.text(p));
        let arguments = module.arguments(node);
        let here = |node: &NodeId| At {
            file: call.file,
            node: *node,
        };
        let first = arguments.first().map(here);
        let with = status.unwrap_or_else(|| set_before(program, call));
        let given = first.map_or(Status::NotShown, |at| status_of(program, at));
        match name {
            "status" | "code" | "writeHead" => status = Some(given),
            "sendStatus" => return Said::Answer(given, Content::None),
            "json" | "jsonp" | "send" | "end" => {
                let content = match arguments.as_slice() {
                    [] => Content::None,
                    [only] if name != "end" => Content::Object(here(only)),
                    // `res.end(text)` and `res.json(400, body)` of old versions.
                    _ => Content::NotShown,
                };
                return Said::Answer(with, content);
            }
            "render" | "sendFile" | "sendfile" | "download" | "write" | "view" => {
                return Said::Answer(with, Content::NotShown);
            }
            "redirect" => return Said::Redirect(arguments.last().map(here)),
            "set" | "setHeader" | "setHeaders" | "header" | "headers" | "type" | "cookie"
            | "setCookie" | "clearCookie" | "removeHeader" | "vary" | "append" | "links"
            | "location" | "attachment" | "getHeader" | "getHeaders" | "getHeaderNames"
            | "hasHeader" | "get" | "on" | "once" | "flushHeaders" | "removeListener" | "off" => {}
            _ => return Said::NotShown,
        }
        let up = tree.parent(node);
        let next = tree.parent(up);
        let goes_on = tree.is(up, "member_expression")
            && tree.is(next, "call_expression")
            && tree.child(next, "function") == Some(up);
        if !goes_on {
            return status.map_or(Said::Nothing, Said::Status);
        }
        node = next;
    }
    Said::NotShown
}

/// The methods of an answer that give one. Whoever puts another function in the place of one of
/// them changes what a handler gives.
pub(crate) fn gives_answer(method: &str) -> bool {
    matches!(
        method,
        "json"
            | "jsonp"
            | "send"
            | "end"
            | "write"
            | "writeHead"
            | "render"
            | "view"
            | "status"
            | "code"
            | "sendStatus"
            | "sendFile"
            | "download"
            | "format"
            | "redirect"
            | "serialize"
            | "serializer"
            | "body"
            | "text"
            | "html"
            | "newResponse"
            | "notFound"
    )
}

/// The status a statement of its own gave the answer: `res.status(401); res.send(body);`.
fn set_before(program: &Program<'_>, call: At) -> Status {
    const NOTHING: Status = Status::Plain(200);
    let Some(module) = program.module(call.file) else {
        return Status::NotShown;
    };
    let tree = &module.tree;
    let object_of = |node: NodeId| tree.child(node, "object").map(|o| module.bare(o));
    let response = tree
        .child(call.node, "function")
        .map(|f| module.bare(f))
        .and_then(object_of)
        .map_or("", |o| tree.text(o));
    let function = module.function_of(call.node);
    let from = function.map_or(0, |f| tree.span(f).0);
    let to = tree.span(call.node).0;
    let mut last: Option<(usize, NodeId, Option<NodeId>)> = None;
    let mut looked = 0;
    for key in ["status", "code", "statusCode"] {
        let named = module.members_called(key);
        let first = named.partition_point(|n| tree.span(*n).0 < from);
        for member in named.iter().skip(first).copied() {
            let start = tree.span(member).0;
            if start >= to {
                break;
            }
            looked += 1;
            if looked > MAX_USES {
                return Status::NotShown;
            }
            let is_same = object_of(member).is_some_and(|o| tree.text(o) == response)
                && module.function_of(member) == function;
            if !is_same || last.is_some_and(|(at, ..)| at > start) {
                continue;
            }
            let up = tree.parent(member);
            let value = if tree.is(up, "assignment_expression") {
                if tree.child(up, "left") != Some(member) {
                    continue;
                }
                tree.child(up, "right")
            } else if tree.is(up, "call_expression") && tree.child(up, "function") == Some(member) {
                // `res.status(400).json(...)` is an answer of its own.
                if tree.is(tree.parent(up), "member_expression") {
                    continue;
                }
                module.arguments(up).first().copied()
            } else {
                continue;
            };
            last = Some((start, up, value));
        }
    }
    let Some((_, set, value)) = last else {
        return NOTHING;
    };
    // It counts for what stands behind it in its own block.
    let mut block = set;
    while !matches!(
        tree.kind(block),
        "statement_block" | "program" | "switch_case" | "switch_default"
    ) {
        block = tree.parent(block);
    }
    let (start, end) = tree.span(block);
    if start <= to && to < end {
        return value.map_or(Status::NotShown, |node| {
            status_of(
                program,
                At {
                    file: call.file,
                    node,
                },
            )
        });
    }
    // One in a branch that leaves is not there any more behind it.
    let leaves = tree.is(block, "statement_block")
        && tree
            .children(block)
            .last()
            .is_some_and(|l| matches!(tree.kind(l), "return_statement" | "throw_statement"));
    if leaves {
        NOTHING
    } else {
        Status::NotShown
    }
}

/// `c.json(body, status)` of Hono.
fn on_context(program: &Program<'_>, module: &Module<'_>, call: At) -> Said {
    let tree = &module.tree;
    let name = tree
        .child(call.node, "function")
        .map(|f| module.bare(f))
        .and_then(|f| tree.child(f, "property"))
        .map_or("", |p| tree.text(p));
    let arguments: Vec<At> = module
        .arguments(call.node)
        .into_iter()
        .map(|node| At {
            file: call.file,
            node,
        })
        .collect();
    let first = arguments.first().copied();
    let status = || match arguments.get(1) {
        None => set_before(program, call),
        Some(at) => match program.value(*at) {
            Value::Code(o) if program.kind(o) == "object" => status_in(program, *at),
            _ => status_of(program, *at),
        },
    };
    match name {
        "json" => Said::Answer(status(), first.map_or(Content::None, Content::Object)),
        "text" | "html" | "body" | "newResponse" | "render" => {
            Said::Answer(status(), Content::NotShown)
        }
        "redirect" => Said::Redirect(first),
        "notFound" => Said::Answer(Status::Plain(404), Content::None),
        "status" => Said::Status(first.map_or(Status::NotShown, |at| status_of(program, at))),
        "header" | "set" | "get" | "setRenderer" | "setLayout" => Said::Nothing,
        _ => Said::NotShown,
    }
}

/// What `new Response(...)` and `Response.json(...)` say, or `None` for any other expression.
pub(crate) fn made(program: &Program<'_>, at: At) -> Option<Said> {
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let node = module.bare(at.node);
    let here = |node| At {
        file: at.file,
        node,
    };
    let arguments = module.arguments(node);
    let first = arguments.first().copied();
    let status = arguments
        .get(1)
        .map_or(Status::Plain(200), |o| status_in(program, here(*o)));
    let called = tree
        .child(node, "function")
        .or_else(|| tree.child(node, "constructor"))
        .map_or("", |f| tree.text(f));
    Some(match (tree.kind(node), called) {
        ("call_expression", "Response.json" | "NextResponse.json") => Said::Answer(
            status,
            first.map_or(Content::None, |node| Content::Object(here(node))),
        ),
        ("call_expression", "Response.redirect" | "NextResponse.redirect") => {
            Said::Redirect(first.map(here))
        }
        ("call_expression", "Response.error") => Said::Answer(Status::Plain(500), Content::None),
        ("call_expression", "NextResponse.next") => Said::Nothing,
        ("new_expression", "Response" | "NextResponse") => {
            let content = match first.map(|f| module.bare(f)) {
                None => Content::None,
                Some(body) if matches!(tree.kind(body), "string" | "null" | "undefined") => {
                    Content::None
                }
                Some(body) => {
                    let is_json = tree
                        .child(body, "function")
                        .is_some_and(|f| tree.text(f) == "JSON.stringify");
                    match module.arguments(body).first() {
                        Some(inner) if is_json => Content::Object(here(*inner)),
                        _ => Content::NotShown,
                    }
                }
            };
            Said::Answer(status, content)
        }
        _ => return None,
    })
}

/// The status in `{ status: 400 }`.
fn status_in(program: &Program<'_>, options: At) -> Status {
    match slot(program, options, "status") {
        Slot::Absent => Status::Plain(200),
        Slot::Code(at) => status_of(program, at),
        _ => Status::NotShown,
    }
}

/// A status written as a number, a constant or a name of a package that lists them.
pub(crate) fn status_of(program: &Program<'_>, at: At) -> Status {
    let number = match program.value(at) {
        Value::Code(at) if program.kind(at) == "number" => program.text(at).parse().ok(),
        Value::Outside(outside)
            if matches!(
                outside.specifier,
                "http-status-codes" | "http-status" | "@nestjs/common"
            ) =>
        {
            outside.path.last().and_then(|name| named_status(name))
        }
        _ => None,
    };
    number.map_or(Status::NotShown, Status::Plain)
}

fn named_status(name: &str) -> Option<u16> {
    Some(match name {
        "OK" => 200,
        "CREATED" => 201,
        "ACCEPTED" => 202,
        "NO_CONTENT" => 204,
        "BAD_REQUEST" => 400,
        "UNAUTHORIZED" => 401,
        "FORBIDDEN" => 403,
        "NOT_FOUND" => 404,
        "METHOD_NOT_ALLOWED" => 405,
        "CONFLICT" => 409,
        "UNPROCESSABLE_ENTITY" => 422,
        "TOO_MANY_REQUESTS" => 429,
        "INTERNAL_SERVER_ERROR" => 500,
        "NOT_IMPLEMENTED" => 501,
        "SERVICE_UNAVAILABLE" => 503,
        _ => return None,
    })
}

/// Whether an answer at `at` refuses the request, so no address works because of it: an error,
/// or anything for `OPTIONS`, which a browser asks by itself before a call to another host.
pub(crate) fn refuses(program: &Program<'_>, at: At, status: Status) -> bool {
    status.is_error()
        || program
            .module(at.file)
            .is_some_and(|m| is_for_options(m, at.node) || is_of_error(m, at.node, status))
}

/// `catch (error) { res.status(error.status || 500).json(...) }`: a status that is worked out
/// from what was thrown is one of an error.
pub(crate) fn is_of_error(module: &Module<'_>, node: NodeId, status: Status) -> bool {
    if status != Status::NotShown {
        return false;
    }
    let tree = &module.tree;
    let mut node = node;
    for _ in 0..MAX_SCOPES {
        let up = tree.parent(node);
        if up == node {
            return false;
        }
        if tree.is(up, "catch_clause") {
            return true;
        }
        if is_function(tree.kind(up)) {
            // `load().catch((error) => ...)`.
            let call = tree.parent(tree.parent(up));
            return tree.child(call, "function").is_some_and(|f| {
                tree.child(f, "property")
                    .is_some_and(|p| tree.text(p) == "catch")
            });
        }
        node = up;
    }
    false
}

fn is_for_options(module: &Module<'_>, node: NodeId) -> bool {
    let tree = &module.tree;
    let mut node = node;
    for _ in 0..MAX_SCOPES {
        let up = tree.parent(node);
        if up == node || is_function(tree.kind(up)) {
            return false;
        }
        let in_branch = tree.is(up, "if_statement") && tree.child(up, "consequence") == Some(node);
        if in_branch
            && tree
                .child(up, "condition")
                .is_some_and(|c| asks_options(module, c))
        {
            return true;
        }
        node = up;
    }
    false
}

/// Whether a condition is `x.method === "OPTIONS"` and nothing else.
fn asks_options(module: &Module<'_>, condition: NodeId) -> bool {
    let tree = &module.tree;
    let condition = module.bare(condition);
    let is_equal = tree
        .child(condition, "operator")
        .is_some_and(|o| matches!(tree.text(o), "===" | "=="));
    let sides = ["left", "right"].map(|side| {
        tree.child(condition, side)
            .map_or("", |n| tree.text(module.bare(n)))
    });
    is_equal
        && sides
            .iter()
            .any(|s| plain_key(s).eq_ignore_ascii_case("options"))
        && sides.iter().any(|s| s.ends_with("method"))
}
