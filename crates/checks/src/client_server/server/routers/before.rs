//! The code that runs before the handler of an address: what `use` and `addHook` put there.

use super::{Kind, Registration, Routers, Shown, What};
use crate::client_server::server::pattern::{Part, Pattern};
use crate::client_server::syntax::{At, Program};

/// Functions that stand in front of one address.
pub(super) const MAX_IN_FRONT: usize = 100;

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

    /// Whether `front` is registered before `call`. The last call of a chain stands around the ones
    /// before it, so the end tells. In two files the code does not show it: then it may be.
    pub(super) fn precedes(&self, front: &Registration<'s>, call: &Registration<'s>) -> bool {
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
