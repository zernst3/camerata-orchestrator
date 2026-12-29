//! Made-up servers and what the map must say of each, in the text files of `cases`. The results
//! were judged one by one; they are no copy of what the code happened to say.

use super::{line, side};
use crate::client_server::app::tests::cases::{listed, place};
use crate::client_server::server::{BasePath, Service};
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
