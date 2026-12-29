//! Whether a server that is read listens where a port is written. A package may start others: a
//! server for a live connection, one for tests. Their ports lead to none of its addresses.

use std::collections::{HashMap, HashSet};

use super::served::{is_node_http, serves};
use super::{member_of, Key, Routers, What};
use crate::client_server::app::slot::{setting, Slot};
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::server::middleware::known::package_behind;
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::{At, Program, Value};

/// The functions and calls that one search has looked at, each with the steps it had left there. One
/// is looked at again only with more left, so the work is bounded on any code.
type Seen = HashMap<At, usize>;

impl Routers<'_, '_> {
    /// Whether `object.listen(...)` starts a server that is read: the app itself, or a server of
    /// Node that hands its requests to it.
    pub(crate) fn listens(&self, object: At) -> bool {
        self.listens_within(object, MAX_FOLLOW)
    }

    fn listens_within(&self, object: At, left: usize) -> bool {
        let Some(left) = left.checked_sub(1) else {
            return false;
        };
        if self.is_app(object) {
            return true;
        }
        let program = self.program;
        let made = match program.value(object) {
            Value::Code(made) => made,
            Value::Unknown => {
                let held = program.field_value(object);
                let held = held.or_else(|| field_of_instance(program, object));
                return held.is_some_and(|at| self.listens_within(at, left));
            }
            _ => return false,
        };
        if !matches!(program.kind(made), "call_expression" | "new_expression") {
            return false;
        }
        if let Some(outside) = package_behind(program, made) {
            let of_node = is_node_http(outside.specifier) || outside.specifier == "spdy";
            return of_node && self.is_given_to(made);
        }
        // `make().listen(4000)`: the one thing that the function gives back.
        let returns = program.callee(made).map(|f| program.returns(f));
        matches!(returns.as_deref(), Some([only]) if self.listens_within(*only, left))
    }

    /// Whether `serve({ port, fetch: app.fetch })` or `Deno.serve({ port }, app.fetch)` hands its
    /// requests to a server that is read.
    pub(crate) fn serves(&self, call: At, options: At) -> bool {
        let fetch = match setting(self.program, options, "fetch") {
            Slot::Code(at) => self.answers(at, MAX_FOLLOW, &mut Seen::new()),
            _ => false,
        };
        fetch || self.is_given_to(call)
    }

    fn is_given_to(&self, call: At) -> bool {
        let Some(module) = self.program.module(call.file) else {
            return false;
        };
        let mut seen = Seen::new();
        let mut arguments = module.arguments(call.node).into_iter();
        arguments.any(|node| self.answers(At { node, ..call }, MAX_FOLLOW, &mut seen))
    }

    /// Whether requests given to what stands at `at` reach a server that is read: the app,
    /// `app.fetch`, `(req, res) => app(req, res)` or `getRequestListener(app.fetch)`.
    fn answers(&self, at: At, left: usize, seen: &mut Seen) -> bool {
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
        if seen.get(&made).is_some_and(|before| *before >= left) {
            return false;
        }
        seen.insert(made, left);
        let tree = &module.tree;
        if is_function(tree.kind(made.node)) {
            let mut inside = tree.subtree(made.node);
            return inside.any(|node| {
                program.work.add(1);
                let called = tree
                    .child(node, "function")
                    .filter(|_| tree.is(node, "call_expression"));
                called.is_some_and(|node| self.answers(At { node, ..made }, left, seen))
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
        hands_on && arguments.any(|node| self.answers(At { node, ..made }, left, seen))
    }

    /// Whether this is an app that is read, also behind the parameter of a function that gets it.
    fn is_app(&self, at: At) -> bool {
        let program = self.program;
        let view = self.view(at, MAX_FOLLOW);
        let view = view.or_else(|| self.view(field_of_instance(program, at)?, MAX_FOLLOW));
        if let Some(view) = view {
            return self.leads_to_app(&view.key);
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

    /// Whether an app is what goes through `key`: the app itself, or a parameter that gets it over
    /// up to [`MAX_FOLLOW`] functions. Each is looked at once.
    fn leads_to_app(&self, key: &Key<'_>) -> bool {
        let mut seen = HashSet::from([key]);
        let mut now = vec![key];
        for _ in 0..=MAX_FOLLOW {
            if now.iter().any(|key| self.made.contains_key(*key)) {
                return true;
            }
            let is_handed = |what: &What<'_>| matches!(what, What::Hands(to) if now.contains(&to));
            let before: Vec<&Key<'_>> = self
                .calls
                .iter()
                .inspect(|(_, calls)| {
                    self.program.work.add(calls.len() as u64);
                })
                .filter(|(_, calls)| calls.iter().any(|call| is_handed(&call.what)))
                .map(|(from, _)| from)
                .filter(|from| seen.insert(from))
                .collect();
            if before.is_empty() {
                return false;
            }
            now = before;
        }
        false
    }
}

/// What `one.app` got in the class of `const one = new App()`, when the class assigns it once.
fn field_of_instance(program: &Program<'_>, at: At) -> Option<At> {
    let module = program.module(at.file)?;
    let node = module.bare(at.node);
    let child = |field| module.tree.child(node, field);
    let name = module.tree.text(child("property")?);
    let object = child("object").map(|node| At { node, ..at })?;
    let Value::Instance(class) = program.value(object) else {
        return None;
    };
    let node = program.module(class.file)?.field_written(name)?;
    let written = At { node, ..class };
    (program.class_of(written) == Some(class)).then_some(written)
}
