//! The packages known to add no address of their own, and what they change on the way.

use super::Changes;
use crate::client_server::app::slot::{slot, Slot};
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::syntax::{At, Outside, Program, Value};

/// Packages whose middleware or plugin adds no address of its own.
pub(crate) fn known_package(specifier: &str) -> bool {
    const KNOWN: [&str; 70] = [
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
        "express-async-handler",
        "express-ejs-layouts",
        "ee-first",
        "on-finished",
        "i18next-http-middleware",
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
    // Hono's own middleware answers no address of its own, apart from the proxy, and
    // `serveStatic` serves files, as `express.static` does.
    let hono = specifier.starts_with("hono/") && !matches!(specifier, "hono/proxy" | "hono/vercel")
        || specifier == "@hono/node-server/serve-static";
    hono || specifier.starts_with("@cypress/code-coverage")
        || matches!(specifier, "@hono/zod-validator" | "@hono/sentry")
        || KNOWN.contains(&specifier)
}

/// What the middleware of a known package changes for the addresses behind it.
pub(super) fn changes_of(program: &Program<'_>, call: Option<At>, specifier: &str) -> Changes {
    // `express.json({ reviver })` gives every value a function of its own.
    let has_reviver = call.is_some_and(|call| {
        let options = program
            .module(call.file)
            .and_then(|m| m.arguments(call.node).first().copied());
        options.is_some_and(|node| {
            let at = At {
                file: call.file,
                node,
            };
            !matches!(slot(program, at, "reviver"), Slot::Absent)
        })
    });
    Changes {
        // `X-HTTP-Method-Override`: a POST may arrive as a PUT.
        methods: matches!(specifier, "method-override" | "hono/method-override"),
        needs: matches!(specifier, "express" | "body-parser") && has_reviver,
        gives: false,
    }
}

/// Packages whose functions only look at the request they are given.
pub(super) fn only_reads_requests(specifier: &str) -> bool {
    const READERS: [&str; 20] = [
        "jsonwebtoken",
        "jose",
        "cookie",
        "accepts",
        "negotiator",
        "request-ip",
        "proxy-addr",
        "forwarded",
        "ua-parser-js",
        "geoip-lite",
        "uuid",
        "nanoid",
        "iron-session",
        "next-auth",
        "pino",
        "winston",
        "firebase-admin",
        "raw-body",
        "content-type",
        "type-is",
    ];
    let whole = |name: &str| {
        specifier
            .strip_prefix(name)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    READERS.iter().any(|name| whole(name))
        || ["@clerk/", "@auth0/", "@auth/", "@supabase/", "@sentry/"]
            .iter()
            .any(|scope| specifier.starts_with(scope))
}

/// Plugins for the settings of Next.js that leave `basePath`, `rewrites` and `redirects` as they
/// are, apart from an address of their own. Read in their published files on 2026-12-22.
pub(crate) fn is_quiet_plugin(specifier: &str) -> bool {
    matches!(
        specifier,
        "@next/bundle-analyzer"
            | "@next/mdx"
            | "@sentry/nextjs"
            | "@serwist/next"
            | "@ducanh2912/next-pwa"
            | "@vanilla-extract/next-plugin"
            | "botid/next/config"
            | "fumadocs-mdx/next"
            | "next-contentlayer"
            | "next-contentlayer2"
            | "next-intl/plugin"
            | "next-pwa"
            | "next-remove-imports"
            | "next-transpile-modules"
            | "nextra"
    )
}

/// The package behind a call: `passport.authenticate("jwt")(req, res)` is `passport`, and
/// `upload.single("file")` is `multer` after `const upload = multer()`.
pub(crate) fn package_behind<'s>(program: &Program<'s>, call: At) -> Option<Outside<'s>> {
    let mut at = call;
    for _ in 0..MAX_FOLLOW * 2 {
        let module = program.module(at.file)?;
        let inner = match module.tree.kind(at.node) {
            "call_expression" => module.tree.child(at.node, "function"),
            "new_expression" => module.tree.child(at.node, "constructor"),
            "member_expression" => module.tree.child(at.node, "object"),
            _ => None,
        }?;
        let inner = At {
            file: at.file,
            node: module.bare(inner),
        };
        at = match program.value(inner) {
            Value::Outside(outside) => return Some(outside),
            Value::Code(made) if made != at => made,
            // `this.app`, set once in the constructor.
            Value::Unknown => match program.field_value(inner) {
                Some(set) => match program.value(set) {
                    Value::Code(made) => made,
                    _ => inner,
                },
                None => inner,
            },
            _ => inner,
        };
    }
    None
}
