//! The code that runs before the handler of an address: what `use` and `addHook` put there.

use super::effects::Effect;
use super::{Kind, Registration, Routers, Shown, What};
use crate::client_server::limits::MAX_MOUNTS;
use crate::client_server::server::pattern::{Part, Pattern};
use crate::client_server::syntax::{At, Program, Value};

/// Functions that stand in front of one address.
pub(super) const MAX_IN_FRONT: usize = 100;
/// Calls that are looked at for one server to find them.
pub(super) const MAX_LOOKED_AT: usize = 200_000;

impl<'s> Routers<'_, 's> {
    /// What `app.use("/admin", auth)` or `addHook("onRequest", auth)` puts in front of the
    /// addresses that are registered after it, with the start of these.
    pub(super) fn in_front(&self, call: &Registration<'s>, kind: Kind) -> Vec<(Pattern, At)> {
        let Some(module) = self.program.module(call.call.file) else {
            return Vec::new();
        };
        let here = |node| At {
            file: call.call.file,
            node,
        };
        let arguments: Vec<At> = module
            .arguments(call.call.node)
            .into_iter()
            .map(here)
            .collect();
        let (paths, rest) = match call.what {
            What::Member("use") => self.placed(&arguments, kind),
            // A name that is not shown makes the server open: `hooked` says it.
            What::Member("addHook")
                if arguments.first().is_none_or(|n| !self.is_of_a_request(*n)) =>
            {
                return Vec::new();
            }
            What::Member("addHook") => (
                vec![Shown::Whole(Pattern::default())],
                arguments.get(1..).unwrap_or_default(),
            ),
            _ => return Vec::new(),
        };
        let runs: Vec<At> = rest
            .iter()
            .copied()
            .filter(|a| self.view_of_router(*a).is_none())
            .collect();
        let mut out = Vec::new();
        for path in paths {
            let (Shown::Whole(mut below) | Shown::Start(mut below)) = path;
            while matches!(below.0.last(), Some(Part::ManyOrNone | Part::Many)) {
                below.0.pop();
            }
            out.extend(runs.iter().map(|at| (below.clone(), *at)));
        }
        out
    }

    /// The same with what a function puts on a router that is handed to it: `setup(app)`, and
    /// `app.register(fp(plugin))` of Fastify. `left` counts the calls that are looked at.
    pub(super) fn all_in_front(
        &self,
        call: &Registration<'s>,
        kind: Kind,
        left: &mut usize,
    ) -> Vec<(Pattern, At)> {
        let mut out = Vec::new();
        let mut open = vec![(call, Pattern::default(), 0)];
        while let Some((call, prefix, depth)) = open.pop() {
            let Some(rest) = left.checked_sub(1) else {
                break;
            };
            *left = rest;
            let prefix = prefix.join(&call.view.prefix);
            let own = self.in_front(call, kind).into_iter();
            out.extend(own.map(|(below, at)| (prefix.join(&below), at)));
            if depth >= MAX_MOUNTS || !self.is_handed(call) {
                continue;
            }
            for effect in self.effects(call, kind) {
                if let Effect::Mount { below, child } = effect {
                    let below = prefix.join(&below);
                    let calls = self.calls.get(&child).into_iter().flatten();
                    open.extend(calls.rev().map(|c| (c, below.clone(), depth + 1)));
                }
            }
        }
        out
    }

    /// Whether the call gives the router itself to a function, and no part of it.
    fn is_handed(&self, call: &Registration<'s>) -> bool {
        match call.what {
            What::Hands(_) => true,
            What::Member("register") => {
                let module = self.program.module(call.call.file);
                let plugin = module.and_then(|m| m.arguments(call.call.node).into_iter().next());
                plugin.is_some_and(|node| {
                    let file = call.call.file;
                    let plugin = self.program.loaded(At { file, node });
                    matches!(plugin, Value::Code(at) if self.program.kind(at) == "call_expression")
                })
            }
            _ => false,
        }
    }

    /// Whether `front` is registered before `call`. The last call of a chain stands around the ones
    /// before it, so the end tells. In two files the code does not show it: then it may be.
    /// A hook of Fastify runs for the addresses before it as well: a route takes the hooks of its
    /// scope when everything is registered (`onPreReady` in `lib/route.js` and `fastify.js`, read
    /// 2026-12-22 on https://github.com/fastify/fastify; its documentation does not say it).
    pub(super) fn precedes(
        &self,
        front: &Registration<'s>,
        call: &Registration<'s>,
        kind: Kind,
    ) -> bool {
        if front.call == call.call {
            return false;
        }
        if kind == Kind::Fastify {
            return true;
        }
        let end = |at: At| {
            let module = self.program.module(at.file);
            module.map_or(0, |m| m.tree.span(at.node).1)
        };
        front.call.file != call.call.file || end(front.call) < end(call.call)
    }
}

/// Whether the call that registers an address is the one that `at` is an argument of: a handler of
/// `app.use` that answers does not stand in front of itself.
pub(super) fn holds(program: &Program<'_>, call: Option<At>, at: At) -> bool {
    call.filter(|call| call.file == at.file)
        .is_some_and(|call| {
            // The calls before it in a chain stand inside the call as well, and not in its arguments.
            program.module(call.file).is_some_and(|m| {
                let arguments = m.tree.child(call.node, "arguments");
                arguments.is_some_and(|a| m.tree.holds(a, at.node))
            })
        })
}
