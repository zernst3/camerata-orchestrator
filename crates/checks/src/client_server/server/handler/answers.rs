//! The fields a handler gives back: the keys of every answer that is no error.

use std::collections::HashSet;

use crate::client_server::app::fields::keys;
use crate::client_server::app::flow::Act;
use crate::client_server::fields::Fields;
use crate::client_server::server::middleware::front::uses_of_parameter;
use crate::client_server::server::reply::{
    is_of_error, made, on_response, Content, Said, Status, Style,
};
use crate::client_server::syntax::{At, Program, Value};

/// The answers of a handler and of the helpers it hands the response to.
struct Given<'p, 's> {
    program: &'p Program<'s>,
    /// The objects that go out with a status that is no error.
    objects: Vec<At>,
    /// Every answer was read.
    all_read: bool,
    /// The calls that gave one.
    seen: HashSet<At>,
}

/// The keys of every answer that is no error.
pub(super) fn given_back(program: &Program<'_>, function: At, style: Style) -> Fields {
    let mut given = Given {
        program,
        objects: Vec::new(),
        all_read: true,
        seen: HashSet::new(),
    };
    if let Some(index) = style.response() {
        given.read_uses(function, index, style);
    }
    if style != Style::Express {
        for returned in program.returns(function) {
            given.read_returned(returned, style);
        }
    }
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
    /// Every use of the response object, in helpers too, must be a known one.
    fn read_uses(&mut self, function: At, index: usize, style: Style) {
        let found = uses_of_parameter(self.program, function, index);
        for one in &found.uses {
            match (one.path.as_slice(), one.act) {
                // Hono: the request is the same object.
                (["req" | "env" | "var" | "executionCtx" | "error" | "event", ..], _)
                    if style == Style::Hono => {}
                (["locals" | "statusCode" | "statusMessage" | "log" | "raw", ..], act)
                    if !matches!((one.path.as_slice(), act), (["raw", ..], _)) => {}
                ([_], Act::Called(call)) => {
                    self.seen.insert(call);
                    self.add(call, on_response(self.program, call, style));
                }
                _ => self.all_read = false,
            }
        }
    }

    fn add(&mut self, at: At, said: Said) {
        match said {
            Said::Nothing | Said::Redirect(_) => {}
            // The answer in another statement finds it.
            Said::Status(_) => {}
            Said::Answer(status, _) if status.is_error() => {}
            Said::Answer(status, content) => {
                let of_error = self
                    .program
                    .module(at.file)
                    .is_some_and(|m| is_of_error(m, at.node, status));
                self.all_read &= matches!(status, Status::Plain(_)) || of_error;
                match content {
                    Content::Object(at) => self.objects.push(at),
                    Content::None => {}
                    Content::NotShown => self.all_read &= of_error,
                }
            }
            Said::NotShown => self.all_read = false,
        }
    }

    /// `return c.json(...)`, `return Response.json(...)` and what a Fastify handler returns.
    fn read_returned(&mut self, returned: At, style: Style) {
        let program = self.program;
        let Some(module) = program.module(returned.file) else {
            self.all_read = false;
            return;
        };
        let node = module.bare(returned.node);
        let at = At {
            file: returned.file,
            node,
        };
        // `return c.json(...)` and `return reply.code(201).send(...)` were read by their use of
        // the response.
        let is_read = |mut node| loop {
            let here = At { node, ..at };
            if self.seen.contains(&here) {
                return true;
            }
            let object = module
                .tree
                .child(node, "function")
                .and_then(|f| module.tree.child(f, "object"));
            match object {
                Some(object) => node = module.bare(object),
                None => return false,
            }
        };
        if is_read(node) {
            return;
        }
        if style != Style::Fastify {
            if let Some(said) = made(program, at) {
                return self.add(at, said);
            }
        }
        // `redirect("/")` and `notFound()` of Next.js throw.
        let calls_out = module.tree.is(node, "call_expression")
            && module.tree.child(node, "function").is_some_and(|f| {
                let called = At {
                    file: at.file,
                    node: f,
                };
                matches!(program.value(called), Value::Outside(o)
                    if o.specifier.starts_with("next/navigation"))
            });
        if calls_out {
            return;
        }
        match program.value(at) {
            // `return reply`: the answer was given before.
            Value::Param(file, p)
                if style == Style::Fastify
                    && file == returned.file
                    && p.index == 1
                    && p.path.is_empty() => {}
            _ if style == Style::Fastify => self.objects.push(at),
            _ => self.all_read = false,
        }
    }
}
