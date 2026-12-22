//! Tables, buckets and caches and who reads and writes them.

use camerata_api_types::system_map::PartKind;

use super::{linked, map_of, named, open_ends};

fn route(body: &str) -> String {
    format!("{body}\n")
}

#[test]
fn supabase_tables_and_buckets_are_read_and_written() {
    let map = map_of(&[
        ("package.json", r#"{ "dependencies": { "next": "15", "@supabase/ssr": "1" } }"#),
        (
            "supabase/migrations/1.sql",
            "create table orders (id int);\ncreate table customers (id int);\n\
             insert into storage.buckets (id) values ('invoices');",
        ),
        (
            "lib/db.ts",
            "import { createServerClient } from '@supabase/ssr';\n\
             export async function open() {\n  return createServerClient('u', 'k', {});\n}",
        ),
        (
            "lib/orders.ts",
            "import type { SupabaseClient } from '@supabase/supabase-js';\n\
             const TABLE = 'orders';\n\
             export async function list(db: SupabaseClient) {\n  \
             return db.from(TABLE).select('id, buyer:customers!inner(name), items(count)');\n}",
        ),
        (
            "app/api/orders/route.ts",
            &route(
                "import { open } from '../../../lib/db';\nimport { list } from '../../../lib/orders';\n\
                 export async function GET() {\n  const db = await open();\n  return list(db);\n}\n\
                 export async function POST(req) {\n  const db = await open();\n  \
                 await db.from('orders').insert({}).select('id').single();\n  \
                 await db.from('audit').upsert({});\n  await db.from(req.table).delete();\n  \
                 const q = db.from('customers');\n  await db.rpc('close_day');\n  \
                 await db.storage.from('invoices').upload('a', 'b');\n  \
                 await db.storage.from('invoices').createSignedUrl('a', 1);\n  \
                 await db.auth.getUser();\n}",
            ),
        ),
    ]);
    let file = "app/api/orders/route.ts";
    assert_eq!(
        linked(&map),
        [
            "GET /api/orders reads customers @ lib/orders.ts:4 derived".to_string(),
            "GET /api/orders reads orders @ lib/orders.ts:4 derived".to_string(),
            format!("POST /api/orders calls Supabase @ {file}:16 exact"),
            format!("POST /api/orders reads invoices @ {file}:15 exact"),
            format!("POST /api/orders writes audit @ {file}:10 exact"),
            format!("POST /api/orders writes invoices @ {file}:14 exact"),
            format!("POST /api/orders writes orders @ {file}:9 exact"),
        ]
    );
    // A table with no migration is there, at the first place that uses it.
    assert!(named(&map, PartKind::Store).contains(&format!("audit @ {file}:10")));
    assert_eq!(
        open_ends(&map),
        [
            format!("name_built_at_run_time writes store - @ {file}:11 x1"),
            format!("action_not_shown - store customers @ {file}:12 x1"),
            format!("action_not_shown calls store close_day() @ {file}:13 x1"),
            "no_code_for_target reads store items @ lib/orders.ts:4 x1".to_string(),
        ]
    );
}

#[test]
fn prisma_tables_are_read_and_written_under_their_real_names() {
    let map = map_of(&[
        ("package.json", r#"{ "dependencies": { "next": "15", "@prisma/client": "6" } }"#),
        (
            "prisma/schema.prisma",
            "model Order {\n  id Int @id\n  @@map(\"orders\")\n}\nmodel OrderItem {\n  id Int @id\n}",
        ),
        (
            "lib/db.ts",
            "import { PrismaClient } from '@prisma/client';\n\
             const kept = globalThis as unknown as { prisma?: PrismaClient };\n\
             export const prisma = kept.prisma ?? new PrismaClient();",
        ),
        (
            "app/api/orders/route.ts",
            "import { prisma } from '../../../lib/db';\n\
             export async function GET() {\n  return prisma.order.findMany();\n}\n\
             export async function POST() {\n  await prisma.$transaction(async (tx) => {\n    \
             await tx.order.create({});\n    await tx.orderItem.createMany({});\n  });\n  \
             await prisma.$executeRaw`update orders set total = ${1}`;\n}",
        ),
    ]);
    let file = "app/api/orders/route.ts";
    assert_eq!(
        linked(&map),
        [
            format!("GET /api/orders reads orders @ {file}:3 exact"),
            format!("POST /api/orders writes OrderItem @ {file}:8 exact"),
            format!("POST /api/orders writes orders @ {file}:7 exact"),
        ]
    );
    assert_eq!(open_ends(&map), [""; 0]);
}

#[test]
fn drizzle_tables_are_parts_and_are_read_and_written() {
    let map = map_of(&[
        ("package.json", r#"{ "dependencies": { "next": "15", "drizzle-orm": "1" } }"#),
        (
            "db/schema.ts",
            "import { pgTable, serial } from 'drizzle-orm/pg-core';\n\
             export const orders = pgTable('orders', { id: serial() });\n\
             export const customers = pgTable('customers', { id: serial() });",
        ),
        (
            "db/index.ts",
            "import { drizzle } from 'drizzle-orm/node-postgres';\nimport * as schema from './schema';\n\
             export const db = drizzle(process.env.URL, { schema });",
        ),
        (
            "app/api/orders/route.ts",
            "import { db } from '../../../db';\nimport { orders, customers } from '../../../db/schema';\n\
             export async function GET() {\n  \
             await db.select().from(orders).leftJoin(customers, on());\n  \
             return db.query.customers.findMany();\n}\n\
             export async function PUT() {\n  await db.update(orders).set({});\n}",
        ),
    ]);
    let file = "app/api/orders/route.ts";
    assert_eq!(
        named(&map, PartKind::Store),
        ["customers @ db/schema.ts:3", "orders @ db/schema.ts:2"]
    );
    assert_eq!(
        linked(&map),
        [
            format!("GET /api/orders reads customers @ {file}:4 exact"),
            format!("GET /api/orders reads orders @ {file}:4 exact"),
            format!("PUT /api/orders writes orders @ {file}:8 exact"),
        ]
    );
}

#[test]
fn sql_in_the_code_names_its_tables() {
    let map = map_of(&[
        ("package.json", r#"{ "dependencies": { "next": "15", "pg": "8" } }"#),
        ("migrations/1.sql", "create table orders (id int);\ncreate table customers (id int);"),
        (
            "app/api/orders/route.ts",
            "import { Pool } from 'pg';\nconst pool = new Pool();\n\
             export async function GET(req) {\n  \
             await pool.query(`select * from orders o join customers c on c.id = o.id where o.id = ${req.id}`);\n  \
             await pool.query('with late as (select 1) select * from late');\n  \
             await pool.query(req.text);\n  await pool.query({ text: 'delete from orders' });\n}",
        ),
    ]);
    let file = "app/api/orders/route.ts";
    assert_eq!(
        linked(&map),
        [
            format!("GET /api/orders reads customers @ {file}:4 exact"),
            format!("GET /api/orders reads orders @ {file}:4 exact"),
            format!("GET /api/orders writes orders @ {file}:7 exact"),
        ]
    );
    assert_eq!(
        open_ends(&map),
        [format!("name_built_at_run_time - store - @ {file}:6 x1")]
    );
}

#[test]
fn collections_a_cache_and_a_file_store_are_found() {
    let map = map_of(&[
        (
            "package.json",
            r#"{ "dependencies": { "next": "15", "firebase": "11", "firebase-admin": "13", "ioredis": "5" } }"#,
        ),
        (
            "app/api/orders/route.ts",
            "import { getFirestore, collection, doc, getDocs, query, setDoc } from 'firebase/firestore';\n\
             import admin from 'firebase-admin';\nimport Redis from 'ioredis';\n\
             import { S3Client, PutObjectCommand, GetObjectCommand } from '@aws-sdk/client-s3';\n\
             const db = getFirestore();\nconst redis = new Redis();\nconst s3 = new S3Client({});\n\
             export async function GET() {\n  await getDocs(query(collection(db, 'orders')));\n  \
             await setDoc(doc(db, 'carts', '1'), {});\n  \
             await admin.firestore().collection('users').doc('1').get();\n  \
             await redis.get('a');\n  await redis.set('a', 1);\n  \
             await s3.send(new PutObjectCommand({ Bucket: 'files', Key: 'a' }));\n  \
             await s3.send(new GetObjectCommand({ Bucket: process.env.FILES, Key: 'a' }));\n}",
        ),
    ]);
    let file = "app/api/orders/route.ts";
    assert_eq!(
        linked(&map),
        [
            format!("GET /api/orders reads Redis @ {file}:12 exact"),
            format!("GET /api/orders reads orders @ {file}:9 exact"),
            format!("GET /api/orders reads users @ {file}:11 exact"),
            format!("GET /api/orders writes Redis @ {file}:13 exact"),
            format!("GET /api/orders writes carts @ {file}:10 exact"),
            format!("GET /api/orders writes files @ {file}:14 exact"),
        ]
    );
    assert_eq!(
        named(&map, PartKind::Bucket),
        [format!("files @ {file}:14")]
    );
    assert_eq!(
        open_ends(&map),
        [format!(
            "name_built_at_run_time reads bucket - @ {file}:15 x1"
        )]
    );
}

#[test]
fn a_method_with_the_name_of_a_database_call_is_no_table() {
    let map = map_of(&[
        ("package.json", r#"{ "dependencies": { "next": "15" } }"#),
        (
            "app/api/x/route.ts",
            "export async function GET() {\n  Array.from('orders').select();\n  \
             Buffer.from('orders').update();\n  shelf().from('orders').select('x');\n  \
             cache.query('select * from orders');\n}",
        ),
    ]);
    assert!(map.links.is_empty());
    assert!(named(&map, PartKind::Store).is_empty());
}

#[test]
fn sql_that_runs_on_a_client_from_nowhere_is_never_silent() {
    let map = map_of(&[
        ("package.json", r#"{ "dependencies": { "next": "15" } }"#),
        ("migrations/1.sql", "create table orders (id int);"),
        (
            "app/api/x/route.ts",
            "import { db } from '@acme/db';\nimport { list } from 'somewhere';\n\
             export async function GET(req) {\n  await db.query('select * from orders');\n  \
             await db.query('delete from parcels');\n  await list.all('newest');\n  \
             await req.db.query('update orders set a = 1');\n}",
        ),
    ]);
    let file = "app/api/x/route.ts";
    assert_eq!(
        linked(&map),
        [
            format!("GET /api/x reads orders @ {file}:4 derived"),
            format!("GET /api/x writes orders @ {file}:7 derived"),
        ]
    );
    assert_eq!(
        open_ends(&map),
        [format!(
            "no_code_for_target writes store parcels @ {file}:5 x1"
        )]
    );
}

#[test]
fn a_function_that_runs_sql_is_read_where_it_is_called() {
    let map = map_of(&[
        (
            "package.json",
            r#"{ "dependencies": { "next": "15", "pg": "8" } }"#,
        ),
        ("migrations/1.sql", "create table orders (id int);"),
        (
            "lib/db.ts",
            "import { Pool } from 'pg';\nconst pool = new Pool();\n\
             export const query = (text, values) => pool.query(text, values);",
        ),
        (
            "app/api/x/route.ts",
            "import { query } from '../../../lib/db';\nexport async function GET(req) {\n  \
             await query('insert into orders values (1)');\n  await query(req.text);\n}",
        ),
    ]);
    let file = "app/api/x/route.ts";
    assert_eq!(
        linked(&map),
        [format!("GET /api/x writes orders @ {file}:3 exact")]
    );
    assert_eq!(
        open_ends(&map),
        [format!("name_built_at_run_time - store - @ {file}:4 x1")]
    );
}

#[test]
fn a_builder_of_sql_names_its_table_and_a_library_that_is_not_read_is_said() {
    let route = "import knexLib from 'knex';\nimport { Kysely } from 'kysely';\nimport { DataSource } from 'typeorm';\n\
                 const knex = knexLib({ client: 'pg' });\nconst db = new Kysely({});\nconst source = new DataSource({});\n\
                 export async function GET(req) {\n  await knex('orders').where({ id: 1 }).first();\n  \
                 await knex('notes').where({ id: 1 }).update({});\n  await knex.into('logs').insert({});\n  \
                 await db.selectFrom('people as p').selectAll().execute();\n  await db.deleteFrom('carts').execute();\n  \
                 await knex(req.table).del();\n  await source.getRepository(Order).find();\n}";
    let map = map_of(&[
        ("package.json", r#"{ "dependencies": { "next": "15" } }"#),
        ("app/api/x/route.ts", route),
    ]);
    let file = "app/api/x/route.ts";
    let link =
        |does: &str, to: &str, line: u32| format!("GET /api/x {does} {to} @ {file}:{line} exact");
    assert_eq!(
        linked(&map),
        [
            link("reads", "orders", 8),
            link("reads", "people", 11),
            link("writes", "carts", 12),
            link("writes", "logs", 10),
            link("writes", "notes", 9),
        ]
    );
    assert_eq!(
        open_ends(&map),
        [
            format!("name_built_at_run_time writes store - @ {file}:13 x1"),
            format!("action_not_shown - store typeorm @ {file}:14 x1"),
        ]
    );
}

#[test]
fn a_row_that_drizzle_writes_is_not_read_as_sql() {
    let map = map_of(&[
        ("package.json", r#"{ "dependencies": { "next": "15" } }"#),
        (
            "app/api/x/route.ts",
            "import { drizzle } from 'drizzle-orm/node-postgres';\nimport { pgTable } from 'drizzle-orm/pg-core';\n\
             const db = drizzle('u');\nconst orders = pgTable('orders', {});\n\
             export async function POST(req) {\n  await db.insert(orders).values(await req.json());\n}",
        ),
    ]);
    assert_eq!(
        linked(&map),
        ["POST /api/x writes orders @ app/api/x/route.ts:6 exact"]
    );
    assert_eq!(open_ends(&map), [""; 0]);
}
