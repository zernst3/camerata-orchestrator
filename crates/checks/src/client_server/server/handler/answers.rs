//! The fields a handler gives back: the keys of every answer that is no error.

use std::collections::HashSet;

use super::{is_error_status, Answers};
use crate::client_server::app::fields::keys;
use crate::client_server::fields::Fields;
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Program};

/// The answers of a handler and of the helpers it hands the response to.
struct Given<'p, 's> {
    program: &'p Program<'s>,
    answers: Answers,
    /// The objects that go out with a status that is no error.
    objects: Vec<At>,
    /// Every answer was read.
    all_read: bool,
    seen: HashSet<At>,
}

/// The keys of every answer that is no error.
pub(super) fn given_back(program: &Program<'_>, function: At, answers: Answers) -> Fields {
    let mut given = Given {
        program,
        answers,
        objects: Vec::new(),
        all_read: true,
        seen: HashSet::new(),
    };
    given.read(function);
    if given.objects.is_empty() {
        return Fields::not_shown();
    }
    let mut fields = Fields::none();
    fields.complete = given.all_read;
    for object in given.objects {
        let (names, complete) = keys(program, object);
        fields.extend(&Fields { names, complete });
    }
    fields
}

impl Given<'_, '_> {
    fn read(&mut self, function: At) {
        if self.seen.len() >= MAX_FOLLOW || !self.seen.insert(function) {
            self.all_read &= self.seen.len() < MAX_FOLLOW;
            return;
        }
        let Some(module) = self.program.module(function.file) else {
            self.all_read = false;
            return;
        };
        match self.answers {
            Answers::Express | Answers::Fastify => self.read_uses(module, function),
            Answers::Hono | Answers::Web => {}
        }
        if self.answers != Answers::Express {
            for returned in self.program.returns(function) {
                self.read_returned(module, returned);
            }
        }
    }

    /// `res.json(...)`: every use of the response object must be a known one.
    fn read_uses(&mut self, module: &Module<'_>, function: At) {
        let tree = &module.tree;
        let here = |node| At {
            file: function.file,
            node,
        };
        for node in tree.subtree(function.node) {
            let is_response = tree.is(node, "identifier")
                && matches!(tree.text(node), "res" | "response" | "_res" | "reply");
            if !is_response {
                continue;
            }
            let up = tree.parent(node);
            match tree.kind(up) {
                "member_expression" => self.read_chain(module, function, up),
                "required_parameter" | "formal_parameters" | "optional_parameter" => {}
                // `handleGET(req, res)`.
                "arguments" => match self.program.callee(here(tree.parent(up))) {
                    Some(helper) => self.read(helper),
                    None => self.all_read = false,
                },
                // `(res) => ...` of something else, and what is not known.
                "arrow_function" => {}
                _ => self.all_read = false,
            }
        }
    }

    /// `res.status(400).json({ ... })` from its first member outwards.
    fn read_chain(&mut self, module: &Module<'_>, function: At, first: NodeId) {
        let tree = &module.tree;
        let mut member = first;
        let mut failed = false;
        for _ in 0..MAX_FOLLOW {
            let name = tree.child(member, "property").map_or("", |p| tree.text(p));
            let call = tree.parent(member);
            if !tree.is(call, "call_expression") {
                self.all_read &= matches!(
                    name,
                    "headersSent" | "statusCode" | "locals" | "log" | "sent" | "writableEnded"
                );
                return;
            }
            let argument = module.arguments(call).first().copied();
            match name {
                "json" | "send" | "jsonp" => {
                    if let Some(argument) = argument.filter(|_| !failed) {
                        self.objects.push(At {
                            file: function.file,
                            node: argument,
                        });
                    }
                    return;
                }
                "status" | "code" => {
                    failed = argument.is_some_and(|a| is_error_status(tree.text(a)));
                }
                "end" => {
                    self.all_read &= failed || argument.is_none();
                    return;
                }
                "set" | "setHeader" | "header" | "type" | "cookie" | "clearCookie"
                | "sendStatus" | "redirect" | "removeHeader" | "vary" | "append" | "links"
                | "location" => {}
                _ => {
                    self.all_read = false;
                    return;
                }
            }
            let up = tree.parent(call);
            if !tree.is(up, "member_expression") {
                return;
            }
            member = up;
        }
        self.all_read = false;
    }

    /// `return c.json(...)`, `return Response.json(...)` and what a Fastify handler returns.
    fn read_returned(&mut self, module: &Module<'_>, returned: At) {
        let tree = &module.tree;
        let node = module.bare(returned.node);
        let here = |node| At {
            file: returned.file,
            node,
        };
        let arguments = match tree.kind(node) {
            "call_expression" | "new_expression" => module.arguments(node),
            _ if self.answers == Answers::Fastify => {
                self.objects.push(here(node));
                return;
            }
            _ => {
                self.all_read = false;
                return;
            }
        };
        let made = tree
            .child(node, "function")
            .or_else(|| tree.child(node, "constructor"))
            .map_or("", |f| tree.text(f));
        let failed = arguments.get(1).is_some_and(|second| {
            tree.subtree(*second)
                .any(|n| tree.is(n, "number") && is_error_status(tree.text(n)))
        });
        let first = arguments.first().copied();
        match (self.answers, made) {
            (_, "Response.json" | "NextResponse.json") | (Answers::Hono, "c.json" | "ctx.json") => {
                match first {
                    Some(first) if !failed => self.objects.push(here(first)),
                    _ => {}
                }
            }
            (
                _,
                "NextResponse.redirect"
                | "Response.redirect"
                | "NextResponse.next"
                | "c.redirect"
                | "c.notFound"
                | "redirect"
                | "notFound",
            ) => {}
            (_, "Response" | "NextResponse") => {
                let Some(first) = first.map(|f| module.bare(f)).filter(|_| !failed) else {
                    return;
                };
                let stringifies = tree
                    .child(first, "function")
                    .is_some_and(|f| tree.text(f) == "JSON.stringify");
                match module.arguments(first).first() {
                    Some(inner) if stringifies => self.objects.push(here(*inner)),
                    _ if matches!(tree.kind(first), "string" | "null") => {}
                    _ => self.all_read = false,
                }
            }
            // `return reply.send(...)` was read by its use of `reply`.
            (Answers::Fastify, made) if made.starts_with("reply") => {}
            (Answers::Fastify, _) => self.objects.push(here(node)),
            _ => self.all_read = false,
        }
    }
}
