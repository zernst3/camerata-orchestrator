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
