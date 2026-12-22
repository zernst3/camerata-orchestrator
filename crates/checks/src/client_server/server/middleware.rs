//! What a function that stands in front of the routes does: pass the request on, refuse it or
//! answer it itself. What is not shown is said to be so, never taken as harmless.

use super::packages::package_name;
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::{At, Program, Value};

/// What a middleware does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// It calls `next`, or it is a helper known to add no address.
    PassesOn,
    /// It answers with 401, 403 or 404, or handles errors.
    Refuses,
    /// It answers every request that reaches it.
    Answers(At),
    NotShown,
}

impl Verdict {
    /// Whether the server may answer more addresses because of it.
    pub(crate) fn adds(self) -> bool {
        matches!(self, Verdict::Answers(_) | Verdict::NotShown)
    }
}

/// Packages whose middleware or plugin adds no address of its own.
pub(crate) fn known_package(specifier: &str) -> bool {
    const KNOWN: [&str; 66] = [
        "cors",
        "helmet",
        "compression",
        "morgan",
        "body-parser",
        "cookie-parser",
        "cookie-session",
        "express-session",
        "express-rate-limit",
        "express-slow-down",
        "express-validator",
        "express-async-errors",
        "express-mongo-sanitize",
        "express-fileupload",
        "express-jwt",
        "express-oauth2-jwt-bearer",
        "express-request-id",
        "express-useragent",
        "express-winston",
        "express-paginate",
        "express-pino-logger",
        "express-history-api-fallback",
        "connect-history-api-fallback",
        "express-http-context",
        "express-requests-logger",
        "express-force-ssl",
        "express-sslify",
        "express-status-monitor",
        "connect-flash",
        "connect-timeout",
        "csurf",
        "csrf-csrf",
        "hpp",
        "lusca",
        "method-override",
        "multer",
        "on-headers",
        "passport",
        "permissions-policy",
        "pino-http",
        "referrer-policy",
        "response-time",
        "serve-favicon",
        "xss-clean",
        "zod-express-middleware",
        "nocache",
        "timeout",
        "dd-trace",
        "@sentry/node",
        "@fastify/cors",
        "@fastify/helmet",
        "@fastify/cookie",
        "@fastify/jwt",
        "@fastify/session",
        "@fastify/secure-session",
        "@fastify/rate-limit",
        "@fastify/multipart",
        "@fastify/formbody",
        "@fastify/sensible",
        "@fastify/swagger",
        "@fastify/compress",
        "@fastify/csrf-protection",
        "@fastify/websocket",
        "@fastify/accepts",
        "@fastify/auth",
        "@fastify/under-pressure",
    ];
    let specifier = &*package_name(specifier);
    // Hono's own middleware answers no address of its own, apart from the proxy, and
    // `serveStatic` serves files, as `express.static` does.
    let hono = specifier.starts_with("hono/") && !matches!(specifier, "hono/proxy" | "hono/vercel")
        || specifier == "@hono/node-server/serve-static";
    hono || specifier.starts_with("@cypress/code-coverage")
        || matches!(specifier, "@hono/zod-validator" | "@hono/sentry")
        || KNOWN.contains(&specifier)
}

/// Judge one argument of `use`.
pub(crate) fn judge(program: &Program<'_>, argument: At) -> Verdict {
    judge_in(program, argument, MAX_FOLLOW)
}

fn judge_in(program: &Program<'_>, argument: At, left: usize) -> Verdict {
    let Some(left) = left.checked_sub(1) else {
        return Verdict::NotShown;
    };
    match program.value(argument) {
        Value::Outside(outside) => of_package(outside.specifier, &outside.path),
        // `const files = inWorker ? undefined : serveStatic(...)`.
        Value::Absent => Verdict::PassesOn,
        Value::Code(at) if is_function(program.kind(at)) => function(program, at),
        Value::Code(at) if program.kind(at) == "call_expression" => {
            let Some(module) = program.module(at.file) else {
                return Verdict::NotShown;
            };
            let Some(callee) = module.tree.child(at.node, "function") else {
                return Verdict::NotShown;
            };
            // `passport.initialize()`, `multer({ ... }).single("file")`: the package behind the
            // chain decides.
            let mut root = callee;
            for _ in 0..MAX_FOLLOW {
                let inner = match module.tree.kind(root) {
                    "member_expression" => module.tree.child(root, "object"),
                    "call_expression" => module.tree.child(root, "function"),
                    _ => None,
                };
                match program.value(At {
                    file: at.file,
                    node: root,
                }) {
                    Value::Outside(outside) => return of_package(outside.specifier, &outside.path),
                    Value::Code(made)
                        if made.node != root && program.kind(made) == "call_expression" =>
                    {
                        // `const upload = multer()` and then `upload.single("file")`.
                        return judge_in(program, made, left);
                    }
                    _ => {}
                }
                match inner {
                    Some(inner) => root = module.bare(inner),
                    None => break,
                }
            }
            // `requireRole("admin")` of the repository gives the middleware back.
            let returns = program
                .callee(at)
                .map(|f| program.returns(f))
                .unwrap_or_default();
            either(returns.iter().map(|r| judge_in(program, *r, left)))
        }
        // `isTest ? open : check` and `given ?? standard`.
        Value::Code(at) => {
            let Some(module) = program.module(at.file) else {
                return Verdict::NotShown;
            };
            let parts = match program.kind(at) {
                "ternary_expression" => ["consequence", "alternative"],
                "binary_expression" => ["left", "right"],
                _ => return Verdict::NotShown,
            };
            either(parts.iter().map(|part| {
                module
                    .tree
                    .child(at.node, part)
                    .map_or(Verdict::NotShown, |node| {
                        let at = At {
                            file: at.file,
                            node,
                        };
                        judge_in(program, at, left)
                    })
            }))
        }
        _ => Verdict::NotShown,
    }
}

/// The verdict on something that may be any of several: harmless only when all of them are.
fn either(all: impl Iterator<Item = Verdict>) -> Verdict {
    let all: Vec<Verdict> = all.collect();
    match all.as_slice() {
        [only] => *only,
        [] => Verdict::NotShown,
        _ if all.iter().any(|v| v.adds()) => Verdict::NotShown,
        _ => Verdict::PassesOn,
    }
}

fn of_package(specifier: &str, path: &[&str]) -> Verdict {
    let specifier = &*package_name(specifier);
    let member = path.iter().rfind(|p| **p != "default");
    let helper = matches!(
        (specifier, member),
        (
            "express",
            Some(&("json" | "urlencoded" | "text" | "raw" | "static"))
        )
    );
    if helper || known_package(specifier) {
        Verdict::PassesOn
    } else {
        Verdict::NotShown
    }
}

/// A function of the repository.
fn function(program: &Program<'_>, at: At) -> Verdict {
    let Some(module) = program.module(at.file) else {
        return Verdict::NotShown;
    };
    let tree = &module.tree;
    let parameters: Vec<&str> = match tree.child(at.node, "parameters") {
        Some(list) => tree
            .children(list)
            .map(|p| tree.text(tree.child(p, "pattern").unwrap_or(p)))
            .collect(),
        None => tree
            .child(at.node, "parameter")
            .map(|p| tree.text(p))
            .into_iter()
            .collect(),
    };
    // `(error, req, res, next)` handles errors.
    if parameters.len() == 4 {
        return Verdict::Refuses;
    }
    let next = parameters.last().copied().unwrap_or_default();
    let mut passes_on = false;
    let mut looks_at_address = false;
    for node in tree.subtree(at.node) {
        match tree.kind(node) {
            "call_expression" => {
                let called = tree.child(node, "function").map_or("", |f| tree.text(f));
                // `passport.authenticate("jwt")(req, res, next)` hands it on.
                let hands_on = || {
                    let given = module.arguments(node);
                    given.iter().any(|a| tree.text(*a) == next)
                };
                passes_on |= parameters.len() > 1 && (called == next || hands_on());
            }
            "member_expression" => {
                let member = tree.child(node, "property").map_or("", |p| tree.text(p));
                if matches!(member, "path" | "url" | "originalUrl" | "pathname") {
                    // Written into a log it decides nothing; compared or matched it does.
                    let up = tree.parent(node);
                    let outer = tree.parent(up);
                    let compares = tree.is(up, "binary_expression")
                        && tree
                            .child(up, "operator")
                            .is_some_and(|o| matches!(tree.text(o), "===" | "==" | "!==" | "!="));
                    let matches = tree.is(up, "member_expression")
                        && tree.is(outer, "call_expression")
                        && tree.child(up, "property").is_some_and(|p| {
                            matches!(
                                tree.text(p),
                                "startsWith" | "endsWith" | "includes" | "match"
                            )
                        });
                    looks_at_address |= compares || matches;
                }
            }
            _ => {}
        }
    }
    let refuses = answers_only_refusals(tree.text(at.node));
    if passes_on {
        // One that picks an address and answers it is a route in disguise.
        return if looks_at_address && !refuses {
            Verdict::NotShown
        } else {
            Verdict::PassesOn
        };
    }
    if refuses {
        Verdict::Refuses
    } else {
        Verdict::Answers(at)
    }
}

/// Whether every status a function names refuses the request, and it names one.
fn answers_only_refusals(text: &str) -> bool {
    let statuses: Vec<u16> = text
        .split(|c: char| !c.is_ascii_digit())
        .filter(|n| n.len() == 3)
        .filter_map(|n| n.parse().ok())
        .filter(|n| (100..600).contains(n))
        .collect();
    let answers = text.contains(".json(") || text.contains(".send(") || text.contains(".end(");
    let gives_file = text.contains(".sendFile(") || text.contains(".render(");
    if statuses.is_empty() {
        return !answers && !gives_file && !text.contains("Response(");
    }
    !gives_file
        && statuses
            .iter()
            .all(|s| matches!(s, 401 | 403 | 404 | 405 | 429))
}
