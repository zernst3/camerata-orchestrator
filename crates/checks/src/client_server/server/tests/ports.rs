//! The port a service listens on. A local address in the app is matched to a service by it, so
//! a port that is not found, or a wrong one, matches nothing.

use super::side;

/// The ports of the only service. `server` stands in `server.ts`.
fn ports(server: &str) -> Vec<u16> {
    let side = side(&[("server.ts", server)]);
    assert_eq!(side.services.len(), 1, "{side:#?}");
    side.services[0].ports.iter().copied().collect()
}

fn express(listens: &str) -> Vec<u16> {
    ports(&format!(
        "import express from 'express'; const app = express();
         app.get('/a', (req, res) => res.json({{}})); {listens}"
    ))
}

fn hono(serves: &str) -> Vec<u16> {
    ports(&format!(
        "import {{ Hono }} from 'hono'; const app = new Hono();
         app.get('/a', (c) => c.json({{}})); {serves}"
    ))
}

#[test]
fn a_port_may_stand_in_an_object_of_settings() {
    let fastify = "import Fastify from 'fastify'; const app = Fastify();
        app.get('/a', async () => ({})); app.listen({ port: 3004, host: '0.0.0.0' });";
    assert_eq!(ports(fastify), [3004]);
    assert_eq!(hono("serve({ fetch: app.fetch, port: 3005 });"), [3005]);
    assert_eq!(hono("Bun.serve({ port: 3006, fetch: app.fetch });"), [3006]);
    assert_eq!(hono("Deno.serve({ port: 3007 }, app.fetch);"), [3007]);
    // Another function's settings, and an object that something else may have changed.
    assert!(hono("watch({ port: 3008 });").is_empty());
    assert!(hono("const o = { port: 3009 }; change(o); serve(o);").is_empty());
}

#[test]
fn a_port_may_be_held_by_a_name_that_makes_it_a_number() {
    let written = "const port = parseInt(process.env.PORT || '3003', 10); app.listen(port);";
    assert_eq!(express(written), [3003]);
    let twice = "const p = process.env.PORT ?? 3002; const port = Number(p); app.listen(port);";
    assert_eq!(express(twice), [3002]);
    // A function of the app may give any number, and a name may stand for itself.
    assert!(express("const port = pick(3003); app.listen(port);").is_empty());
    assert!(express("const port = Number(port); app.listen(port);").is_empty());
}

#[test]
fn a_port_that_is_written_in_the_call() {
    assert_eq!(express("app.listen(3000);"), [3000]);
    assert_eq!(express("app.listen(process.env.PORT || 3001);"), [3001]);
    assert_eq!(
        express("app.listen(Number.parseInt('3013'), () => {});"),
        [3013]
    );
    assert!(express("app.use(3015);").is_empty());
    assert!(express("app.listen(pick(3014));").is_empty());
    assert!(express("").is_empty());
}

#[test]
fn a_port_of_a_script_and_the_one_next_js_takes_by_itself() {
    let route = (
        "app/api/a/route.ts",
        "export async function GET() { return Response.json({}); }",
    );
    let next = |scripts: &str| {
        let package = format!(r#"{{"dependencies":{{"next":"16"}},"scripts":{{{scripts}}}}}"#);
        let side = side(&[("package.json", &package), route]);
        side.services[0].ports.iter().copied().collect::<Vec<_>>()
    };
    assert_eq!(next(""), [3000]);
    assert_eq!(next(r#""dev":"next dev -p 3010""#), [3010]);
    assert_eq!(
        next(r#""dev":"next dev --port 3012","start":"PORT=3011 next start""#),
        [3011, 3012]
    );
    assert_eq!(next(r#""dev":"next dev -p""#), [3000]);
}

#[test]
fn a_port_of_another_server_in_the_package_is_not_taken() {
    let live = "function live(request) { return new Response('x'); }";
    let both = "serve({ fetch: app.fetch, port: 3000 });";
    for other in [
        "Bun.serve({ port: 9090, fetch: (request) => live(request) });",
        "Bun.serve({ port: 9090, fetch: live });",
        "serve({ port: 9090, fetch(request) { return live(request); } });",
        "Deno.serve({ port: 9090 }, live);",
        "const o = { port: 9090, fetch: live }; serve(o);",
        "serve({ port: 9090 });",
    ] {
        assert_eq!(hono(&format!("{live} {both} {other}")), [3000], "{other}");
    }
    for other in [
        "import net from 'net'; net.createServer(live).listen({ port: 9000 });",
        "import net from 'net'; net.createServer(live).listen(9000);",
        "import http from 'http'; http.createServer(live).listen(9000);",
        "import http from 'http'; http.createServer((req, res) => live(req)).listen(9000);",
        "import http from 'http'; const other = http.createServer(); other.listen(9000);",
        "metrics.listen(9000);",
        "function start(server) { server.listen(9000); } start(metrics);",
    ] {
        let said = express(&format!("{other} {live} app.listen(4000);"));
        assert_eq!(said, [4000], "{other}");
    }
}

#[test]
fn a_port_of_a_server_that_hands_its_requests_to_the_app() {
    for server in [
        "http.createServer(app).listen(4000);",
        "http.createServer((req, res) => app(req, res)).listen(4000);",
        "const server = http.createServer({ key }, app); server.listen({ port: 4000 });",
        "const server = new http.Server(app); server.listen(4000);",
        "function take(req, res) { log(req); app.handle(req, res); }
         http.createServer(take).listen(4000);",
        "function start(server) { server.listen(4000); } start(app);",
        "function start({ app: server }) { server.listen(4000); } start({ app: app });",
        "class Api { constructor() { this.app = app; } run() { this.app.listen(4000); } }",
        "class Api { constructor() { this.server = http.createServer(app); }
         run() { this.server.listen(4000); } }",
    ] {
        let said = express(&format!("import http from 'node:http'; {server}"));
        assert_eq!(said, [4000], "{server}");
    }
    for server in [
        "serve({ port: 4000, fetch: (request) => app.fetch(request, env) });",
        "serve({ port: 4000, fetch(request) { return app.fetch(request); } });",
        "import http from 'http'; import { getRequestListener } from '@hono/node-server';
         http.createServer(getRequestListener(app.fetch)).listen(4000);",
    ] {
        assert_eq!(hono(server), [4000], "{server}");
    }
    let next = "import next from 'next'; import { createServer } from 'http';
        const app = next({ dev }); const handle = app.getRequestHandler();
        app.prepare().then(() => createServer((req, res) => handle(req, res)).listen(4000));";
    let side = side(&[
        ("package.json", r#"{"dependencies":{"next":"16"}}"#),
        ("server.js", next),
        (
            "app/api/a/route.ts",
            "export async function GET() { return Response.json({}); }",
        ),
    ]);
    assert_eq!(side.services[0].ports.iter().collect::<Vec<_>>(), [&4000]);
}

#[test]
fn a_port_of_an_app_that_a_class_or_a_helper_holds() {
    for server in [
        "class Api { constructor() { this.app = app; } } const one = new Api(); one.app.listen(4000);",
        "class Api { constructor() { this.app = app; } } new Api().app.listen(4000);",
        "class Api { constructor() { this.app = app; } } const one = new Api();
         http.createServer(one.app).listen(4000);",
        "class Api { constructor() { this.server = http.createServer(app); } }
         const one = new Api(); one.server.listen(4000);",
        "function make() { return http.createServer(app); } make().listen(4000);",
        "const make = () => http.createServer(app); const server = make(); server.listen(4000);",
        "import spdy from 'spdy'; spdy.createServer({ key }, app).listen(4000);",
        "import serverless from 'serverless-http'; http.createServer(serverless(app)).listen(4000);",
    ] {
        let said = express(&format!("import http from 'node:http'; {server}"));
        assert_eq!(said, [4000], "{server}");
    }
    for other in [
        "class Api { constructor() { this.other = live; this.app = app; } } const one = new Api();
         one.other.listen(9000);",
        "class Api { constructor() { this.live = make(); } } class Two { constructor() { this.app = app; } }
         const one = new Api(); one.app.listen(9000);",
        "function make() { return http.createServer(live); } make().listen(9000);",
        "function make(on) { if (on) return http.createServer(app); return live; } make(1).listen(9000);",
        "function make() { return make(); } make().listen(9000);",
        // Nobody knows what these packages do with the app.
        "import proxy from 'some-proxy'; proxy.createServer(app).listen(9000);",
        "import wrap from 'some-wrap'; http.createServer(wrap(app)).listen(9000);",
    ] {
        let said = express(&format!("import http from 'node:http'; {other} app.listen(4000);"));
        assert_eq!(said, [4000], "{other}");
    }
}

#[test]
fn any_free_port_is_none() {
    assert!(express("app.listen(0);").is_empty());
    assert!(hono("serve({ port: 0, fetch: app.fetch });").is_empty());
}
