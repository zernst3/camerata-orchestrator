use super::route;
use crate::client_server::fields::Fields;

fn shown(fields: &Fields) -> String {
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
            "import express from 'express'; const app = express();
             app.post('/a', asyncHandler(async (req, res) => { const { to } = req.body;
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
