//! Made-up servers and what the map must say of each, in the text files of `cases`. The results
//! were judged one by one; they are no copy of what the code happened to say. What is known to be
//! wrong stands under "Wrong today", with what is true.

use super::{line, side};
use crate::client_server::app::tests::cases::{listed, place};
use crate::client_server::server::{BasePath, Route, Service};
use crate::ends_shared::{assert_apps, assert_rows};

/// `server.ts:3 POST /a needs[x] gives[y +]` for each address, then what opens the server and
/// what is sent elsewhere.
fn addresses(service: &Service) -> String {
    let mut out = String::new();
    for route in &service.routes {
        let needs = listed("needs", &route.needs);
        let gives = listed("gives", &route.gives);
        out += &format!("{} {}{needs}{gives}\n", place(&route.place), line(route));
    }
    for open in &service.opens {
        let at = open.place.as_ref().map_or(String::new(), place);
        out += &format!("{at} open {}: {:?}", open.below.shown(), open.why);
        if !open.except.is_empty() {
            out += &format!(" but {:?}", open.except);
        }
        out += "\n";
    }
    for rewrite in &service.rewrites {
        let at = place(&rewrite.place);
        let sometimes = if rewrite.conditional { " at times" } else { "" };
        let (from, to) = (&rewrite.source, &rewrite.destination);
        out += &format!("{at} rewrites {from} to {to:?}{sometimes}\n");
    }
    out
}

/// `Express in "api" on 3000`.
fn name(service: &Service) -> String {
    let names: Vec<&str> = service.frameworks.iter().map(|f| f.name()).collect();
    let mut out = format!("{} in {:?}", names.join(" and "), service.folder);
    let ports: Vec<String> = service.ports.iter().map(u16::to_string).collect();
    if !ports.is_empty() {
        out += &format!(" on {}", ports.join(" "));
    }
    if service.base_path != BasePath::None {
        out += &format!(" below {:?}", service.base_path);
    }
    out
}

/// All the map says of the servers of a repository.
fn said(files: &[(&str, &str)]) -> String {
    let side = side(files);
    let services = side.services.iter();
    let mut out: String = services
        .map(|s| format!("{}\n{}", name(s), addresses(s)))
        .collect();
    for other in &side.others {
        out += &format!("other server {other:?}\n");
    }
    out
}

#[test]
fn frameworks() {
    assert_apps(include_str!("cases/frameworks.txt"), said);
}

#[test]
fn servers_that_are_not_read() {
    assert_apps(include_str!("cases/other_servers.txt"), said);
}

/// What the map says of `code` in front of the route of `server`, which alone reads as `alone`.
fn in_front(code: &str, server: [&str; 2], alone: &str) -> String {
    let source = format!("{} {code}\n{}", server[0], server[1]);
    let side = side(&[("server.ts", &source)]);
    assert_eq!(side.services.len(), 1, "{code}: {side:#?}");
    let said = addresses(&side.services[0]);
    let lines: Vec<&str> = said
        .lines()
        .map(|l| l.split_once(' ').map_or(l, |(_, rest)| rest))
        .map(|l| if l == alone { "same" } else { l })
        .collect();
    lines.join("; ")
}

#[test]
fn in_front_of_a_route_of_express() {
    let server = [
        "import express from 'express'; const app = express(); app.use(express.json());",
        "app.post('/x', (req, res) => {
            if (!req.body.a) return res.status(400).end();
            res.json({ b: 1 });
        });",
    ];
    assert_rows(include_str!("cases/in_front_of_express.txt"), |code| {
        in_front(code, server, "POST /x needs[a] gives[b]")
    });
}

#[test]
fn in_front_of_a_route_of_hono() {
    let server = [
        "import { Hono } from 'hono'; const app = new Hono();",
        "app.post('/x', async (c) => {
            const q = await c.req.json();
            if (!q.a) return c.json({}, 400);
            return c.json({ b: 1 });
        });
        export default app;",
    ];
    assert_rows(include_str!("cases/in_front_of_hono.txt"), |code| {
        in_front(code, server, "POST /x needs[+] gives[b]")
    });
}

#[test]
fn in_front_of_a_route_of_fastify() {
    let server = [
        "import Fastify from 'fastify'; const app = Fastify();",
        "app.post('/x', async (request, reply) => {
            if (!request.body.a) return reply.code(400).send();
            return { b: 1 };
        });",
    ];
    assert_rows(include_str!("cases/in_front_of_fastify.txt"), |code| {
        in_front(code, server, "POST /x needs[a] gives[b]")
    });
}

/// The addresses of the only service, without their places. `skip` starts a line that belongs to
/// a file which stands there for every row.
fn without_places(files: &[(&str, &str)], skip: &str) -> String {
    let side = side(files);
    assert_eq!(side.services.len(), 1, "{side:#?}");
    let said = addresses(&side.services[0]);
    let lines: Vec<&str> = said
        .lines()
        .filter(|l| skip.is_empty() || !l.starts_with(skip))
        .map(|l| l.split_once(' ').map_or(l, |(_, rest)| rest))
        .collect();
    if lines.is_empty() {
        return "nothing".to_string();
    }
    lines.join("; ")
}

const NEXT: (&str, &str) = ("package.json", r#"{"dependencies":{"next":"16"}}"#);

#[test]
fn methods_a_handler_answers() {
    assert_rows(
        include_str!("cases/methods_a_handler_answers.txt"),
        |body| {
            let source = format!("export default async function handler(req, res) {{ {body} }}");
            let said = without_places(&[NEXT, ("pages/api/a.ts", &source)], "");
            let (methods, _) = said.split_once(" /api/a").expect("the only address");
            methods.to_string()
        },
    );
}

#[test]
fn a_middleware_of_next_js() {
    let route = (
        "app/api/a/route.ts",
        "export async function GET() { return Response.json({ a: 1 }); }",
    );
    assert_rows(include_str!("cases/middleware_of_next.txt"), |code| {
        let source = format!("import {{ NextResponse }} from 'next/server'; {code}");
        let files = [NEXT, ("middleware.ts", &source), route];
        without_places(&files, route.0).replace(": Rewrites", "")
    });
}

/// Each section of the rows starts with the name of a framework. `source` makes a file of it.
fn by_framework(text: &str, source: fn(&str, &str) -> String, tidy: fn(String) -> String) {
    let mut sections = text.trim_end().split("\n\n");
    let about = sections.next().unwrap_or_default();
    for section in sections {
        let (name, rows) = section.split_once('\n').expect("a name and rows");
        let name = name.trim_start_matches("# ");
        assert_rows(&format!("{about} {name}\n\n{rows}\n"), |code| {
            tidy(without_places(&[("server.ts", &source(name, code))], ""))
        });
    }
}

/// A server called `app`, and an empty handler for it.
fn started(framework: &str) -> (&'static str, &'static str) {
    match framework {
        "express" => (
            "import express from 'express'; const app = express();",
            "(req, res) => res.end()",
        ),
        "fastify" => (
            "import Fastify from 'fastify'; const app = Fastify();",
            "async () => 1",
        ),
        "hono" => (
            "import { Hono } from 'hono'; const app = new Hono(); export default app;",
            "(c) => c.text('')",
        ),
        other => panic!("{other} is no framework"),
    }
}

/// What the rows say beside the route that every server has.
fn beside_the_route(said: String) -> String {
    let more: Vec<&str> = said
        .split("; ")
        .filter(|l| *l != "GET /a gives[+]")
        .collect();
    or_nothing(&more.join("; ").replace(" gives[+]", ""))
}

#[test]
fn patterns() {
    by_framework(
        include_str!("cases/patterns.txt"),
        |framework, pattern| {
            let (start, handler) = started(framework);
            let pattern = pattern.replace('\\', "\\\\");
            format!("{start} app.get('{pattern}', {handler});")
        },
        |said| said.replace("GET ", "").replace(" gives[+]", ""),
    );
}

#[test]
fn registrations() {
    by_framework(
        include_str!("cases/registrations.txt"),
        |framework, line| {
            let (start, handler) = started(framework);
            format!("{start} app.get('/a', {handler}); {line}")
        },
        beside_the_route,
    );
}

#[test]
fn ways_to_make_a_server() {
    by_framework(
        include_str!("cases/made_servers.txt"),
        |framework, made| {
            let (_, handler) = started(framework);
            format!(
                "import {{ Hono }} from 'hono'; import Fastify, {{ fastify }} from 'fastify';
                 const app = {made}; app.get('/a', {handler}); export default app;"
            )
        },
        beside_the_route,
    );
}

#[test]
fn files_of_next_js() {
    const HANDLER: &str = "export function GET() { return Response.json({}); }";
    const API: &str = "export default function run(req, res) { res.json({}); }";
    let first = ("app/api/z/route.ts", HANDLER);
    assert_rows(include_str!("cases/files_of_next.txt"), |path| {
        let handler = if path.contains("pages/") {
            API
        } else {
            HANDLER
        };
        let said = without_places(&[NEXT, first, (path, handler)], first.0);
        said.replace("GET ", "").replace(" gives[+]", "")
    });
}

/// The only route of a server.
fn only(files: &[(&str, &str)]) -> Route {
    let side = side(files);
    let routes: Vec<&Route> = side.services.iter().flat_map(|s| &s.routes).collect();
    assert_eq!(routes.len(), 1, "{side:#?}");
    routes[0].clone()
}

fn or_nothing(fields: &str) -> String {
    match fields.trim() {
        "" => "nothing".to_string(),
        fields => fields.to_string(),
    }
}

/// `needs[a] gives[b]`.
fn both(route: &Route) -> String {
    let needs = listed("needs", &route.needs);
    or_nothing(&(needs + &listed("gives", &route.gives)))
}

const EXPRESS: &str = "import express from 'express'; import { z } from 'zod';
    import * as y from 'yup'; const app = express(); app.use(express.json());";

#[test]
fn fields_a_handler_of_express_needs() {
    let needs = |source: &str| {
        let route = only(&[("server.ts", source)]);
        or_nothing(listed("", &route.needs).trim().trim_matches(['[', ']']))
    };
    assert_rows(include_str!("cases/fields_a_handler_needs.txt"), |body| {
        needs(&format!(
            "{EXPRESS} app.post('/x', async (req, res, next) => {{ {body} }});"
        ))
    });
    assert_rows(include_str!("cases/fields_of_a_zod_object.txt"), |schema| {
        needs(&format!(
            "{EXPRESS} const s = {schema};
             app.post('/x', (req, res) => {{ s.parse(req.body); res.json({{}}); }});"
        ))
    });
}

#[test]
fn fields_a_handler_of_express_gives() {
    assert_rows(include_str!("cases/fields_a_handler_gives.txt"), |body| {
        let source = format!("{EXPRESS} app.get('/x', async (req, res) => {{ {body} }});");
        let route = only(&[("server.ts", &source)]);
        or_nothing(listed("", &route.gives).trim().trim_matches(['[', ']']))
    });
}

#[test]
fn fields_of_a_web_handler() {
    assert_rows(include_str!("cases/fields_of_a_web_handler.txt"), |body| {
        let source = format!(
            "import {{ NextResponse }} from 'next/server'; import {{ z }} from 'zod';
             import {{ StatusCodes }} from 'http-status-codes';
             export async function POST(request, context) {{ {body} }}"
        );
        both(&only(&[NEXT, ("app/x/route.ts", &source)]))
    });
}

#[test]
fn fields_of_a_hono_handler() {
    assert_rows(include_str!("cases/fields_of_a_hono_handler.txt"), |code| {
        let source = format!(
            "import {{ Hono }} from 'hono'; import {{ validator }} from 'hono/validator';
             import {{ zValidator }} from '@hono/zod-validator'; import {{ z }} from 'zod';
             const app = new Hono(); app.post('/x', {code}); export default app;"
        );
        both(&only(&[("server.ts", &source)]))
    });
}

#[test]
fn fields_of_a_fastify_schema() {
    assert_rows(
        include_str!("cases/fields_of_a_fastify_schema.txt"),
        |schema| {
            let source = format!(
                "import Fastify from 'fastify'; const app = Fastify();
                 app.post('/x', {{ schema: {schema} }}, async (request, reply) => load());"
            );
            both(&only(&[("server.ts", &source)]))
        },
    );
}
