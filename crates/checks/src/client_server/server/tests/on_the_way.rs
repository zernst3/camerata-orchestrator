//! The ways an address, a method or a field can change between the call and the handler: section
//! 2.5 of the design, the server half. Each has a test with a twin that changes nothing.

use super::fields::shown;
use super::{lines, one, only, side};
use crate::client_server::server::{BasePath, Destination, Methods, OpenReason};

const HEAD: &str = "import express from 'express'; const app = express();";

/// An Express server with one known route behind `source`.
fn app(source: &str) -> Vec<String> {
    one(&format!("{HEAD} {source} app.get('/known', f);"))
}

fn quiet(source: &str) {
    assert_eq!(app(source), ["GET /known"], "{source}");
}

/// The server is open at `below`. What is not read there may change the routes behind it too.
fn open(source: &str, below: &str) {
    let found = app(source);
    let opening = format!("open {below}");
    assert!(found.contains(&opening), "{source}\n{found:?}");
}

#[test]
fn a_proxy_opens_the_addresses_it_stands_on() {
    let proxy = |rest: &str| {
        format!("import httpProxy from 'http-proxy'; const proxy = httpProxy.createProxyServer(); {rest}")
    };
    open(
        &proxy("app.use('/api', (req, res) => proxy.web(req, res, { target }));"),
        "/api",
    );
    open(
        &proxy("app.use('/api', (req, res, next) => proxy.web(req, res, { target }, next));"),
        "/api",
    );
    open(
        "import { createHandler } from 'graph-kit'; const h = createHandler();
         app.use('/graphql', (req, res, next) => h(req, res, next));",
        "/graphql",
    );
    quiet(
        "import session from 'express-session'; const keep = session({ secret });
         app.use('/api', (req, res, next) => keep(req, res, next));",
    );
}

#[test]
fn a_middleware_that_answers_some_addresses_opens_the_server() {
    for source in [
        "app.use((req, res, next) => { switch (req.path) { case '/ping':
           return res.json({ ok: 1 }); default: next(); } });",
        "app.use((req, res, next) => { const { path } = req;
           if (path === '/ping') return res.json({ ok: 1 }); next(); });",
        "app.use((req, res, next) => { if (/^\\/ping/.test(req.path)) return res.json({}); next(); });",
        "const handlers = { '/ping': (req, res) => res.json({}) };
         app.use((req, res, next) => { const h = handlers[req.path]; if (h) return h(req, res); next(); });",
        "app.use((req, res, next) => { const old = map[req.path]; if (old) return res.redirect(old); next(); });",
        "app.use((req, res, next) => { if (req.path === '/old') return res.redirect('/new'); next(); });",
    ] {
        open(source, "/");
    }
    open(
        "app.use('/flags', (req, res, next) => { if (req.query.all) return res.json({ flags: [] }); next(); });",
        "/flags",
    );
    open(
        "function send(r, b) { r.json(b); } app.use('/version', (req, res) => send(res, { v: 1 }));",
        "/version",
    );
    for source in [
        "app.use((req, res, next) => { switch (req.path) { case '/ping':
           return res.status(404).json({}); default: next(); } });",
        "app.use((req, res, next) => { if (req.path.startsWith('/admin') && !req.user)
           return res.status(403).json({}); next(); });",
        "function deny(r, b) { r.status(403).json(b); }
         app.use((req, res, next) => { if (!req.user) return deny(res, {}); next(); });",
        "app.use((req, res, next) => { if (!req.user) return res.redirect('/login'); next(); });",
        "app.use((req, res, next) => { res.set('x', 'y'); res.locals.user = req.user; next(); });",
        "app.use((req, res, next) => { res.on('finish', () => log(req.path)); next(); });",
        "app.use((req, res, next) => { if (req.method === 'OPTIONS') return res.sendStatus(204); next(); });",
    ] {
        quiet(source);
    }
}

#[test]
fn a_middleware_that_writes_another_address_or_method_is_no_silent_step() {
    let of = |source: &str| {
        side(&[("s.ts", &format!("{HEAD} {source} app.get('/known', f);"))])
            .services
            .remove(0)
    };
    let service =
        of("app.use((req, res, next) => { req.url = req.url.replace('/v1', ''); next(); });");
    assert_eq!(service.opens.len(), 1);
    assert_eq!(service.opens[0].why, OpenReason::Rewrites);
    for source in [
        "app.use((req, res, next) => { req.method = req.query._method; next(); });",
        "import override from 'method-override'; app.use(override('_method'));",
    ] {
        assert_eq!(app(source), ["? /known"], "{source}");
    }
    quiet(
        "app.use((req, res, next) => { req.started = 1; req.user = load(req.headers); next(); });",
    );
}

#[test]
fn a_method_of_the_app_that_is_not_known_opens_its_address() {
    open(
        "for (const m of ['get', 'post']) { app[m]('/loop', (req, res) => res.json({})); }",
        "/loop",
    );
    open("app.search('/find', (req, res) => res.json({}));", "/find");
    open("const add = app.get.bind(app); add('/bound', f);", "/");
    open("const { get } = app; get.call(app, '/taken', f);", "/");
    open("app.router.stack.push(layer);", "/");
    quiet(
        "app.set('trust proxy', 1); app.disable('etag'); app.locals.title = 'x'; app.listen(3000);",
    );
    quiet("console.log(app.locals.title); app.on('mount', () => 1);");

    let hono = |source: &str| {
        one(&format!(
            "import {{ OpenAPIHono }} from '@hono/zod-openapi'; const app = new OpenAPIHono();
             app.get('/known', f); {source} export default app;"
        ))
    };
    assert_eq!(
        hono("app.doc('/doc', { openapi: '3.0.0' });"),
        ["GET /known", "open /doc"]
    );
    assert_eq!(
        hono("app.onError((e, c) => c.json({}, 500));"),
        ["GET /known"]
    );
}

#[test]
fn a_middleware_of_hono_that_gives_an_answer_opens_its_addresses() {
    let hono = |source: &str| {
        one(&format!(
            "import {{ Hono }} from 'hono'; const app = new Hono(); {source}
             app.get('/known', f); export default app;"
        ))
    };
    let opens = |source: &str, below: &str| {
        let found = hono(source);
        assert!(
            found.contains(&format!("open {below}")),
            "{source}\n{found:?}"
        );
    };
    opens(
        "app.use('/api/*', async (c, next) => { const r = await fetch(to + c.req.path);
         if (r.ok) return r; await next(); });",
        "/api",
    );
    opens(
        "app.use(async (c, next) => { if (c.req.path === '/ping') return c.text('pong'); await next(); });",
        "/",
    );
    opens(
        "app.use(async (c, next) => { await next(); if (c.res.status === 404) c.res = await other(c.req.path); });",
        "/",
    );
    opens(
        "import { proxy } from 'hono/proxy'; app.use('/p/*', (c) => proxy(to));",
        "/p",
    );
    for source in [
        "app.use(async (c, next) => { if (!c.get('user')) return c.json({}, 401); await next(); });",
        "app.use(async (c, next) => { c.set('at', 1); await next(); c.header('x', 'y'); });",
        "app.use((c, next) => next());",
        "import { bearerAuth } from 'hono/bearer-auth'; const check = bearerAuth({ token });
         app.use((c, next) => check(c, next));",
    ] {
        assert_eq!(hono(source), ["GET /known"], "{source}");
    }
}

#[test]
fn an_answer_for_what_no_route_takes_is_a_route_of_its_own() {
    let fastify = |source: &str| {
        one(&format!(
            "import fastify from 'fastify'; const app = fastify(); app.get('/known', f); {source}"
        ))
    };
    assert_eq!(
        fastify("app.setNotFoundHandler((req, reply) => reply.sendFile('index.html'));"),
        ["ANY /{anything}", "GET /known"]
    );
    assert_eq!(
        fastify("app.setNotFoundHandler((req, reply) => forward(req, reply));"),
        ["GET /known", "open /"]
    );
    assert_eq!(
        fastify("app.setNotFoundHandler((req, reply) => reply.code(404).send({ error: 1 }));"),
        ["GET /known"]
    );
}

#[test]
fn hooks_of_fastify_are_judged_by_what_they_do() {
    let fastify = |options: &str, source: &str| {
        side(&[(
            "s.ts",
            &format!(
                "import fastify from 'fastify'; const app = fastify({options}); {source}
                 app.post('/known', (req, reply) => {{ if (!req.body.a) return reply.code(400).send({{}});
                 return {{ b: 1 }}; }});"
            ),
        )])
        .services
        .remove(0)
    };
    let fields = |options: &str, source: &str| {
        let service = fastify(options, source);
        let route = &service.routes[0];
        (
            shown(&route.needs),
            shown(&route.gives),
            service.opens.len(),
        )
    };
    let whole = ("a".to_string(), "b".to_string(), 0);
    let unknown = |opens| (" and more".to_string(), "b and more".to_string(), opens);
    assert_eq!(fields("", ""), whole);
    assert_eq!(
        fields(
            "{ logger: true }",
            "app.addHook('onRequest', async (req, reply) => { if (!req.headers.a) reply.code(401).send(); });"
        ),
        whole
    );
    assert_eq!(
        fields(
            "",
            "app.addHook('onResponse', async (req) => { log(req.url); });"
        ),
        whole
    );
    assert_eq!(
        fields(
            "",
            "app.addHook('onSend', async (req, reply, body) => wrap(body));"
        ),
        ("a".to_string(), "b and more".to_string(), 0)
    );
    assert_eq!(
        fields(
            "",
            "app.addHook('preValidation', async (req) => { req.body = camel(req.body); });"
        ),
        (" and more".to_string(), "b".to_string(), 0)
    );
    assert_eq!(
        fields(
            "",
            "app.addHook('onRequest', async (req, reply) => { if (x) reply.send({}); });"
        ),
        unknown(1)
    );
    assert_eq!(
        fields("{ rewriteUrl: (req) => cut(req.url) }", ""),
        unknown(1)
    );
}

#[test]
fn what_parses_or_renames_fields_leaves_them_not_shown() {
    let fields = |before: &str, between: &str| {
        let side = side(&[(
            "s.ts",
            &format!(
                "{HEAD} {before} app.post('/a', {between} (req, res) => {{
                 if (!req.body.name) return res.status(400).end(); res.json({{ id: 1 }}); }});"
            ),
        )]);
        let route = &side.services[0].routes[0];
        (shown(&route.needs), shown(&route.gives))
    };
    let whole = ("name".to_string(), "id".to_string());
    let needs = (" and more".to_string(), "id".to_string());
    let gives = ("name".to_string(), "id and more".to_string());
    let both = (" and more".to_string(), "id and more".to_string());
    assert_eq!(fields("app.use(express.json());", ""), whole);
    assert_eq!(
        fields("app.use(express.json({ reviver: rename }));", ""),
        needs
    );
    assert_eq!(
        fields(
            "app.use((req, res, next) => { req.body = camel(req.body); next(); });",
            ""
        ),
        needs
    );
    assert_eq!(
        fields(
            "app.use((req, res, next) => { for (const k of Object.keys(req.body)) req.body[camel(k)] = 1; next(); });",
            ""
        ),
        needs
    );
    assert_eq!(
        fields(
            "app.use((req, res, next) => { const old = res.json; res.json = (b) => old.call(res, { data: b }); next(); });",
            ""
        ),
        gives
    );
    assert_eq!(fields("app.set('json replacer', snake);", ""), gives);
    assert_eq!(fields("app.set('json spaces', 2);", ""), whole);
    assert_eq!(
        fields(
            "app.use('/other', (req, res, next) => { req.body = x; next(); });",
            ""
        ),
        whole,
        "on another address"
    );
    assert_eq!(
        fields("import rename from 'rename-kit';", "rename(),"),
        both
    );
    assert_eq!(
        fields(
            "",
            "(req, res, next) => { req.body = camel(req.body); next(); },"
        ),
        needs
    );
    assert_eq!(
        fields("", "(req, res, next) => { Body.parse(req.body); next(); },"),
        whole
    );
}

#[test]
fn a_wrapper_around_a_handler_counts_unless_it_only_hands_on() {
    let next = |wrapper: &str| {
        let side = side(&[
            ("package.json", r#"{"dependencies":{"next":"16"}}"#),
            (
                "app/api/a/route.ts",
                &format!(
                    "{wrapper} export const POST = wrap(async (request) => {{
                     const {{ name }} = await request.json();
                     if (!name) return Response.json({{}}, {{ status: 400 }});
                     return Response.json({{ id: 1 }}); }});"
                ),
            ),
        ]);
        let route = &side.services[0].routes[0];
        (shown(&route.needs), shown(&route.gives))
    };
    let whole = ("name".to_string(), "id".to_string());
    let both = (" and more".to_string(), "id and more".to_string());
    assert_eq!(
        next(
            "function wrap(h) { return async (request, context) => { const user = await load();
             if (!user) return Response.json({}, { status: 401 }); return h(request, { ...context, user }); }; }"
        ),
        whole
    );
    assert_eq!(next("const wrap = (h) => (...args) => h(...args);"), whole);
    assert_eq!(next("import { wrap } from 'wrap-kit';"), both);
    assert_eq!(
        next(
            "const wrap = (h) => async (request) => { const r = await h(request);
             return Response.json({ data: await r.json() }); };"
        ),
        ("name".to_string(), "id and more".to_string())
    );
    assert_eq!(
        next("const wrap = (h) => async (request) => h(camel(request));"),
        both
    );
}

#[test]
fn a_function_in_front_of_the_whole_server_counts() {
    let node = |body: &str| {
        only(&[(
            "s.ts",
            &format!(
                "import http from 'http'; {HEAD} app.get('/known', f);
                 http.createServer((req, res) => {{ {body} }}).listen(3000);"
            ),
        )])
    };
    assert_eq!(node("app(req, res);"), ["GET /known"]);
    assert_eq!(
        node("if (req.url === '/ping') return res.end('pong'); app(req, res);"),
        ["? /known", "open /"]
    );
    assert_eq!(
        node("req.url = req.url.slice(3); app(req, res);"),
        ["? /known", "open /"]
    );
    let worker = |body: &str| {
        one(&format!(
            "import {{ Hono }} from 'hono'; const app = new Hono(); app.get('/known', f);
             export default {{ fetch(request, env) {{ {body} }} }};"
        ))
    };
    assert_eq!(worker("return app.fetch(request, env);"), ["GET /known"]);
    assert_eq!(
        worker("if (env.x) return new Response('x'); return app.fetch(request, env);"),
        ["? /known", "open /"]
    );
    assert_eq!(
        worker("return app.fetch(new Request(request, { headers: more }), env);"),
        ["GET /known"]
    );
    assert_eq!(
        worker("return app.fetch(new Request(request, { headers, method: 'POST' }), env);"),
        ["? /known", "open /"]
    );
    assert_eq!(
        worker("return app.fetch(new Request(cut(request.url), request), env);"),
        ["? /known", "open /"]
    );
    let custom = |body: &str| {
        only(&[
            ("package.json", r#"{"dependencies":{"next":"16"}}"#),
            ("app/api/a/route.ts", "export function GET() {}"),
            (
                "server.js",
                &format!(
                    "const {{ createServer }} = require('node:http'); const next = require('next');
                     const app = next({{ dev }}); const handle = app.getRequestHandler();
                     createServer((req, res) => {{ {body} }}).listen(3000);"
                ),
            ),
        ])
    };
    assert_eq!(custom("handle(req, res);"), ["GET /api/a"]);
    assert_eq!(
        custom("if (req.url === '/x') return app.render(req, res, '/a'); handle(req, res);"),
        ["? /api/a", "open /"]
    );
}

#[test]
fn settings_that_move_addresses_are_read_or_open_the_app() {
    let next = |config: &str| {
        side(&[
            ("package.json", r#"{"dependencies":{"next":"16"}}"#),
            ("app/api/a/route.ts", "export function GET() {}"),
            ("next.config.mjs", config),
        ])
        .services
        .remove(0)
    };
    let moved = next(
        "export default { async redirects() { return [
         { source: '/api/v1/a', destination: '/api/a', permanent: true }]; } };",
    );
    assert_eq!(moved.rewrites.len(), 1);
    assert_eq!(
        moved.rewrites[0].destination,
        Destination::Inside("/api/a".to_string())
    );
    assert_eq!(lines(&moved), ["GET /api/a"]);
    let hidden = next("export default { redirects: load };");
    assert_eq!(lines(&hidden), ["GET /api/a", "open /"]);
    let plugin = |name: &str| {
        next(&format!(
            "import plugin from '{name}'; export default plugin()({{ basePath: '/shop' }});"
        ))
    };
    let known = plugin("@next/bundle-analyzer");
    assert_eq!(known.base_path, BasePath::Known("/shop".to_string()));
    assert_eq!(lines(&known), ["GET /api/a"]);
    let unknown = plugin("some-kit");
    assert_eq!(unknown.base_path, BasePath::NotShown);
    assert_eq!(lines(&unknown), ["GET /api/a", "open /"]);
}

#[test]
fn a_redirect_in_front_of_next_works_like_an_address() {
    let front = |source: &str| {
        only(&[
            ("package.json", r#"{"dependencies":{"next":"16"}}"#),
            ("app/api/a/route.ts", "export function GET() {}"),
            (
                "middleware.ts",
                &format!("export function middleware(request) {{ const {{ pathname }} = request.nextUrl; {source} return NextResponse.next(); }}"),
            ),
        ])
    };
    assert_eq!(
        front(
            "if (pathname === '/old') return NextResponse.redirect(new URL('/new', request.url));"
        ),
        ["GET /api/a", "open /old"]
    );
    assert_eq!(
        front("if (map[pathname]) return NextResponse.redirect(map[pathname]);"),
        ["GET /api/a", "open /"]
    );
    for harmless in [
        "if (!user && pathname.startsWith('/app')) return NextResponse.redirect(new URL('/login', request.url));",
        "if (!user) { const url = request.nextUrl.clone(); url.pathname = '/login'; return NextResponse.redirect(url); }",
    ] {
        assert_eq!(front(harmless), ["GET /api/a"], "{harmless}");
    }
}

#[test]
fn a_router_mounted_twice_or_through_a_list_is_never_lost() {
    let files = |mount: &str| {
        only(&[
            ("s.ts", &format!("{HEAD} import r from './r'; {mount}")),
            (
                "r.ts",
                "import {Router} from 'express'; const r = Router(); r.get('/x', f); export default r;",
            ),
        ])
    };
    assert_eq!(
        files("app.use('/a', r); app.use('/b', r);"),
        ["GET /a/x", "GET /b/x"]
    );
    assert_eq!(files("app.use(['/a', '/b'], r);"), ["GET /a/x", "GET /b/x"]);
    let listed = files("const all = [['/a', r]]; all.forEach(([p, one]) => app.use(p, one));");
    assert!(listed.contains(&"open /".to_string()), "{listed:?}");
}

#[test]
fn the_methods_a_route_shows_are_the_ones_it_was_given() {
    let side = side(&[(
        "s.ts",
        &format!("{HEAD} app.route('/a').get(f).post(g); app.all('/b', h);"),
    )]);
    let any = side.services[0]
        .routes
        .iter()
        .filter(|r| r.methods == Methods::Any)
        .count();
    assert_eq!(any, 1);
    assert_eq!(lines(&side.services[0]), ["ANY /b", "GET /a", "POST /a"]);
}

#[test]
fn a_helper_around_a_middleware_is_read_with_what_it_is_given() {
    const CATCH: &str = "const catchErrors = (run) => async (req, res, next) => {
        try { await run(req, res, next); } catch (e) { next(e); } };";
    quiet(&format!(
        "{CATCH} app.use(catchErrors(async (req, res, next) => {{
         if (!req.headers.a) throw new Error('a'); req.user = 1; next(); }}));"
    ));
    open(
        &format!(
            "{CATCH} app.use(catchErrors(async (req, res, next) => {{
             if (req.query.a) return res.json({{}}); next(); }}));"
        ),
        "/",
    );
    const UNLESS: &str = "const unless = (skip, run) => (req, res, next) =>
        skip(req) ? next() : run(req, res, next);";
    quiet(&format!(
        "import limit from 'express-rate-limit'; {UNLESS}
         app.use(unless((req) => req.path === '/x', limit({{ max: 5 }})));"
    ));
    open(
        &format!("{UNLESS} import kit from 'some-kit'; app.use(unless((req) => 1, kit()));"),
        "/",
    );
    open(
        "const cut = (run) => (req, res, next) => run(strip(req), res, next);
         app.use(cut((req, res, next) => next()));",
        "/",
    );
}

#[test]
fn a_status_of_its_own_statement_counts_for_the_answer_behind_it() {
    quiet(
        "app.use((req, res, next) => { if (!req.user) { res.status(401); res.json({}); return; } next(); });",
    );
    quiet(
        "app.use((req, res, next) => { if (!req.user) { res.statusCode = 401; return res.end(); } next(); });",
    );
    for open_one in [
        "app.use((req, res, next) => { if (req.user) { res.status(200); res.json({}); return; } next(); });",
        "app.use((req, res, next) => { if (!req.user) { res.status(401); } if (req.query.a) return res.json({}); next(); });",
        "app.use((req, res, next) => { if (!req.user) { res.status(401); log(); return next(); }
         if (req.query.a) return res.json({}); next(); });",
    ] {
        open(open_one, "/");
    }
}

#[test]
fn what_an_error_gives_back_is_no_answer() {
    quiet(
        "app.use(async (req, res, next) => { try { await check(req.headers); next(); }
         catch (e) { res.status(e.status || 500).json({}); } });",
    );
    open(
        "app.use(async (req, res, next) => { const r = await ask(req.headers);
         if (r.done) return res.status(r.status).json({}); next(); });",
        "/",
    );
    open(
        "app.use(async (req, res, next) => { try { await check(req.headers); next(); }
         catch (e) { res.json({}); } });",
        "/",
    );
}

#[test]
fn what_an_app_puts_on_its_fastify_server_is_followed_by_its_name() {
    let fastify = |put: &str, used: &str| {
        one(&format!(
            "import fastify from 'fastify'; const app = fastify(); {put} {used} app.get('/known', f);"
        ))
    };
    const CHECK: &str = "app.decorate('check', async (req, reply) => {
        if (!req.headers.a) return reply.code(401).send({}); });";
    for (put, used) in [
        (CHECK, "app.addHook('onRequest', app.check);"),
        ("", "app.addHook('onRequest', app.csrfProtection);"),
        ("app.decorate('mail', new Mailer());", "app.mail.send('x');"),
        ("app.decorate('mail', (to) => send(to));", "app.mail('x');"),
        (
            "",
            "app.setErrorHandler((e, req, reply) => app.errorHandler(e, req, reply));",
        ),
    ] {
        assert_eq!(fastify(put, used), ["GET /known"], "{put} {used}");
    }
    const ANSWERS: &str = "app.decorate('check', async (req, reply) => {
        if (req.query.a) return reply.send({}); });";
    for (put, used) in [
        (ANSWERS, "app.addHook('onRequest', app.check);"),
        ("", "app.addHook('onRequest', app.check);"),
        (
            &*format!("{CHECK} {ANSWERS}"),
            "app.addHook('onRequest', app.check);",
        ),
        (
            "app.decorate('add', function () { this.get('/more', f); });",
            "app.add();",
        ),
        ("", "app.add('/more');"),
        ("", "app.v1.get('/more', f);"),
    ] {
        assert_eq!(fastify(put, used), ["? /known", "open /"], "{put} {used}");
    }
}

#[test]
fn a_name_another_file_gives_something_else_is_not_the_router() {
    let files = |other: &str| {
        only(&[
            (
                "s.ts",
                &format!("{HEAD} import * as users from './users'; app.use('/users', users.handlers);"),
            ),
            (
                "users.ts",
                "import {Router} from 'express'; const r = Router(); r.get('/x', f); export { r as handlers };",
            ),
            ("other.ts", other),
        ])
    };
    assert_eq!(
        files("class Jobs { run() { this.handlers['a'](); } } export function go(jobs) { jobs.handlers[name](1); }"),
        ["GET /users/x"]
    );
    assert_eq!(
        files("import * as all from './users'; all.handlers.search('/y', f);"),
        ["GET /users/x", "open /users/y"]
    );
    assert_eq!(
        files("const all = require('./users'); all.handlers[method]('/y', f);"),
        ["GET /users/x", "open /users/y"]
    );
}

#[test]
fn a_redirect_of_signed_in_people_opens_the_pages_it_names() {
    let front = |source: &str| {
        only(&[
            ("package.json", r#"{"dependencies":{"next":"16"}}"#),
            ("app/api/a/route.ts", "export function GET() {}"),
            (
                "middleware.ts",
                &format!("export function middleware(request) {{ const {{ pathname }} = request.nextUrl; {source} return NextResponse.next(); }}"),
            ),
        ])
    };
    assert_eq!(
        front(
            "const base = process.env.NEXT_PUBLIC_BASE ?? '';
             if (!token) return NextResponse.redirect(new URL(`${base}/login?from=${pathname}`, request.url));
             if (token && ['/login', '/join'].includes(pathname)) return NextResponse.redirect(new URL('/', request.url));"
        ),
        ["GET /api/a", "open /join", "open /login"]
    );
    assert_eq!(
        front("return NextResponse.redirect(new URL(`/v2${pathname}`, request.url));"),
        ["GET /api/a", "open /"]
    );
}
