//! What a listener answers with: `done({ ok: true })`. The answers to an event are messages of
//! their own that go the other way. Whether one must have an answer is no question here: only what
//! it holds is compared.

use super::*;
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;
use crate::message_ends::code::behind::Callers;
use crate::message_ends::fields::taken::{parameters, taken_at};

pub(in crate::message_ends) const TO_APP: Road = Road {
    name: "Socket.IO, answers to the app",
    back: None,
    any_case: false,
    takes_whole_channels: false,
    names_say_enough: true,
    signs: &["emit", "socket"],
};
pub(in crate::message_ends) const TO_SERVER: Road = Road {
    name: "Socket.IO, answers to the server",
    back: None,
    any_case: false,
    takes_whole_channels: false,
    names_say_enough: true,
    signs: &["emit", "socket"],
};

/// The road of the answers to the events of a road.
pub(in crate::message_ends) fn road_of(events: Road) -> Road {
    match events.name == super::TO_SERVER.name {
        true => TO_APP,
        false => TO_SERVER,
    }
}

/// Functions that a listener hands the answer on to.
const MAX_CALLS: usize = 4;

impl Walk<'_, '_, '_> {
    /// The answers of a listener: one end for each.
    pub(super) fn answers_of(&mut self, of: &End, name: &Written, listener: Option<At>, call: At) {
        if name.pattern.plain().is_none() {
            return;
        }
        let mut calls = Vec::new();
        let is_shown = match listener.and_then(|listener| self.code.function(listener)) {
            Some(function) => self.answered_in(function, None, MAX_CALLS, &mut calls),
            None => false,
        };
        for call in calls {
            let values = self.code.arguments(call);
            let body = Body::Given(given(self.code, &values, call, None));
            self.answer(of, name, call, body);
        }
        if !is_shown {
            self.answer(of, name, call, Body::NotShown);
        }
    }

    /// What the sender does with the answer to its message.
    pub(super) fn answer_taken(&mut self, of: &End, part: Part, name: &Written, call: At) {
        let code = self.code;
        let method = code.method(call);
        if name.pattern.plain().is_none() {
            return;
        }
        let waits = method.is_some_and(|(_, method)| method == "emitWithAck");
        // The server gets the answers of many as one list.
        let is_of_many = part == Part::Server;
        if waits {
            let taken = taken_at(code, call).filter(|_| !is_of_many);
            let body = taken.map_or(Body::NotShown, Body::Taken);
            return self.answer(of, name, call, body);
        }
        let Some(last) = code.arguments(call).last().copied() else {
            return;
        };
        if Some(last) == code.argument(call, 0) {
            return;
        }
        // `socket.timeout(5000).emit(...)` gives a failure first.
        let has_limit = method.is_some_and(|(object, _)| {
            let mut object = object;
            loop {
                match code.method(object) {
                    Some((_, "timeout")) => break true,
                    Some((inner, _)) => object = inner,
                    None => break false,
                }
            }
        });
        for (by, function) in code.functions(last) {
            let Some(function) = function else {
                // Nothing shows that it is a function at all.
                if code.last_name(last).is_some_and(is_named_as_one) {
                    self.answer(of, name, call, Body::NotShown);
                }
                continue;
            };
            let is_other = |own: By| by.is_some_and(|by| by.call != own.call);
            if name.by.is_some_and(is_other) {
                continue;
            }
            let taken = taken(code, function, usize::from(has_limit), Callers::NotKnown)
                .filter(|_| !is_of_many);
            self.answer(of, name, call, taken.map_or(Body::NotShown, Body::Taken));
        }
    }

    fn answer(&mut self, of: &End, name: &Written, at: At, body: Body) {
        let mut end = self
            .code
            .end(of.side.other(), road_of(of.road), &of.channel, name, at);
        if of.side == Side::Receives {
            end.place = self.code.place(at);
        }
        end.proven = of.proven;
        end.other_end = OtherEnd::NotNeeded;
        end.body = body;
        self.lists.ends.push(end);
    }

    /// The calls that answer in a function. `only` is the parameter that holds the answer, or
    /// `None` when each may. `false` when the answer goes on to code that isn't shown.
    fn answered_in(
        &self,
        function: At,
        only: Option<usize>,
        left: usize,
        calls: &mut Vec<At>,
    ) -> bool {
        let Some((module, left)) = self
            .code
            .program
            .module(function.file)
            .zip(left.checked_sub(1))
        else {
            return false;
        };
        let tree = &module.tree;
        let own = parameters(module, function.node);
        // Another value may be handed on too. Only the last one can be the answer then.
        let mut last_goes_on = false;
        for (index, parameter) in own.iter().enumerate() {
            let name = tree.child(*parameter, "pattern").unwrap_or(*parameter);
            let is_other = only.is_some_and(|only| only != index);
            if is_other || !tree.is(name, "identifier") {
                continue;
            }
            let Some(key) = module.key_of(tree.text(name), name) else {
                continue;
            };
            let is_last = index + 1 == own.len();
            let from = calls.len();
            for place in module.places_of(key) {
                let here = At {
                    file: function.file,
                    node: *place,
                };
                last_goes_on |= !self.answered_at(module, here, left, calls) && is_last;
            }
            // `render(room)` calls what `room` holds.
            if calls.len() > from && only.is_none() && !is_last {
                calls.truncate(from);
            }
        }
        !last_goes_on
    }

    /// One use of the answer. `false` when it goes on to code that isn't shown.
    fn answered_at(&self, module: &Module<'_>, at: At, left: usize, calls: &mut Vec<At>) -> bool {
        let tree = &module.tree;
        let up = tree.parent(at.node);
        let is = |field: &str| tree.child(up, field) == Some(at.node);
        let here = |node: NodeId| At {
            file: at.file,
            node,
        };
        match tree.kind(up) {
            "call_expression" if is("function") => {
                calls.push(here(up));
                true
            }
            "arguments" => {
                let call = here(tree.parent(up));
                let index = self.code.arguments(call).iter().position(|a| *a == at);
                let next = self.code.program.callee(call).zip(index);
                next.is_some_and(|(function, index)| {
                    self.answered_in(function, Some(index), left, calls)
                })
            }
            // `if (done)`, `typeof done === "function" && done(...)`, or where it is declared
            "unary_expression"
            | "if_statement"
            | "parenthesized_expression"
            | "expression_statement"
            | "ternary_expression"
            | "formal_parameters"
            | "required_parameter"
            | "optional_parameter"
            | "assignment_pattern" => true,
            "binary_expression" => {
                is("left") || tree.text(up).contains("instanceof") || tree.text(up).contains("==")
            }
            _ => false,
        }
    }
}

/// `callback`, `onJoined`
fn is_named_as_one(name: &str) -> bool {
    let after = name.strip_prefix("on").and_then(|rest| rest.chars().next());
    if after.is_some_and(char::is_uppercase) {
        return true;
    }
    let name = name.to_lowercase();
    let signs = [
        "callback", "cb", "ack", "done", "fn", "handler", "resolve", "then", "answer",
    ];
    signs.iter().any(|sign| name.contains(sign))
}
