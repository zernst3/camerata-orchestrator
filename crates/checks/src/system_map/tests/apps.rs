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
