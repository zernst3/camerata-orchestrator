//! Small apps, one for each way the code hides what it reaches. Each has a list of the lines the
//! map must give and of what it must say it does not know, and both lists are whole: a step that is
//! dropped without a word fails here.

use super::{linked, map_of, open_ends};

struct App {
    name: &'static str,
    files: &'static [(&'static str, &'static str)],
    links: &'static [&'static str],
    said: &'static [&'static str],
}

const NEXT: (&str, &str) = ("package.json", r#"{ "dependencies": { "next": "15" } }"#);
const FASTIFY: (&str, &str) = ("package.json", r#"{ "dependencies": { "fastify": "5" } }"#);
const EXPRESS: (&str, &str) = ("package.json", r#"{ "dependencies": { "express": "4" } }"#);
const HONO: (&str, &str) = ("package.json", r#"{ "dependencies": { "hono": "4" } }"#);
/// Code that two parts reach: the plain address keeps the use from being one that nobody reaches.
const PAY: (&str, &str) = (
    "lib/pay.ts",
    "export async function pay() { await fetch('https://pay.example/a'); }\n\
     export async function drop() { await fetch('https://drop.example/a'); }",
);
const PLAIN: (&str, &str) = (
    "app/api/plain/route.ts",
    "import { pay, drop } from '../../../lib/pay';\nexport async function GET() { await pay(); await drop(); }",
);
const PLAIN_PAYS: &str = "GET /api/plain calls pay.example @ lib/pay.ts:1 derived";
const PLAIN_DROPS: &str = "GET /api/plain calls drop.example @ lib/pay.ts:2 derived";
const X_PAYS: &str = "GET /api/x calls pay.example @ lib/pay.ts:1 derived";
const X_DROPS: &str = "GET /api/x calls drop.example @ lib/pay.ts:2 derived";

fn check(apps: &[App]) {
    let mut wrong = Vec::new();
    for app in apps {
        let map = map_of(app.files);
        let (links, said) = (linked(&map), open_ends(&map));
        if links != app.links || said != app.said {
            wrong.push(format!(
                "{}\n  links {links:#?}\n  wanted {:#?}\n  said {said:#?}\n  wanted {:#?}",
                app.name, app.links, app.said
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn two_things_on_one_line_are_told_apart() {
    check(&[
        App {
            name: "two addresses of Express on one line",
            files: &[
                EXPRESS,
                (
                    "server.ts",
                    "import express from 'express';\nconst app = express();\n\
                     app.get('/a', async () => { await fetch('https://a.example/x'); }); app.get('/b', async () => { await fetch('https://b.example/x'); });\n\
                     app.listen(1);",
                ),
            ],
            links: &[
                "GET /a calls a.example @ server.ts:3 exact",
                "GET /b calls b.example @ server.ts:3 exact",
            ],
            said: &[],
        },
        App {
            name: "a chain of Hono on one line",
            files: &[
                HONO,
                (
                    "server.ts",
                    "import { Hono } from 'hono';\n\
                     export const app = new Hono().get('/a', async (c) => { await fetch('https://a.example/x'); return c.json(1); }).get('/b', async (c) => { await fetch('https://b.example/x'); return c.json(1); });\n\
                     export default app;",
                ),
            ],
            links: &[
                "GET /a calls a.example @ server.ts:2 exact",
                "GET /b calls b.example @ server.ts:2 exact",
            ],
            said: &[],
        },
        App {
            name: "an address written in a handler is not one the server registers",
            files: &[
                EXPRESS,
                (
                    "server.ts",
                    "import express from 'express';\nconst app = express();\n\
                     app.get('/a', async (req, res) => {\n  const to = '/api/other';\n  await forward(to);\n});\n\
                     app.listen(1);",
                ),
            ],
            links: &[],
            said: &["action_not_shown calls endpoint /api/other @ server.ts:4 x1"],
        },
    ]);
}

const INNGEST: (&str, &str) = (
    "package.json",
    r#"{ "dependencies": { "next": "15", "inngest": "3", "pg": "8", "bullmq": "5" } }"#,
);

#[test]
fn a_job_is_not_a_part_of_the_code_that_registers_it() {
    check(&[
        App {
            name: "the address that serves Inngest",
            files: &[
                INNGEST,
                (
                    "lib/jobs.ts",
                    "import { Inngest } from 'inngest';\nimport { Pool } from 'pg';\nconst pool = new Pool();\n\
                     export const inngest = new Inngest({ id: 'shop' });\n\
                     export const purge = inngest.createFunction({ id: 'purge' }, { cron: '0 3 * * *' }, async () => {\n  \
                     await pool.query('delete from orders');\n});",
                ),
                (
                    "app/api/inngest/route.ts",
                    "import { serve } from 'inngest/next';\nimport { inngest, purge } from '../../../lib/jobs';\n\
                     export const { GET, POST, PUT } = serve({ client: inngest, functions: [purge] });",
                ),
            ],
            links: &[
                "GET /api/inngest calls Inngest @ app/api/inngest/route.ts:3 derived",
                "POST /api/inngest calls Inngest @ app/api/inngest/route.ts:3 derived",
                "PUT /api/inngest calls Inngest @ app/api/inngest/route.ts:3 derived",
                "purge writes orders @ lib/jobs.ts:6 exact",
            ],
            said: &[],
        },
        App {
            name: "an address that uses a worker",
            files: &[
                INNGEST,
                (
                    "lib/worker.ts",
                    "import { Worker } from 'bullmq';\n\
                     export const worker = new Worker('emails', async () => {\n  \
                     await fetch('https://mail.example/send');\n});",
                ),
                (
                    "app/api/x/route.ts",
                    "import { worker } from '../../../lib/worker';\n\
                     export async function GET() { await worker.pause(); watch(worker); }",
                ),
            ],
            links: &[
                "emails calls mail.example @ lib/worker.ts:3 exact",
                "emails handles emails @ lib/worker.ts:2 exact",
            ],
            said: &[],
        },
    ]);
}

const PG: (&str, &str) = (
    "package.json",
    r#"{ "dependencies": { "next": "15", "pg": "8" } }"#,
);

#[test]
fn forms_of_sql_name_the_right_tables() {
    check(&[App {
        name: "merge, copy, delete with a second table and several emptied at once",
        files: &[
            PG,
            (
                "app/api/x/route.ts",
                "import { Pool } from 'pg';\nconst pool = new Pool();\nexport async function POST() {\n  \
                 await pool.query('merge into totals using sales s on s.id = totals.id when matched then update set n = 1');\n  \
                 await pool.query('copy orders from stdin');\n  \
                 await pool.query('copy bills (id, name) to stdout');\n  \
                 await pool.query('delete from carts using customers c where c.id = carts.id');\n  \
                 await pool.query('truncate table logs, marks');\n  \
                 await pool.query('select purge_all()');\n  \
                 await pool.query('select now()');\n}",
            ),
        ],
        links: &[
            "POST /api/x reads bills @ app/api/x/route.ts:6 exact",
            "POST /api/x reads customers @ app/api/x/route.ts:7 exact",
            "POST /api/x reads sales @ app/api/x/route.ts:4 exact",
            "POST /api/x writes carts @ app/api/x/route.ts:7 exact",
            "POST /api/x writes logs @ app/api/x/route.ts:8 exact",
            "POST /api/x writes marks @ app/api/x/route.ts:8 exact",
            "POST /api/x writes orders @ app/api/x/route.ts:5 exact",
            "POST /api/x writes totals @ app/api/x/route.ts:4 exact",
        ],
        said: &["action_not_shown - store purge_all() @ app/api/x/route.ts:9 x1"],
    }]);
}

const STRIPE: (&str, &str) = (
    "package.json",
    r#"{ "dependencies": { "next": "15", "stripe": "17", "mongodb": "6" } }"#,
);
const HOOK: (&str, &str) = (
    "app/api/hook/route.ts",
    "import Stripe from 'stripe';\nconst stripe = new Stripe('x');\n\
     export async function POST() { stripe.webhooks.constructEvent('a', 'b', 'c'); }",
);
const HOOK_LINK: &str = "POST /api/hook handles Stripe @ app/api/hook/route.ts:3 exact";
const CHECKOUT: (&str, &str) = (
    "app/api/checkout/route.ts",
    "import { getStripe } from '../../../lib/stripe';\n\
     export async function POST() {\n  await getStripe().checkout.sessions.create({});\n}",
);

#[test]
fn a_client_made_on_first_use_keeps_its_calls() {
    check(&[
        App {
            name: "a client kept in a let",
            files: &[
                STRIPE,
                HOOK,
                CHECKOUT,
                (
                    "lib/stripe.ts",
                    "import Stripe from 'stripe';\nlet s: Stripe | null = null;\n\
                     export function getStripe() {\n  if (!s) s = new Stripe('x');\n  return s;\n}",
                ),
            ],
            links: &[
                "POST /api/checkout calls Stripe @ app/api/checkout/route.ts:3 exact",
                HOOK_LINK,
            ],
            said: &[],
        },
        App {
            name: "a client kept in a way that is not followed",
            files: &[
                STRIPE,
                HOOK,
                CHECKOUT,
                (
                    "lib/stripe.ts",
                    "import Stripe from 'stripe';\nconst kept = new Map();\n\
                     kept.set('s', new Stripe('x'));\n\
                     export function getStripe() { return kept.get('s'); }",
                ),
            ],
            links: &[HOOK_LINK],
            said: &["action_not_shown calls - getStripe().checkout.sessions.create @ app/api/checkout/route.ts:3 x1"],
        },
        App {
            name: "a client kept in an object",
            files: &[
                STRIPE,
                HOOK,
                CHECKOUT,
                (
                    "lib/stripe.ts",
                    "import Stripe from 'stripe';\nconst box: any = {};\n\
                     export function getStripe() {\n  box.s ??= new Stripe('x');\n  return box.s;\n}",
                ),
            ],
            links: &[
                "POST /api/checkout calls Stripe @ app/api/checkout/route.ts:3 exact",
                HOOK_LINK,
            ],
            said: &[],
        },
        App {
            name: "a client kept in a field of a class",
            files: &[
                STRIPE,
                HOOK,
                (
                    "app/api/checkout/route.ts",
                    "import Stripe from 'stripe';\nclass Till {\n  s: Stripe | null = null;\n  \
                     open() { this.s = new Stripe('x'); }\n  \
                     close() { this.s = null; }\n  \
                     async take() { await this.s!.charges.create({}); }\n}\n\
                     export async function POST() { const till = new Till(); till.open(); await till.take(); }",
                ),
            ],
            links: &[
                "POST /api/checkout calls Stripe @ app/api/checkout/route.ts:6 derived",
                HOOK_LINK,
            ],
            said: &[],
        },
        App {
            name: "a cached client of MongoDB",
            files: &[
                STRIPE,
                (
                    "lib/db.ts",
                    "import { MongoClient, Db } from 'mongodb';\nlet client: MongoClient | null = null;\nlet db: Db | null = null;\n\
                     export async function getDb() {\n  if (db) return db;\n  client = new MongoClient('x');\n  \
                     await client.connect();\n  db = client.db('shop');\n  return db;\n}",
                ),
                (
                    "app/api/x/route.ts",
                    "import { getDb } from '../../../lib/db';\nexport async function GET() {\n  \
                     const db = await getDb();\n  return Response.json(await db.collection('orders').find().toArray());\n}",
                ),
            ],
            links: &["GET /api/x reads orders @ app/api/x/route.ts:4 exact"],
            said: &[],
        },
        App {
            name: "a promise of a client that two branches set",
            files: &[
                STRIPE,
                (
                    "lib/db.ts",
                    "import { MongoClient } from 'mongodb';\nlet client;\nlet clientPromise: Promise<MongoClient>;\n\
                     if (process.env.NODE_ENV === 'development') {\n  if (!global._p) {\n    client = new MongoClient('x');\n    \
                     global._p = client.connect();\n  }\n  clientPromise = global._p;\n} else {\n  \
                     client = new MongoClient('x');\n  clientPromise = client.connect();\n}\nexport default clientPromise;",
                ),
                (
                    "app/api/x/route.ts",
                    "import clientPromise from '../../../lib/db';\nexport async function POST() {\n  \
                     const client = await clientPromise;\n  await client.db().collection('orders').insertOne({});\n}",
                ),
            ],
            links: &["POST /api/x writes orders @ app/api/x/route.ts:4 exact"],
            said: &[],
        },
    ]);
}

const X_BIND: (&str, &str) = (
    "app/api/x/route.ts",
    "import { pay } from '../../../lib/pay';\nexport async function GET() {\n  \
     const now = pay.bind(null, 1);\n  await now();\n}",
);

#[test]
fn code_that_is_handed_on_is_followed_or_said() {
    check(&[
        App {
            name: "bind",
            files: &[NEXT, PAY, PLAIN, X_BIND],
            links: &[PLAIN_DROPS, PLAIN_PAYS, X_PAYS],
            said: &[],
        },
        App {
            name: "bind in a form",
            files: &[
                NEXT,
                PAY,
                PLAIN,
                (
                    "app/page.tsx",
                    "import { pay } from '../lib/pay';\n\
                     export default function P() { return <form action={pay.bind(null, 1)} />; }",
                ),
            ],
            links: &[
                "/ calls pay.example @ lib/pay.ts:1 derived",
                PLAIN_DROPS,
                PLAIN_PAYS,
            ],
            said: &[],
        },
        App {
            name: "a bound method as a handler",
            files: &[
                EXPRESS,
                (
                    "server.ts",
                    "import express from 'express';\n\
                     class Cart {\n  async add(req, res) { await fetch('https://pay.example/a'); }\n  \
                     async list(req, res) { await fetch('https://list.example/a'); }\n}\n\
                     const c = new Cart();\nconst app = express();\n\
                     app.post('/l', c.add.bind(c));\napp.get('/m', (req, res) => c.add(req, res));\napp.get('/n', (req, res) => c.list(req, res));\napp.listen(1);",
                ),
            ],
            links: &[
                "GET /m calls pay.example @ server.ts:3 derived",
                "GET /n calls list.example @ server.ts:4 derived",
                "POST /l calls pay.example @ server.ts:3 derived",
            ],
            said: &[],
        },
        App {
            name: "call and apply",
            files: &[
                NEXT,
                PAY,
                PLAIN,
                (
                    "app/api/x/route.ts",
                    "import { pay, drop } from '../../../lib/pay';\nexport async function GET() {\n  \
                     await pay.call(null);\n  await drop.apply(null, []);\n}",
                ),
            ],
            links: &[PLAIN_DROPS, PLAIN_PAYS, X_DROPS, X_PAYS],
            said: &[],
        },
        App {
            name: "an object read by a key",
            files: &[
                NEXT,
                PAY,
                PLAIN,
                (
                    "app/api/x/route.ts",
                    "import { pay, drop } from '../../../lib/pay';\nconst actions = { add: pay, remove: drop };\n\
                     export async function GET(req) {\n  await actions[req.kind]();\n}",
                ),
            ],
            links: &[PLAIN_DROPS, PLAIN_PAYS, X_DROPS, X_PAYS],
            said: &[],
        },
        App {
            name: "an object read by a key that is written",
            files: &[
                NEXT,
                PAY,
                PLAIN,
                (
                    "app/api/x/route.ts",
                    "import { pay, drop } from '../../../lib/pay';\nconst actions = { add: pay, remove: drop };\n\
                     export async function GET(req) {\n  await actions['add']();\n}",
                ),
            ],
            links: &[PLAIN_DROPS, PLAIN_PAYS, X_PAYS],
            said: &[],
        },
        App {
            name: "a function taken by a key and given a name",
            files: &[
                NEXT,
                PAY,
                PLAIN,
                (
                    "app/api/x/route.ts",
                    "import { pay, drop } from '../../../lib/pay';\nconst actions = { add: pay, remove: drop };\n\
                     export async function GET(req) {\n  const run = actions[req.kind];\n  await run();\n}",
                ),
            ],
            links: &[PLAIN_DROPS, PLAIN_PAYS, X_DROPS, X_PAYS],
            said: &[],
        },
        App {
            name: "a map of functions",
            files: &[
                NEXT,
                PAY,
                PLAIN,
                (
                    "app/api/x/route.ts",
                    "import { pay } from '../../../lib/pay';\nconst actions = new Map([['add', pay]]);\n\
                     export async function GET(req) {\n  await actions.get(req.kind)();\n}",
                ),
            ],
            links: &[PLAIN_DROPS, PLAIN_PAYS, X_PAYS],
            said: &[],
        },
        App {
            name: "an object of functions that a loop runs",
            files: &[
                NEXT,
                PAY,
                PLAIN,
                (
                    "app/api/x/route.ts",
                    "import { pay } from '../../../lib/pay';\nconst actions = { pay };\n\
                     export async function GET() {\n  for (const run of Object.values(actions)) await run();\n}",
                ),
            ],
            links: &[PLAIN_DROPS, PLAIN_PAYS, X_PAYS],
            said: &[],
        },
        App {
            name: "one of two functions",
            files: &[
                NEXT,
                PAY,
                PLAIN,
                (
                    "app/api/x/route.ts",
                    "import { pay, drop } from '../../../lib/pay';\nconst run = process.env.A ? pay : drop;\n\
                     export async function GET() {\n  await run();\n}",
                ),
            ],
            links: &[PLAIN_DROPS, PLAIN_PAYS, X_DROPS, X_PAYS],
            said: &[],
        },
        App {
            name: "a function in a let",
            files: &[
                NEXT,
                PAY,
                PLAIN,
                (
                    "app/api/x/route.ts",
                    "import { pay, drop } from '../../../lib/pay';\nlet run = pay;\nif (process.env.A) run = drop;\n\
                     export async function GET() {\n  await run();\n}",
                ),
            ],
            links: &[PLAIN_DROPS, PLAIN_PAYS, X_DROPS, X_PAYS],
            said: &[],
        },
        App {
            name: "a function put in an object later",
            files: &[
                NEXT,
                PAY,
                PLAIN,
                (
                    "app/api/x/route.ts",
                    "import { pay } from '../../../lib/pay';\n\
                     export async function GET() {\n  const box: any = {};\n  box.run = pay;\n  await box.run();\n}",
                ),
            ],
            links: &[PLAIN_DROPS, PLAIN_PAYS, X_PAYS],
            said: &[],
        },
        App {
            name: "a list that is spread",
            files: &[
                EXPRESS,
                (
                    "server.ts",
                    "import express from 'express';\nasync function pay() { await fetch('https://pay.example/a'); }\n\
                     const steps = [pay];\nconst app = express();\n\
                     app.get('/a', ...steps);\napp.get('/b', pay);\napp.listen(1);",
                ),
            ],
            links: &[
                "GET /a calls pay.example @ server.ts:2 derived",
                "GET /b calls pay.example @ server.ts:2 derived",
            ],
            said: &[],
        },
    ]);
}

const REPO: (&str, &str) = (
    "lib/repo.ts",
    "export class OrderRepo {\n  async all() { await fetch('https://all.example/a'); }\n  \
     async find() { await fetch('https://find.example/a'); }\n}",
);
const PLAIN_REPO: (&str, &str) = (
    "app/api/plain/route.ts",
    "import { OrderRepo } from '../../../lib/repo';\n\
     export async function GET() { const r = new OrderRepo(); await r.all(); await r.find(); }",
);
const PLAIN_ALL: &str = "GET /api/plain calls all.example @ lib/repo.ts:2 derived";
const PLAIN_FINDS: &str = "GET /api/plain calls find.example @ lib/repo.ts:3 derived";
const X_ALL: &str = "GET /api/x calls all.example @ lib/repo.ts:2 derived";
const X_SERVICE: (&str, &str) = (
    "app/api/x/route.ts",
    "import { OrderRepo } from '../../../lib/repo';\nimport { OrderService } from '../../../lib/service';\n\
     export async function GET() {\n  await new OrderService(new OrderRepo()).list();\n}",
);

#[test]
fn an_object_that_is_handed_on_is_followed_or_said() {
    check(&[
        App {
            name: "a service that is given its repository",
            files: &[
                NEXT,
                REPO,
                PLAIN_REPO,
                X_SERVICE,
                (
                    "lib/service.ts",
                    "export class OrderService {\n  constructor(repo) { this.repo = repo; }\n  \
                     async list() { return this.repo.all(); }\n}",
                ),
            ],
            links: &[PLAIN_ALL, PLAIN_FINDS],
            said: &["action_not_shown calls - this.repo.all @ lib/service.ts:3 x1"],
        },
        App {
            name: "the same with a name that lists have too",
            files: &[
                NEXT,
                REPO,
                PLAIN_REPO,
                X_SERVICE,
                (
                    "lib/service.ts",
                    "export class OrderService {\n  constructor(private repo: any) {}\n  \
                     async list() { return this.repo.find(); }\n}",
                ),
            ],
            links: &[PLAIN_ALL, PLAIN_FINDS],
            said: &["action_not_shown calls - this.repo.find @ lib/service.ts:3 x1"],
        },
        App {
            name: "the same with the class as its type",
            files: &[
                NEXT,
                REPO,
                PLAIN_REPO,
                X_SERVICE,
                (
                    "lib/service.ts",
                    "import { OrderRepo } from './repo';\nexport class OrderService {\n  constructor(private readonly repo: OrderRepo) {}\n  \
                     async list() { return this.repo.all(); }\n}",
                ),
            ],
            links: &[PLAIN_ALL, PLAIN_FINDS, X_ALL],
            said: &[],
        },
        App {
            name: "an object given to a function",
            files: &[
                NEXT,
                REPO,
                PLAIN_REPO,
                (
                    "app/api/x/route.ts",
                    "import { OrderRepo } from '../../../lib/repo';\nasync function list(repo) { return repo.all(); }\n\
                     export async function GET() { await list(new OrderRepo()); }",
                ),
            ],
            links: &[PLAIN_ALL, PLAIN_FINDS],
            said: &["action_not_shown calls - repo.all @ app/api/x/route.ts:2 x1"],
        },
        App {
            name: "an object that is the default of a parameter",
            files: &[
                NEXT,
                REPO,
                PLAIN_REPO,
                (
                    "app/api/x/route.ts",
                    "import { OrderRepo } from '../../../lib/repo';\nasync function list(repo = new OrderRepo()) { return repo.all(); }\n\
                     export async function GET() { await list(); }",
                ),
            ],
            links: &[PLAIN_ALL, PLAIN_FINDS, X_ALL],
            said: &[],
        },
        App {
            name: "an object that a function gives back",
            files: &[
                NEXT,
                REPO,
                PLAIN_REPO,
                (
                    "app/api/x/route.ts",
                    "import { OrderRepo } from '../../../lib/repo';\nlet kept: OrderRepo;\n\
                     function repo() { kept = kept ?? new OrderRepo(); return kept; }\n\
                     export async function GET() { await repo().all(); const { all } = repo(); await all(); }",
                ),
            ],
            links: &[PLAIN_ALL, PLAIN_FINDS, X_ALL],
            said: &[],
        },
        App {
            name: "an object given to a package",
            files: &[
                NEXT,
                REPO,
                PLAIN_REPO,
                (
                    "app/api/x/route.ts",
                    "import { OrderRepo } from '../../../lib/repo';\nimport { container } from 'boxes';\n\
                     export async function GET() { container.register(new OrderRepo()); }",
                ),
            ],
            links: &[PLAIN_ALL, PLAIN_FINDS],
            said: &["action_not_shown calls - OrderRepo @ app/api/x/route.ts:3 x1"],
        },
        App {
            name: "a client given to a function",
            files: &[
                STRIPE,
                HOOK,
                (
                    "app/api/x/route.ts",
                    "import Stripe from 'stripe';\nconst stripe = new Stripe('x');\n\
                     async function charge(client) { await client.charges.create({}); }\n\
                     export async function GET() { await charge(stripe); }",
                ),
            ],
            links: &[
                "GET /api/x calls Stripe @ app/api/x/route.ts:4 derived",
                HOOK_LINK,
            ],
            said: &[],
        },
        App {
            name: "what is plain stays plain",
            files: &[
                STRIPE,
                (
                    "lib/data.ts",
                    "import Stripe from 'stripe';\nexport const stripe = new Stripe('x');\n\
                     export async function rows() { return JSON.parse('[]'); }\nexport let total = 0;\ntotal = 1;",
                ),
                (
                    "app/api/x/route.ts",
                    "import { rows, total } from '../../../lib/data';\n\
                     export async function GET(req) {\n  const all = await rows();\n  const body = await req.json();\n  \
                     const names = all.map((r) => r.name.trim()).filter(Boolean).join(',');\n  \
                     const one = all.find((r) => r.id === body.id);\n  all.push(one);\n  \
                     console.log(total.toFixed(2), req.headers.get('a'), new Date().toISOString());\n  \
                     return Response.json({ names, at: one.created.getTime() });\n}",
                ),
            ],
            links: &[],
            said: &["action_not_shown calls outside_service - @ lib/data.ts:1 x1"],
        },
    ]);
}

const MONGOOSE: (&str, &str) = (
    "package.json",
    r#"{ "dependencies": { "next": "15", "mongoose": "8" } }"#,
);

#[test]
fn documents_of_mongoose_name_their_model() {
    check(&[
        App {
            name: "a model that is made once",
            files: &[
                MONGOOSE,
                (
                    "models/order.ts",
                    "import mongoose from 'mongoose';\nconst schema = new mongoose.Schema({});\n\
                     export default mongoose.models.Order || mongoose.model('Order', schema);",
                ),
                (
                    "models/item.ts",
                    "import { models, model, Schema } from 'mongoose';\n\
                     export const Item = models.Item ?? model('Item', new Schema({}));",
                ),
                (
                    "app/api/x/route.ts",
                    "import Order from '../../../models/order';\nimport { Item } from '../../../models/item';\n\
                     export async function GET() {\n  await Order.find({});\n  await Item.findOne({});\n}\n\
                     export async function POST(req) {\n  const o = new Order(await req.json());\n  await o.save();\n}\n\
                     export async function PUT() {\n  const o = await Order.findById(1);\n  o.n = 2;\n  await o.save();\n}\n\
                     export async function PATCH(req) {\n  await touch(req.order);\n}\nasync function touch(order) {\n  await order.save();\n}",
                ),
            ],
            links: &[
                "GET /api/x reads Item @ app/api/x/route.ts:5 exact",
                "GET /api/x reads Order @ app/api/x/route.ts:4 exact",
                "POST /api/x writes Order @ app/api/x/route.ts:9 exact",
                "PUT /api/x reads Order @ app/api/x/route.ts:12 exact",
                "PUT /api/x writes Order @ app/api/x/route.ts:14 exact",
            ],
            said: &["action_not_shown writes store order.save @ app/api/x/route.ts:20 x1"],
        },
        App {
            name: "a model taken from the library",
            files: &[
                MONGOOSE,
                (
                    "app/api/x/route.ts",
                    "import mongoose from 'mongoose';\nexport async function GET() {\n  \
                     await mongoose.models.Order.find({});\n  await mongoose.connection.db.stats();\n}",
                ),
            ],
            links: &["GET /api/x reads Order @ app/api/x/route.ts:3 exact"],
            said: &[],
        },
    ]);
}

const DRIZZLE: (&str, &str) = (
    "package.json",
    r#"{ "dependencies": { "next": "15", "drizzle-orm": "0.36", "pg": "8" } }"#,
);

#[test]
fn tables_of_drizzle_are_named_or_said() {
    check(&[App {
        name: "a name before each table, a schema and a table that is not shown",
        files: &[
            DRIZZLE,
            (
                "db/schema.ts",
                "import { pgTable, pgTableCreator, pgSchema, text } from 'drizzle-orm/pg-core';\n\
                 const createTable = pgTableCreator((n) => `shop_${n}`);\n\
                 export const orders = createTable('order', { id: text('id') });\n\
                 export const users = pgTable('users', { id: text('id') });\n\
                 export const billing = pgSchema('billing');\n\
                 export const invoices = billing.table('invoices', { id: text('id') });",
            ),
            (
                "db/index.ts",
                "import { drizzle } from 'drizzle-orm/node-postgres';\nexport const db = drizzle('x');",
            ),
            (
                "app/api/x/route.ts",
                "import { db } from '../../../db';\nimport { orders, users, invoices } from '../../../db/schema';\n\
                 export async function POST(req) {\n  await db.select().from(orders);\n  await db.select().from(users);\n  \
                 await db.transaction(async (tx) => {\n    await tx.insert(invoices).values({});\n  });\n  \
                 const late = db.select().from(users).as('late');\n  await db.select().from(late);\n  \
                 await db.delete(req.table);\n}",
            ),
        ],
        links: &[
            "POST /api/x reads shop_order @ app/api/x/route.ts:4 exact",
            "POST /api/x reads users @ app/api/x/route.ts:5 exact",
            "POST /api/x writes billing.invoices @ app/api/x/route.ts:7 exact",
        ],
        said: &["name_built_at_run_time writes store req.table @ app/api/x/route.ts:11 x1"],
    }]);
}

const PRISMA: (&str, &str) = (
    "package.json",
    r#"{ "dependencies": { "next": "15", "@prisma/client": "6", "mongodb": "6", "drizzle-orm": "0.36" } }"#,
);

#[test]
fn a_variable_that_reads_and_writes_does_both_and_related_tables_are_named() {
    check(&[
        App {
            name: "a collection in a variable",
            files: &[
                PRISMA,
                (
                    "app/api/x/route.ts",
                    "import { MongoClient } from 'mongodb';\nconst db = new MongoClient('x').db();\n\
                     export async function POST() {\n  const c = db.collection('orders');\n  \
                     await c.findOne({});\n  await c.insertOne({});\n}",
                ),
            ],
            links: &[
                "POST /api/x reads orders @ app/api/x/route.ts:4 exact",
                "POST /api/x writes orders @ app/api/x/route.ts:4 exact",
            ],
            said: &[],
        },
        App {
            name: "relations of Prisma",
            files: &[
                PRISMA,
                (
                    "prisma/schema.prisma",
                    "datasource db {\n  provider = \"postgresql\"\n}\n\
                     model Order {\n  id Int @id\n  items Item[]\n  buyer User? @relation(fields: [id], references: [id])\n}\n\
                     model Item {\n  id Int @id\n  order Order\n  goods Good[]\n}\n\
                     model User {\n  id Int @id\n}\nmodel Good {\n  id Int @id\n  @@map(\"goods\")\n}",
                ),
                (
                    "app/api/x/route.ts",
                    "import { PrismaClient } from '@prisma/client';\nconst prisma = new PrismaClient();\n\
                     export async function GET() {\n  await prisma.order.findMany({\n    include: { items: { include: { goods: true } }, buyer: false },\n  });\n}\n\
                     export async function POST(req) {\n  await prisma.order.create({ data: { items: { create: [{}] } } });\n}\n\
                     export async function PUT(req) {\n  await prisma.order.findMany({ include: req.with });\n}",
                ),
            ],
            links: &[
                "GET /api/x reads Item @ app/api/x/route.ts:4 exact",
                "GET /api/x reads Order @ app/api/x/route.ts:4 exact",
                "GET /api/x reads goods @ app/api/x/route.ts:4 exact",
                "POST /api/x writes Item @ app/api/x/route.ts:9 exact",
                "POST /api/x writes Order @ app/api/x/route.ts:9 exact",
                "PUT /api/x reads Order @ app/api/x/route.ts:12 exact",
            ],
            said: &["action_not_shown reads store include @ app/api/x/route.ts:12 x1"],
        },
        App {
            name: "relations of Drizzle",
            files: &[
                PRISMA,
                (
                    "db/schema.ts",
                    "import { pgTable, text } from 'drizzle-orm/pg-core';\n\
                     export const orders = pgTable('orders', { id: text('id') });\n\
                     export const items = pgTable('order_items', { id: text('id') });",
                ),
                (
                    "app/api/x/route.ts",
                    "import { drizzle } from 'drizzle-orm/node-postgres';\nconst db = drizzle('x');\n\
                     export async function GET() {\n  await db.query.orders.findMany({ with: { items: true, buyer: true } });\n}",
                ),
            ],
            links: &[
                "GET /api/x reads order_items @ app/api/x/route.ts:4 derived",
                "GET /api/x reads orders @ app/api/x/route.ts:4 exact",
            ],
            said: &["no_code_for_target reads store buyer @ app/api/x/route.ts:4 x1"],
        },
    ]);
}

#[test]
fn a_table_named_at_run_time_is_said_for_a_client_that_is_not_in_the_list() {
    check(&[App {
        name: "a client of another package",
        files: &[
            PG,
            ("supabase/migrations/1.sql", "create table orders (id int);"),
            (
                "app/api/x/route.ts",
                "import { pool } from '@acme/db';\nexport async function GET(req) {\n  \
                 await pool.query(`select * from ${req.table}`);\n  await pool.query('select * from orders');\n}",
            ),
        ],
        links: &["GET /api/x reads orders @ app/api/x/route.ts:4 derived"],
        said: &["name_built_at_run_time - store - @ app/api/x/route.ts:3 x1"],
    }]);
}

const MANY: (&str, &str) = (
    "package.json",
    r#"{ "dependencies": { "next": "15", "@supabase/supabase-js": "2", "knex": "3", "firebase": "11", "@trigger.dev/sdk": "3", "stripe": "17" } }"#,
);

#[test]
fn what_is_left_is_said_and_what_is_plain_is_not() {
    check(&[
        App {
            name: "a query of Supabase that is put together in steps",
            files: &[
                MANY,
                ("supabase/migrations/1.sql", "create table orders (id int);"),
                (
                    "app/api/x/route.ts",
                    "import { createClient } from '@supabase/supabase-js';\nconst db = createClient('a', 'b');\n\
                     export async function GET(req) {\n  let query = db.from('orders').select();\n  \
                     if (req.id) query = query.eq('id', req.id);\n  query = query.limit(3);\n  return Response.json(await query);\n}",
                ),
            ],
            links: &["GET /api/x reads orders @ app/api/x/route.ts:4 exact"],
            said: &[],
        },
        App {
            name: "the same with a client from another file",
            files: &[
                MANY,
                ("supabase/migrations/1.sql", "create table orders (id int);"),
                (
                    "lib/db.ts",
                    "import { createClient } from '@supabase/supabase-js';\nexport const db = createClient('a', 'b');",
                ),
                (
                    "app/api/x/route.ts",
                    "import { db } from '../../../lib/db';\n\
                     export async function GET(req) {\n  let query = db.from('orders').select();\n  \
                     if (req.id) query = query.eq('id', req.id);\n  return Response.json(await query);\n}",
                ),
            ],
            links: &["GET /api/x reads orders @ app/api/x/route.ts:3 exact"],
            said: &[],
        },
        App {
            name: "a client of Supabase that is handed in",
            files: &[
                MANY,
                ("supabase/migrations/1.sql", "create table orders (id int);"),
                (
                    "app/api/x/route.ts",
                    "import { createClient } from '@supabase/supabase-js';\nconst db = createClient('a', 'b');\n\
                     async function load(client) {\n  await client.from('orders').select();\n  \
                     await client.auth.getUser();\n}\n\
                     export async function GET() { await load(db); }",
                ),
            ],
            links: &["GET /api/x reads orders @ app/api/x/route.ts:4 derived"],
            said: &["action_not_shown calls - client.auth.getUser @ app/api/x/route.ts:5 x1"],
        },
        App {
            name: "a table of Knex in a variable",
            files: &[
                MANY,
                (
                    "app/api/x/route.ts",
                    "import knex from 'knex';\nconst db = knex({});\n\
                     export async function GET() {\n  const orders = db('orders');\n  \
                     await orders.where({ id: 1 });\n  await orders.insert({});\n}",
                ),
            ],
            links: &[
                "GET /api/x reads orders @ app/api/x/route.ts:4 exact",
                "GET /api/x writes orders @ app/api/x/route.ts:4 exact",
            ],
            said: &[],
        },
        App {
            name: "a document of Firestore that is read and written",
            files: &[
                MANY,
                (
                    "app/page.tsx",
                    "import { getFirestore, doc, getDoc, setDoc } from 'firebase/firestore';\nconst db = getFirestore();\n\
                     export default async function P() {\n  const ref = doc(db, 'orders', '1');\n  \
                     await getDoc(ref);\n  await setDoc(ref, {});\n  return null;\n}",
                ),
            ],
            links: &[
                "/ reads orders @ app/page.tsx:4 exact",
                "/ writes orders @ app/page.tsx:4 exact",
            ],
            said: &[],
        },
        App {
            name: "a job of Trigger.dev that an address starts",
            files: &[
                MANY,
                (
                    "trigger/hello.ts",
                    "import { task } from '@trigger.dev/sdk/v3';\n\
                     export const hello = task({ id: 'hello', run: async () => { await fetch('https://mail.example/a'); } });",
                ),
                (
                    "app/api/x/route.ts",
                    "import { hello } from '../../../trigger/hello';\nexport async function GET() { await hello.trigger({}); }",
                ),
            ],
            links: &["hello calls mail.example @ trigger/hello.ts:2 exact"],
            said: &["action_not_shown calls job hello.trigger @ app/api/x/route.ts:2 x1"],
        },
        App {
            name: "functions that are put in an object by a call",
            files: &[
                NEXT,
                PAY,
                PLAIN,
                (
                    "app/api/x/route.ts",
                    "import * as pay from '../../../lib/pay';\nconst box: any = {};\nObject.assign(box, pay);\n\
                     export async function GET() { await box.drop(); }",
                ),
            ],
            links: &[PLAIN_DROPS, PLAIN_PAYS],
            said: &["action_not_shown calls - box.drop @ app/api/x/route.ts:4 x1"],
        },
        App {
            name: "a whole module that is handed on",
            files: &[
                NEXT,
                PAY,
                PLAIN,
                (
                    "app/api/x/route.ts",
                    "import * as pay from '../../../lib/pay';\nimport { serve } from 'served';\n\
                     export async function GET() { return serve(pay); }",
                ),
            ],
            links: &[PLAIN_DROPS, PLAIN_PAYS, X_DROPS, X_PAYS],
            said: &[],
        },
        App {
            name: "an instance that a class keeps of itself",
            files: &[
                NEXT,
                REPO,
                PLAIN_REPO,
                (
                    "app/api/x/route.ts",
                    "import { OrderRepo } from '../../../lib/repo';\nclass Box {\n  static kept = new Map();\n  \
                     static repo() { return Box.kept.get('a'); }\n}\n\
                     export async function GET() { await Box.repo().all(); }",
                ),
            ],
            links: &[PLAIN_ALL, PLAIN_FINDS],
            said: &["action_not_shown calls - Box.repo().all @ app/api/x/route.ts:6 x1"],
        },
        App {
            name: "a wrapped handler",
            files: &[
                NEXT,
                PAY,
                PLAIN,
                (
                    "app/api/x/route.ts",
                    "import { pay } from '../../../lib/pay';\nimport { guarded } from 'guards';\n\
                     const steps = { handler: async () => { await pay(); } };\n\
                     export const GET = guarded(steps.handler);",
                ),
            ],
            links: &[PLAIN_DROPS, PLAIN_PAYS, X_PAYS],
            said: &[],
        },
        App {
            name: "a handler built by a function of the app",
            files: &[
                NEXT,
                PAY,
                PLAIN,
                (
                    "app/api/x/route.ts",
                    "import { pay } from '../../../lib/pay';\nfunction build(run) { return async () => { await run(); }; }\n\
                     export const GET = build(pay);",
                ),
            ],
            links: &[PLAIN_DROPS, PLAIN_PAYS, X_PAYS],
            said: &[],
        },
    ]);
}

#[test]
fn a_step_that_many_parts_reach_is_said_for_each_and_the_rest_is_counted() {
    let mut files = vec![
        ("package.json".to_string(), NEXT.1.to_string()),
        (
            "lib/box.ts".to_string(),
            "const box: any = {};\nObject.assign(box, load());\nexport async function run() { await box.go(); }".to_string(),
        ),
    ];
    for i in 0..30 {
        files.push((
            format!("app/api/a{i:02}/route.ts"),
            "import { run } from '../../../lib/box';\nexport async function GET() { await run(); }"
                .to_string(),
        ));
    }
    let files: Vec<(&str, &str)> = files.iter().map(|(p, t)| (&**p, &**t)).collect();
    let map = map_of(&files);
    let said: Vec<_> = map
        .not_determined
        .iter()
        .filter(|n| n.subject.as_deref() == Some("box.go"))
        .collect();
    assert_eq!(said.iter().filter(|n| n.part.is_some()).count(), 25);
    assert_eq!(said.iter().map(|n| n.count).sum::<u32>(), 30, "{said:#?}");
}

#[test]
fn a_name_with_two_meanings_gives_both() {
    check(&[
        App {
            name: "a client of one of two companies",
            files: &[
                ("package.json", r#"{ "dependencies": { "next": "15", "resend": "4", "stripe": "17" } }"#),
                (
                    "app/api/x/route.ts",
                    "import Stripe from 'stripe';\nimport { Resend } from 'resend';\n\
                     const client: any = process.env.A ? new Stripe('x') : new Resend('y');\n\
                     export async function GET() { await client.things.create({}); }",
                ),
            ],
            links: &[
                "GET /api/x calls Resend @ app/api/x/route.ts:4 derived",
                "GET /api/x calls Stripe @ app/api/x/route.ts:4 derived",
            ],
            said: &[],
        },
        App {
            name: "one of two tables",
            files: &[
                DRIZZLE,
                (
                    "app/api/x/route.ts",
                    "import { drizzle } from 'drizzle-orm/node-postgres';\nimport { pgTable, text } from 'drizzle-orm/pg-core';\n\
                     const db = drizzle('x');\nconst orders = pgTable('orders', { id: text('id') });\n\
                     const carts = pgTable('carts', { id: text('id') });\n\
                     export async function GET(req) {\n  const table = req.cart ? carts : orders;\n  await db.select().from(table);\n}",
                ),
            ],
            links: &[
                "GET /api/x reads carts @ app/api/x/route.ts:8 derived",
                "GET /api/x reads orders @ app/api/x/route.ts:8 derived",
            ],
            said: &[],
        },
        App {
            name: "a model of Prisma by a key",
            files: &[
                PRISMA,
                (
                    "app/api/x/route.ts",
                    "import { PrismaClient } from '@prisma/client';\nconst prisma: any = new PrismaClient();\n\
                     export async function GET(req) { await prisma[req.model].findMany(); }",
                ),
            ],
            links: &[],
            said: &["name_built_at_run_time reads store - @ app/api/x/route.ts:3 x1"],
        },
    ]);
}

#[test]
fn classes_and_events_are_followed_or_said() {
    check(&[
        App {
            name: "the method and the constructor of the class it extends",
            files: &[
                NEXT,
                REPO,
                PLAIN_REPO,
                (
                    "app/api/x/route.ts",
                    "import { OrderRepo } from '../../../lib/repo';\n\
                     class Base { constructor() { fetch('https://made.example/a'); } async all() { await fetch('https://base.example/a'); } }\n\
                     class Mine extends Base {\n  constructor() { super(); }\n  async all() { return super.all(); }\n}\n\
                     export async function GET() { await new Mine().all(); }",
                ),
            ],
            links: &[
                PLAIN_ALL,
                PLAIN_FINDS,
                "GET /api/x calls base.example @ app/api/x/route.ts:2 derived",
                "GET /api/x calls made.example @ app/api/x/route.ts:2 derived",
            ],
            said: &[],
        },
        App {
            name: "a method that a class below replaces",
            files: &[
                NEXT,
                (
                    "lib/mail.ts",
                    "export class Mail {\n  async run() { await this.send(); }\n  async send() { await fetch('https://base.example/a'); }\n}\n\
                     export class Fast extends Mail {\n  async send() { await fetch('https://fast.example/a'); }\n}",
                ),
                (
                    "app/api/x/route.ts",
                    "import { Mail } from '../../../lib/mail';\nexport async function GET() { await new Mail().send(); }",
                ),
                (
                    "app/api/y/route.ts",
                    "import { Fast } from '../../../lib/mail';\nexport async function GET() { await new Fast().run(); }",
                ),
            ],
            links: &[
                "GET /api/x calls base.example @ lib/mail.ts:3 derived",
                "GET /api/y calls base.example @ lib/mail.ts:3 derived",
            ],
            said: &[
                "action_not_shown calls - this.send @ lib/mail.ts:2 x1",
                "caller_not_shown calls outside_service - @ lib/mail.ts:6 x1",
            ],
        },
        App {
            name: "a client that a getter makes",
            files: &[
                STRIPE,
                HOOK,
                (
                    "app/api/x/route.ts",
                    "import Stripe from 'stripe';\nclass Till {\n  get client() { return new Stripe('x'); }\n  \
                     async take() { await this.client.charges.create({}); }\n}\n\
                     export async function GET() { await new Till().take(); }",
                ),
            ],
            links: &[
                "GET /api/x calls Stripe @ app/api/x/route.ts:4 derived",
                HOOK_LINK,
            ],
            said: &[],
        },
        App {
            name: "an event that other code answers",
            files: &[
                NEXT,
                PAY,
                PLAIN,
                (
                    "lib/bus.ts",
                    "import { EventEmitter } from 'node:events';\nimport { pay } from './pay';\n\
                     export const bus = new EventEmitter();\nbus.on('paid', pay);",
                ),
                (
                    "app/api/x/route.ts",
                    "import { bus } from '../../../lib/bus';\nexport async function GET() { bus.emit('paid'); }",
                ),
            ],
            links: &[PLAIN_DROPS, PLAIN_PAYS],
            said: &["action_not_shown calls - bus.emit @ app/api/x/route.ts:2 x1"],
        },
        App {
            name: "code that is loaded late",
            files: &[
                NEXT,
                PAY,
                PLAIN,
                (
                    "app/api/x/route.ts",
                    "export async function GET(req) {\n  const { pay } = await import('../../../lib/pay');\n  await pay();\n  \
                     const other = await import(req.name);\n  await other.run();\n}",
                ),
            ],
            links: &[PLAIN_DROPS, PLAIN_PAYS, X_PAYS],
            said: &["action_not_shown calls - import() @ app/api/x/route.ts:4 x1"],
        },
    ]);
}

#[test]
fn what_a_package_or_the_language_only_hands_on_is_said() {
    check(&[
        App {
            name: "a client of HTTP in a let",
            files: &[
                ("package.json", r#"{ "dependencies": { "next": "15", "axios": "1" } }"#),
                (
                    "app/api/x/route.ts",
                    "import axios from 'axios';\nlet api: any;\n\
                     function client() { if (!api) api = axios.create({ baseURL: 'https://pay.example' }); return api; }\n\
                     export async function GET() { await client().post('/charge'); }",
                ),
            ],
            links: &["GET /api/x calls pay.example @ app/api/x/route.ts:4 exact"],
            said: &["action_not_shown calls outside_service - @ app/api/x/route.ts:3 x1"],
        },
        App {
            name: "an object in a context",
            files: &[
                NEXT,
                PAY,
                PLAIN,
                (
                    "lib/api.tsx",
                    "import { createContext, useContext } from 'react';\nimport { pay } from './pay';\n\
                     const Api = createContext<any>(null);\nexport const useApi = () => useContext(Api);\n\
                     export function Box({ children }) { return <Api.Provider value={{ pay }}>{children}</Api.Provider>; }",
                ),
                (
                    "app/layout.tsx",
                    "import { Box } from '../lib/api';\nexport default function L({ children }) { return <Box>{children}</Box>; }",
                ),
                (
                    "app/page.tsx",
                    "import { useApi } from '../lib/api';\n\
                     export default function P() { const api = useApi(); return <b onClick={() => api.pay()} />; }",
                ),
            ],
            links: &[
                "/ calls pay.example @ lib/pay.ts:1 derived",
                PLAIN_DROPS,
                PLAIN_PAYS,
            ],
            said: &["action_not_shown calls - api.pay @ app/page.tsx:2 x1"],
        },
        App {
            name: "a client that is made by a proxy and one that is kept by the language",
            files: &[
                NEXT,
                (
                    "app/api/x/route.ts",
                    "const db: any = new Proxy({}, { get: () => load() });\n\
                     export async function GET() {\n  await db.orders.all();\n  await (globalThis as any).mail.send({});\n  \
                     globalThis.crypto.randomUUID();\n}",
                ),
            ],
            links: &[],
            said: &[
                "action_not_shown calls - db.orders.all @ app/api/x/route.ts:3 x1",
                "action_not_shown calls - globalThis.mail.send @ app/api/x/route.ts:4 x1",
            ],
        },
        App {
            name: "what a component gets",
            files: &[
                NEXT,
                (
                    "app/page.tsx",
                    "import React, { useState } from 'react';\n\
                     class Row extends React.Component<any> { render() { return <b onClick={() => this.props.onSave()} />; } }\n\
                     function Name({ onSave, ...rest }) { const [on, setOn] = useState(false); return <i onClick={() => { setOn(!on); onSave(); }} {...rest} />; }\n\
                     export default function P() { return <><Row onSave={() => fetch('https://a.example/x')} /><Name onSave={() => {}} /></>; }",
                ),
            ],
            links: &["/ calls a.example @ app/page.tsx:4 exact"],
            said: &[],
        },
    ]);
}

#[test]
fn what_runs_before_an_address_or_a_page_belongs_to_it() {
    check(&[
        App {
            name: "a function in front of a folder of addresses",
            files: &[
                EXPRESS,
                (
                    "server.ts",
                    "import express from 'express';\nimport { orders } from './orders';\nconst app = express();\n\
                     async function auth(req, res, next) { await fetch('https://auth.example/a'); next(); }\n\
                     async function log(req, res, next) { await fetch('https://log.example/a'); next(); }\n\
                     app.get('/early', (req, res) => res.json(1));\n\
                     app.use('/admin', auth);\napp.use(log);\n\
                     app.get('/admin/x', (req, res) => res.json(1));\n\
                     app.get('/open', (req, res) => res.json(1));\n\
                     app.post('/login', auth, (req, res) => res.json(1));\n\
                     app.use('/admin/orders', orders);\napp.listen(1);",
                ),
                (
                    "orders.ts",
                    "import { Router } from 'express';\nexport const orders = Router();\n\
                     orders.get('/', (req, res) => res.json(1));",
                ),
            ],
            links: &[
                "GET /admin/orders calls auth.example @ server.ts:4 derived",
                "GET /admin/orders calls log.example @ server.ts:5 derived",
                "GET /admin/x calls auth.example @ server.ts:4 derived",
                "GET /admin/x calls log.example @ server.ts:5 derived",
                "GET /open calls log.example @ server.ts:5 derived",
                "POST /login calls auth.example @ server.ts:4 derived",
                "POST /login calls log.example @ server.ts:5 derived",
            ],
            said: &[],
        },
        App {
            name: "a chain of Hono with a function in front",
            files: &[
                HONO,
                (
                    "server.ts",
                    "import { Hono } from 'hono';\n\
                     export const app = new Hono().use('/api/*', async (c, next) => { await fetch('https://auth.example/a'); await next(); }).get('/api/a', (c) => c.json(1)).get('/b', (c) => c.json(1));\n\
                     export default app;",
                ),
            ],
            links: &["GET /api/a calls auth.example @ server.ts:2 derived"],
            said: &[],
        },
        App {
            name: "the middleware of Next.js",
            files: &[
                NEXT,
                (
                    "lib/auth.ts",
                    "export async function check() { await fetch('https://auth.example/a'); }",
                ),
                (
                    "middleware.ts",
                    "import { NextResponse } from 'next/server';\nimport { check } from './lib/auth';\n\
                     export async function middleware(req) { await check(); return NextResponse.next(); }\n\
                     export const config = { matcher: ['/account/:path*', '/api/orders'] };",
                ),
                ("app/page.tsx", "export default function P() { return null; }"),
                ("app/account/[id]/page.tsx", "export default function P() { return null; }"),
                (
                    "app/api/orders/route.ts",
                    "export async function GET() { return Response.json(1); }",
                ),
                (
                    "app/api/login/route.ts",
                    "import { check } from '../../../lib/auth';\nexport async function POST() { await check(); }",
                ),
            ],
            links: &[
                "/account/[id] calls auth.example @ lib/auth.ts:1 derived",
                "GET /api/orders calls auth.example @ lib/auth.ts:1 derived",
                "POST /api/login calls auth.example @ lib/auth.ts:1 derived",
            ],
            said: &[],
        },
    ]);
}

#[test]
fn a_populated_field_reads_its_model_or_is_said() {
    check(&[App {
        name: "a field with a model in the schema and one without",
        files: &[
            MONGOOSE,
            (
                "models/order.ts",
                "import mongoose, { Schema } from 'mongoose';\n\
                 const schema = new Schema({ customer: { type: Schema.Types.ObjectId, ref: 'Customer' }, items: [{ type: Schema.Types.ObjectId, ref: 'Item' }] });\n\
                 export const Order = mongoose.model('Order', schema);",
            ),
            (
                "app/api/x/route.ts",
                "import { Order } from '../../../models/order';\n\
                 export async function GET() {\n  await Order.find().populate('customer').populate({ path: 'items' });\n  \
                 await Order.findOne().populate('seller');\n}",
            ),
        ],
        links: &[
            "GET /api/x reads Customer @ app/api/x/route.ts:3 exact",
            "GET /api/x reads Item @ app/api/x/route.ts:3 exact",
            "GET /api/x reads Order @ app/api/x/route.ts:3 exact",
        ],
        said: &["action_not_shown reads store seller @ app/api/x/route.ts:4 x1"],
    }]);
}

#[test]
fn more_functions_in_front_than_one_map_reads_are_said() {
    let mut text = "import express from 'express';\nconst app = express();\n".to_string();
    for i in 0..120 {
        text.push_str(&format!(
            "app.use((q, r, next) => {{ fetch('https://f{i}.example/a'); next(); }});\n"
        ));
    }
    text.push_str("app.get('/a', (q, r) => r.json(1));\napp.listen(1);");
    let map = map_of(&[EXPRESS, ("server.ts", &text)]);
    assert_eq!(linked(&map).len(), 100);
    let said = super::gaps(&map);
    let is_said = |g: &String| g.starts_with("framework_not_read endpoint Express @ server.ts:103");
    assert!(said.iter().any(is_said), "{said:#?}");
}

#[test]
fn a_document_out_of_a_list_belongs_to_the_model_of_the_query() {
    let row = |name, body: &'static str, links: &'static [&'static str], said| {
        App {
        name,
        files: Box::leak(Box::new([
            MONGOOSE,
            (
                "models/order.ts",
                "import mongoose from 'mongoose';\nexport const Order = mongoose.model('Order', new mongoose.Schema({}));",
            ),
            ("app/api/x/route.ts", body),
        ])),
        links,
        said,
    }
    };
    check(&[
        row(
            "a list pattern",
            "import { Order } from '../../../models/order';\nexport async function GET() {\n  \
             const [o] = await Order.find();\n  await o.deleteOne();\n}",
            &[
                "GET /api/x reads Order @ app/api/x/route.ts:3 exact",
                "GET /api/x writes Order @ app/api/x/route.ts:4 exact",
            ],
            &[],
        ),
        row(
            "a loop",
            "import { Order } from '../../../models/order';\nexport async function GET() {\n  \
             const list = await Order.find();\n  for (const o of list) await o.deleteOne();\n}",
            &[
                "GET /api/x reads Order @ app/api/x/route.ts:3 exact",
                "GET /api/x writes Order @ app/api/x/route.ts:4 exact",
            ],
            &[],
        ),
        row(
            "a list pattern on several queries at once",
            "import { Order } from '../../../models/order';\nexport async function GET() {\n  \
             const [o] = await Promise.all([Order.findOne()]);\n  await o.deleteOne();\n}",
            &["GET /api/x reads Order @ app/api/x/route.ts:3 exact"],
            &["action_not_shown writes store o.deleteOne @ app/api/x/route.ts:4 x1"],
        ),
    ]);
}

#[test]
fn what_runs_before_an_address_is_there_beside_another_caller() {
    const AUTH: (&str, &str) = (
        "auth.ts",
        "export async function auth(a, b) { await fetch('https://auth.example/a'); }",
    );
    check(&[
        App {
            name: "a router with a function in front, beside a login",
            files: &[
                EXPRESS,
                AUTH,
                (
                    "server.ts",
                    "import express from 'express';\nimport { auth } from './auth';\nconst app = express();\n\
                     const r = express.Router();\nr.use(auth);\nr.get('/a', (q, s) => s.json(1));\n\
                     app.use('/r', r);\napp.post('/login', auth, (q, s) => s.json(1));\napp.listen(1);",
                ),
            ],
            links: &[
                "GET /r/a calls auth.example @ auth.ts:1 derived",
                "POST /login calls auth.example @ auth.ts:1 derived",
            ],
            said: &[],
        },
        App {
            name: "a hook of Fastify after its address, and one in a plugin of its own",
            files: &[
                FASTIFY,
                AUTH,
                (
                    "server.ts",
                    "import Fastify from 'fastify';\nimport { auth } from './auth';\nconst app = Fastify();\n\
                     async function log() { await fetch('https://log.example/a'); }\n\
                     app.get('/a', async () => 1);\napp.addHook('onRequest', auth);\n\
                     app.register(async (own) => { own.addHook('preHandler', log); own.get('/b', async () => 1); });\n\
                     app.listen({ port: 1 });",
                ),
            ],
            links: &[
                "GET /a calls auth.example @ auth.ts:1 derived",
                "GET /b calls auth.example @ auth.ts:1 derived",
                "GET /b calls log.example @ server.ts:4 derived",
            ],
            said: &[],
        },
        App {
            name: "a hook of a plugin that fastify-plugin opens to the app",
            files: &[
                FASTIFY,
                AUTH,
                (
                    "server.ts",
                    "import Fastify from 'fastify';\nimport fp from 'fastify-plugin';\nimport { auth } from './auth';\n\
                     const app = Fastify();\nconst guard = fp(async (own) => { own.addHook('onRequest', auth); });\n\
                     app.register(guard);\napp.get('/a', async () => 1);\n\
                     app.post('/login', { preHandler: auth }, async () => 1);\napp.listen({ port: 1 });",
                ),
            ],
            links: &[
                "GET /a calls auth.example @ auth.ts:1 derived",
                "POST /login calls auth.example @ auth.ts:1 derived",
            ],
            said: &[],
        },
        App {
            name: "a function that sets up the app it gets",
            files: &[
                EXPRESS,
                AUTH,
                (
                    "server.ts",
                    "import express from 'express';\nimport { auth } from './auth';\nconst app = express();\n\
                     function setup(server) { server.use('/a', auth); }\n\
                     app.get('/a/early', (q, s) => s.json(1));\nsetup(app);\n\
                     app.get('/a/b', (q, s) => s.json(1));\napp.get('/c', (q, s) => s.json(1));\n\
                     app.post('/login', auth, (q, s) => s.json(1));\napp.listen(1);",
                ),
            ],
            links: &[
                "GET /a/b calls auth.example @ auth.ts:1 derived",
                "POST /login calls auth.example @ auth.ts:1 derived",
            ],
            said: &[],
        },
    ]);
}

#[test]
fn functions_that_hand_a_router_to_each_other_end_and_are_said() {
    let mut text = "import express from 'express';\nconst app = express();\n".to_string();
    for i in 0..30 {
        let next = (i + 1) % 30;
        text.push_str(&format!(
            "function f{i}(a) {{ a.use((q, r, n) => {{ fetch('https://x{i}.example/a'); n(); }}); f{next}(a); f{next}(a); }}\n"
        ));
    }
    text.push_str("f0(app);\napp.get('/a', (q, r) => r.json(1));\napp.listen(1);");
    let map = map_of(&[EXPRESS, ("server.ts", &text)]);
    let said = super::gaps(&map);
    assert!(
        said.iter()
            .any(|g| g.starts_with("framework_not_read endpoint Express")),
        "{said:#?}"
    );
}

#[test]
fn only_the_hooks_of_a_request_are_in_front_of_an_address() {
    check(&[
        App {
            name: "hooks that run when the server starts or stops",
            files: &[
                FASTIFY,
                (
                    "server.ts",
                    "import Fastify from 'fastify';\nconst app = Fastify();\n\
                     app.addHook('onClose', async () => { await fetch('https://close.example/a'); });\n\
                     app.addHook('onReady', async () => { await fetch('https://ready.example/a'); });\n\
                     app.addHook('onListen', async () => { await fetch('https://listen.example/a'); });\n\
                     app.addHook('preClose', async () => { await fetch('https://pre.example/a'); });\n\
                     app.addHook('onRequest', async () => { await fetch('https://auth.example/a'); });\n\
                     app.addHook('onResponse', async () => { await fetch('https://log.example/a'); });\n\
                     app.get('/a', async () => 1);\napp.listen({ port: 1 });",
                ),
            ],
            links: &[
                "GET /a calls auth.example @ server.ts:7 derived",
                "GET /a calls log.example @ server.ts:8 derived",
            ],
            said: &[
                "caller_not_shown calls outside_service - @ server.ts:5 x1",
                "caller_not_shown calls outside_service - @ server.ts:3 x1",
                "caller_not_shown calls outside_service - @ server.ts:6 x1",
                "caller_not_shown calls outside_service - @ server.ts:4 x1",
            ],
        },
        App {
            name: "a hook whose event is only known while the app runs",
            files: &[
                FASTIFY,
                (
                    "server.ts",
                    "import Fastify from 'fastify';\nconst app = Fastify();\n\
                     app.addHook(process.env.EVENT, async () => { await fetch('https://auth.example/a'); });\n\
                     app.get('/a', async () => 1);\napp.listen({ port: 1 });",
                ),
            ],
            links: &[],
            said: &[
                "action_not_shown - endpoint /a @ server.ts:4 x1",
                "caller_not_shown calls outside_service - @ server.ts:3 x1",
            ],
        },
    ]);
}

#[test]
fn this_in_an_object_is_that_object() {
    check(&[
        App {
            name: "a service object whose method calls another one of its own",
            files: &[
                NEXT,
                (
                    "lib/orders.ts",
                    "export const orders = {\n  \
                     async remove(id) { await fetch('https://orders.example/a'); },\n  \
                     async removeAll(ids) { for (const id of ids) await this.remove(id); },\n  \
                     clear: async function (ids) { await Promise.all(ids.map((id) => this.remove(id))); },\n};",
                ),
                (
                    "app/api/one/route.ts",
                    "import { orders } from '../../../lib/orders';\nexport async function POST() { await orders.remove(1); }",
                ),
                (
                    "app/api/all/route.ts",
                    "import { orders } from '../../../lib/orders';\nexport async function POST() { await orders.removeAll([1]); }",
                ),
                (
                    "app/api/clear/route.ts",
                    "import { orders } from '../../../lib/orders';\nexport async function POST() { await orders.clear([1]); }",
                ),
            ],
            links: &[
                "POST /api/all calls orders.example @ lib/orders.ts:2 derived",
                "POST /api/clear calls orders.example @ lib/orders.ts:2 derived",
                "POST /api/one calls orders.example @ lib/orders.ts:2 derived",
            ],
            said: &[],
        },
        App {
            name: "a method that the object and the class do not show",
            files: &[
                NEXT,
                (
                    "lib/orders.ts",
                    "export const orders = { async all() { await this.purge(); } };\n\
                     export class Jobs { async run() { await this.work(); } }\n\
                     export async function old() { await this.sweep(); }",
                ),
                (
                    "app/api/x/route.ts",
                    "import { orders, Jobs, old } from '../../../lib/orders';\n\
                     export async function POST() { await orders.all(); await new Jobs().run(); await old(); }",
                ),
            ],
            links: &[],
            said: &[
                "action_not_shown calls - this.purge @ lib/orders.ts:1 x1",
                "action_not_shown calls - this.sweep @ lib/orders.ts:3 x1",
                "action_not_shown calls - this.work @ lib/orders.ts:2 x1",
            ],
        },
    ]);
}

#[test]
fn a_change_to_one_of_many_documents_is_linked_or_said() {
    const ORDER: (&str, &str) = (
        "models/order.ts",
        "import mongoose from 'mongoose';\nexport const Order = mongoose.model('Order', new mongoose.Schema({}));\n\
         export const Item = mongoose.model('Item', new mongoose.Schema({}));",
    );
    let forms = [
        "const [o] = await Order.find(); await o.CHANGE();",
        "const list = await Order.find(); for (const o of list) await o.CHANGE();",
        "for (const o of await Order.find()) await o.CHANGE();",
        "const list = await Order.find(); await Promise.all(list.map((o) => o.CHANGE()));",
        "const list = await Order.find(); list.forEach(async function (o) { await o.CHANGE(); });",
        "const list = await Order.find(); await list[0].CHANGE();",
        "const list = await Order.find(); await list.at(0).CHANGE();",
        "const list = await Order.find(); await list.filter((o) => o.old)[0].CHANGE();",
        "const list = await Order.find(); const o = list.find((o) => o.old); await o.CHANGE();",
    ];
    for form in forms {
        for change in ["deleteOne", "updateOne", "replaceOne", "remove", "save"] {
            let code = format!(
                "import {{ Order }} from '../../../models/order';\nexport async function GET() {{\n{}\n}}",
                form.replace("CHANGE", change)
            );
            let map = map_of(&[MONGOOSE, ORDER, ("app/api/x/route.ts", &code)]);
            assert_eq!(
                linked(&map),
                [
                    "GET /api/x reads Order @ app/api/x/route.ts:3 exact",
                    "GET /api/x writes Order @ app/api/x/route.ts:3 exact"
                ],
                "{form} {change}"
            );
            assert!(
                open_ends(&map).is_empty(),
                "{form} {change}: {:?}",
                open_ends(&map)
            );
        }
    }
    // What the list holds is something else than what the query gave, or it is not shown.
    let others = [
        (
            "const list = (await Order.find()).map((o) => new Item(o)); await list[0].CHANGE();",
            "list[...]",
        ),
        (
            "await drop(kept); async function drop(list) { await list.map((o) => o.CHANGE()); }",
            "o",
        ),
    ];
    for (form, name) in others {
        for change in ["deleteOne", "updateOne", "replaceOne", "remove", "save"] {
            let code = format!(
                "import {{ Order, Item }} from '../../../models/order';\nlet kept = [];\n\
                 export async function GET() {{\n{}\n}}",
                form.replace("CHANGE", change)
            );
            let map = map_of(&[MONGOOSE, ORDER, ("app/api/x/route.ts", &code)]);
            let wrong = "GET /api/x writes Order @ app/api/x/route.ts:4 exact".to_string();
            assert!(!linked(&map).contains(&wrong), "{form} {change}");
            let entry =
                format!("action_not_shown writes store {name}.{change} @ app/api/x/route.ts:4 x1");
            assert!(
                open_ends(&map).contains(&entry),
                "{form} {change}: {:?}",
                open_ends(&map)
            );
        }
    }
}

#[test]
fn a_field_of_this_keeps_every_value_it_gets() {
    check(&[App {
        name: "a client that a method puts on the object on first use",
        files: &[
            (
                "package.json",
                r#"{ "dependencies": { "next": "15", "stripe": "17" } }"#,
            ),
            (
                "app/api/x/route.ts",
                "import Stripe from 'stripe';\nclass Till {\n  client = null;\n  \
                 open() { this.client = new Stripe('x'); }\n  \
                 async take() { if (!this.client) this.open(); await this.client.charges.create({}); }\n}\n\
                 export async function GET() { await new Till().take(); }",
            ),
        ],
        links: &["GET /api/x calls Stripe @ app/api/x/route.ts:5 derived"],
        said: &[],
    }]);
}

#[test]
fn a_collection_that_is_also_used_in_a_way_that_is_not_read_says_it() {
    check(&[App {
        name: "one collection, read once and used once in a way no table knows",
        files: &[
            (
                "package.json",
                r#"{ "dependencies": { "next": "15", "mongodb": "6" } }"#,
            ),
            (
                "app/api/x/route.ts",
                "import { MongoClient } from 'mongodb';\nconst db = new MongoClient('x').db();\n\
                 export async function GET() {\n  const c = db.collection('orders');\n  \
                 await c.findOne({});\n  await c.mystery({});\n}",
            ),
        ],
        links: &["GET /api/x reads orders @ app/api/x/route.ts:4 exact"],
        said: &["action_not_shown - store orders @ app/api/x/route.ts:4 x1"],
    }]);
}

#[test]
fn a_model_of_a_connection_is_one_of_mongoose() {
    check(&[App {
        name: "a connection that is made by a call",
        files: &[
            MONGOOSE,
            (
                "app/api/x/route.ts",
                "import mongoose from 'mongoose';\nconst conn = mongoose.createConnection('x');\n\
                 const Order = conn.model('Order', new mongoose.Schema({}));\n\
                 export async function GET() { await Order.find(); }",
            ),
        ],
        links: &["GET /api/x reads Order @ app/api/x/route.ts:4 exact"],
        said: &[],
    }]);
}

#[test]
fn a_relation_that_no_schema_shows_is_said_where_it_is_asked_for() {
    check(&[App {
        name: "include without the relation in the schema, and a plain column in select",
        files: &[
            (
                "package.json",
                r#"{ "dependencies": { "next": "15", "@prisma/client": "6" } }"#,
            ),
            ("prisma/schema.prisma", "model Order {\n  id Int @id\n}"),
            (
                "app/api/x/route.ts",
                "import { PrismaClient } from '@prisma/client';\nconst prisma = new PrismaClient();\n\
                 export async function GET() {\n  await prisma.order.findMany({ include: { items: true } });\n  \
                 await prisma.order.findMany({ select: { total: true } });\n}",
            ),
        ],
        links: &["GET /api/x reads Order @ app/api/x/route.ts:4 exact"],
        said: &["action_not_shown reads store items @ app/api/x/route.ts:4 x1"],
    }]);
}

#[test]
fn an_address_that_is_handed_to_a_function_is_no_registration() {
    check(&[App {
        name: "an address of the app that a package gets",
        files: &[
            NEXT,
            (
                "app/api/orders/route.ts",
                "export async function GET() { return Response.json(1); }",
            ),
            (
                "app/api/x/route.ts",
                "import { send } from '@acme/http';\nexport async function GET() { await send('/api/orders'); }",
            ),
        ],
        links: &[],
        said: &["action_not_shown calls endpoint /api/orders @ app/api/x/route.ts:2 x1"],
    }]);
}

#[test]
fn an_event_that_an_object_sends_itself_is_said() {
    check(&[App {
        name: "a class that is an emitter of events",
        files: &[
            NEXT,
            (
                "app/api/x/route.ts",
                "import { EventEmitter } from 'node:events';\n\
                 class Bus extends EventEmitter { pay() { this.emit('paid'); } }\n\
                 export async function GET() { new Bus().pay(); }",
            ),
        ],
        links: &[],
        said: &["action_not_shown calls - this.emit @ app/api/x/route.ts:2 x1"],
    }]);
}

#[test]
fn a_method_of_the_app_with_the_name_of_a_change_is_followed() {
    check(&[
        App {
            name: "a service object beside Mongoose",
            files: &[
                MONGOOSE,
                (
                    "app/api/x/route.ts",
                    "import mongoose from 'mongoose';\nconst Order = mongoose.model('Order', new mongoose.Schema({}));\n\
                     const orders = { async remove(id) { await Order.deleteMany({ id }); } };\n\
                     export async function POST() { await orders.remove(1); }",
                ),
            ],
            links: &["POST /api/x writes Order @ app/api/x/route.ts:3 derived"],
            said: &[],
        },
        App {
            name: "an object in a class with a method of the same name",
            files: &[
                NEXT,
                (
                    "app/api/x/route.ts",
                    "class Shop {\n  async remove() { await fetch('https://wrong.example/a'); }\n  \
                     make() {\n    return {\n      async remove() { await fetch('https://right.example/a'); },\n      \
                     async all() { await this.remove(); },\n    };\n  }\n}\n\
                     export async function POST() { await new Shop().make().all(); }",
                ),
            ],
            links: &["POST /api/x calls right.example @ app/api/x/route.ts:5 derived"],
            said: &["caller_not_shown calls outside_service - @ app/api/x/route.ts:2 x1"],
        },
    ]);
}

#[test]
fn a_document_or_a_model_that_is_one_of_two_gives_both() {
    const MODELS: (&str, &str) = (
        "models/order.ts",
        "import mongoose from 'mongoose';\nexport const Order = mongoose.model('Order', new mongoose.Schema({}));\n\
         export const Item = mongoose.model('Item', new mongoose.Schema({}));",
    );
    let run = |code: &str| {
        let code = format!(
            "import {{ Order, Item }} from '../../../models/order';\n\
             export async function POST(x, late) {{\n{code}\n}}"
        );
        let map = map_of(&[MONGOOSE, MODELS, ("app/api/x/route.ts", &code)]);
        let writes = linked(&map).into_iter().filter(|l| l.contains(" writes "));
        (writes.collect::<Vec<_>>(), open_ends(&map))
    };
    let line =
        |name: &str, sure: &str| format!("POST /api/x writes {name} @ app/api/x/route.ts:3 {sure}");
    let of_two = [
        "const l = x ? await Order.find() : await Item.find(); for (const o of l) await o.deleteOne();",
        "let l = await Order.find(); if (x) l = await Item.find(); for (const o of l) await o.deleteOne();",
        "for (const o of (await Order.find()).concat(await Item.find())) await o.deleteOne();",
        "for (const o of [...await Order.find(), ...await Item.find()]) await o.deleteOne();",
        "const o = x ? await Order.findOne() : await Item.findOne(); await o.deleteOne();",
        "const o = x ? new Order({}) : new Item({}); await o.save();",
        "const M = x ? Order : Item; await M.deleteMany({});",
        "const M = x ? Order : Item; const o = await M.findOne(); await o.deleteOne();",
        "let M = Order; if (x) M = Item; await new M({}).save();",
    ];
    for code in of_two {
        let both = vec![line("Item", "derived"), line("Order", "derived")];
        assert_eq!(run(code), (both, Vec::new()), "{code}");
    }
    // One of the two is not shown.
    let half = [
        (
            "const l = x ? await Order.find() : late; for (const o of l) await o.deleteOne();",
            "o.deleteOne",
        ),
        (
            "const l = x ? await Order.find() : nowhere; await l[0].deleteOne();",
            "l[...].deleteOne",
        ),
        (
            "for (const o of (await Order.find()).concat(late)) await o.deleteOne();",
            "o.deleteOne",
        ),
        (
            "const M = x ? Order : late; await M.deleteMany({});",
            "M.deleteMany",
        ),
    ];
    for (code, name) in half {
        let entry = format!("action_not_shown writes store {name} @ app/api/x/route.ts:3 x1");
        assert_eq!(
            run(code),
            (vec![line("Order", "derived")], vec![entry]),
            "{code}"
        );
    }
    // Two values and one model.
    let of_one = [
        "const l = x ? await Order.find() : await Order.find({ x }); for (const o of l) await o.deleteOne();",
        "let o = null; if (x) o = await Order.findOne(); await o.deleteOne();",
        "let l = []; if (x) l = await Order.find(); await l[0].deleteOne();",
        "let q = Order.find(); if (x) q = q.limit(1); const l = await q; await l[0].deleteOne();",
        "let l = await Order.find(); l = l.filter((o) => o.old); for (const o of l) await o.deleteOne();",
        "const l = await Order.find(); const o = l[0]; await o.deleteOne();",
    ];
    for code in of_one {
        assert_eq!(
            run(code),
            (vec![line("Order", "exact")], Vec::new()),
            "{code}"
        );
    }
}

#[test]
fn a_method_of_this_that_is_handed_on_or_named_by_a_key_is_followed_or_said() {
    let one = |name, lib: &'static str, links, said| {
        App {
        name,
        files: Box::leak(Box::new([
            NEXT,
            ("lib/orders.ts", lib),
            (
                "app/api/one/route.ts",
                "import { orders } from '../../../lib/orders';\nexport async function POST() { await orders.remove(1); }",
            ),
            (
                "app/api/all/route.ts",
                "import { orders } from '../../../lib/orders';\nexport async function POST(q) { await orders.all([1], q); }",
            ),
        ])),
        links,
        said,
    }
    };
    const BOTH: &[&str] = &[
        "POST /api/all calls orders.example @ lib/orders.ts:2 derived",
        "POST /api/one calls orders.example @ lib/orders.ts:2 derived",
    ];
    const ONE: &[&str] = &["POST /api/one calls orders.example @ lib/orders.ts:2 derived"];
    const SAID: &[&str] = &["action_not_shown calls - this[...] @ lib/orders.ts:3 x1"];
    check(&[
        one(
            "handed to map",
            "export const orders = {\n  async remove(id) { await fetch('https://orders.example/a'); },\n  \
             async all(ids) { await Promise.all(ids.map(this.remove)); },\n};",
            BOTH,
            &[],
        ),
        one(
            "handed to forEach with this",
            "export const orders = {\n  async remove(id) { await fetch('https://orders.example/a'); },\n  \
             async all(ids) { ids.forEach(this.remove, this); },\n};",
            BOTH,
            &[],
        ),
        one(
            "an open key of the object",
            "export const orders = {\n  async remove(id) { await fetch('https://orders.example/a'); },\n  \
             async all(ids, kind) { await this[kind](ids); },\n};",
            BOTH,
            &[],
        ),
        one(
            "a key of the object that is shown",
            "export const orders = {\n  async remove(id) { await fetch('https://orders.example/a'); },\n  \
             async all(ids) { await this['remove'](ids); },\n};",
            BOTH,
            &[],
        ),
        one(
            "an open key of a class",
            "class Orders {\n  async remove(id) { await fetch('https://orders.example/a'); }\n  \
             async all(ids, kind) { await this[kind](ids); }\n}\nexport const orders = new Orders();",
            ONE,
            SAID,
        ),
        one(
            "a key of a class that is shown",
            "class Orders {\n  async remove(id) { await fetch('https://orders.example/a'); }\n  \
             async all(ids) { await this['remove'](ids); }\n}\nexport const orders = new Orders();",
            BOTH,
            &[],
        ),
    ]);
}

#[test]
fn a_document_behind_more_names_than_are_looked_at_is_said() {
    let mut code =
        "import { Order } from '../../../models/order';\nexport async function POST(x) {\n"
            .to_string();
    code.push_str("const o0 = await Order.findOne();\n");
    for i in 1..300 {
        // Every name stands for the one before it twice: each is looked at once.
        code.push_str(&format!("const o{i} = x ? o{0} : o{0};\n", i - 1));
    }
    let map_with = |last: &str| {
        let text = format!("{code}{last}\n}}");
        let order = (
            "models/order.ts",
            "import mongoose from 'mongoose';\nexport const Order = mongoose.model('Order', new mongoose.Schema({}));",
        );
        map_of(&[MONGOOSE, order, ("app/api/x/route.ts", &text)])
    };
    let writes = |map| {
        let all = linked(map).into_iter();
        all.filter(|l| l.contains(" writes ")).collect::<Vec<_>>()
    };
    let near = map_with("await o60.deleteOne();");
    assert_eq!(
        writes(&near),
        ["POST /api/x writes Order @ app/api/x/route.ts:303 exact"]
    );
    assert!(open_ends(&near).is_empty());
    let far = map_with("await o299.deleteOne();");
    assert!(writes(&far).is_empty());
    assert_eq!(
        open_ends(&far),
        ["action_not_shown writes store o299.deleteOne @ app/api/x/route.ts:303 x1"]
    );
    // A model that is shown stands beside the names past the limit.
    let half = map_with("const o = x ? o299 : await Order.findOne(); await o.deleteOne();");
    assert_eq!(
        writes(&half),
        ["POST /api/x writes Order @ app/api/x/route.ts:303 derived"]
    );
    assert_eq!(
        open_ends(&half),
        ["action_not_shown writes store o.deleteOne @ app/api/x/route.ts:303 x1"]
    );
}
