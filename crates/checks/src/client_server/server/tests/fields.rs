use super::route;
use crate::client_server::fields::Fields;

pub(super) fn shown(fields: &Fields) -> String {
    let names: Vec<&str> = fields.names.iter().map(String::as_str).collect();
    let more = if fields.complete { "" } else { " and more" };
    format!("{}{more}", names.join(" "))
}

fn next(source: &str) -> (String, String) {
    let route = route(&[
        ("package.json", r#"{"dependencies":{"next":"16"}}"#),
        ("app/api/a/route.ts", source),
    ]);
    (shown(&route.needs), shown(&route.gives))
}

fn server(source: &str) -> (String, String) {
    let route = route(&[("server.ts", source)]);
    (shown(&route.needs), shown(&route.gives))
}

#[test]
fn a_checked_body_needs_what_the_schema_needs() {
    assert_eq!(
        next(
            "import { z } from 'zod'; const Body = z.object({ name: z.string().min(1),
             note: z.string().optional(), size: z.number().default(1) });
             export async function POST(request) { const body = Body.parse(await request.json());
             return Response.json({ id: 1, name: body.name }); }"
        ),
        ("name".to_string(), "id name".to_string())
    );
}

#[test]
fn a_guard_makes_a_field_needed_and_reading_it_does_not() {
    assert_eq!(
        next(
            "export async function POST(request) { const { name, note } = await request.json();
             if (!name) return NextResponse.json({ error: 'x' }, { status: 400 });
             if (!note) log('none'); return NextResponse.json({ ok: true }); }"
        ),
        ("name".to_string(), "ok".to_string())
    );
}

#[test]
fn what_is_handed_on_or_spread_is_not_shown_whole() {
    assert_eq!(
        next(
            "export async function POST(request) { const body = await request.json();
             const row = await save(body); return Response.json({ ...row, ok: true }); }"
        ),
        (" and more".to_string(), "ok and more".to_string())
    );
    let (_, gives) = next("export async function GET() { return Response.json(await load()); }");
    assert_eq!(gives, " and more");
}

#[test]
fn express_answers_and_wrapped_handlers_are_read() {
    assert_eq!(
        server(
            "import express from 'express'; import asyncHandler from 'express-async-handler';
             const app = express(); app.post('/a', asyncHandler(async (req, res) => { const { to } = req.body;
             if (!to) return res.status(400).json({ error: 'to' }); res.status(201).json({ id: 1 }); }));"
        ),
        ("to".to_string(), "id".to_string())
    );
}

#[test]
fn fastify_schemas_and_hono_validators_are_read() {
    assert_eq!(
        server(
            "import fastify from 'fastify'; const app = fastify();
             app.post('/a', { schema: { body: { type: 'object', required: ['name'], properties: {} },
             response: { 200: { type: 'object', properties: { id: {} } } } } }, async () => load());"
        ),
        ("name".to_string(), "id".to_string())
    );
    assert_eq!(
        server(
            "import { Hono } from 'hono'; import { zValidator } from '@hono/zod-validator';
             import { z } from 'zod'; const app = new Hono();
             app.post('/a', zValidator('json', z.object({ name: z.string() })), (c) => c.json({ id: 1 }));
             export default app;"
        ),
        ("name".to_string(), "id".to_string())
    );
}

#[test]
fn a_response_that_is_handed_on_is_followed_or_makes_the_answer_not_whole() {
    let app = |source: &str| {
        server(&format!(
            "import express from 'express'; const app = express(); {source}"
        ))
        .1
    };
    assert_eq!(
        app(
            "app.get('/a', (req, res) => { if (x) return res.status(405).json({ error: 1 });
             one(req, res); }); function one(req, res) { res.json({ data: 1 }); }"
        ),
        "data"
    );
    assert_eq!(
        app("app.get('/a', (req, res) => { if (x) return res.json({ kept: 1 }); load(res); });"),
        "kept and more"
    );
    assert_eq!(
        app("app.get('/a', (req, res) => { if (x) return res.json({ kept: 1 }); res.respond({ b: 1 }); });"),
        "kept and more"
    );
    assert_eq!(
        app("app.get('/a', (req, res) => { res.set('x', 'y').status(200).json({ kept: 1 }); });"),
        "kept"
    );
    assert_eq!(
        next(
            "export async function GET(request) { if (x) return Response.json({ a: 1 });
             return other(request); }"
        )
        .1,
        "a and more"
    );
}

#[test]
fn an_answer_in_a_name_is_whole_until_something_may_change_it() {
    let gives = |change: &str| {
        server(&format!(
            "import express from 'express';\nconst app = express();\n\
             app.get('/a', (req, res) => {{ const b = {{ a: 1 }}; {change} res.status(200).json(b); }});\n\
             app.listen(3000);\n"
        ))
        .1
    };
    assert_eq!(gives(""), "a");
    assert_eq!(gives("console.log(b);"), "a");
    assert_eq!(gives("if (req.x) return res.json(b);"), "a", "given twice");
    assert_eq!(gives("fill(b);"), "a and more");
    assert_eq!(gives("b.c = 1;"), "a and more");
}

/// What a POST handler of Next.js with this body needs.
fn needs(before: &str, body: &str) -> String {
    next(&format!(
        "import {{ z }} from 'zod'; {before} export async function POST(request) {{ {body}
         return Response.json({{ ok: 1 }}); }}"
    ))
    .0
}

#[test]
fn a_field_a_request_may_do_without_is_not_needed() {
    const NO: &str = "return Response.json({}, { status: 400 });";
    for (body, needed) in [
        (format!("const {{ email, phone }} = await request.json(); if (!email && !phone) {NO}"), " and more"),
        (format!("const {{ type, card }} = await request.json(); if (type === 'card' && !card) {NO}"), " and more"),
        (format!("const {{ type, card }} = await request.json(); if (type === 'card') {{ if (!card) {NO} }}"), ""),
        (format!("let {{ size }} = await request.json(); size = size || 10; if (!size) {NO}"), " and more"),
        (format!("const {{ size = 10 }} = await request.json(); if (!size) {NO}"), ""),
        (format!("const body = await request.json(); body.size ??= 10; if (!body.size) {NO}"), " and more"),
        (format!("const body = await request.json(); fill(body); if (!body.size) {NO}"), " and more"),
        (format!("const {{ draft, title }} = await request.json(); if (draft) return Response.json({{ ok: 1 }}); if (!title) {NO}"), " and more"),
        ("const { name } = await request.json(); if (!name) { log(400); }".to_string(), ""),
        ("const { user: { name } } = await request.json(); if (!name) return no();".to_string(), " and more"),
        (format!("try {{ const {{ a }} = await request.json(); if (!a) throw new Error('a'); }} catch {{ return Response.json({{ ok: 1 }}); }} if (x) {NO}"), " and more"),
    ] {
        assert_eq!(needs("", &body), needed, "{body}");
    }
    for (body, needed) in [
        (format!("const {{ email, phone }} = await request.json(); if (!email || !phone) {NO}"), "email phone"),
        (format!("const {{ email, phone }} = await request.json(); if (!(email && phone)) {NO}"), "email phone"),
        (format!("const {{ mail: email }} = await request.json(); if (!email) {NO}"), "mail"),
        (format!("const body = await request.json(); if (body.size === undefined) {NO} body.size = 1;"), "size"),
        (format!("const {{ items }} = await request.json(); if (!Array.isArray(items)) {NO}"), "items"),
        ("const { a } = await request.json(); if (!a) throw new Error('a');".to_string(), "a"),
    ] {
        assert_eq!(needs("", &body), needed, "{body}");
    }
}

#[test]
fn a_schema_needs_what_it_refuses_a_request_without() {
    let of = |schema: &str| {
        needs(
            &format!(
                "const base = z.object({{ a: z.string(), b: z.string() }}); const Body = {schema};"
            ),
            "const body = Body.parse(await request.json());",
        )
    };
    for (schema, needed) in [
        ("base", "a b"),
        ("base.extend({ a: z.string().optional() })", "b"),
        ("base.extend({ c: z.number() })", "a b c"),
        ("base.partial().extend({ c: z.number() })", "c"),
        ("base.partial({ a: true })", " and more"),
        ("base.omit({ a: true })", " and more"),
        ("base.extend({ c: z.coerce.string() })", "a b"),
        (
            "base.extend({ c: z.string().or(z.undefined()) })",
            "a b and more",
        ),
        ("base.extend({ ...more })", " and more"),
    ] {
        assert_eq!(of(schema), needed, "{schema}");
    }
    assert_eq!(
        needs(
            "import * as y from 'yup'; const Body = y.object({ a: y.string() });",
            "const body = Body.parse(await request.json());"
        ),
        " and more",
        "another package lets every field be left out"
    );
    let checked = |after: &str| {
        needs(
            "const Body = z.object({ a: z.string() });",
            &format!("const body = await request.json(); const r = Body.safeParse(body); {after}"),
        )
    };
    assert_eq!(
        checked("if (!r.success) return Response.json({}, { status: 400 });"),
        "a"
    );
    assert_eq!(checked("const data = r.success ? r.data : {};"), "");
}

#[test]
fn a_field_of_a_fastify_schema_with_a_default_is_filled_in() {
    let of = |options: &str| {
        server(&format!(
            "import fastify from 'fastify'; const app = fastify();
             app.post('/a', {{ {options} }}, async () => load());"
        ))
    };
    let body = "schema: { body: { type: 'object', required: ['a', 'b'],
        properties: { a: { type: 'string', default: 'x' }, b: { type: 'string' } } } }";
    assert_eq!(of(body).0, "b");
    assert_eq!(
        of(&format!("attachValidation: true, {body}")).0,
        " and more"
    );
    let gives = |response: &str| of(&format!("schema: {{ response: {{ {response} }} }}")).1;
    assert_eq!(
        gives("200: { type: 'object', properties: { id: {} } }"),
        "id"
    );
    assert_eq!(
        gives(
            "200: { type: 'object', properties: { id: {} } }, 201: { type: 'object', properties: { at: {} } }"
        ),
        "at id and more"
    );
    assert_eq!(
        gives("200: { type: 'object', properties: { id: {} }, additionalProperties: true }"),
        "id and more"
    );
}

#[test]
fn an_answer_counts_whatever_the_response_is_called_and_unless_it_is_an_error() {
    let app = |source: &str| {
        server(&format!(
            "import express from 'express'; const app = express(); {source}"
        ))
        .1
    };
    assert_eq!(
        app("function ok(r, body) { r.json({ data: body }); }
             app.get('/a', (req, res) => { if (x) return res.json({ a: 1 }); ok(res, load()); });"),
        "a data"
    );
    assert_eq!(
        app("app.get('/a', (request, out) => { out.json({ a: 1 }); });"),
        "a"
    );
    assert_eq!(
        app("app.get('/a', (req, res) => { res.status(ok ? 200 : 500).json({ a: 1 }); });"),
        "a and more"
    );
    assert_eq!(
        app("app.get('/a', (req, res) => { if (x) return res.json({ a: 1 }); res.status(500).json({ e: 1 }); });"),
        "a"
    );
    let web = |source: &str| next(&format!("export async function GET(r) {{ {source} }}")).1;
    assert_eq!(
        web("if (r.fast) return Response.json({ a: 1 });
             return Response.json({ a: 1, b: 2 }, { status: r.ok ? 200 : 500 });"),
        "a b and more"
    );
    assert_eq!(
        web("if (r.fast) return Response.json({ a: 1 });
             return Response.json({ b: 2 }, { status: 200, headers: { 'x-size': 500 } });"),
        "a b"
    );
    assert_eq!(
        web("if (r.fast) return Response.json({ a: 1 }); return Response.json({ b: 2 }, { status: 500 });"),
        "a"
    );
}

/// The names that `GET /orders/:id` gives, with its handler in a file of its own.
fn given_by_a_controller(routes: &str, controller: &str) -> String {
    let routes =
        format!("const router = require('express').Router(); {routes} module.exports = router;");
    let found = route(&[
        (
            "index.js",
            "const express = require('express'); const app = express();
             app.use(require('./routes/orders')); app.listen(3000);",
        ),
        ("routes/orders.js", &routes),
        ("controllers/orders.js", controller),
    ]);
    format!("{:?}", found.gives)
}

#[test]
fn a_handler_in_a_controller_is_read_in_every_way_of_writing_one() {
    const BODY: &str = "async (req, res) => { const o = await find(req.params.id);
        res.json({ id: o.id, dueDate: o.due }); };";
    const CLASS: &str =
        "class Orders { async show(req, res) { const o = await this.db.find(req.params.id);
        res.json({ id: o.id, dueDate: o.due }); } }";
    let whole = "const orders = require('../controllers/orders'); ";
    let one = "const { show } = require('../controllers/orders'); ";
    let direct = given_by_a_controller(
        &format!("{one} router.get('/orders/:id', show);"),
        &format!("const show = {BODY} module.exports = {{ show }};"),
    );
    assert!(direct.contains("dueDate"), "{direct}");
    let mut wrong = Vec::new();
    for (routes, controller) in [
        (
            format!("{whole} router.get('/orders/:id', orders.show);"),
            format!("exports.show = {BODY}"),
        ),
        (
            format!("{one} router.get('/orders/:id', show);"),
            format!("exports.show = {BODY}"),
        ),
        (
            format!("{whole} router.get('/orders/:id', orders.show);"),
            format!("module.exports.show = {BODY}"),
        ),
        (
            format!("{whole} router.get('/orders/:id', orders.show.bind(orders));"),
            format!("{CLASS} module.exports = new Orders();"),
        ),
        (
            format!("{whole} router.get('/orders/:id', orders.show);"),
            format!("{CLASS} module.exports = new Orders();"),
        ),
        (
            "const Orders = require('../controllers/orders'); const orders = new Orders();
             router.get('/orders/:id', (req, res) => orders.show(req, res));"
                .to_string(),
            format!("{CLASS} module.exports = Orders;"),
        ),
    ] {
        let given = given_by_a_controller(&routes, &controller);
        if given != direct {
            wrong.push(format!("{routes} | {controller}: {given}"));
        }
    }
    assert!(wrong.is_empty(), "{direct}\n{}", wrong.join("\n"));
}
