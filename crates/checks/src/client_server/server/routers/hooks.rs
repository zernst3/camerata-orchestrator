//! What runs around the handlers of a router: hooks, callbacks of a parameter and the functions
//! between an address and its handler.

use super::effects::{style, Effect};
use super::{Kind, Routers};
use crate::client_server::app::slot::Slot;
use crate::client_server::server::middleware::front::front;
use crate::client_server::server::middleware::{judge, Changes, Verdict};
use crate::client_server::server::pattern::Pattern;
use crate::client_server::server::reply::Style;
use crate::client_server::server::OpenReason;
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::{At, Value};
use crate::client_server::text::{plain, Reader};

/// The events of a request and its answer. The others run when the server starts or stops, or when
/// an address or a plugin is registered. Read 2026-12-22 on
/// https://github.com/fastify/fastify/blob/main/docs/Reference/Hooks.md
const OF_A_REQUEST: [&str; 10] = [
    "onRequest",
    "preParsing",
    "preValidation",
    "preHandler",
    "preSerialization",
    "onSend",
    "onResponse",
    "onError",
    "onTimeout",
    "onRequestAbort",
];

impl<'s> Routers<'_, 's> {
    /// Whether `addHook(name, ...)` runs its function for a request.
    pub(super) fn is_of_a_request(&self, name: At) -> bool {
        let names = Reader::new(self.program).read(name);
        let shown = names.first().and_then(|t| plain(t));
        names.len() == 1 && shown.is_some_and(|n| OF_A_REQUEST.contains(&n.as_str()))
    }

    /// `fastify.addHook("preHandler", check)`.
    pub(super) fn hooked(&self, arguments: &[At]) -> Vec<Effect<'s>> {
        let lost = || Effect::lost(Pattern::default(), OpenReason::NotRead, None);
        let [name, hook, ..] = arguments else {
            return lost();
        };
        let names = Reader::new(self.program).read(*name);
        let Some(name) = names
            .first()
            .and_then(|t| plain(t))
            .filter(|_| names.len() == 1)
        else {
            return lost();
        };
        match name.as_str() {
            "onRequest" | "preParsing" | "preValidation" | "preHandler" => {
                let mut effects = match self.judge_hook(*hook) {
                    Verdict::PassesOn(changes) => Effect::changed(changes),
                    Verdict::NotShown(why) => Effect::lost(Pattern::default(), why, None),
                    Verdict::Answers(_) => lost(),
                };
                if name == "preParsing" {
                    effects.extend(Effect::changed(Changes {
                        needs: true,
                        ..Changes::default()
                    }));
                }
                effects
            }
            "preSerialization" | "onSend" => Effect::changed(Changes {
                gives: true,
                ..Changes::default()
            }),
            "onResponse" | "onError" | "onTimeout" | "onRequestAbort" | "onReady" | "onListen"
            | "onClose" | "preClose" => Vec::new(),
            _ => lost(),
        }
    }

    /// `fastify.addHook("onRequest", fastify.authorize)` runs what `decorate` put there.
    pub(super) fn judge_hook(&self, hook: At) -> Verdict {
        let program = self.program;
        let name = program.module(hook.file).and_then(|m| {
            let property = m.tree.child(m.bare(hook.node), "property")?;
            Some(m.tree.text(property))
        });
        let put = name.and_then(|n| self.decorations.get(n));
        match (name, put.map(Vec::as_slice)) {
            // Of `@fastify/csrf-protection`: it refuses a request without the token.
            (Some("csrfProtection"), None) => Verdict::PassesOn(Changes::default()),
            (_, Some([only])) => judge(program, *only, Style::Fastify),
            _ => judge(program, hook, Style::Fastify),
        }
    }

    /// What the functions between the address and the handler change about the fields.
    pub(super) fn on_the_way(&self, between: &[At], kind: Kind) -> Changes {
        let mut changes = Changes::default();
        for argument in between {
            let hooks = match (kind, self.program.value(*argument)) {
                (Kind::Fastify, Value::Code(o)) if self.program.kind(o) == "object" => {
                    self.hooks_in(*argument, &mut changes)
                }
                _ => vec![*argument],
            };
            for hook in hooks {
                changes = changes.and(self.changes_of(hook, kind));
            }
        }
        changes
    }

    /// The hooks in the options of one route.
    pub(super) fn hooks_in(&self, options: At, changes: &mut Changes) -> Vec<At> {
        let mut hooks = Vec::new();
        for key in ["onRequest", "preValidation", "preHandler"] {
            match self.slot(options, key) {
                Slot::Absent => {}
                Slot::Code(at) => hooks.push(at),
                _ => *changes = Changes::ALL,
            }
        }
        let is_given = |key| !matches!(self.slot(options, key), Slot::Absent);
        changes.needs |= is_given("preParsing") || is_given("validatorCompiler");
        changes.gives |=
            is_given("preSerialization") || is_given("onSend") || is_given("serializerCompiler");
        hooks
    }

    pub(super) fn changes_of(&self, one: At, kind: Kind) -> Changes {
        let program = self.program;
        if let Value::Code(list) = program.value(one) {
            if program.kind(list) == "array" {
                let Some(module) = program.module(list.file) else {
                    return Changes::ALL;
                };
                return module
                    .tree
                    .children(list.node)
                    .map(|node| At {
                        file: list.file,
                        node,
                    })
                    .map(|at| match judge(program, at, style(kind)) {
                        Verdict::PassesOn(changes) => changes,
                        _ => Changes::ALL,
                    })
                    .fold(Changes::default(), Changes::and);
            }
        }
        let verdict = if kind == Kind::Fastify {
            self.judge_hook(one)
        } else {
            judge(program, one, style(kind))
        };
        match verdict {
            Verdict::PassesOn(changes) => changes,
            _ => Changes::ALL,
        }
    }

    pub(super) fn of_parameter(&self, callback: Option<&At>, kind: Kind) -> Vec<Effect<'s>> {
        let changes = callback.and_then(|at| match self.program.value(*at) {
            Value::Code(f) if is_function(self.program.kind(f)) => {
                let front = front(self.program, f, style(kind), &|_| false);
                (front.hidden.is_none() && !front.answers).then_some(front.changes)
            }
            _ => None,
        });
        match changes {
            Some(changes) => Effect::changed(changes),
            None => Effect::lost(Pattern::default(), OpenReason::NotRead, None),
        }
    }
}
