//! Shapes found by reading real apps: correct code that was reported by mistake once and code that
//! was taken for a check and is none. Every name is made up.

use super::*;

const LIST: &str = "import { db } from '@/lib/db';\nexport async function GET() {\n  return Response.json(await db.invoice.findMany());\n}\n";
/// Lets everything under `/api` and `/auth` through, as most starters do.
const PAGES_ONLY: (&str, &str) = (
    "proxy.ts",
    "import { NextResponse } from 'next/server';\nimport { auth } from '@/auth';\nexport async function proxy(request) {\n  if (!(await auth())) return NextResponse.redirect(new URL('/login', request.url));\n  return NextResponse.next();\n}\nexport const config = { matcher: ['/((?!api|auth|_next).*)'] };\n",
);

// ── signing in ──────────────────────────────────────────────────────────────────────────

#[test]
fn every_step_of_signing_in_is_open_to_everybody() {
    let step = "import { db } from '@/lib/db';\nexport async function POST(request) {\n  const { email } = await request.json();\n  const user = await db.user.findUnique({ where: { email } });\n  if (!user) return new Response(null, { status: 404 });\n  await db.user.update({ where: { email }, data: { tries: 0 } });\n  return new Response(null);\n}\n";
    for at in [
        "app/api/auth/join/route.ts",
        "app/api/auth/resend-code/route.ts",
        "app/api/auth/unlock-account/route.ts",
        "app/api/auth/saml/userinfo/route.ts",
        "app/api/auth/two-factor/route.ts",
        "app/api/auth/callback/route.ts",
        "app/verify/route.ts",
    ] {
        for gate in [PROXY, PAGES_ONLY] {
            assert_silent(&[AUTH, gate, DB, (at, step)]);
        }
    }
    // The same words elsewhere are no sign in: this confirms somebody's booking.
    for at in [
        "app/api/bookings/confirm/route.ts",
        "app/api/orders/session/route.ts",
        "app/api/orders/verify/route.ts",
    ] {
        assert_fault(&[AUTH, PROXY, DB, (at, step)], &format!("{at}:4"));
    }
    // Standing below `/api/auth` is not enough.
    assert_fault(
        &[AUTH, PROXY, DB, ("app/api/auth/people/route.ts", LIST)],
        "app/api/auth/people/route.ts:3",
    );
}

#[test]
fn an_address_that_says_whether_a_name_is_free_is_not_determined() {
    let free = "import { db } from '@/lib/db';\nexport async function POST(request) {\n  const { name } = await request.json();\n  const taken = await db.profile.count({ where: { name } });\n  return Response.json({ free: taken === 0 });\n}\n";
    for at in [
        "app/api/nickname/available/route.ts",
        "app/api/profiles/exists/route.ts",
    ] {
        assert_not_determined(
            &[AUTH, PAGES_ONLY, DB, (at, free)],
            "whether something is free",
        );
    }
    assert_fault(
        &[
            AUTH,
            PAGES_ONLY,
            DB,
            ("app/api/nickname/find/route.ts", free),
        ],
        "app/api/nickname/find/route.ts:4",
    );
}

// ── a check that is made by the code of a package ───────────────────────────────────────

#[test]
fn a_token_handed_to_a_package_together_with_the_code_is_not_determined() {
    let package = PACKAGE.replace("\"date-fns\"", "\"staff-sync\": \"1\", \"date-fns\"");
    let direct = "import { headers } from 'next/headers';\nimport { sync } from 'staff-sync';\nimport { db } from '@/lib/db';\nasync function onEvent(event) {\n  await db.user.delete({ where: { email: event.email } });\n}\nexport async function POST(request) {\n  const list = await headers();\n  const secret = list.get('Authorization');\n  const answer = await sync.requests.handle({ body: await request.json(), secret }, onEvent);\n  return Response.json(answer);\n}\n";
    let helper = "import { sync } from 'staff-sync';\nimport { tokenOf } from '@/lib/token';\nimport { db } from '@/lib/db';\nexport default async function handler(req, res) {\n  const message = { body: req.body, secret: tokenOf(req) };\n  const answer = await sync.handle(message, async (event) => {\n    await db.user.delete({ where: { email: event.email } });\n  });\n  res.status(200).json(answer);\n}\n";
    let token = "export function tokenOf(req) {\n  const header = req.headers.authorization || null;\n  return header ? header.split(' ')[1] : null;\n}\n";
    let app = [
        AUTH,
        PAGES_ONLY,
        DB,
        ("package.json", package.as_str()),
        ("lib/token.ts", token),
    ];
    let why = "the code does not show whether that is checked there";
    assert_not_determined(&with(&app, "app/api/staff/route.ts", direct), why);
    let row = assert_not_determined(&with(&app, "pages/api/staff/[...step].ts", helper), why);
    assert!(row.contains("`/api/staff/[...step]`"), "{row}");
    // With no token in it, the package has nothing to check.
    let open = direct.replace(", secret }", " }");
    assert_fault(
        &with(&app, "app/api/staff/route.ts", &open),
        "app/api/staff/route.ts:10",
    );
}

#[test]
fn a_finished_payment_asked_for_at_the_payment_service_is_a_check() {
    let package = PACKAGE.replace("\"date-fns\"", "\"stripe\": \"18\", \"date-fns\"");
    let back = "import { db } from '@/lib/db';\nimport { stripe } from '@/lib/stripe';\nexport async function GET(request) {\n  const id = request.nextUrl.searchParams.get('session_id');\n  const paid = await stripe.checkout.sessions.retrieve(id);\n  const buyer = await db.user.findUnique({ where: { id: paid.client_reference_id } });\n  if (!buyer) throw new Error('unknown');\n  return Response.json({ plan: buyer.plan });\n}\n";
    let app = [
        AUTH,
        PAGES_ONLY,
        DB,
        ("package.json", package.as_str()),
        ("lib/stripe.ts", "import Stripe from 'stripe';\nexport const stripe = new Stripe(process.env.STRIPE_SECRET_KEY);\n"),
        ("app/api/pay/done/route.ts", back),
    ];
    assert_silent(&app);
    // A customer of the payment service named by the visitor proves nothing.
    let named = back.replace("checkout.sessions.retrieve", "customers.retrieve");
    assert_fault(
        &with(&app, "app/api/pay/done/route.ts", &named),
        "app/api/pay/done/route.ts:6",
    );
}

/// The settings of a sign in package read the user table to sign somebody in.
#[test]
fn the_settings_of_the_sign_in_package_are_no_place() {
    let settings = "import CredentialsProvider from 'next-auth/providers/credentials';\nimport { db } from '@/lib/db';\nexport const settingsFor = (req, res) => {\n  const providers = [];\n  providers.push(\n    CredentialsProvider({\n      async authorize({ email }) {\n        return db.user.findUnique({ where: { email } });\n      },\n    }),\n  );\n  const settings = {\n    providers,\n    callbacks: {\n      async session({ session }) {\n        session.user = await db.user.findUnique({ where: { email: session.user.email } });\n        return session;\n      },\n    },\n  };\n  return settings;\n};\n";
    let session = "import { getServerSession } from 'next-auth/next';\nimport { settingsFor } from '@/lib/settings';\nexport const readSession = async (req, res) => {\n  const settings = settingsFor(req, res);\n  return await getServerSession(req, res, settings);\n};\n";
    let own = "import { db } from '@/lib/db';\nimport { readSession } from '@/lib/session';\nexport default async function handler(req, res) {\n  const session = await readSession(req, res);\n  const invoices = await db.invoice.findMany({ where: { ownerId: session.user.id } });\n  res.json(invoices);\n}\n";
    let app = [
        AUTH,
        PROXY,
        DB,
        ("lib/settings.ts", settings),
        ("lib/session.ts", session),
        ("pages/api/invoices.ts", own),
    ];
    assert_silent(&app);
    // The session is read and never used: a finding, and no "could not be followed".
    let unread = own.replace("{ where: { ownerId: session.user.id } }", "");
    assert_fault(
        &with(&app, "pages/api/invoices.ts", &unread),
        "pages/api/invoices.ts:5",
    );
}

#[test]
fn a_row_of_the_person_that_must_be_there_is_a_check() {
    let drop = "import { auth } from '@/auth';\nimport { db } from '@/lib/db';\nexport async function DELETE(request) {\n  const session = await auth();\n  const id = request.nextUrl.searchParams.get('id');\n  await db.invoice.findFirstOrThrow({ where: { id, ownerId: session.user.id } });\n  await db.invoice.delete({ where: { id } });\n  return new Response(null);\n}\n";
    let at = "app/api/invoices/route.ts";
    assert_silent(&[AUTH, PROXY, DB, (at, drop)]);
    // Any row will do, or a missing row stops nothing.
    let anybodys = drop.replace("id, ownerId: session.user.id", "id");
    assert_eq!(
        faults(&run(&[AUTH, PROXY, DB, (at, &anybodys)])),
        [format!("{at}:6")]
    );
    let ignored = drop.replace("findFirstOrThrow", "findFirst");
    assert_fault(&[AUTH, PROXY, DB, (at, &ignored)], &format!("{at}:7"));
}

// ── what is taken for a check and is none ───────────────────────────────────────────────

/// `getSession` that passes an unknown error on: it does not turn the signed out away.
#[test]
fn an_error_that_is_passed_on_is_no_check() {
    let package = PACKAGE.replace("\"date-fns\"", "\"better-auth\": \"1.4.0\", \"date-fns\"");
    let session = "import { isAPIError } from 'better-auth/api';\nimport { headers } from 'next/headers';\nimport { service } from '@/lib/service';\nconst isOver = (error) => isAPIError(error) && error.status === 'UNAUTHORIZED';\nexport const getSession = async () => {\n  try {\n    return await service.api.getSession({ headers: await headers() });\n  } catch (error) {\n    if (!isOver(error)) throw error;\n    return null;\n  }\n};\n";
    let service =
        "import { betterAuth } from 'better-auth';\nexport const service = betterAuth({});\n";
    let proxy = PROXY
        .1
        .replace("@/auth", "@/lib/session")
        .replace("auth", "getSession");
    let page = "import { db } from '@/lib/db';\nimport { getSession } from '@/lib/session';\nexport default async function Page() {\n  const session = await getSession();\n  const invoices = await db.invoice.findMany();\n  return <p>{session?.user.name}{invoices.length}</p>;\n}\n";
    let app = [
        DB,
        ("proxy.ts", proxy.as_str()),
        ("package.json", package.as_str()),
        ("lib/service.ts", service),
        ("lib/session.ts", session),
        ("app/invoices/page.tsx", page),
    ];
    assert_fault(&app, "app/invoices/page.tsx:5");
    let checked = page.replace(
        "  const invoices",
        "  if (!session) throw new Error('signed out');\n  const invoices",
    );
    assert_silent(&with(&app, "app/invoices/page.tsx", &checked));
}

/// The outermost layout stands above the sign in page too, so it protects nothing.
#[test]
fn a_layout_above_the_sign_in_page_protects_nothing() {
    let layout = "import { redirect } from 'next/navigation';\nimport { auth } from '@/auth';\nexport default async function Layout({ children }) {\n  const session = await auth();\n  if (!session) redirect('/login');\n  return <main>{children}</main>;\n}\n";
    let page = "import { db } from '@/lib/db';\nexport default async function Page() {\n  return <p>{(await db.article.findMany()).length}</p>;\n}\n";
    let login = "'use client';\nexport default function Page() {\n  return <form />;\n}\n";
    let app = [
        AUTH,
        DB,
        ("app/layout.tsx", layout),
        ("app/login/page.tsx", login),
        ("app/articles/page.tsx", page),
    ];
    assert_silent(&app);
    // One folder further in, the sign in page is not below it.
    let inner = [
        AUTH,
        DB,
        ("app/(inside)/layout.tsx", layout),
        ("app/login/page.tsx", login),
        ("app/(inside)/articles/page.tsx", page),
    ];
    assert_fault(&inner, "app/(inside)/articles/page.tsx:3");
}

/// A layout that looks something up to decide whether a part of the app is switched on.
#[test]
fn a_layout_that_shows_nothing_of_what_it_reads_is_no_place() {
    let part = "import { notFound } from 'next/navigation';\nimport { db } from '@/lib/db';\nexport async function stopWhenOff(id) {\n  const account = await db.account.findUnique({ where: { id } });\n  if (!account.reports) notFound();\n}\n";
    let layout = "import { stopWhenOff } from '@/lib/part';\nexport default async function Layout({ params, children }) {\n  const { id } = await params;\n  await stopWhenOff(id);\n  return <section>{children}</section>;\n}\n";
    let app = [
        AUTH,
        PROXY,
        DB,
        ("lib/part.ts", part),
        ("app/[id]/reports/layout.tsx", layout),
    ];
    assert_silent(&app);
    let shown = "import { db } from '@/lib/db';\nexport default async function Layout({ params, children }) {\n  const { id } = await params;\n  const account = await db.account.findUnique({ where: { id } });\n  return <section><h1>{account.email}</h1>{children}</section>;\n}\n";
    assert_fault(
        &with(&app, "app/[id]/reports/layout.tsx", shown),
        "app/[id]/reports/layout.tsx:4",
    );
    let by_part = "import { Head } from '@/lib/head';\nexport default async function Layout({ children }) {\n  return <section><Head />{children}</section>;\n}\n";
    let head = "import { db } from '@/lib/db';\nexport async function Head() {\n  const accounts = await db.account.findMany();\n  return <h1>{accounts.length}</h1>;\n}\n";
    let mut with_head = with(&app, "app/[id]/reports/layout.tsx", by_part);
    with_head.push(("lib/head.tsx", head));
    assert_fault(&with_head, "app/[id]/reports/layout.tsx:3");
}

// ── what is taken for data and is none ──────────────────────────────────────────────────

#[test]
fn the_client_of_another_service_is_no_database() {
    let package = PACKAGE.replace(
        "\"date-fns\"",
        "\"sign-here\": \"2\", \"mail-out\": \"4\", \"date-fns\"",
    );
    let client = "import { SignHere } from 'sign-here';\nexport const getSigning = () => new SignHere({ apiKey: process.env.SIGN_KEY });\n";
    let done = "import { getSigning } from '@/lib/signing';\nexport async function POST(request) {\n  const { id } = await request.json();\n  const signing = getSigning();\n  await signing.documents.update({ id, folder: 'done' });\n  return new Response(null);\n}\n";
    let mail = "export async function POST(request) {\n  const { email } = await request.json();\n  await fetch('https://api.mail.example/emails', {\n    method: 'POST',\n    headers: { Authorization: `Bearer ${process.env.MAIL_API_KEY}` },\n    body: JSON.stringify({ to: 'us@acme.example', email }),\n  });\n  return new Response(null);\n}\n";
    let hash = "import crypto from 'node:crypto';\nexport async function POST(request) {\n  const sum = crypto.createHash('sha256').update(await request.text()).digest('hex');\n  return Response.json({ sum });\n}\n";
    let app = [
        AUTH,
        PAGES_ONLY,
        DB,
        ("package.json", package.as_str()),
        ("lib/signing.ts", client),
    ];
    // A contact form takes something in from everybody.
    assert_silent(&with(&app, "app/api/contact/route.ts", mail));
    assert_silent(&with(&app, "app/api/sum/route.ts", hash));
    assert_silent(&[AUTH, PROXY, ("app/api/sum/route.ts", hash)]);
    assert_not_determined(
        &with(&app, "app/api/signed/route.ts", done),
        "it asks another service with a secret of the app",
    );
    // Behind the proxy only, the app says itself that this is protected.
    let behind = with(
        &with(&app, "proxy.ts", PROXY.1),
        "app/api/signed/route.ts",
        done,
    );
    assert_fault(&behind, "app/api/signed/route.ts:5");
    // A database behind a function of its own is a database.
    let by_function = "import { PrismaClient } from '@prisma/client';\nexport const getDb = () => new PrismaClient();\n";
    let list = "import { getDb } from '@/lib/client';\nexport async function GET() {\n  return Response.json(await getDb().invoice.findMany());\n}\n";
    let mut database = with(&app, "app/api/invoices/route.ts", list);
    database.push(("lib/client.ts", by_function));
    assert_fault(&database, "app/api/invoices/route.ts:3");
}

// ── code that is there and was not found ────────────────────────────────────────────────

#[test]
fn the_import_names_of_a_package_and_files_that_are_no_code_are_followed() {
    let package = PACKAGE.replace(
        "\"dependencies\"",
        "\"imports\": { \"#lib/*\": \"./code/lib/*.ts\", \"#ui\": { \"default\": \"./code/ui.tsx\" } }, \"dependencies\"",
    );
    let page = "import words from '../../words/en.json';\nimport { db } from '#lib/db';\nimport { join } from '#lib/join';\nimport { Box } from '#ui';\nimport { parse } from 'hoisted-parser';\nimport { auth } from '@/auth';\nexport default async function Page() {\n  const session = await auth();\n  if (!session) return null;\n  parse(words);\n  return <Box name={join('a', words)}>{(await db.article.findMany()).length}</Box>;\n}\n";
    let app = [
        AUTH,
        PROXY,
        ("package.json", package.as_str()),
        ("code/lib/db.ts", DB.1),
        (
            "code/lib/join.ts",
            "export const join = (...parts) => parts.join(' ');\n",
        ),
        (
            "code/ui.tsx",
            "export const Box = ({ name, children }) => <div title={name}>{children}</div>;\n",
        ),
        ("app/articles/page.tsx", page),
    ];
    assert_silent(&app);
    let open = page.replace("  if (!session) return null;\n", "");
    assert_fault(
        &with(&app, "app/articles/page.tsx", &open),
        "app/articles/page.tsx:10",
    );
    // A folder of the app that is not there is still said.
    let gone = open.replace("'hoisted-parser'", "'code/reader'");
    assert_not_determined(
        &with(&app, "app/articles/page.tsx", &gone),
        "`parse` from `code/reader`",
    );
}

#[test]
fn one_function_for_every_method_is_one_place() {
    let handler = "import { db } from '@/lib/db';\nconst handler = async () => Response.json(await db.invoice.findMany());\nexport { handler as GET, handler as POST, handler as DELETE };\n";
    let row = assert_fault(
        &[AUTH, PROXY, DB, ("app/api/invoices/route.ts", handler)],
        "app/api/invoices/route.ts:2",
    );
    assert!(
        row.message.contains("The address `/api/invoices` reads"),
        "{}",
        row.message
    );
}

/// A session of the app's own, found by the token in the cookie header.
#[test]
fn a_session_found_by_the_token_in_the_cookie_header_is_a_check() {
    let session = "import { parse } from 'cookie';\nimport { store } from '@/lib/store';\nimport { read } from '@/lib/guest';\nexport async function guestOf(req, id) {\n  const all = parse(req.headers.cookie || '');\n  const token = all[`guest_${id}`];\n  if (!token) return null;\n  const guest = await store.get(`guest:${token}`);\n  return guest && guest.until > Date.now() ? guest : null;\n}\nexport async function guestBy(req, id) {\n  const token = parse(req.headers.cookie || '')[`guest_${id}`];\n  return read(token);\n}\n";
    let read = "import { store } from '@/lib/store';\nexport async function read(token) {\n  if (!token) return null;\n  return store.get(`guest:${token}`);\n}\n";
    let file = "import { db } from '@/lib/db';\nimport { guestOf } from '@/lib/session';\nexport default async function handler(req, res) {\n  const { id } = req.query;\n  const invitation = await db.invitation.findUnique({ where: { id } });\n  if (!invitation) return res.status(404).end();\n  const guest = await guestOf(req, id);\n  if (!guest) return res.status(401).end();\n  res.json(await db.invoice.findUnique({ where: { id: invitation.invoiceId } }));\n}\n";
    let package = PACKAGE.replace("\"date-fns\"", "\"@upstash/redis\": \"1\", \"date-fns\"");
    let app = [
        AUTH,
        PAGES_ONLY,
        DB,
        ("package.json", package.as_str()),
        ("lib/session.ts", session),
        ("lib/guest.ts", read),
        (
            "lib/store.ts",
            "import { Redis } from '@upstash/redis';\nexport const store = new Redis({});\n",
        ),
        ("pages/api/file.ts", file),
    ];
    assert_silent(&app);
    assert_silent(&with(
        &app,
        "pages/api/file.ts",
        &file.replace("guestOf", "guestBy"),
    ));
    // The id in the address is no token.
    let by_id = file.replace(
        "await guestOf(req, id)",
        "await db.view.findUnique({ where: { id: req.query.view } })",
    );
    assert_fault(
        &with(&app, "pages/api/file.ts", &by_id),
        "pages/api/file.ts:9",
    );
    // A cookie that is only there proves nothing.
    let there = "import { parse } from 'cookie';\nexport async function guestOf(req, id) {\n  return parse(req.headers.cookie || '')[`guest_${id}`];\n}\n";
    assert_not_determined(
        &with(&app, "lib/session.ts", there),
        "which is no proof of who is asking",
    );
}

// ── what nothing was said about ─────────────────────────────────────────────────────────

/// The database keeps every row for its owner and the secret key goes past that, at an address
/// the proxy leaves out. The name of the table does not say that anything is at stake.
#[test]
fn rows_that_belong_to_somebody_read_with_the_secret_key_are_said() {
    let sql = "create table public.engines (id uuid primary key, user_id uuid not null, label text);\nalter table public.engines enable row level security;\ncreate policy \"Allow full access to own engines\"\n  on public.engines\nusing (user_id = auth.uid());\ncreate policy \"shared engines\" on public.engines for select using (sharing <> 'private');\n";
    let route = "import { createClient } from '@supabase/supabase-js';\nexport async function POST(request) {\n  const { id } = await request.json();\n  const admin = createClient(process.env.SUPABASE_URL, process.env.SUPABASE_SERVICE_ROLE_KEY);\n  const { data } = await admin.from('engines').select('*').eq('id', id).single();\n  return Response.json(data);\n}\n";
    let app = [
        AUTH,
        PAGES_ONLY,
        ("supabase/migrations/20260101000000_init.sql", sql),
        ("app/api/run/route.ts", route),
    ];
    assert_not_determined(
        &app,
        "the database gives the rows of `engines` to their owner only",
    );
    // Rows that the database gives to everybody are no secret.
    let open = sql.replace("sharing <> 'private'", "true");
    assert_silent(&with(
        &app,
        "supabase/migrations/20260101000000_init.sql",
        &open,
    ));
    let no_owner = "create table public.engines (id uuid primary key, label text);\nalter table public.engines enable row level security;\n";
    assert_silent(&with(
        &app,
        "supabase/migrations/20260101000000_init.sql",
        no_owner,
    ));
}

/// A cookie that switches a part of the app on for a tester says nothing about who is asking.
#[test]
fn a_cookie_with_the_switches_of_the_app_is_no_check() {
    let switches = "import { cookies } from 'next/headers';\nimport { notFound } from 'next/navigation';\nexport const SWITCHES_COOKIE = 'feature-overrides';\nexport async function requirePart(part) {\n  const jar = await cookies();\n  const on = JSON.parse(jar.get(SWITCHES_COOKIE)?.value ?? '{}');\n  if (on[part] === false) notFound();\n}\n";
    let page = "import { db } from '@/lib/db';\nimport { requirePart } from '@/lib/parts';\nexport default async function Page() {\n  await requirePart('reports');\n  return <p>{(await db.invoice.findMany()).length}</p>;\n}\n";
    let app = [
        AUTH,
        PROXY,
        DB,
        ("lib/parts.ts", switches),
        ("app/reports/page.tsx", page),
    ];
    assert_fault(&app, "app/reports/page.tsx:5");
    let by_text = switches.replace("jar.get(SWITCHES_COOKIE)", "jar.get('beta-features')");
    assert_fault(
        &with(&app, "lib/parts.ts", &by_text),
        "app/reports/page.tsx:5",
    );
    // The same jar, handed on to the code that finds the person in it.
    let person = "import { db } from '@/lib/db';\nexport async function personIn(jar) {\n  return db.session.findUnique({ where: { id: jar.get('session')?.value } });\n}\n";
    let both = "import { cookies } from 'next/headers';\nimport { db } from '@/lib/db';\nimport { personIn } from '@/lib/person';\nexport default async function Page() {\n  const jar = await cookies();\n  const theme = jar.get('theme')?.value;\n  const person = await personIn(jar);\n  if (!person) return null;\n  return <p className={theme}>{(await db.invoice.findMany()).length}</p>;\n}\n";
    let mut handed_on = with(&app, "app/reports/page.tsx", both);
    handed_on.push(("lib/person.ts", person));
    assert_silent(&handed_on);
}

#[test]
fn a_file_beside_a_route_is_no_route() {
    let app = [
        AUTH,
        PROXY,
        DB,
        ("app/api/invoices/route.helpers.ts", LIST),
        ("app/invoices/page.parts.tsx", "import { db } from '@/lib/db';\nexport default async function Page() {\n  return <p>{(await db.invoice.findMany()).length}</p>;\n}\n"),
    ];
    assert_silent(&app);
    assert_fault(
        &with(&app, "app/api/invoices/route.ts", LIST),
        "app/api/invoices/route.ts:3",
    );
}

/// A proxy that closes the app for maintenance, with a cookie for the people who work on it.
#[test]
fn a_proxy_for_maintenance_is_no_sign_in() {
    let proxy = "import { NextResponse } from 'next/server';\nimport { isBypass, BYPASS_COOKIE } from '@/lib/maintenance';\nexport async function proxy(request) {\n  if (process.env.MAINTENANCE === '1') {\n    const bypass = request.cookies.get(BYPASS_COOKIE)?.value;\n    if (!bypass || !(await isBypass(bypass))) {\n      return NextResponse.redirect(new URL('/maintenance', request.url));\n    }\n  }\n  return NextResponse.next();\n}\nexport const config = { matcher: ['/((?!api|_next).*)'] };\n";
    let lib = "export const BYPASS_COOKIE = 'maintenance-bypass';\nexport const isBypass = async (value) => value === process.env.BYPASS;\n";
    let page = "import { db } from '@/lib/db';\nexport default async function Page({ params }) {\n  const { id } = await params;\n  const event = await db.event.findUnique({ where: { id } });\n  return <p>{event.title}{(await db.user.findUnique({ where: { id: event.host } })).name}</p>;\n}\n";
    let app = [
        AUTH,
        DB,
        ("proxy.ts", proxy),
        ("lib/maintenance.ts", lib),
        ("app/e/[id]/page.tsx", page),
    ];
    let rows = run(&app);
    assert!(faults(&rows).is_empty(), "{rows:#?}");
    // The same with a token compared in constant time, in functions of its own.
    let by_parts = "import { NextResponse } from 'next/server';\nimport { isMaintenance, isValidBypassToken, isValidBypassCookie, BYPASS_COOKIE } from '@/lib/maintenance';\nasync function handleMaintenance(req) {\n  const token = req.nextUrl.searchParams.get('token');\n  if (token && (await isValidBypassToken({ token }))) return NextResponse.redirect(new URL('/', req.nextUrl));\n  const bypass = req.cookies.get(BYPASS_COOKIE)?.value;\n  if (bypass && (await isValidBypassCookie({ value: bypass }))) return null;\n  return NextResponse.redirect(new URL('/maintenance', req.nextUrl));\n}\nexport const proxy = async (req) => {\n  if (isMaintenance()) {\n    const res = await handleMaintenance(req);\n    if (res) return res;\n  }\n  return NextResponse.next();\n};\nexport const config = { matcher: ['/((?!api|_next).*)'] };\n";
    let compared = "import { timingSafeEqual } from 'node:crypto';\nexport const BYPASS_COOKIE = 'maintenance-bypass';\nexport const isMaintenance = () => process.env.MAINTENANCE === '1';\nexport async function isValidBypassToken({ token }) {\n  return timingSafeEqual(Buffer.from(token), Buffer.from(process.env.BYPASS));\n}\nexport async function isValidBypassCookie({ value }) {\n  return timingSafeEqual(Buffer.from(value), Buffer.from(process.env.BYPASS));\n}\n";
    let rows = run(&with(
        &with(&app, "proxy.ts", by_parts),
        "lib/maintenance.ts",
        compared,
    ));
    assert!(faults(&rows).is_empty(), "{rows:#?}");
    // A part of the app with its own check in the layout is judged by that one.
    let layout = "import { redirect } from 'next/navigation';\nimport { auth } from '@/auth';\nexport default async function Layout({ children }) {\n  if (!(await auth())) redirect('/login');\n  return <main>{children}</main>;\n}\n";
    let mut inside = with(&app, "app/(inside)/people/page.tsx", "import { db } from '@/lib/db';\nexport default async function Page() {\n  return <p>{await db.user.count()}</p>;\n}\n");
    inside.push(("app/(inside)/layout.tsx", layout));
    let rows = run(&inside);
    assert_eq!(faults(&rows), ["app/(inside)/people/page.tsx:3"]);
    assert!(
        rows[0].message.contains("app/(inside)/layout.tsx"),
        "{}",
        rows[0].message
    );
}

/// A proxy that reads a cookie and sends somebody elsewhere is no sign in by that alone.
#[test]
fn a_proxy_that_only_remembers_where_somebody_came_from_is_no_sign_in() {
    let proxy = "import { NextResponse } from 'next/server';\nimport { remember } from '@/lib/came-from';\nexport async function proxy(request) {\n  if (request.nextUrl.hostname === 'www.acme.example') {\n    return NextResponse.redirect(new URL(request.nextUrl.pathname, 'https://acme.example'));\n  }\n  const response = NextResponse.next();\n  const known = request.cookies.get('acme_ref')?.value;\n  if (!known) remember(request.cookies.get('acme_ref'), response);\n  return response;\n}\nexport const config = { matcher: ['/((?!api|_next).*)'] };\n";
    let page = "import { db } from '@/lib/db';\nexport default async function Page() {\n  return <p>{(await db.user.findMany()).length}</p>;\n}\n";
    let app = [
        AUTH,
        DB,
        ("proxy.ts", proxy),
        ("lib/came-from.ts", "export function remember(value, response) {\n  response.cookies.set('acme_ref', value ?? 'direct');\n}\n"),
        ("app/people/page.tsx", page),
    ];
    assert_silent(&app);
    // Sent to the sign in page, or a cookie that says what it is: that is a sign in.
    for (from, to) in [
        ("'https://acme.example'", "request.url"),
        (
            "cookies.get('acme_ref')?.value;",
            "cookies.get('acme_session')?.value;",
        ),
    ] {
        let mut text = proxy.replace(from, to);
        if to == "request.url" {
            text = text
                .replace(
                    "request.nextUrl.hostname === 'www.acme.example'",
                    "!request.cookies.get('acme')",
                )
                .replace("new URL(request.nextUrl.pathname", "new URL('/login'");
        }
        assert_fault(&with(&app, "proxy.ts", &text), "app/people/page.tsx:3");
    }
}

/// An action is judged by the pages that use it, each action of a file by its own.
#[test]
fn an_action_that_an_open_page_uses_too_is_meant_for_everybody() {
    let actions = "'use server';\nimport { db } from '@/lib/db';\nexport async function loginWay(email) {\n  return (await db.user.findUnique({ where: { email } })) ? 'password' : 'email';\n}\nexport async function dropMember(id) {\n  await db.user.delete({ where: { id } });\n}\nexport async function answer(id) {\n  await db.guest.update({ where: { id }, data: { coming: true } });\n}\n";
    let layout = "import { redirect } from 'next/navigation';\nimport { auth } from '@/auth';\nexport default async function Layout({ children }) {\n  if (!(await auth())) redirect('/login');\n  return <main>{children}</main>;\n}\n";
    let button = |name: &str, from: &str| {
        format!("'use client';\nimport {{ {name} }} from '{from}';\nexport function Button({{ id }}) {{\n  return <button onClick={{() => {name}(id)}}>go</button>;\n}}\n")
    };
    let page = |from: &str| {
        format!("import {{ Button }} from '{from}';\nexport default function Page() {{\n  return <Button id=\"1\" />;\n}}\n")
    };
    let (way, drop, coming) = (
        button("loginWay", "@/features/actions"),
        button("dropMember", "@/features"),
        button("answer", "@/features/actions"),
    );
    let (login, people, guest) = (
        page("@/features/way"),
        page("@/features/drop"),
        page("@/features/coming"),
    );
    let app = [
        AUTH,
        DB,
        ("features/actions.ts", actions),
        ("features/index.ts", "export * from './actions';\n"),
        ("features/way.tsx", way.as_str()),
        ("features/drop.tsx", drop.as_str()),
        ("features/coming.tsx", coming.as_str()),
        ("app/login/page.tsx", login.as_str()),
        ("app/guest/[id]/page.tsx", guest.as_str()),
        ("app/(inside)/layout.tsx", layout),
        ("app/(inside)/people/page.tsx", people.as_str()),
        ("app/(inside)/guests/page.tsx", guest.as_str()),
    ];
    assert_fault(&app, "features/actions.ts:7");
    // Two closed pages of which one runs in the browser and one stands in a folder for admins.
    let in_browser = format!("'use client';\n{people}");
    let mut two = with(&app, "app/(admin)/people/page.tsx", &in_browser);
    two.retain(|(p, _)| *p != "app/(inside)/people/page.tsx");
    two.push(("app/(inside)/staff/page.tsx", people.as_str()));
    assert_fault(&two, "features/actions.ts:7");
}

/// The check of a layout may stand in a component around the page.
#[test]
fn a_layout_whose_check_stands_in_a_component_around_the_page() {
    let layout = "import { Suspense } from 'react';\nimport { redirect } from 'next/navigation';\nimport { auth } from '@/auth';\nasync function StaffOnly({ children }) {\n  const session = await auth();\n  if (session?.user.role !== 'staff') redirect('/');\n  return <main>{children}</main>;\n}\nexport default function Layout({ children }) {\n  return (\n    <Suspense>\n      <StaffOnly>{children}</StaffOnly>\n    </Suspense>\n  );\n}\n";
    let page = "import { db } from '@/lib/db';\nexport default async function Page() {\n  return <p>{await db.user.count()}</p>;\n}\n";
    let app = [
        AUTH,
        DB,
        ("app/office/layout.tsx", layout),
        ("app/office/page.tsx", page),
    ];
    let row = assert_fault(&app, "app/office/page.tsx:3");
    assert!(
        row.message.contains("app/office/layout.tsx"),
        "{}",
        row.message
    );
    // A menu that shows nothing to the signed out turns nobody away.
    let menu = layout
        .replace("redirect('/');\n", "return null;\n")
        .replace("<main>{children}</main>", "<a href=\"/me\">me</a>")
        .replace(
            "<StaffOnly>{children}</StaffOnly>",
            "<StaffOnly />{children}",
        );
    assert_silent(&with(&app, "app/office/layout.tsx", &menu));
}

/// `withStep(handler, requireStaff)`: the check is a function that the wrapper is handed.
#[test]
fn a_check_that_a_wrapper_is_handed_by_name() {
    let wrap = "import { auth } from '@/auth';\nfunction withStep(handler, step, scope) {\n  return async (request, context) => {\n    let current = request;\n    if (step) {\n      const answer = await step(request);\n      if (answer instanceof Response) return answer;\n      current = answer;\n    }\n    return handler(current, context);\n  };\n}\nasync function staffStep(request) {\n  const session = await auth();\n  if (!session?.user) return Response.json({ error: 'signed out' }, { status: 401 });\n  request.user = session.user;\n  return request;\n}\nasync function logStep(request) {\n  if (!request.headers.get('x-trace')) return request;\n  console.log(request.url);\n  return request;\n}\nexport function withStaff(scope: string, handler: Handler): Handler;\nexport function withStaff(handler: Handler): Handler;\nexport function withStaff(first: string | Handler, handler?: Handler): Handler {\n  if (typeof first === 'string') return withStep(handler!, staffStep, first);\n  return withStep(first, staffStep);\n}\nexport function withLog(scope, handler) {\n  return withStep(handler, logStep, scope);\n}\n";
    let route = "import { db } from '@/lib/db';\nimport { withStaff } from '@/lib/wrap';\nexport const GET = withStaff('people', async () => {\n  const people = await listAll();\n  return Response.json(people);\n});\nasync function listAll() {\n  return db.user.findMany();\n}\n";
    let app = [
        AUTH,
        PROXY,
        DB,
        ("lib/wrap.ts", wrap),
        ("app/api/people/route.ts", route),
    ];
    assert_silent(&app);
    assert_fault(
        &with(
            &app,
            "app/api/people/route.ts",
            &route.replace("withStaff", "withLog"),
        ),
        "app/api/people/route.ts:4",
    );
}

/// The token is read in one function and looked up in the next: a session of the app's own.
#[test]
fn a_session_token_that_goes_from_one_helper_to_the_next() {
    let session = "import { cookies } from 'next/headers';\nimport { db } from '@/lib/db';\nimport { digest } from '@/lib/digest';\nconst NAME = 'session';\nexport async function readToken() {\n  const jar = await cookies();\n  return jar.get(NAME)?.value;\n}\nexport async function findSession(token) {\n  const id = digest(token);\n  const found = await db.session.findUnique({ where: { id } });\n  if (!found) return { session: null, user: null };\n  const user = await db.user.findUnique({ where: { id: found.userId } });\n  return { session: found, user };\n}\nexport async function validate() {\n  const token = await readToken();\n  if (!token) return { session: null, user: null };\n  return findSession(token);\n}\nexport const currentUser = async () => {\n  const { user } = await validate();\n  return user ?? undefined;\n};\nexport const mustBeSignedIn = async () => {\n  const user = await currentUser();\n  if (!user) throw new Error('signed out');\n  return user;\n};\n";
    let action = "'use server';\nimport { db } from '@/lib/db';\nimport { mustBeSignedIn } from '@/lib/session';\nexport async function drop(id) {\n  const user = await mustBeSignedIn();\n  await db.invoice.delete({ where: { id, ownerId: user.id } });\n}\n";
    let page = "import { drop } from './actions';\nexport default function Page() {\n  return <form action={drop} />;\n}\n";
    let app = [
        AUTH,
        PROXY,
        DB,
        ("lib/digest.ts", "import { createHash } from 'node:crypto';\nexport const digest = (text) => createHash('sha256').update(text).digest('hex');\n"),
        ("lib/session.ts", session),
        ("app/invoices/actions.ts", action),
        ("app/invoices/page.tsx", page),
    ];
    assert_silent(&app);
    // The lookup in the same function that reads the token by a helper.
    let short = session.replace("return findSession(token);", "const found = await db.session.findUnique({ where: { id: token } });\n  return { session: found, user: found?.user };");
    assert_silent(&with(&app, "lib/session.ts", &short));
    // The token is there and nobody looks it up.
    let there = session.replace("return findSession(token);", "return { user: { id: 1 } };");
    assert_not_determined(
        &with(&app, "lib/session.ts", &there),
        "which is no proof of who is asking",
    );
}

/// A list of members is no part of the app for members only.
#[test]
fn a_folder_with_the_members_of_a_group_does_not_say_protected() {
    let page = "import { db } from '@/lib/db';\nexport default async function Page() {\n  return <p>{(await db.profile.findMany()).length}</p>;\n}\n";
    assert_silent(&[AUTH, DB, ("app/groups/[id]/members/page.tsx", page)]);
    assert_fault(
        &[AUTH, DB, ("app/(members)/files/page.tsx", page)],
        "app/(members)/files/page.tsx:3",
    );
}

/// The proxy of a sign in package that only keeps the session going lets everybody through.
#[test]
fn a_proxy_that_only_keeps_the_session_going_is_no_gate() {
    let package = PACKAGE.replace("\"date-fns\"", "\"@clerk/nextjs\": \"6\", \"date-fns\"");
    let page = "import { db } from '@/lib/db';\nexport default async function Page() {\n  return <p>{(await db.user.findMany()).length}</p>;\n}\n";
    let end = "export const config = { matcher: ['/((?!_next).*)'] };\n";
    let app = [
        AUTH,
        DB,
        ("package.json", package.as_str()),
        ("app/people/page.tsx", page),
    ];
    let hosted = "import { clerkMiddleware } from '@clerk/nextjs/server';\n";
    let language = "import { NextResponse } from 'next/server';\nconst known = clerkMiddleware((_auth, request) => NextResponse.next({ request }));\nexport default async function proxy(request, event) {\n  if (request.nextUrl.pathname === '/old') return NextResponse.redirect(new URL('/new', request.url));\n  return known(request, event);\n}\n";
    for idle in [
        format!("{hosted}export default clerkMiddleware();\n{end}"),
        format!("{hosted}{language}{end}"),
        format!("export {{ auth as proxy }} from '@/auth';\n{end}"),
        format!("import {{ auth }} from '@/auth';\nexport default auth;\n{end}"),
    ] {
        assert_silent(&with(&app, "proxy.ts", &idle));
    }
    let settings = "import NextAuth from 'next-auth';\nexport const { auth } = NextAuth({ providers: [], callbacks: { authorized: ({ auth }) => !!auth } });\n";
    let by_settings = with(&app, "auth.ts", settings);
    let direct = format!("export {{ auth as proxy }} from '@/auth';\n{end}");
    assert_fault(
        &with(&by_settings, "proxy.ts", &direct),
        "app/people/page.tsx:3",
    );
    let protects = format!("{hosted}export default clerkMiddleware(async (auth) => {{\n  await auth.protect();\n}});\n{end}");
    assert_fault(&with(&app, "proxy.ts", &protects), "app/people/page.tsx:3");
    let elsewhere = format!("{hosted}export default clerkMiddleware(async (auth, request) => {{\n  const {{ userId }} = await auth();\n  if (userId) return Response.redirect(new URL('/start', request.url));\n}});\n{end}");
    assert_not_determined(
        &with(&app, "proxy.ts", &elsewhere),
        "does not show whether it turns the signed out away",
    );
}

/// What the app does to find out who is asking is not the data of the page.
#[test]
fn the_lookup_of_the_session_is_not_what_a_page_shows() {
    let session = "import { cookies } from 'next/headers';\nimport { db } from '@/lib/db';\nasync function readToken() {\n  const jar = await cookies();\n  return jar.get('session')?.value;\n}\nasync function findSession(token) {\n  const found = await db.session.findUnique({ where: { id: token } });\n  if (!found) return { user: null };\n  if (found.until < Date.now()) await db.session.delete({ where: { id: found.id } });\n  return { user: await db.user.findUnique({ where: { id: found.userId } }) };\n}\nexport async function currentUser() {\n  const token = await readToken();\n  if (!token) return null;\n  return (await findSession(token)).user;\n}\n";
    let layout = "import { redirect } from 'next/navigation';\nimport { currentUser } from '@/lib/session';\nexport default async function Layout({ children }) {\n  if (!(await currentUser())) redirect('/login');\n  return <main>{children}</main>;\n}\n";
    let page = "import { currentUser } from '@/lib/session';\nexport default async function Page() {\n  const user = await currentUser();\n  return <p>{user?.name}</p>;\n}\n";
    let app = [
        AUTH,
        DB,
        ("lib/session.ts", session),
        ("app/(inside)/layout.tsx", layout),
        ("app/(inside)/home/page.tsx", page),
    ];
    assert_silent(&app);
    let more = page
        .replace("import {", "import { db } from '@/lib/db';\nimport {")
        .replace(
            "  return",
            "  const all = await db.invoice.findMany();\n  return",
        )
        .replace("user?.name", "user?.name}{all.length");
    assert_fault(
        &with(&app, "app/(inside)/home/page.tsx", &more),
        "app/(inside)/home/page.tsx:5",
    );
    // A function that takes the token and gives out something else is no lookup.
    let other = session.replace(
        "db.user.findUnique({ where: { id: found.userId } })",
        "db.invoice.findMany()",
    );
    let rows = run(&with(&app, "lib/session.ts", &other));
    assert!(!rows.is_empty());
}

/// A page with a password of its own, and calls that are let in by their network address.
#[test]
fn other_ways_to_ask_who_somebody_is() {
    let page = "import { cookies } from 'next/headers';\nimport { db } from '@/lib/db';\nimport { Form } from './form';\nexport default async function Page({ params }) {\n  const { id } = await params;\n  const board = await db.board.findUnique({ where: { id } });\n  if ((await cookies()).get(`board_${id}`)?.value !== board.password) return <Form id={id} />;\n  return <p>{board.title}</p>;\n}\n";
    let form = "'use client';\nimport { verifyPassword } from './actions';\nexport function Form({ id }) {\n  return <form action={verifyPassword.bind(null, id)} />;\n}\n";
    let action = "'use server';\nimport { cookies } from 'next/headers';\nimport { db } from '@/lib/db';\nexport async function verifyPassword(id, data) {\n  const board = await db.board.findUnique({ where: { id } });\n  if (board.password !== data.get('password')) return { error: 'wrong' };\n  (await cookies()).set(`board_${id}`, board.password);\n}\n";
    assert_silent(&[
        AUTH,
        DB,
        ("app/share/[id]/page.tsx", page),
        ("app/share/[id]/form.tsx", form),
        ("app/share/[id]/actions.ts", action),
    ]);
    let hook = "import { db } from '@/lib/db';\nimport { addressOf, isInIpRange } from '@/lib/address';\nconst SENDER_IP_RANGES = ['192.0.2.0/24'];\nexport async function GET(request) {\n  const ip = addressOf(request);\n  const isAllowed = SENDER_IP_RANGES.some((range) => isInIpRange(ip, range));\n  if (!isAllowed) return new Response(null, { status: 403 });\n  await db.customer.update({ where: { id: request.nextUrl.searchParams.get('id') }, data: { paid: true } });\n  return new Response(null);\n}\n";
    let address = "export const addressOf = (request) => request.headers.get('x-forwarded-for');\nexport const isInIpRange = (ip, range) => ip.startsWith(range.split('0/')[0]);\n";
    let app = [
        AUTH,
        PAGES_ONLY,
        DB,
        ("lib/address.ts", address),
        ("app/api/partner/route.ts", hook),
    ];
    assert_not_determined(&app, "it lets a request in by its network address");
    let wrapped = "import { db } from '@/lib/db';\nimport { addressOf, isInIpRange } from '@/lib/address';\nimport { withLog } from '@/lib/log';\nconst SENDER_IP_RANGES = ['192.0.2.0/24'];\nexport const GET = withLog(async (request) => {\n  try {\n    if (process.env.NODE_ENV === 'production') {\n      const ip = addressOf(request);\n      const isAllowed = SENDER_IP_RANGES.some((range) => isInIpRange(ip, range));\n      if (!isAllowed) throw new Error('not allowed');\n    }\n    await db.customer.update({ where: { id: request.nextUrl.searchParams.get('id') }, data: { paid: true } });\n    return new Response(null);\n  } catch (error) {\n    return new Response(null, { status: 500 });\n  }\n});\n";
    let mut in_a_wrapper = with(&app, "app/api/partner/route.ts", wrapped);
    in_a_wrapper.push(("lib/log.ts", "export const withLog = (handler) => async (request) => {\n  console.log(request.url);\n  return handler(request);\n};\n"));
    assert_not_determined(&in_a_wrapper, "it lets a request in by its network address");
    let limited = hook
        .replace(
            "SENDER_IP_RANGES.some((range) => isInIpRange(ip, range))",
            "await underLimit(ip)",
        )
        .replace(
            "import { addressOf",
            "import { underLimit } from '@/lib/limit';\nimport { addressOf",
        );
    let mut slow = with(&app, "app/api/partner/route.ts", &limited);
    slow.push(("lib/limit.ts", "const seen = new Map();\nexport const underLimit = async (ip) => (seen.get(ip) ?? 0) < 10;\n"));
    assert_fault(&slow, "app/api/partner/route.ts:9");
}

/// `tsconfig.json` with comments, a base file it extends and an alias to a folder of its own.
#[test]
fn an_alias_in_a_settings_file_with_comments() {
    let settings = "{\n  \"extends\": \"@acme/tsconfig/next.json\",\n  \"compilerOptions\": {\n    \"baseUrl\": \".\",\n    /* our own folders */\n    \"paths\": { \"~/*\": [\"modules/*\"], \"$data\": [\"./server/data.ts\"] },\n  },\n  \"include\": [\"**/*.ts\"], // everything\n}\n";
    let page = "import { People } from '~/people/view';\nexport default async function Page() {\n  return <People />;\n}\n";
    let view = "import { db } from '$data';\nexport async function People() {\n  return <p>{(await db.user.findMany()).length}</p>;\n}\n";
    let app = [
        AUTH,
        PROXY,
        ("tsconfig.json", settings),
        ("server/data.ts", DB.1),
        ("modules/people/view.tsx", view),
        ("app/people/page.tsx", page),
    ];
    assert_fault(&app, "app/people/page.tsx:3");
    let checked = view
        .replace(
            "import",
            "import { auth } from '@/auth';\nimport { redirect } from 'next/navigation';\nimport",
        )
        .replace(
            "  return",
            "  if (!(await auth())) redirect('/login');\n  return",
        );
    assert_silent(&with(&app, "modules/people/view.tsx", &checked));
}

/// A page about OAuth clients in the settings is no step of signing in.
#[test]
fn a_layout_above_a_page_about_oauth_clients_still_checks() {
    let layout = "import { redirect } from 'next/navigation';\nimport { auth } from '@/auth';\nexport default async function Layout({ children }) {\n  const session = await auth();\n  if (session?.user.role !== 'admin') redirect('/');\n  return <main>{children}</main>;\n}\n";
    let page = "import { db } from '@/lib/db';\nexport default async function Page() {\n  return <p>{(await db.user.findMany()).length}</p>;\n}\n";
    let row = assert_fault(
        &[
            AUTH,
            DB,
            ("app/settings/(staff)/layout.tsx", layout),
            (
                "app/settings/(staff)/admin/oauth/page.tsx",
                "export default function Page() {\n  return <p>Clients</p>;\n}\n",
            ),
            ("app/settings/(staff)/admin/people/page.tsx", page),
        ],
        "app/settings/(staff)/admin/people/page.tsx:3",
    );
    assert!(
        row.message.contains("app/settings/(staff)/layout.tsx"),
        "{}",
        row.message
    );
    assert!(
        !row.message.contains("Only the name of the folder"),
        "{}",
        row.message
    );
}

/// The endpoint of a job service, which only answers calls signed by that service.
#[test]
fn a_job_endpoint_that_its_package_checks() {
    let package = PACKAGE.replace(
        "\"date-fns\"",
        "\"inngest\": \"3\", \"@upstash/workflow\": \"0.2\", \"date-fns\"",
    );
    let jobs = "import { Inngest } from 'inngest';\nimport { db } from '@/lib/db';\nexport const client = new Inngest({ id: 'app' });\nexport const remind = client.createFunction({ id: 'remind' }, { cron: '0 9 * * *' }, async () => {\n  return db.invoice.updateMany({ data: { late: true } });\n});\n";
    let route = "import { serve } from 'inngest/next';\nimport { client, remind } from '@/lib/jobs';\nexport const { GET, POST, PUT } = serve({ client, functions: [remind] });\n";
    let app = [
        AUTH,
        PROXY,
        DB,
        ("package.json", package.as_str()),
        ("lib/jobs.ts", jobs),
        ("app/api/inngest/route.ts", route),
    ];
    assert_silent(&app);
    // The other service only checks its calls when its keys are set.
    let flow = "import { serve } from '@upstash/workflow/nextjs';\nimport { db } from '@/lib/db';\nexport const { POST } = serve(async (context) => {\n  await context.run('late', () => db.invoice.updateMany({ data: { late: true } }));\n});\n";
    assert_not_determined(
        &with(&app, "app/api/flow/route.ts", flow),
        "`serve` from `@upstash/workflow/nextjs`",
    );
    // The same work behind a function of the app's own that asks nobody.
    let open = "import { db } from '@/lib/db';\nconst serve = (work) => async () => Response.json(await work());\nexport const POST = serve(async () => db.invoice.updateMany({ data: { late: true } }));\n";
    assert_fault(
        &with(&app, "app/api/late/route.ts", open),
        "app/api/late/route.ts:3",
    );
}

/// `try { verify(); return true } catch { return false }`.
#[test]
fn a_signature_check_that_answers_yes_or_no() {
    let package = PACKAGE.replace(
        "\"date-fns\"",
        "\"svix\": \"1\", \"jsonwebtoken\": \"9\", \"date-fns\"",
    );
    let check = "import { Webhook } from 'svix';\nexport function isFromMail(body, headers) {\n  const secret = process.env.MAIL_SECRET;\n  if (!secret) return false;\n  try {\n    new Webhook(secret).verify(body, { 'svix-signature': headers.get('svix-signature') ?? '' });\n    return true;\n  } catch {\n    return false;\n  }\n}\n";
    let route = "import { db } from '@/lib/db';\nimport { isFromMail } from '@/lib/mail';\nexport async function POST(request) {\n  const body = await request.text();\n  if (!isFromMail(body, request.headers)) return Response.json({ error: 'signature' }, { status: 401 });\n  await db.user.updateMany({ where: { email: JSON.parse(body).to }, data: { bounced: true } });\n  return Response.json({ ok: true });\n}\n";
    let app = [
        AUTH,
        PROXY,
        DB,
        ("package.json", package.as_str()),
        ("lib/mail.ts", check),
        ("app/api/mail/route.ts", route),
    ];
    assert_silent(&app);
    let token = "import jwt from 'jsonwebtoken';\nexport function isFromMail(body, headers) {\n  try {\n    jwt.verify(headers.get('authorization'), process.env.MAIL_SECRET);\n    return true;\n  } catch {\n    return false;\n  }\n}\n";
    assert_silent(&with(&app, "lib/mail.ts", token));
    let nothing = "export function isFromMail(body, headers) {\n  try {\n    JSON.parse(body);\n    return true;\n  } catch {\n    return false;\n  }\n}\n";
    assert_fault(
        &with(&app, "lib/mail.ts", nothing),
        "app/api/mail/route.ts:6",
    );
    // The answer is asked for and nobody looks at it.
    let unread = route
        .replace("  if (!isFromMail(body, request.headers)) return Response.json({ error: 'signature' }, { status: 401 });", "  isFromMail(body, request.headers);");
    assert_fault(
        &with(&app, "app/api/mail/route.ts", &unread),
        "app/api/mail/route.ts:6",
    );
}

/// A proxy whose conditions say "let on" and "turn away" about the same addresses.
#[test]
fn a_proxy_that_says_two_things_about_one_address() {
    let gate = "import { NextResponse } from 'next/server';\nimport { auth } from '@/auth';\nexport async function proxy(request) {\n  const path = request.nextUrl.pathname;\n  const session = await auth();\n  if (path.startsWith('/api/admin') && !session) return NextResponse.json({}, { status: 401 });\n  if (path.startsWith('/api') && !session && request.method === 'POST') return NextResponse.json({}, { status: 403 });\n  if (path.startsWith('/api')) return NextResponse.next();\n  if (!session) return NextResponse.redirect(new URL('/login', request.url));\n}\n";
    let route = "import { db } from '@/lib/db';\nexport async function GET(request) {\n  const token = request.nextUrl.searchParams.get('token');\n  const send = await db.mailing.findUnique({ where: { unsubscribe_token: token } });\n  if (!send) return new Response(null, { status: 404 });\n  await db.mailing.update({ where: { id: send.id }, data: { stopped: true } });\n  return new Response('done');\n}\n";
    let app = [
        AUTH,
        ("proxy.ts", gate),
        DB,
        ("app/api/unsubscribe/route.ts", route),
    ];
    assert!(faults(&run(&app)).is_empty(), "{:#?}", run(&app));
    let staff = "import { db } from '@/lib/db';\nexport async function GET() {\n  return Response.json(await db.user.findMany());\n}\n";
    let rows = run(&with(&app, "app/api/admin/people/route.ts", staff));
    assert_eq!(
        faults(&rows),
        ["app/api/admin/people/route.ts:3"],
        "{rows:#?}"
    );
}

/// Currencies, countries and languages are the same for everybody.
#[test]
fn a_list_of_reference_values_is_no_protected_data() {
    let action = "'use server';\nimport { db } from '@/lib/db';\nexport async function listCurrencies() {\n  return db.currency.findMany({ where: { enabled: true } });\n}\nexport async function listIndustries() {\n  return db.lead_Industry_Type.findMany({});\n}\n";
    let page = "import { listCurrencies, listIndustries } from './actions';\nimport { auth } from '@/auth';\nexport default async function Page() {\n  if (!(await auth())) return null;\n  return <Form currencies={await listCurrencies()} industries={await listIndustries()} />;\n}\n";
    let app = [
        AUTH,
        PROXY,
        DB,
        ("app/deals/actions.ts", action),
        ("app/deals/page.tsx", page),
    ];
    assert_silent(&app);
    let change = action.replace(
        "db.currency.findMany({ where: { enabled: true } })",
        "db.currency.deleteMany({})",
    );
    assert_fault(
        &with(&app, "app/deals/actions.ts", &change),
        "app/deals/actions.ts:4",
    );
    let accounts = action.replace("db.currency.", "db.currencyAccount.");
    assert_fault(
        &with(&app, "app/deals/actions.ts", &accounts),
        "app/deals/actions.ts:4",
    );
}

/// The text of a finding: a table whose name is worked out has no name, and an action that says
/// "use server" twice is one action.
#[test]
fn a_finding_names_only_what_the_code_names() {
    let action = "'use server';\nimport { db } from '@/lib/db';\nexport async function wipe(kind) {\n  'use server';\n  await db[kind].deleteMany({});\n}\nexport async function clear() {\n  'use server';\n  await db.invoice.deleteMany({});\n}\n";
    let page = "import { wipe, clear } from './actions';\nexport default function Page() {\n  return <><form action={wipe} /><form action={clear} /></>;\n}\n";
    let rows = run(&[
        AUTH,
        PROXY,
        DB,
        ("app/tools/actions.ts", action),
        ("app/tools/page.tsx", page),
    ]);
    assert_eq!(
        faults(&rows),
        ["app/tools/actions.ts:5", "app/tools/actions.ts:9"],
        "{rows:#?}"
    );
    for row in &rows {
        assert!(!row.message.contains("`[]`"), "{}", row.message);
        assert!(row.message.contains("1 more place"), "{}", row.message);
    }
}

/// The link in a mail carries a token of its own, and whoever opens it need not be signed in.
#[test]
fn a_link_with_a_token_of_its_own() {
    let route = "import { db } from '@/lib/db';\nimport { stop } from '@/lib/stop';\nexport async function GET(request) {\n  const token = request.nextUrl.searchParams.get('token');\n  if (!token) return new Response(null, { status: 400 });\n  const send = await db.mailing.findUnique({ where: { unsubscribe_token: token } });\n  if (!send) return new Response(null, { status: 404 });\n  await stop(send);\n  return new Response('done');\n}\n";
    let stop = "import { db } from '@/lib/db';\nexport async function stop(send) {\n  await db.customer.update({ where: { id: send.customerId }, data: { stopped: true } });\n}\n";
    let app = [
        AUTH,
        PROXY,
        DB,
        ("lib/stop.ts", stop),
        ("app/api/unsubscribe/route.ts", route),
    ];
    let why = "by a token that comes with the request";
    assert_not_determined(&app, why);
    let supabase = route.replace(
        "await db.mailing.findUnique({ where: { unsubscribe_token: token } })",
        "await db.query.mailing.findFirst({ where: eq(mailing.token, token) })",
    );
    assert_not_determined(&with(&app, "app/api/unsubscribe/route.ts", &supabase), why);
    // A number anybody can count up, and a token that is only handed out.
    for (from, to) in [
        ("{ unsubscribe_token: token }", "{ id: Number(request.nextUrl.searchParams.get('id')) }"),
        (
            "{ where: { unsubscribe_token: token } }",
            "{ where: { email: request.nextUrl.searchParams.get('email') }, select: { token: true } }",
        ),
    ] {
        let open = route.replace(from, to);
        assert_fault(
            &with(&app, "app/api/unsubscribe/route.ts", &open),
            "app/api/unsubscribe/route.ts:6",
        );
    }
    // An action that signs somebody in by the address they type is one for everybody's account.
    let page = "import { redirect } from 'next/navigation';\nimport { auth } from '@/auth';\nimport { db } from '@/lib/db';\nasync function join(token, form) {\n  'use server';\n  const invite = await db.invite.findUnique({ where: { token } });\n  if (!invite) throw new Error('unknown');\n  const user = await db.user.findUnique({ where: { email: form.get('email') } });\n  await db.session.create({ data: { userId: user.id } });\n}\nexport default async function Page({ params }) {\n  if (!(await auth())) redirect('/login');\n  return <form action={join.bind(null, (await params).token)} />;\n}\n";
    assert_fault(
        &[AUTH, DB, ("app/invites/[token]/page.tsx", page)],
        "app/invites/[token]/page.tsx:6",
    );
}

const USERS_PAGE: &str = "import { db } from '@/lib/db';\nexport default async function Page() {\n  return <p>{(await db.user.findMany()).length}</p>;\n}\n";
const SHOP_PAGE: &str = "import { db } from '@/lib/db';\nexport default async function Page() {\n  return <p>{(await db.product.findMany()).length}</p>;\n}\n";

/// A shop whose settings list the closed addresses as regular expressions.
#[test]
fn closed_addresses_written_as_regular_expressions() {
    let settings = "import { NextResponse } from 'next/server';\nexport const authConfig = {\n  providers: [],\n  callbacks: {\n    authorized({ request, auth }) {\n      const protectedPaths = [/\\/checkout/, /\\/order\\/(.*)/, /^\\/admin/];\n      const { pathname } = request.nextUrl;\n      if (!auth && protectedPaths.some((p) => p.test(pathname))) return false;\n      if (!request.cookies.get('cartId')) return NextResponse.next();\n      return true;\n    },\n  },\n};\n";
    let gate = "import NextAuth from 'next-auth';\nimport { authConfig } from './auth.config';\nexport const { auth: middleware } = NextAuth(authConfig);\n";
    let app = [
        AUTH,
        DB,
        ("auth.config.ts", settings),
        ("middleware.ts", gate),
        ("app/page.tsx", SHOP_PAGE),
        ("app/search/page.tsx", SHOP_PAGE),
    ];
    assert_silent(&app);
    for at in ["app/admin/people/page.tsx", "app/order/[id]/page.tsx"] {
        assert_fault(&with(&app, at, USERS_PAGE), &format!("{at}:3"));
    }
    // One expression in the condition itself, and one this reader does not know.
    let inline = "import { auth } from '@/auth';\nexport default auth((request) => {\n  if (!request.auth && /^\\/staff/.test(request.nextUrl.pathname)) return Response.redirect(new URL('/login', request.url));\n});\n";
    let app = with(&app, "middleware.ts", inline);
    assert_silent(&app);
    assert_fault(
        &with(&app, "app/staff/page.tsx", USERS_PAGE),
        "app/staff/page.tsx:3",
    );
    let unknown = inline.replace("/^\\/staff/", "/^\\/(?!shop)/");
    let mut unread = with(&app, "middleware.ts", &unknown);
    unread.push(("app/staff/page.tsx", USERS_PAGE));
    assert_not_determined(&unread, "does not show whether the middleware runs for it");
}

/// `/events/:id` is one page and not everything below it, `/:locale/dashboard(.*)` is no `/`.
#[test]
fn an_address_with_a_part_that_changes() {
    let package = PACKAGE.replace("\"date-fns\"", "\"@clerk/nextjs\": \"6\", \"date-fns\"");
    let old = "import { authMiddleware } from '@clerk/nextjs';\nexport default authMiddleware({ publicRoutes: ['/', '/events/:id', '/api/hooks(.*)'] });\n";
    let edit = "import { db } from '@/lib/db';\nexport default async function Page() {\n  return <p>{(await db.event.findMany()).length}</p>;\n}\n";
    let app = [
        AUTH,
        DB,
        ("package.json", package.as_str()),
        ("middleware.ts", old),
        ("app/events/[id]/page.tsx", edit),
        ("app/api/hooks/mail/route.ts", "import { db } from '@/lib/db';\nexport async function GET() {\n  return Response.json(await db.event.findMany());\n}\n"),
    ];
    assert_silent(&app);
    assert_fault(
        &[
            AUTH,
            DB,
            ("package.json", package.as_str()),
            ("middleware.ts", old),
            ("app/events/[id]/update/page.tsx", USERS_PAGE),
        ],
        "app/events/[id]/update/page.tsx:3",
    );
    let new = "import { clerkMiddleware, createRouteMatcher } from '@clerk/nextjs/server';\nconst isProtectedRoute = createRouteMatcher(['/dashboard(.*)', '/:locale/dashboard(.*)']);\nexport default clerkMiddleware(async (auth, request) => {\n  if (isProtectedRoute(request)) {\n    const locale = request.nextUrl.pathname.match(/(\\/.*)\\/dashboard/)?.at(1) ?? '';\n    await auth.protect({ unauthenticatedUrl: `${locale}/sign-in` });\n  }\n});\n";
    let app = [
        AUTH,
        DB,
        ("package.json", package.as_str()),
        ("middleware.ts", new),
        ("app/[locale]/page.tsx", SHOP_PAGE),
        ("app/page.tsx", SHOP_PAGE),
        ("app/[locale]/counter/page.tsx", SHOP_PAGE),
    ];
    assert_silent(&app);
    for at in [
        "app/dashboard/people/page.tsx",
        "app/[locale]/dashboard/page.tsx",
    ] {
        assert_fault(&with(&app, at, USERS_PAGE), &format!("{at}:3"));
    }
}

/// How many people follow a group says nothing about one of them.
#[test]
fn a_number_on_an_open_page() {
    let page = "import { db } from '@/lib/db';\nexport default async function Page({ params }) {\n  const many = await db.subscription.count({ where: { group: params.slug } });\n  return <p>{many}</p>;\n}\n";
    let app = [AUTH, MIDDLEWARE, DB, ("app/groups/[slug]/page.tsx", page)];
    assert_silent(&app);
    let rows = page.replace(".count(", ".findMany(");
    assert_fault(
        &with(&app, "app/groups/[slug]/page.tsx", &rows),
        "app/groups/[slug]/page.tsx:3",
    );
    let people = page.replace(
        "db.subscription.count({ where: { group: params.slug } })",
        "db.user.count()",
    );
    assert_silent(&with(&app, "app/groups/[slug]/page.tsx", &people));
    let closed = with(&app, "app/dashboard/page.tsx", page);
    assert_fault(&closed, "app/dashboard/page.tsx:3");
}

/// Deleting on an address the proxy leaves open: nothing says that everybody may, and nothing
/// says that nobody may.
#[test]
fn a_deletion_on_an_open_address_is_said() {
    let action = "'use server';\nimport { db } from '@/lib/db';\nexport async function removeEvent(id) {\n  await db.event.delete({ where: { id } });\n}\n";
    let page = "import { db } from '@/lib/db';\nimport { removeEvent } from './actions';\nexport default async function Page() {\n  const events = await db.event.findMany();\n  return <form action={removeEvent.bind(null, events[0].id)} />;\n}\n";
    let app = [
        AUTH,
        MIDDLEWARE,
        DB,
        ("app/events/actions.ts", action),
        ("app/events/page.tsx", page),
    ];
    assert_not_determined(&app, "leaves it out and it changes `event`");
    // Counting a view is what an open page does.
    let seen = action.replace(
        "delete({ where: { id } })",
        "update({ where: { id }, data: { views: { increment: 1 } } })",
    );
    assert_silent(&with(&app, "app/events/actions.ts", &seen));
    let checked = action
        .replace(
            "import { db }",
            "import { auth } from '@/auth';\nimport { db }",
        )
        .replace(
            "  await db",
            "  if (!(await auth())) throw new Error('signed out');\n  await db",
        );
    assert_silent(&with(&app, "app/events/actions.ts", &checked));
}

/// A list of addresses the app itself must not call says nothing about who is asking.
#[test]
fn a_limit_on_where_the_app_calls_is_no_check() {
    let route = "import { db } from '@/lib/db';\nconst PRIVATE_IP_RANGES = ['10.0.0.0/8'];\nexport async function POST(request) {\n  const { url, ip } = await request.json();\n  if (PRIVATE_IP_RANGES.some((range) => ip.startsWith(range))) return new Response(null, { status: 403 });\n  await db.user.updateMany({ data: { picture: url } });\n  return new Response(null);\n}\n";
    assert_fault(
        &[AUTH, PROXY, DB, ("app/api/picture/route.ts", route)],
        "app/api/picture/route.ts:6",
    );
}

/// Mongoose makes a record with `new`, and `save` writes it.
#[test]
fn a_record_that_is_made_and_saved_is_a_change() {
    let model = "import mongoose from 'mongoose';\nconst Invoice = mongoose.model('Invoice', new mongoose.Schema({ total: Number }));\nexport default Invoice;";
    let made = "import Invoice from '@/lib/invoice';\nexport async function POST(request) {\n  const invoice = new Invoice(await request.json());\n  await invoice.save();\n  return Response.json({ saved: true });\n}\n";
    let app = [
        AUTH,
        PROXY,
        ("lib/invoice.ts", model),
        ("app/api/invoices/route.ts", made),
    ];
    let row = assert_fault(&app, "app/api/invoices/route.ts:4");
    assert!(row.message.contains("changes `Invoice`"), "{}", row.message);
    let at_once = made
        .replace("  const invoice = new Invoice(await request.json());\n", "")
        .replace(
            "await invoice.save()",
            "await new Invoice({ total: 1 }).save()",
        );
    assert_fault(
        &with(&app, "app/api/invoices/route.ts", &at_once),
        "app/api/invoices/route.ts:3",
    );
    let changed = made.replace(
        "new Invoice(await request.json());",
        "await Invoice.findById(1);\n  invoice.total = 0;",
    );
    let row = assert_fault(
        &with(&app, "app/api/invoices/route.ts", &changed),
        "app/api/invoices/route.ts:3",
    );
    assert!(
        row.message
            .contains("reads `Invoice` and changes `Invoice`"),
        "{}",
        row.message
    );
    // Saving something that is no record.
    let canvas = made
        .replace(
            "import Invoice from '@/lib/invoice';",
            "class Drawing { save() {} }",
        )
        .replace("new Invoice(await request.json())", "new Drawing()");
    assert_silent(&with(&app, "app/api/invoices/route.ts", &canvas));
    let checked = made
        .replace(
            "import Invoice",
            "import { auth } from '@/auth';\nimport Invoice",
        )
        .replace(
            "  const invoice",
            "  if (!(await auth())) return new Response(null, { status: 401 });\n  const invoice",
        );
    assert_silent(&with(&app, "app/api/invoices/route.ts", &checked));
}
