//! Which part uses which: a screen and the address it calls, an address and the services it uses.

use camerata_api_types::system_map::PartKind;

use super::{linked, map_of, named, open_ends};

const NEXT: (&str, &str) = (
    "package.json",
    r#"{ "dependencies": { "next": "15", "stripe": "17", "@supabase/supabase-js": "2" } }"#,
);

#[test]
fn a_screen_calls_an_address_that_uses_the_payment_service() {
    let map = map_of(&[
        NEXT,
        (
            "app/checkout/page.tsx",
            "import { PayButton } from '../../components/PayButton';\n\
             export default function Checkout() {\n  return <main><PayButton /></main>;\n}",
        ),
        (
            "components/PayButton.tsx",
            "'use client';\nexport function PayButton() {\n  async function pay() {\n    \
             await fetch('/api/checkout', { method: 'POST' });\n  }\n  \
             return <button onClick={pay}>Pay</button>;\n}",
        ),
        (
            "lib/stripe.ts",
            "import Stripe from 'stripe';\nexport const stripe = new Stripe(process.env.KEY!);",
        ),
        (
            "app/api/checkout/route.ts",
            "import { stripe } from '../../../lib/stripe';\nimport { receipt } from '../../../lib/mail';\n\
             export async function POST() {\n  await stripe.charges.create({ amount: 1 });\n  \
             await receipt();\n}\nexport async function GET() {}",
        ),
        (
            "lib/mail.ts",
            "import { Resend } from 'resend';\nconst resend = new Resend('x');\n\
             export async function receipt() {\n  await resend.emails.send({ to: 'a' });\n}",
        ),
    ]);
    assert_eq!(
        named(&map, PartKind::Endpoint),
        [
            "GET /api/checkout @ app/api/checkout/route.ts:7",
            "POST /api/checkout @ app/api/checkout/route.ts:3",
        ]
    );
    assert_eq!(
        linked(&map),
        [
            "/checkout calls POST /api/checkout @ components/PayButton.tsx:4 derived",
            "POST /api/checkout calls Resend @ lib/mail.ts:4 derived",
            "POST /api/checkout calls Stripe @ app/api/checkout/route.ts:4 exact",
        ]
    );
    assert_eq!(open_ends(&map), [""; 0]);
}

#[test]
fn the_ways_a_component_reaches_its_code_are_followed() {
    let map = map_of(&[
        NEXT,
        (
            "app/page.tsx",
            "import dynamic from 'next/dynamic';\nimport { useSave } from '../lib/save';\n\
             import * as ui from '../ui';\nimport { signUp } from '../lib/actions';\n\
             const Late = dynamic(() => import('../ui/Late'));\n\
             const Named = dynamic(() => import('../ui/Named').then((m) => m.Named));\n\
             export default function Home() {\n  const save = useSave();\n  \
             return <form action={signUp}><ui.Kept.Panel /><Late /><Named /></form>;\n}",
        ),
        ("lib/save.ts", "export function useSave() {\n  return () => fetch('/api/a');\n}"),
        ("lib/actions.ts", "'use server';\nexport async function signUp() {\n  await fetch('https://b.example/x');\n}"),
        ("ui/index.ts", "import { Panel } from './Panel';\nexport const Kept = { Panel };"),
        ("ui/Panel.tsx", "import { memo } from 'react';\nexport const Panel = memo(function P() {\n  fetch('/api/c');\n  return null;\n});"),
        ("ui/Late.tsx", "export default class Late {\n  render() {\n    fetch('/api/d');\n  }\n}"),
        ("ui/Named.tsx", "export function Named() {\n  fetch('/api/e');\n}"),
        ("app/api/a/route.ts", "export function GET() {}"),
        ("app/api/c/route.ts", "export function GET() {}"),
        ("app/api/d/route.ts", "export function GET() {}"),
        ("app/api/e/route.ts", "export function GET() {}"),
    ]);
    assert_eq!(
        linked(&map),
        [
            "/ calls GET /api/a @ lib/save.ts:2 derived",
            "/ calls GET /api/c @ ui/Panel.tsx:3 derived",
            "/ calls GET /api/d @ ui/Late.tsx:3 derived",
            "/ calls GET /api/e @ ui/Named.tsx:2 derived",
            "/ calls b.example @ lib/actions.ts:3 derived",
        ]
    );
}

#[test]
fn the_frame_around_a_page_belongs_to_every_page_below_it() {
    let map = map_of(&[
        NEXT,
        (
            "app/layout.tsx",
            "export default function L() {\n  fetch('/api/me');\n}",
        ),
        ("app/page.tsx", "export default function A() {}"),
        ("app/shop/page.tsx", "export default function B() {}"),
        (
            "app/shop/layout.tsx",
            "export default function S() {\n  fetch('/api/cart');\n}",
        ),
        ("app/api/me/route.ts", "export function GET() {}"),
        ("app/api/cart/route.ts", "export function GET() {}"),
    ]);
    assert_eq!(
        linked(&map),
        [
            "/ calls GET /api/me @ app/layout.tsx:2 derived",
            "/shop calls GET /api/cart @ app/shop/layout.tsx:2 derived",
            "/shop calls GET /api/me @ app/layout.tsx:2 derived",
        ]
    );
}

#[test]
fn an_address_built_at_run_time_is_not_determined() {
    let map = map_of(&[
        NEXT,
        (
            "app/page.tsx",
            "export default function Home({ url, id }) {\n  fetch(url);\n  \
             fetch(`${process.env.NEXT_PUBLIC_API}/orders`);\n  fetch('/api/none');\n  \
             fetch(`/api/orders/${id}`);\n  fetch('/api/orders/1', { method: pick() });\n}",
        ),
        (
            "app/api/orders/[id]/route.ts",
            "export function GET() {}\nexport function DELETE() {}",
        ),
    ]);
    assert_eq!(
        linked(&map),
        ["/ calls GET /api/orders/{value} @ app/page.tsx:5 exact"]
    );
    assert_eq!(
        open_ends(&map),
        [
            "address_built_at_run_time calls endpoint - @ app/page.tsx:2 x1",
            "base_address_not_shown calls endpoint NEXT_PUBLIC_API /orders @ app/page.tsx:3 x1",
            "action_not_shown calls endpoint /api/orders/1 @ app/page.tsx:6 x1",
            "no_code_for_target calls endpoint GET /api/none @ app/page.tsx:4 x1",
        ]
    );
}

#[test]
fn a_call_goes_to_the_one_server_that_answers_it() {
    let api = "import express from 'express';\nconst app = express();\n";
    let map = map_of(&[
        ("web/package.json", r#"{ "name": "web", "dependencies": { "next": "15" } }"#),
        (
            "web/app/page.tsx",
            "export default function Home() {\n  fetch(`${process.env.API_URL}/orders`);\n  \
             fetch('http://localhost:4001/health');\n  fetch(`${process.env.API_URL}/health`);\n}",
        ),
        ("a/package.json", r#"{ "name": "a", "dependencies": { "express": "5" } }"#),
        ("b/package.json", r#"{ "name": "b", "dependencies": { "express": "5" } }"#),
        (
            "a/index.js",
            &format!("{api}app.get('/orders', (req, res) => res.json([]));\napp.get('/health', ok);\nfunction ok() {{}}\napp.listen(4000);"),
        ),
        (
            "b/index.js",
            &format!("{api}app.get('/health', (req, res) => res.json({{}}));\napp.listen(4001);"),
        ),
    ]);
    assert_eq!(
        linked(&map),
        [
            "/ calls GET /health @ web/app/page.tsx:3 derived",
            "/ calls GET /orders @ web/app/page.tsx:2 derived",
        ]
    );
    let parts = map.parts_by_id();
    let health = map.links.iter().find(|l| l.at.line == 3).unwrap();
    assert_eq!(parts[&health.to].at.path, "b/index.js");
    assert_eq!(
        open_ends(&map),
        ["more_than_one_fits calls endpoint GET /health @ web/app/page.tsx:4 x1"]
    );
}

#[test]
fn a_host_is_named_by_the_company_or_as_it_is_written_and_never_with_a_key() {
    let map = map_of(&[
        NEXT,
        (
            "app/api/x/route.ts",
            "export async function GET() {\n  await fetch('https://api.stripe.com/v1/charges');\n  \
             await fetch('https://user:pass9@api.paylane.example:8443/v1?key=abc123');\n  \
             await fetch('https://eu.api.mailgun.net/v3');\n}",
        ),
    ]);
    assert_eq!(
        linked(&map),
        [
            "GET /api/x calls Mailgun @ app/api/x/route.ts:4 exact",
            "GET /api/x calls Stripe @ app/api/x/route.ts:2 exact",
            "GET /api/x calls api.paylane.example @ app/api/x/route.ts:3 exact",
        ]
    );
    let saved = serde_json::to_string(&map).unwrap();
    for secret in ["pass9", "abc123", "user"] {
        assert!(!saved.contains(secret), "{secret}");
    }
}

#[test]
fn a_webhook_handles_what_the_service_sends() {
    let map = map_of(&[
        NEXT,
        (
            "app/api/hooks/route.ts",
            "import Stripe from 'stripe';\nconst stripe = new Stripe('k');\n\
             export async function POST(req) {\n  \
             const event = stripe.webhooks.constructEvent(await req.text(), 's', 't');\n}",
        ),
    ]);
    assert_eq!(
        linked(&map),
        ["POST /api/hooks handles Stripe @ app/api/hooks/route.ts:4 exact"]
    );
}

#[test]
fn a_use_that_no_part_reaches_is_said() {
    let map = map_of(&[
        NEXT,
        ("app/page.tsx", "export default function Home() {}"),
        (
            "scripts/pay.ts",
            "import Stripe from 'stripe';\nconst stripe = new Stripe('k');\n\
             async function main() {\n  await stripe.charges.list();\n  await fetch(process.argv[2]);\n}\nmain();",
        ),
        ("lib/idle.ts", "import { Resend } from 'resend';\nexport const mail = new Resend('k');"),
    ]);
    assert_eq!(linked(&map), [""; 0]);
    assert_eq!(
        open_ends(&map),
        [
            "address_built_at_run_time calls endpoint - @ scripts/pay.ts:5 x1",
            "action_not_shown calls outside_service - @ lib/idle.ts:1 x1",
            "caller_not_shown calls outside_service - @ scripts/pay.ts:4 x1",
        ]
    );
    let known = |n: &&camerata_api_types::system_map::NotDetermined| n.part.is_some();
    assert_eq!(map.not_determined.iter().filter(known).count(), 2);
}

#[test]
fn two_functions_that_call_each_other_end() {
    let map = map_of(&[
        NEXT,
        (
            "app/api/x/route.ts",
            "export async function GET() { a(1); }\nfunction a(n) { b(n); }\n\
             function b(n) { a(n);\n  fetch('https://x.example'); }",
        ),
    ]);
    assert_eq!(
        linked(&map),
        ["GET /api/x calls x.example @ app/api/x/route.ts:4 derived"]
    );
}

#[test]
fn the_connections_of_python_code_are_said_to_be_not_read() {
    let map = map_of(&[
        ("requirements.txt", "fastapi\nstripe\n"),
        ("main.py", "import stripe\nfrom fastapi import FastAPI\n"),
        ("pay.py", "import stripe\n"),
    ]);
    assert_eq!(linked(&map), [""; 0]);
    assert_eq!(
        open_ends(&map),
        ["language_not_read calls - Python @ main.py:1 x2"]
    );
}

#[test]
fn each_way_to_register_an_address_leads_to_its_own_code() {
    let server = "import express from 'express';\nimport { list } from './orders';\nimport { orders } from './router';\n\
                  const app = express();\n\
                  app.get('/a', (req, res) => fetch('https://a.example')); app.post('/a', (req, res) => fetch('https://b.example'));\n\
                  app.get('/list', auth, list);\napp.use('/orders', orders);\n\
                  app.all('/any', (req, res) => {\n  fetch('https://any.example');\n});\n\
                  function auth(req, res, next) {\n  fetch('https://auth.example');\n}\napp.listen(3000);";
    let map = map_of(&[
        ("package.json", r#"{ "dependencies": { "express": "5" } }"#),
        ("server.js", server),
        ("orders.js", "export function list() {\n  fetch('https://list.example');\n}"),
        (
            "router.js",
            "import { Router } from 'express';\nexport const orders = Router();\n\
             orders.route('/:id').get((req, res) => fetch('https://one.example')).delete((req, res) => fetch('https://gone.example'));",
        ),
    ]);
    assert_eq!(
        linked(&map),
        [
            "ANY /any calls any.example @ server.js:9 exact",
            "DELETE /orders/{value} calls gone.example @ router.js:3 exact",
            "GET /a calls a.example @ server.js:5 exact",
            "GET /list calls auth.example @ server.js:12 derived",
            "GET /list calls list.example @ orders.js:2 derived",
            "GET /orders/{value} calls one.example @ router.js:3 exact",
            "POST /a calls b.example @ server.js:5 exact",
        ]
    );
    assert_eq!(open_ends(&map), [""; 0]);
}

#[test]
fn an_address_in_a_form_or_an_unknown_client_is_said() {
    let map = map_of(&[
        NEXT,
        (
            "app/page.tsx",
            "export default function Home() {\n  new EventSource('/api/live');\n  \
             return <form action=\"/api/join\"><a href=\"/api/file\">x</a><img src=\"/logo.png\" /></form>;\n}",
        ),
        ("app/api/join/route.ts", "export function POST() {}"),
    ]);
    assert_eq!(
        open_ends(&map),
        [
            "action_not_shown calls endpoint /api/join @ app/page.tsx:3 x1",
            "action_not_shown calls endpoint /api/live @ app/page.tsx:2 x1",
        ]
    );
}

#[test]
fn a_call_that_only_a_server_that_is_not_read_may_answer_is_not_said_to_be_wrong() {
    let page = "export default function Home() {\n  fetch(`${process.env.API}/orders`);\n  \
                fetch('http://localhost:9000/orders');\n  fetch('/api/none');\n}";
    let map = map_of(&[
        (
            "web/package.json",
            r#"{ "dependencies": { "next": "15" } }"#,
        ),
        ("web/app/page.tsx", page),
        ("api/package.json", r#"{ "dependencies": { "koa": "2" } }"#),
        ("api/index.js", "import Koa from 'koa';"),
    ]);
    let reasons: Vec<String> = map
        .not_determined
        .iter()
        .filter(|n| n.link_kind.is_some())
        .map(|n| format!("{} {}", n.reason, n.subject.as_deref().unwrap_or("-")))
        .collect();
    assert_eq!(
        reasons,
        [
            "base_address_not_shown API /orders",
            "no_code_for_target GET /api/none",
            "framework_not_read GET /orders",
        ]
    );
    // Koa is named once, by its package.
    let koa = map.not_determined.iter();
    assert_eq!(
        koa.filter(|n| n.subject.as_deref() == Some("Koa")).count(),
        1
    );
}

#[test]
fn the_most_exact_address_answers() {
    let route = "export function GET() {}";
    let calls = [
        "/api/orders/new",
        "/api/orders/7",
        "/api/orders/7/lines/2",
        "/api/orders?all=1",
    ];
    let page: String = calls.iter().map(|c| format!("  fetch('{c}');\n")).collect();
    let map = map_of(&[
        NEXT,
        (
            "app/page.tsx",
            &format!("export default function Home({{ q, kind }}) {{\n{page}  fetch(`/api/orders${{q}}`);\n  fetch(`/api/${{kind}}`);\n}}"),
        ),
        ("app/api/orders/route.ts", route),
        ("app/api/orders/new/route.ts", route),
        ("app/api/orders/[id]/route.ts", route),
        ("app/api/orders/[id]/[...rest]/route.ts", route),
    ]);
    assert_eq!(
        linked(&map),
        [
            "/ calls GET /api/orders @ app/page.tsx:5 exact",
            "/ calls GET /api/orders/new @ app/page.tsx:2 exact",
            "/ calls GET /api/orders/{value} @ app/page.tsx:3 exact",
            "/ calls GET /api/orders/{value}/{one or more} @ app/page.tsx:4 exact",
        ]
    );
    assert_eq!(
        open_ends(&map),
        ["address_built_at_run_time calls endpoint GET /api/{value} @ app/page.tsx:7 x1"]
    );
}

#[test]
fn a_request_by_a_plain_module_or_a_socket_is_a_call() {
    let route = "import https from 'node:https';\nimport { request } from 'undici';\nimport needle from 'needle';\n\
                 export async function GET(req) {\n  https.request('https://raw.example/x');\n  \
                 https.get({ hostname: 'opt.example', path: '/x' });\n  await request(`https://und.example/${req.id}`);\n  \
                 needle('get', 'https://old.example');\n  new WebSocket('wss://live.example/ws?key=k');\n  \
                 https.request(req.url);\n  new EventSource('/live');\n  https.createServer(() => {});\n}";
    let map = map_of(&[NEXT, ("app/api/x/route.ts", route)]);
    let file = "app/api/x/route.ts";
    let calls = |to: &str, line: u32| format!("GET /api/x calls {to} @ {file}:{line} exact");
    assert_eq!(
        linked(&map),
        [
            calls("live.example", 9),
            calls("old.example", 8),
            calls("opt.example", 6),
            calls("raw.example", 5),
            calls("und.example", 7),
        ]
    );
    assert_eq!(
        open_ends(&map),
        [
            format!("address_built_at_run_time calls endpoint - @ {file}:10 x1"),
            format!("action_not_shown calls endpoint /live @ {file}:11 x1"),
        ]
    );
}

#[test]
fn a_file_of_the_app_that_is_not_there_is_never_silent() {
    let route = "import { sb } from '@/lib/sb';\nimport * as pay from '../../../lib/pay';\nimport { z } from 'zod';\n\
                 export async function POST() {\n  await sb.from('orders').insert({});\n  \
                 await pay.charge();\n  z.string();\n}";
    let map = map_of(&[
        (
            "package.json",
            r#"{ "dependencies": { "next": "15", "@supabase/supabase-js": "2" } }"#,
        ),
        ("supabase/migrations/1.sql", "create table orders (id int);"),
        ("app/api/x/route.ts", route),
        (
            "app/page.tsx",
            "import Box from './box';\nexport default function P() { return <Box />; }",
        ),
    ]);
    assert_eq!(
        linked(&map),
        ["POST /api/x writes orders @ app/api/x/route.ts:5 derived"]
    );
    assert_eq!(
        open_ends(&map),
        [
            "no_code_for_target calls - lib/pay @ app/api/x/route.ts:6 x1",
            "no_code_for_target calls - box @ app/page.tsx:2 x1",
        ]
    );
}

#[test]
fn a_host_that_is_shown_is_enough_when_the_path_is_built_at_run_time() {
    let route = "export async function POST(req) {\n  const body = await req.json();\n  \
                 await fetch(`https://pay.example/v1/${body.id}?a=${encodeURIComponent(body.x)}`);\n  \
                 await fetch('https://plain.example/' + Date.now());\n  \
                 await fetch('https://region.' + body.region);\n  \
                 await fetch(`https://${body.host}/x`);\n}";
    let map = map_of(&[
        ("package.json", r#"{ "dependencies": { "next": "15" } }"#),
        ("app/api/a/route.ts", route),
    ]);
    assert_eq!(
        linked(&map),
        [
            "POST /api/a calls pay.example @ app/api/a/route.ts:3 exact",
            "POST /api/a calls plain.example @ app/api/a/route.ts:4 exact",
        ]
    );
    assert_eq!(
        open_ends(&map),
        ["address_built_at_run_time calls endpoint - @ app/api/a/route.ts:5 x2"]
    );
}

#[test]
fn a_request_that_is_not_followed_is_said_although_another_one_goes_to_the_same_host() {
    let map = map_of(&[
        ("package.json", r#"{ "dependencies": { "next": "15" } }"#),
        (
            "app/api/a/route.ts",
            "export async function GET() {\n  await fetch(\n    'https://pay.example/a');\n}",
        ),
        (
            "app/api/b/route.ts",
            "import { client } from '../../../lib/client';\nexport async function GET() {\n  \
             await client.post('https://pay.example/b');\n}",
        ),
        ("lib/client.ts", "export const client = make();"),
    ]);
    assert_eq!(
        linked(&map),
        ["GET /api/a calls pay.example @ app/api/a/route.ts:2 exact"]
    );
    assert_eq!(
        open_ends(&map),
        [
            "action_not_shown calls - client.post @ app/api/b/route.ts:3 x1",
            "action_not_shown calls outside_service - @ app/api/b/route.ts:3 x1",
        ]
    );
}
