//! Functions that get each request of a server of Node beside the framework on it.

use super::served::is_node_http;
use super::{member_of, Routers};
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::server::middleware::known::package_behind;
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::{plain_key, At, Program, Value};

impl Routers<'_, '_> {
    /// `server.on("request", handler)` on the server of Node below a framework: the handler gets
    /// each request as well.
    pub(super) fn read_listener(&mut self, call: At) {
        let program = self.program;
        let Some((object, "on" | "addListener" | "once" | "prependListener")) =
            member_of(program, call)
        else {
            return;
        };
        let Some(module) = program.module(call.file) else {
            return;
        };
        let arguments = module.arguments(call.node);
        let is_request = arguments.first().is_some_and(|e| {
            module.tree.is(*e, "string") && plain_key(module.tree.text(*e)) == "request"
        });
        if !is_request || !self.is_node_server(object) {
            return;
        }
        let handler = arguments.get(1).map(|node| {
            program.value(At {
                file: call.file,
                node: *node,
            })
        });
        match handler {
            Some(Value::Code(f)) if is_function(program.kind(f)) => self.raw.push(f),
            _ => self.listened.push(call),
        }
    }

    /// `http.createServer(...)`, `app.listen(...)` and `fastify.server`.
    pub(super) fn is_node_server(&self, object: At) -> bool {
        let program = self.program;
        let made = match program.value(object) {
            Value::Code(made) if program.kind(made) == "call_expression" => made,
            _ => {
                let Some(module) = program.module(object.file) else {
                    return false;
                };
                let node = module.bare(object.node);
                let of_router = module.tree.child(node, "object").filter(|_| {
                    module
                        .tree
                        .child(node, "property")
                        .is_some_and(|p| module.tree.text(p) == "server")
                });
                return of_router.is_some_and(|node| {
                    self.view(
                        At {
                            file: object.file,
                            node,
                        },
                        MAX_FOLLOW,
                    )
                    .is_some()
                });
            }
        };
        match member_of(program, made) {
            Some((router, "listen")) if self.view(router, MAX_FOLLOW).is_some() => true,
            _ => package_behind(program, made).is_some_and(|o| is_node_http(o.specifier)),
        }
    }
}

/// The function given to `http.createServer`.
pub(super) fn raw_server(program: &Program<'_>, call: At) -> Option<At> {
    let module = program.module(call.file)?;
    let function = module.tree.child(call.node, "function")?;
    let here = |node| At {
        file: call.file,
        node,
    };
    let Value::Outside(outside) = program.value(here(function)) else {
        return None;
    };
    if !is_node_http(outside.specifier)
        || !matches!(
            outside.path.last(),
            Some(&("createServer" | "createSecureServer"))
        )
    {
        return None;
    }
    module
        .arguments(call.node)
        .into_iter()
        .find_map(|node| match program.value(here(node)) {
            Value::Code(f) if is_function(program.kind(f)) => Some(f),
            _ => None,
        })
}
