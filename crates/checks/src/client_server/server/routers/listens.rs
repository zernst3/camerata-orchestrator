//! Whether a server that is read listens where a port is written. A package may start others: a
//! server for a live connection, one for tests. Their ports lead to none of its addresses.

use super::served::{is_node_http, serves};
use super::{member_of, Key, Routers, What};
use crate::client_server::app::slot::{setting, Slot};
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::server::middleware::known::package_behind;
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::{At, Program, Value};

impl Routers<'_, '_> {
    /// Whether `object.listen(...)` starts a server that is read: the app itself, or a server of
    /// Node that hands its requests to it.
    pub(crate) fn listens(&self, object: At) -> bool {
        if self.is_app(object) {
            return true;
        }
        let program = self.program;
        let made = match program.value(object) {
            Value::Code(made) => Some(made),
            Value::Unknown => program.field_value(object).map(|at| code(program, at)),
            _ => None,
        };
        let made = made.filter(|made| {
            matches!(program.kind(*made), "call_expression" | "new_expression")
                && package_behind(program, *made)
                    .is_some_and(|o| is_node_http(o.specifier) || o.specifier == "spdy")
        });
        made.is_some_and(|made| self.is_given_to(made))
    }

    /// Whether `serve({ port, fetch: app.fetch })` or `Deno.serve({ port }, app.fetch)` hands its
    /// requests to a server that is read.
    pub(crate) fn serves(&self, call: At, options: At) -> bool {
        let fetch = match setting(self.program, options, "fetch") {
            Slot::Code(at) => self.answers(at, MAX_FOLLOW),
            _ => false,
        };
        fetch || self.is_given_to(call)
    }

    fn is_given_to(&self, call: At) -> bool {
        let Some(module) = self.program.module(call.file) else {
            return false;
        };
        let mut arguments = module.arguments(call.node).into_iter();
        arguments.any(|node| self.answers(At { node, ..call }, MAX_FOLLOW))
    }

    /// Whether requests given to what stands at `at` reach a server that is read: the app,
    /// `app.fetch`, `(req, res) => app(req, res)` or `getRequestListener(app.fetch)`.
    fn answers(&self, at: At, left: usize) -> bool {
        let program = self.program;
        let (Some(left), Some(module)) = (left.checked_sub(1), program.module(at.file)) else {
            return false;
        };
        let tree = &module.tree;
        let node = module.bare(at.node);
        let here = |node| At { node, ..at };
        if let Some(object) = tree.child(node, "object") {
            let member = tree.child(node, "property").map(|p| tree.text(p));
            if matches!(member, Some("fetch" | "handle" | "routing")) && self.is_app(here(object)) {
                return true;
            }
        }
        if self.is_app(here(node)) {
            return true;
        }
        let Value::Code(made) = program.value(here(node)) else {
            return false;
        };
        let Some(module) = program.module(made.file) else {
            return false;
        };
        let tree = &module.tree;
        if is_function(tree.kind(made.node)) {
            let mut inside = tree.subtree(made.node);
            return inside.any(|node| {
                let called = tree
                    .child(node, "function")
                    .filter(|_| tree.is(node, "call_expression"));
                called.is_some_and(|node| self.answers(At { node, ..made }, left))
            });
        }
        if !tree.is(made.node, "call_expression") {
            return false;
        }
        // `next({ dev }).getRequestHandler()`.
        if let Some((object, "getRequestHandler" | "getUpgradeHandler")) = member_of(program, made)
        {
            return self.is_app(object);
        }
        let hands_on = package_behind(program, made).is_some_and(|o| serves(o.specifier));
        let mut arguments = module.arguments(made.node).into_iter();
        hands_on && arguments.any(|node| self.answers(At { node, ..made }, left))
    }

    /// Whether this is an app that is read, also behind the parameter of a function that gets it.
    fn is_app(&self, at: At) -> bool {
        let program = self.program;
        if let Some(view) = self.view(at, MAX_FOLLOW) {
            return self.leads_to_app(&view.key, MAX_FOLLOW);
        }
        // An app of Next.js behind a server of its own.
        let made = match program.value(at) {
            Value::Code(made) if program.kind(made) == "call_expression" => made,
            _ => return false,
        };
        let function = program
            .module(made.file)
            .and_then(|m| m.tree.child(made.node, "function"));
        function.is_some_and(|node| {
            matches!(program.value(At { node, ..made }), Value::Outside(o) if o.specifier == "next")
        })
    }

    fn leads_to_app(&self, key: &Key<'_>, left: usize) -> bool {
        if self.made.contains_key(key) {
            return true;
        }
        let Some(left) = left.checked_sub(1) else {
            return false;
        };
        self.calls.iter().any(|(from, calls)| {
            let is_handed = |what: &What<'_>| matches!(what, What::Hands(to) if to == key);
            calls.iter().any(|c| is_handed(&c.what)) && self.leads_to_app(from, left)
        })
    }
}

fn code(program: &Program<'_>, at: At) -> At {
    match program.value(at) {
        Value::Code(made) => made,
        _ => at,
    }
}
