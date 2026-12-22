//! Who gets a router and adds no address to it, and which registrations run for developers only.

use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::server::middleware::known::package_behind;
use crate::client_server::server::packages::package_name;
use crate::client_server::syntax::{plain_key, At, Program, Value};

/// The server of Node itself.
pub(super) fn is_node_http(specifier: &str) -> bool {
    let name = specifier.strip_prefix("node:").unwrap_or(specifier);
    matches!(name, "http" | "https" | "http2")
}

/// Whether `call` gets a router and only serves it, tests it or prints it. A function is known
/// by its package, never by its name alone.
pub(super) fn only_serves(program: &Program<'_>, call: At) -> bool {
    if let Some(outside) = package_behind(program, call) {
        return serves(outside.specifier);
    }
    let Some(module) = program.module(call.file) else {
        return false;
    };
    let tree = &module.tree;
    let Some(function) = tree.child(call.node, "function").map(|f| module.bare(f)) else {
        return false;
    };
    let value = program.value(At {
        file: call.file,
        node: function,
    });
    match value {
        Value::Global(_) => {
            let text = tree.text(function);
            text.starts_with("console.")
                || matches!(text, "Promise.resolve" | "Deno.serve" | "Bun.serve")
        }
        // `new Promise((resolve) => ... resolve(app))`.
        Value::Param(file, p) => {
            p.index == 0
                && p.path.is_empty()
                && program.module(file).is_some_and(|m| {
                    let list = m.tree.parent(p.function);
                    let made = m.tree.parent(list);
                    m.tree.is(made, "new_expression")
                        && m.tree
                            .child(made, "constructor")
                            .is_some_and(|c| m.tree.text(c) == "Promise")
                })
        }
        _ => false,
    }
}

fn serves(specifier: &str) -> bool {
    let specifier = &*package_name(specifier);
    is_node_http(specifier)
        || specifier.starts_with("hono/") && specifier != "hono/proxy"
        || specifier.starts_with("@sentry/")
        || specifier.starts_with("firebase-functions")
        || matches!(
            specifier,
            "@hono/node-server"
                // `new ExpressAdapter(app)`: Nest runs on the server it is given.
                | "@nestjs/platform-express"
                | "spdy"
                | "serverless-http"
                | "aws-serverless-express"
                | "@vendia/serverless-express"
                | "@codegenie/serverless-express"
                | "@fastify/aws-lambda"
                | "aws-lambda-fastify"
                | "@google-cloud/functions-framework"
                | "express-list-endpoints"
                | "light-my-request"
                | "supertest"
                | "chai"
                | "chai-http"
        )
}

/// Whether the statement around `at` runs only where the setting says "development":
/// `if (process.env.NODE_ENV === "development") app.use(proxy)`. What stands under any other
/// condition counts, `!== "production"` too: a server may run without the setting.
pub(super) fn only_in_development(program: &Program<'_>, at: At) -> bool {
    let Some(module) = program.module(at.file) else {
        return false;
    };
    let tree = &module.tree;
    let mut node = at.node;
    loop {
        let up = tree.parent(node);
        if up == node {
            return false;
        }
        let holds = tree.is(up, "if_statement") && tree.child(up, "consequence") == Some(node);
        let condition = tree.child(up, "condition").filter(|_| holds);
        if condition.is_some_and(|node| {
            is_development(
                program,
                At {
                    file: at.file,
                    node,
                },
                MAX_FOLLOW,
            )
        }) {
            return true;
        }
        node = up;
    }
}

fn is_development(program: &Program<'_>, condition: At, left: usize) -> bool {
    let (Some(left), Some(module)) = (left.checked_sub(1), program.module(condition.file)) else {
        return false;
    };
    let node = module.bare(condition.node);
    let here = |node| At {
        file: condition.file,
        node,
    };
    // `const isDev = process.env.NODE_ENV === "development"`, by its name.
    if let Value::Code(made) = program.value(here(node)) {
        if made != here(node) {
            return is_development(program, made, left);
        }
    }
    let tree = &module.tree;
    let sides = (tree.child(node, "left"), tree.child(node, "right"));
    let (Some(one), Some(other)) = sides else {
        return false;
    };
    match tree.child(node, "operator").map_or("", |o| tree.text(o)) {
        "&&" => {
            is_development(program, here(one), left) || is_development(program, here(other), left)
        }
        "===" | "==" => {
            let is_setting = |n| tree.text(module.bare(n)) == "process.env.NODE_ENV";
            let is_word = |n| {
                let n = module.bare(n);
                tree.is(n, "string") && plain_key(tree.text(n)) == "development"
            };
            is_setting(one) && is_word(other) || is_word(one) && is_setting(other)
        }
        _ => false,
    }
}
