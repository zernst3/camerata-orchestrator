//! The packages known to add no address of their own, and what they change on the way.

use super::Changes;
use crate::client_server::app::slot::{slot, Slot};
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::server::packages::package_name;
use crate::client_server::syntax::{At, Outside, Program, Value};

/// Whether what a package gives is middleware or a plugin that adds no address of its own.
pub(crate) fn known_package(outside: &Outside<'_>) -> bool {
    let specifier = outside.specifier;
    // `addRoute`, `missingKeyHandler` and `getResourcesHandler` answer.
    if specifier == "i18next-http-middleware" {
        return matches!(outside.path.last(), Some(&("handle" | "LanguageDetector")));
    }
    is_known(specifier)
}

/// Helpers that give back the function they were given: what that one does decides.
pub(super) fn wraps_a_function(specifier: &str) -> bool {
    let specifier = &*package_name(specifier);
    matches!(
        specifier,
        "hono/factory" | "express-async-handler" | "express-async-wrap" | "express-asyncify"
    )
}

fn is_known(specifier: &str) -> bool {
    let specifier = &*package_name(specifier);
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
        "express-ejs-layouts",
        "ee-first",
        "on-finished",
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
    let hono = specifier.starts_with("hono/")
        && !matches!(specifier, "hono/proxy" | "hono/vercel" | "hono/factory")
        || specifier == "@hono/node-server/serve-static";
    hono || specifier.starts_with("@cypress/code-coverage")
        || matches!(specifier, "@hono/zod-validator" | "@hono/sentry")
        || KNOWN.contains(&specifier)
}

/// What the middleware of a known package changes for the addresses behind it.
pub(super) fn changes_of(
    program: &Program<'_>,
    call: Option<At>,
    specifier: &str,
    member: Option<&str>,
) -> Changes {
    let specifier = &*package_name(specifier);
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
        needs: match specifier {
            "express" | "body-parser" => has_reviver,
            // It puts a page and a limit into the query.
            "express-paginate" => true,
            // What the function gives back takes the place of what was sent.
            "hono/validator" => true,
            "zod-express-middleware" => member.is_none_or(|m| m.starts_with("process")),
            _ => false,
        },
        gives: false,
    }
}

/// Functions of packages that only look at the request they are given. Where a package has
/// others that answer, the ones that look are named.
pub(super) fn only_reads_requests(outside: &Outside<'_>) -> bool {
    const WHOLE: [&str; 17] = [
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
        "firebase-admin",
        "raw-body",
        "content-type",
        "type-is",
    ];
    const SOME: [(&str, &[&str]); 6] = [
        (
            "next-auth",
            &[
                "getServerSession",
                "unstable_getServerSession",
                "getToken",
                "getSession",
                "auth",
            ],
        ),
        ("@auth/", &["getSession", "getToken"]),
        (
            "@clerk/",
            &[
                "getAuth",
                "auth",
                "currentUser",
                "authenticateRequest",
                "clerkClient",
                "clerkMiddleware",
            ],
        ),
        (
            "@auth0/",
            &[
                "getSession",
                "getAccessToken",
                "updateSession",
                "withApiAuthRequired",
            ],
        ),
        (
            "@supabase/",
            &[
                "createServerClient",
                "createClient",
                "createPagesServerClient",
                "createServerSupabaseClient",
                "createMiddlewareClient",
                "createMiddlewareSupabaseClient",
                "createRouteHandlerClient",
                "createBrowserClient",
                "parseCookieHeader",
            ],
        ),
        (
            "@sentry/",
            &[
                "captureException",
                "captureMessage",
                "setUser",
                "setContext",
                "setTag",
                "withScope",
            ],
        ),
    ];
    let specifier = &*package_name(outside.specifier);
    let is_in = |name: &str| {
        name.ends_with('/') && specifier.starts_with(name)
            || specifier
                .strip_prefix(name)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    WHOLE.iter().any(|name| is_in(name))
        || SOME
            .iter()
            .any(|(name, members)| is_in(name) && outside.path.iter().any(|m| members.contains(m)))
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
