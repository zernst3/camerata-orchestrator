//! The server half of "known only when every step is known": a router, a request and an answer
//! that take a step the map does not recognize are not determined. Each has a twin that looks
//! the same and changes nothing.

use super::fields::shown;
use super::{one, route};

const HEAD: &str = "import express from 'express'; const app = express();";

/// A server with one route behind `source`, its methods, needed fields and answer fields.
fn express(source: &str) -> String {
    let found = one(&format!("{HEAD} {source} app.post('/known', known);"));
    found.join(", ")
}

/// Every row leaves the known route alone and opens nothing.
fn quiet(rows: &[&str]) {
    let wrong: Vec<_> = rows
        .iter()
        .map(|row| (row, express(row)))
        .filter(|(_, found)| found != "POST /known")
        .collect();
    assert!(wrong.is_empty(), "not known: {wrong:#?}");
}

/// Every row opens the server at its root.
fn open(rows: &[&str]) {
    let wrong: Vec<_> = rows
        .iter()
        .map(|row| (row, express(row)))
        .filter(|(_, found)| !found.contains("open /"))
        .collect();
    assert!(wrong.is_empty(), "read as if nothing was there: {wrong:#?}");
}

fn fields(files: &[(&str, &str)]) -> String {
    let found = route(files);
    format!("{} / {}", shown(&found.needs), shown(&found.gives))
}

/// The needed fields and the answer's of a route that needs `a` and gives `b`, behind `source`.
fn behind(source: &str) -> String {
    fields(&[(
        "server.ts",
        &format!(
            "{HEAD} app.use(express.json()); {source}
             app.post('/x', (req, res) => {{ if (!req.body.a) return res.status(400).end(); res.json({{ b: 1 }}); }});"
        ),
    )])
}

#[test]
fn what_a_middleware_puts_on_the_request_is_known_or_changes_the_fields() {
    assert_eq!(behind(""), "a / b");
    for harmless in [
        "app.use((req, res, next) => { req.user = 1; next(); });",
        "app.use((req, res, next) => { req.log.info(req.url); next(); });",
        "app.use((req, res, next) => { const id = req.get('x-id'); next(); });",
        "app.use((req, res, next) => { res.locals.a = req.query.a; next(); });",
        "app.use((req, res, next) => { res.success = (d) => res.json(d); next(); });",
    ] {
        assert_eq!(behind(harmless), "a / b", "{harmless}");
    }
    for change in [
        "app.use((req, res, next) => { req.query = clean(req.query); next(); });",
        "app.use((req, res, next) => { req.params.a = 1; next(); });",
        "app.use((req, res, next) => { delete req.query.a; next(); });",
        "app.use((req, res, next) => { clean(req.query); next(); });",
        "app.use((req, res, next) => { req.headers['content-type'] = 'text/plain'; next(); });",
        "app.set('query parser', (text) => parse(text));",
    ] {
        let found = behind(change);
        assert!(found.starts_with(" and more"), "{change}: {found}");
    }
    for change in [
        "app.use((req, res, next) => { res.sendStatus = (n) => res.json({ n }); next(); });",
        "app.use((req, res, next) => { res.format = wrap(res.format); next(); });",
    ] {
        let found = behind(change);
        assert!(found.ends_with("and more"), "{change}: {found}");
    }
}

#[test]
fn a_member_of_the_request_that_is_not_known_may_answer() {
    quiet(&[
        "app.use((req, res, next) => { req.on('close', stop); next(); });",
        "app.use((req, res, next) => { req.session.save(); next(); });",
        "app.use((req, res, next) => { if (req.isAuthenticated()) count(); next(); });",
        "app.use((req, res, next) => { req.setTimeout(500); next(); });",
    ]);
    open(&[
        "app.use((req, res, next) => { req.forward('/v2'); next(); });",
        "app.use((req, res) => { req.pipe(other); });",
        "app.use((req, res, next) => { req.res.json({ ok: 1 }); });",
        "app.use((req, res, next) => { req.socket.end('pong'); });",
        "app.use((req, res, next) => { req[name](1); next(); });",
    ]);
}

#[test]
fn a_parameter_callback_is_a_middleware() {
    quiet(&["app.param('id', (req, res, next, id) => { req.row = id; next(); });"]);
    open(&[
        "app.param('id', (req, res, next, id) => { if (id === 'me') return res.json({}); next(); });",
        "app.param('id', load);",
    ]);
}

#[test]
fn a_router_given_to_a_function_is_harmless_only_for_known_packages() {
    quiet(&[
        "import http from 'http'; http.createServer(app).listen(3000);",
        "import serverless from 'serverless-http'; export const handler = serverless(app);",
        "import request from 'supertest'; request(app);",
        "console.log(app);",
    ]);
    open(&[
        "import { handle } from 'route-kit'; handle(app);",
        "import { serve } from 'route-kit'; serve(app);",
        "import { log } from 'route-kit'; log(app);",
        "import kit from 'route-kit'; kit.createServer(app);",
        "import { request } from 'route-kit'; request(app);",
    ]);
}

#[test]
fn a_registration_whose_arguments_are_spread_is_not_known() {
    open(&[
        "app.get(...entry);",
        "app.use(...all);",
        "app.route(...entry).get(f);",
        "app.get.apply(app, entry);",
        "Reflect.apply(app.get, app, entry);",
    ]);
}

#[test]
fn what_a_fastify_hook_does_with_the_raw_answer_counts() {
    let hook = |body: &str| {
        one(&format!(
            "import fastify from 'fastify'; const app = fastify();
             app.addHook('onRequest', (req, reply, done) => {{ {body} done(); }}); app.get('/known', f);"
        ))
        .join(", ")
    };
    for harmless in [
        "reply.raw.setHeader('x', '1');",
        "reply.raw.on('finish', stop);",
        "reply.log.info('x');",
        "req.jwtVerify();",
        "req.user = req.unsignCookie(req.cookies.id);",
        "req.server.db.find(req.url);",
    ] {
        assert_eq!(hook(harmless), "GET /known", "{harmless}");
    }
    for answers in [
        "reply.raw.end('pong');",
        "reply.raw.write('pong');",
        "pong(reply.raw);",
        "const { raw } = reply; raw.end('pong');",
        "reply.hijack();",
        "req.server.routing(req.raw, other);",
    ] {
        assert!(
            hook(answers).contains("open /"),
            "{answers}: {}",
            hook(answers)
        );
    }
}

#[test]
fn a_hono_middleware_that_changes_the_context_changes_the_answers() {
    let app = |source: &str| {
        fields(&[(
            "server.ts",
            &format!(
                "import {{ Hono }} from 'hono'; const app = new Hono();
                 app.use(async (c, next) => {{ {source} await next(); }});
                 app.get('/x', (c) => c.json({{ b: 1 }})); export default app;"
            ),
        )])
    };
    assert_eq!(app("c.set('user', 1);"), " / b");
    assert_eq!(app("c.header('x', '1');"), " / b");
    for change in ["c.json = wrap(c.json);", "c.body = other;"] {
        assert!(
            app(change).ends_with("and more"),
            "{change}: {}",
            app(change)
        );
    }
}

/// The fields a handler with this code needs before it refuses a request without `a`.
fn needs(code: &str) -> String {
    let found = route(&[(
        "server.ts",
        &format!(
            "{HEAD} app.post('/x', (req, res) => {{ {code} if (!req.body.a) return res.status(400).end(); res.json({{ b: 1 }}); }});"
        ),
    )]);
    shown(&found.needs)
}

#[test]
fn a_field_that_may_be_filled_in_before_it_is_asked_for_is_not_needed() {
    for harmless in [
        "",
        "const x = req.body.b;",
        "log(req.url);",
        "console.log(req.body);",
    ] {
        assert!(
            needs(harmless).starts_with('a'),
            "{harmless}: {}",
            needs(harmless)
        );
    }
    for filled in [
        "req.body.a ??= 'x';",
        "const b = req.body; b.a = b.a || 'x';",
        "let b; b = req.body; b.a = 'x';",
        "fill(req);",
        "fill(req.body);",
        "const { body } = req; fill(body);",
        "const parts = [req.body]; parts[0].a = 'x';",
        "const kept = { body: req.body }; fill(kept);",
        "fill({ ...req });",
        "req.setDefaults({ a: 1 });",
        "Object.assign(req, { body: { a: 1 } });",
        "for (const b of [req.body]) { b.a = 'x'; }",
        "[req.body].forEach((b) => { b.a = 'x'; });",
        "Object.defineProperty(req, 'body', { value: { a: 1 } });",
        "this.fill(req);",
        "const r = req; r.body = { a: 1 };",
    ] {
        assert_eq!(needs(filled), " and more", "{filled}");
    }
}

#[test]
fn a_check_of_a_value_made_of_the_body_asks_for_a_field_that_is_not_shown() {
    let of = |code: &str| {
        let found = route(&[(
            "server.ts",
            &format!("{HEAD} app.post('/x', (req, res) => {{ {code} res.json({{}}); }});"),
        )]);
        shown(&found.needs)
    };
    // About something else than the body.
    assert_eq!(
        of("const n = limits.b; if (!n) return res.status(400).end();"),
        ""
    );
    for code in [
        "const n = req.body.a.b; if (!n) return res.status(400).end();",
        "const n = Number(req.body.a); if (n < 3) return res.status(400).end();",
        "const n = req.body.a.b; const m = n.c; if (!m) return res.status(400).end();",
    ] {
        assert!(of(code).ends_with(" and more"), "{code}: {}", of(code));
    }
}

/// The fields a handler with this code gives.
fn gives(code: &str) -> String {
    let found = route(&[(
        "server.ts",
        &format!("{HEAD} app.get('/x', async (req, res) => {{ {code} }});"),
    )]);
    shown(&found.gives)
}

#[test]
fn an_answer_that_takes_a_step_that_is_not_known_is_not_whole() {
    for (code, expected) in [
        ("res.json({ b: 1 });", "b"),
        ("const out = { b: 1 }; res.json(out);", "b"),
        ("res.set('x', '1'); res.json({ b: 1 });", "b"),
        ("const r = res; r.json({ b: 1 });", "b"),
        (
            "if (x) return res.status(404).json({ e: 1 }); res.json({ b: 1 });",
            "b",
        ),
    ] {
        assert_eq!(gives(code), expected, "{code}");
    }
    for code in [
        "if (x) return show(res); res.json({ b: 1 });",
        "if (x) return res[kind]({ c: 1 }); res.json({ b: 1 });",
        "const send = res.json.bind(res); if (x) return send({ c: 1 }); res.json({ b: 1 });",
        "const { json } = res; if (x) return json.call(res, { c: 1 }); res.json({ b: 1 });",
        "const out = { b: 1 }; out.c = 1; add(out); res.json(out);",
        "const out = { b: 1 }; const s = [out]; s[0].c = 1; res.json(out);",
        "const o = { res }; if (x) return o.res.json({ c: 1 }); res.json({ b: 1 });",
        "if (x) return kept.push(res); res.json({ b: 1 });",
        "res.json = wrap(res.json); res.json({ b: 1 });",
        "if (x) return res.success({ c: 1 }); res.json({ b: 1 });",
        "if (x) return res.status(code).json({ c: 1 }); res.json({ b: 1 });",
        "stream.pipe(res); res.json({ b: 1 });",
        "if (x) { res.write('{'); return; } res.json({ b: 1 });",
        "class A { constructor(r) { this.r = r; } go() { this.r.json({ c: 1 }); } } if (x) return new A(res).go(); res.json({ b: 1 });",
    ] {
        let found = gives(code);
        assert!(found.ends_with("and more") || found == "b c", "{code}: {found}");
    }
}

#[test]
fn a_wrapper_of_a_package_is_what_it_was_given() {
    let hono = |source: &str| {
        one(&format!(
            "import {{ Hono }} from 'hono'; import {{ createMiddleware, createFactory }} from 'hono/factory';
             const app = new Hono(); {source} app.get('/known', f); export default app;"
        ))
        .join(", ")
    };
    assert_eq!(
        hono("app.use(createMiddleware(async (c, next) => { c.set('a', 1); await next(); }));"),
        "GET /known"
    );
    for source in [
        "app.use(createMiddleware(async (c, next) => { if (c.req.path === '/ping') return c.json({}); await next(); }));",
        "app.use(createFactory().createMiddleware(async (c, next) => { if (c.req.path === '/ping') return c.json({}); await next(); }));",
        "app.use(async (c, next) => { c.env.outgoing.end('pong'); });",
        "app.use(async (c, next) => { c.event.respondWith(pong()); });",
        "app.route(...entry);",
    ] {
        assert!(hono(source).contains("open /"), "{source}: {}", hono(source));
    }
    let wrap = "import wrap from 'express-async-handler';";
    quiet(&[&format!(
        "{wrap} app.use(wrap(async (req, res, next) => {{ req.a = 1; next(); }}));"
    )]);
    open(&[&format!(
        "{wrap} app.use(wrap(async (req, res, next) => {{ if (req.path === '/ping') return res.json({{}}); next(); }}));"
    )]);
}

#[test]
fn a_redirect_is_the_way_to_the_sign_in_only_when_the_address_does_not_choose_it() {
    quiet(&[
        "app.use((req, res, next) => { if (!req.user) return res.redirect('/login'); next(); });",
        "const isIn = (req) => Boolean(req.user);
         app.use((req, res, next) => { if (!isIn(req)) return res.redirect('/login'); next(); });",
    ]);
    open(&[
        "const isOld = (req) => req.path === '/old';
         app.use((req, res, next) => { if (isOld(req)) return res.redirect('/new'); next(); });",
        "app.use((req, res, next) => { if (req['path'] === '/old') return res.redirect('/new'); next(); });",
        "app.use('/old', (req, res) => res.redirect('/new'));",
    ]);
}

#[test]
fn a_bound_answer_is_harmless_only_where_it_is_wrapped() {
    quiet(&[
        "app.use((req, res, next) => { const end = res.end.bind(res);
           res.end = (...all) => { count(); return end(...all); }; next(); });",
    ]);
    open(&[
        "app.use((req, res, next) => { const send = res.json.bind(res);
           if (req.path === '/ping') return send({}); next(); });",
        "app.use((req, res, next) => { const send = res.json.bind(res); later(send); next(); });",
        // Bound to something the code does not show.
        "app.use((req, res, next) => { const send = res.json.bind(shared); later(send); next(); });",
    ]);
}

#[test]
fn a_package_that_answers_or_rewrites_opens_the_server() {
    quiet(&[
        "import cors from 'cors'; app.use(cors());",
        "import { getToken } from 'next-auth/jwt';
         app.use(async (req, res, next) => { req.user = await getToken({ req }); next(); });",
        "import jwt from 'jsonwebtoken';
         app.use((req, res, next) => { req.user = jwt.verify(req.headers.authorization, key); next(); });",
        "import i18n from 'i18next-http-middleware'; app.use(i18n.handle(i18next));",
    ]);
    open(&[
        "import history from 'connect-history-api-fallback'; app.use(history());",
        "import fallback from 'express-history-api-fallback'; app.use(fallback('index.html', { root }));",
        "import { ExpressAuth } from '@auth/express';
         app.use((req, res, next) => ExpressAuth(config)(req, res, next));",
        "import NextAuth from 'next-auth'; app.use((req, res, next) => NextAuth(req, res, config));",
        "import i18n from 'i18next-http-middleware';
         i18n.addRoute(i18next, '/:lng/key', ['en'], app, 'get', f);",
    ]);
    let after =
        behind("import paginate from 'express-paginate'; app.use(paginate.middleware(10, 50));");
    assert!(after.starts_with(" and more"), "{after}");
}

#[test]
fn an_option_that_answers_or_renames_counts() {
    let app = |options: &str, more: &str| {
        one(&format!(
            "import fastify from 'fastify'; import swagger from '@fastify/swagger';
             import pressure from '@fastify/under-pressure'; import multipart from '@fastify/multipart';
             const app = fastify({options}); {more}
             app.get('/known', {{ schema }}, f);"
        ))
        .join(", ")
    };
    assert_eq!(app("{ logger: true }", ""), "GET /known");
    assert_eq!(app("", "app.register(swagger, { openapi });"), "GET /known");
    assert_eq!(
        app("", "app.register(pressure, { maxHeapUsedBytes });"),
        "GET /known"
    );
    for more in [
        "app.register(swagger, { exposeRoute: true, routePrefix: '/docs' });",
        "app.register(pressure, { exposeStatusRoute: true });",
        "app.register(pressure, options);",
    ] {
        assert!(
            app("", more).contains("open /"),
            "{more}: {}",
            app("", more)
        );
    }
    let needs = |options: &str| {
        let found = route(&[(
            "server.ts",
            &format!(
                "import fastify from 'fastify'; const app = fastify({options});
                 app.post('/x', (req, reply) => {{ if (!req.body.a) return reply.code(400).send(); reply.send({{ b: 1 }}); }});"
            ),
        )]);
        shown(&found.needs)
    };
    assert_eq!(needs("{ logger: true }"), "a");
    assert_eq!(
        needs("{ querystringParser: (text) => parse(text) }"),
        " and more"
    );
    assert_eq!(needs("{ ...options }"), " and more");
}

#[test]
fn a_change_to_every_request_or_answer_of_the_framework_counts() {
    for change in [
        "app.response.json = function (body) { this.send(wrap(body)); };",
        "express.response.json = function (body) { this.send(wrap(body)); };",
        "app.request.body = fill;",
    ] {
        let found = behind(change);
        assert!(found.contains("and more"), "{change}: {found}");
    }
}

#[test]
fn a_registration_that_runs_in_development_only_opens_nothing() {
    let proxy = "import { createProxyMiddleware } from 'http-proxy-middleware';";
    for only_there in [
        "if (process.env.NODE_ENV === 'development') { app.use(createProxyMiddleware({ target })); }",
        "if (process.env.NODE_ENV === 'development' && proxied) app.use(createProxyMiddleware({ target }));",
        "const isDev = process.env.NODE_ENV === 'development'; if (isDev) app.use(createProxyMiddleware({ target }));",
        "if ('development' == process.env.NODE_ENV) app.use(createProxyMiddleware({ target }));",
    ] {
        assert_eq!(express(&format!("{proxy} {only_there}")), "POST /known", "{only_there}");
    }
    for elsewhere in [
        "if (process.env.NODE_ENV === 'production') app.use(createProxyMiddleware({ target }));",
        "if (process.env.NODE_ENV !== 'production') app.use(createProxyMiddleware({ target }));",
        "if (process.env.NODE_ENV !== 'development') app.use(createProxyMiddleware({ target }));",
        "if (process.env.NODE_ENV === 'development') { f(); } else app.use(createProxyMiddleware({ target }));",
        "if (process.env.NODE_ENV === 'development' || all) app.use(createProxyMiddleware({ target }));",
        "let isDev = process.env.NODE_ENV === 'development'; isDev = true; if (isDev) app.use(createProxyMiddleware({ target }));",
        "if (isDev) app.use(createProxyMiddleware({ target }));",
        "if (process.env.MODE === 'development') app.use(createProxyMiddleware({ target }));",
    ] {
        let found = express(&format!("{proxy} {elsewhere}"));
        assert!(found.contains("open /"), "{elsewhere}: {found}");
    }
}

#[test]
fn the_proxy_file_of_the_development_server_opens_no_server() {
    let setup = "const { createProxyMiddleware } = require('http-proxy-middleware');
        module.exports = function (app) { app.use('/api', createProxyMiddleware({ target })); };";
    let server = &format!(
        "{HEAD} app.use('/x', (req, res) => {{ res.json({{}}); }}); app.get('/known', f);"
    );
    let found = super::side(&[("src/setupProxy.js", setup), ("server/index.ts", server)]);
    assert_eq!(found.services.len(), 1);
    assert_eq!(
        super::lines(&found.services[0]),
        ["ANY /x/{anything}", "GET /known"]
    );
}

#[test]
fn a_raw_server_that_listens_for_requests_opens_the_server() {
    quiet(&["const server = app.listen(3000); server.on('error', stop);"]);
    open(&[
        "import http from 'http'; const server = http.createServer(app); server.on('request', other);",
        "const server = app.listen(3000); server.on('request', other);",
        "app.server.on('request', other);",
    ]);
}

/// The routes and openings of a Next.js app with `middleware.ts` and one route.
fn next_app(files: &[(&str, &str)]) -> String {
    let mut all = vec![
        ("package.json", r#"{"dependencies":{"next":"16"}}"#),
        (
            "app/api/known/route.ts",
            "export async function GET() { return Response.json({ b: 1 }); }",
        ),
    ];
    all.extend(files);
    super::only(&all).join(", ")
}

#[test]
fn a_redirect_to_an_address_of_the_app_opens_it_unless_it_is_the_sign_in() {
    let middleware = |body: &str| {
        next_app(&[(
            "middleware.ts",
            &format!(
                "import {{ NextResponse }} from 'next/server';
                 export function middleware(request) {{ {body} return NextResponse.next(); }}"
            ),
        )])
    };
    for harmless in [
        "if (!request.cookies.get('s')) return NextResponse.redirect(new URL('/login', request.url));",
        "if (!request.cookies.get('s')) return NextResponse.redirect(new URL('/api/auth/signin', request.url));",
        "if (isOld(request.nextUrl.pathname)) return NextResponse.redirect(new URL('/welcome', request.url));",
    ] {
        assert_eq!(middleware(harmless), "GET /api/known", "{harmless}");
    }
    for moves in [
        "if (isOld(request.nextUrl.pathname)) return NextResponse.redirect(new URL('/api/known', request.url));",
        "if (pathname.startsWith('/api/v')) return NextResponse.json({});",
    ] {
        assert!(middleware(moves).contains("open /"), "{moves}: {}", middleware(moves));
    }
    // `/api/v1/x` starts with `/api/v` as well.
    assert!(
        !middleware("if (pathname.startsWith('/api/v')) return NextResponse.json({});")
            .contains("open /api/v")
    );
}

#[test]
fn a_route_file_without_a_method_that_is_read_is_still_a_route() {
    assert_eq!(
        next_app(&[("app/api/x/route.ts", "module.exports = make();")]),
        "? /api/x, GET /api/known"
    );
}

#[test]
fn a_name_that_only_looks_like_the_answer_of_the_web_is_not_one() {
    let file = |source: &str| {
        let found = route(&[
            ("package.json", r#"{"dependencies":{"next":"16"}}"#),
            ("lib/response.ts", "export const Response = { json: (body) => wrap(body) }; export const redirect = (body) => body;"),
            ("app/api/a/route.ts", source),
        ]);
        shown(&found.gives)
    };
    assert_eq!(
        file("export function GET() { return Response.json({ b: 1 }); }"),
        "b"
    );
    assert_eq!(
        file("import { redirect } from 'next/navigation'; export function GET() { if (x) return redirect('/'); return Response.json({ b: 1 }); }"),
        "b"
    );
    for source in [
        "import { Response } from '../../../lib/response'; export function GET() { return Response.json({ b: 1 }); }",
        "import { redirect } from '../../../lib/response'; export function GET() { if (x) return redirect({ c: 1 }); return Response.json({ b: 1 }); }",
    ] {
        assert!(file(source).ends_with("and more"), "{source}: {}", file(source));
    }
}

#[test]
fn an_address_in_other_letters_is_the_same_one_in_front_of_a_route() {
    let found = fields(&[(
        "server.ts",
        &format!(
            "{HEAD} app.use('/API', (req, res, next) => {{ res.json = wrap(res.json); next(); }});
             app.get('/api/x', (req, res) => res.json({{ b: 1 }}));"
        ),
    )]);
    assert!(found.ends_with("and more"), "{found}");
}

#[test]
fn a_schema_with_parts_of_other_schemas_is_not_whole() {
    let needs = |schema: &str| {
        let found = route(&[(
            "server.ts",
            &format!(
                "import fastify from 'fastify'; const app = fastify();
                 app.post('/x', {{ schema: {{ body: {schema} }} }}, f);"
            ),
        )]);
        shown(&found.needs)
    };
    assert_eq!(needs("{ type: 'object', required: ['a'] }"), "a");
    for schema in [
        "{ type: 'object', required: ['a'], allOf: [other] }",
        "{ $ref: 'order#' }",
        "{ content: { 'application/json': { schema } } }",
        "{ oneOf: [one, other] }",
    ] {
        assert!(
            needs(schema).ends_with(" and more"),
            "{schema}: {}",
            needs(schema)
        );
    }
}
