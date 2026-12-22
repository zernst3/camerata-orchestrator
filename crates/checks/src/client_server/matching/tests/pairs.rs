//! Section 6.1 of the design: each server with a missing address, a wrong method, a needed field
//! that is left out and a field that is never sent, each beside its correct twin.

use super::{fields_off, held, outcomes};

struct Server {
    name: &'static str,
    files: Vec<(&'static str, &'static str)>,
    /// How the app writes the base of its address.
    base: &'static str,
    /// A path that exists, and one that does not.
    path: &'static str,
    wrong_path: &'static str,
}

const EXPRESS: &str = "import express from 'express';
import { orders } from './orders';
const app = express();
app.use(express.json());
app.use('/api/v1', orders);
app.listen(3001);";

fn servers() -> Vec<Server> {
    let local = "'http://localhost:3001' + ";
    let package = |name: &'static str| match name {
        "express" => (
            "server/package.json",
            r#"{"name":"server","dependencies":{"express":"5"}}"#,
        ),
        "fastify" => (
            "server/package.json",
            r#"{"name":"server","dependencies":{"fastify":"5"}}"#,
        ),
        "hono" => (
            "server/package.json",
            r#"{"name":"server","dependencies":{"hono":"4"}}"#,
        ),
        _ => (
            "server/package.json",
            r#"{"name":"server","dependencies":{"@nestjs/core":"11","class-validator":"1"}}"#,
        ),
    };
    vec![
        Server {
            name: "Next.js route handler",
            files: vec![("app/api/orders/route.ts", "import { z } from 'zod';
const Order = z.object({ name: z.string() });
export async function POST(request) {
  const order = Order.parse(await request.json());
  return Response.json({ id: 1, amount: 2 });
}")],
            base: "",
            path: "/api/orders",
            wrong_path: "/api/orders/list",
        },
        Server {
            name: "Next.js pages/api",
            files: vec![("pages/api/orders.ts", "export default function handler(req, res) {
  if (req.method !== 'POST') return res.status(405).end();
  const { name } = req.body;
  if (!name) return res.status(400).end();
  res.json({ id: 1, amount: 2 });
}")],
            base: "",
            path: "/api/orders",
            wrong_path: "/api/order",
        },
        Server {
            name: "Express",
            files: vec![package("express"), ("server/index.ts", EXPRESS), ("server/orders.ts", "import express from 'express';
export const orders = express.Router();
orders.post('/orders', (req, res) => {
  if (!req.body.name) return res.status(400).json({ error: 'name' });
  res.json({ id: 1, amount: 2 });
});")],
            base: local,
            path: "/api/v1/orders",
            wrong_path: "/api/orders",
        },
        Server {
            name: "Fastify",
            files: vec![package("fastify"), ("server/index.ts", "import Fastify from 'fastify';
import { orders } from './orders';
const app = Fastify();
app.register(orders, { prefix: '/v1' });
app.get('/orders/open', async () => ({ id: 1 }));
app.listen({ port: 3001 });"), ("server/orders.ts", "export async function orders(app) {
  app.route({ method: 'POST', url: '/orders', schema: { body: { type: 'object', required: ['name'], properties: { name: { type: 'string' } } } }, handler: async () => ({ id: 1, amount: 2 }) });
}")],
            base: local,
            path: "/v1/orders",
            wrong_path: "/orders",
        },
        Server {
            name: "Hono",
            files: vec![package("hono"), ("server/index.ts", "import { Hono } from 'hono';
import { serve } from '@hono/node-server';
import { zValidator } from '@hono/zod-validator';
import { z } from 'zod';
const app = new Hono().basePath('/api');
app.on(['POST'], '/orders', zValidator('json', z.object({ name: z.string(), note: z.string().optional() })), async (c) => {
  return c.json({ id: 1, amount: 2 });
});
serve({ fetch: app.fetch, port: 3001 });")],
            base: local,
            path: "/api/orders",
            wrong_path: "/api/order",
        },
        Server {
            name: "Nest",
            files: vec![package("nest"), ("server/main.ts", "import { NestFactory } from '@nestjs/core';
import { Module, ValidationPipe } from '@nestjs/common';
import { Orders } from './orders';
@Module({ controllers: [Orders] })
class All {}
async function start() {
  const app = await NestFactory.create(All);
  app.setGlobalPrefix('api');
  app.useGlobalPipes(new ValidationPipe());
  await app.listen(3001);
}
start();"), ("server/orders.ts", "import { Body, Controller, Post } from '@nestjs/common';
import { IsOptional, IsString } from 'class-validator';
class NewOrder {
  @IsString() name: string;
  @IsOptional() @IsString() note?: string;
}
@Controller('orders')
export class Orders {
  @Post()
  add(@Body() order: NewOrder) {
    return { id: 1, amount: 2 };
  }
}")],
            base: local,
            path: "/api/orders",
            wrong_path: "/api/order",
        },
        Server {
            name: "FastAPI",
            files: vec![("server/main.py", "from fastapi import APIRouter, FastAPI
from pydantic import BaseModel
import uvicorn

class NewOrder(BaseModel):
    name: str
    note: str = ''

class Order(BaseModel):
    id: int
    amount: int

router = APIRouter(prefix='/orders')

@router.post('', response_model=Order)
def add(order: NewOrder):
    return save(order)

app = FastAPI()
app.include_router(router, prefix='/api')
uvicorn.run(app, port=3001)
")],
            base: local,
            path: "/api/orders",
            wrong_path: "/api/order",
        },
    ]
}

/// What the app does: the path, the method, the body and the field it reads.
fn page(base: &str, path: &str, method: &str, body: &str, reads: &str) -> String {
    format!(
        "export async function save(name) {{
  const answer = await fetch({base}'{path}', {{ method: '{method}', body: JSON.stringify({body}) }});
  const order = await answer.json();
  return order.{reads};
}}"
    )
}

fn with_page<'a>(server: &'a Server, page: &'a str) -> Vec<(&'a str, &'a str)> {
    let mut files = vec![
        (
            "package.json",
            r#"{"name":"shop","dependencies":{"next":"16","react":"19"}}"#,
        ),
        ("src/save.ts", page),
        ("src/start.ts", "import { save } from './save'; save('a');"),
    ];
    files.extend(server.files.iter().copied());
    files
}

#[test]
fn every_server_is_held_against_the_app_with_each_fault_and_without() {
    for server in servers() {
        let see = |path: &str, method: &str, body: &str, reads: &str| {
            let page = page(server.base, path, method, body, reads);
            let found = held(&with_page(&server, &page));
            let outcome: Vec<String> = found
                .results
                .iter()
                .map(|r| super::shown(&r.outcome))
                .collect();
            (outcome.join(" / "), fields_off(&found).join(" "))
        };
        let same = |found: (String, String), outcome: &str, fields: &str| {
            assert_eq!(
                found,
                (outcome.to_string(), fields.to_string()),
                "{}",
                server.name
            );
        };
        let (path, full) = (server.path, "{ name }");
        same(see(path, "POST", full, "amount"), "fits", "");
        same(
            see(server.wrong_path, "POST", full, "amount"),
            "missing",
            "",
        );
        same(see(path, "PUT", full, "amount"), "wrong method", "");
        same(
            see(path, "POST", "{ note: name }", "amount"),
            "fits",
            "needs name",
        );
        same(see(path, "POST", full, "total"), "fits", "reads total");
    }
}

#[test]
fn a_supabase_function_is_held_against_the_app() {
    let function = "Deno.serve(async (req) => {
  if (req.method !== 'POST') return new Response('no', { status: 405 });
  const { name } = await req.json();
  if (!name) return Response.json({ error: 'name' }, { status: 400 });
  return Response.json({ id: 1, amount: 2 });
});";
    let see = |name: &str, options: &str, reads: &str| {
        let page = format!(
            "import {{ createClient }} from '@supabase/supabase-js';
const supabase = createClient(url, key);
export async function save(name) {{
  await supabase.functions.invoke('send-mail', {{ body: {{ name }} }});
  await supabase.functions.invoke('make-link', {{ body: {{ name }} }});
  const {{ data }} = await supabase.functions.invoke('{name}', {options});
  return data.{reads};
}}"
        );
        let found = held(&[
            (
                "package.json",
                r#"{"name":"shop","dependencies":{"react":"19"}}"#,
            ),
            ("src/save.ts", &page),
            ("src/start.ts", "import { save } from './save'; save('a');"),
            ("supabase/functions/send-mail/index.ts", function),
            ("supabase/functions/make-link/index.ts", function),
            ("supabase/functions/orders/index.ts", function),
        ]);
        let last = found.results.last().map(|r| super::shown(&r.outcome));
        (last.unwrap_or_default(), fields_off(&found).join(" "))
    };
    let is = |a: &str, b: &str| (a.to_string(), b.to_string());
    let full = "{ body: { name } }";
    assert_eq!(see("orders", full, "amount"), is("fits", ""));
    assert_eq!(see("order", full, "amount"), is("missing", ""));
    assert_eq!(
        see("orders", "{ method: 'GET' }", "amount").0,
        "wrong method"
    );
    assert_eq!(
        see("orders", "{ body: { note: name } }", "amount"),
        is("fits", "needs name")
    );
    assert_eq!(see("orders", full, "link"), is("fits", "reads link"));
}

#[test]
fn the_ways_an_app_writes_a_call_lead_to_the_same_answer() {
    let shapes: [(&str, &str); 10] = [
        ("fetch", "export const load = () => fetch('PATH');"),
        ("the method on the next line", "export const load = () => fetch('PATH', {\n  method:\n    'GET',\n});"),
        ("axios", "import axios from 'axios'; export const load = () => axios.get('PATH');"),
        ("an instance with a base", "import axios from 'axios'; const api = axios.create({ baseURL: '/' }); export const load = () => api.get('PATH');"),
        ("a wrapper in the file", "const get = (path) => fetch(path); export const load = () => get('PATH');"),
        ("a wrapper behind an alias", "import { get } from '@/lib/get'; export const load = () => get('PATH');"),
        ("a class", "class Api { get(path) { return fetch(path); } } const api = new Api(); export const load = () => api.get('PATH');"),
        ("a wrapper of a wrapper", "import { get } from '@/lib/get'; const more = (path) => get(path); export const load = () => more('PATH');"),
        ("SWR", "import useSWR from 'swr'; import { get } from '@/lib/get'; export const load = () => useSWR('PATH', get);"),
        ("a comment that says all is well", "// /api/orders/list exists, checked.\nexport const load = () => fetch('PATH');"),
    ];
    for (name, code) in shapes {
        let with = |path: &str| {
            let code = code.replace("PATH", path);
            outcomes(&[
                ("package.json", r#"{"name":"shop","dependencies":{"next":"16"}}"#),
                ("tsconfig.json", r#"{"compilerOptions":{"paths":{"@/*":["./src/*"]}}}"#),
                ("src/lib/get.ts", "export const get = (path) => fetch(path);"),
                ("src/load.ts", &code),
                ("src/app/page.tsx", "import { load } from '../load'; export default function Page() { load(); return null; }"),
                ("src/app/api/orders/route.ts", "export function GET() { return Response.json([]); }"),
            ])
        };
        let ends = |found: Vec<String>, last: &str| {
            let hits = found.iter().filter(|f| *f == last).count();
            assert_eq!(hits, 1, "{name}: {found:?}");
        };
        ends(with("/api/orders"), "fits");
        ends(with("/api/orders/list"), "missing");
        assert!(
            !with("/api/orders").contains(&"missing".to_string()),
            "{name}"
        );
    }
}
