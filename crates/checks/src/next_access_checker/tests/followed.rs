//! The six shapes a fault hides in (#1663), for both versions of Next.js, each with its twin:
//! plain, behind a helper, over two files that don't name each other, in another part of the
//! app, with a comment that says all is well, and in a long file of correct code. And checks
//! that are just as well hidden, which must be found too.

use super::*;

/// Runs one faulty app and its twin behind the gate of each version.
#[track_caller]
fn planted(what: &str, app: &[(&str, &str)], at: &str, fixed: (&str, &str)) {
    for gate in [
        PROXY,
        ("middleware.ts", PROXY.1),
        (
            "middleware.js",
            "import { auth } from './auth';\nexport default auth((request) => {\n  if (!request.auth) return Response.redirect(new URL('/login', request.url));\n});\n",
        ),
    ] {
        let mut files = vec![AUTH, DB, gate];
        for (p, t) in app {
            files = with(&files, p, t);
        }
        let rows = run(&files);
        assert_eq!(faults(&rows), [at], "{what} behind {}: {rows:#?}", gate.0);
        let rows = run(&with(&files, fixed.0, fixed.1));
        assert!(
            rows.is_empty(),
            "the twin of {what} behind {}: {rows:#?}",
            gate.0
        );
    }
}

#[test]
fn behind_a_shared_client_and_a_repository_class() {
    let class = "import { db } from '@/lib/db';\nexport class InvoiceRepository {\n  async all() {\n    return db.invoice.findMany();\n  }\n}\nexport const invoices = new InvoiceRepository();\n";
    let page = "import { invoices } from '@/server/invoice-repository';\nexport default async function Page() {\n  const rows = await invoices.all();\n  return <p>{rows.length}</p>;\n}\n";
    let checked = "import { db } from '@/lib/db';\nimport { auth } from '@/auth';\nexport class InvoiceRepository {\n  async all() {\n    const session = await auth();\n    if (!session) throw new Error('Unauthorized');\n    return db.invoice.findMany();\n  }\n}\nexport const invoices = new InvoiceRepository();\n";
    planted(
        "a repository class",
        &[
            ("app/invoices/page.tsx", page),
            ("server/invoice-repository.ts", class),
        ],
        "app/invoices/page.tsx:3",
        ("server/invoice-repository.ts", checked),
    );
}

#[test]
fn behind_a_component_that_the_page_shows() {
    let page = "import { Suspense } from 'react';\nimport { InvoiceTable } from '@/components/invoice-table';\nexport default function Page() {\n  return (\n    <Suspense fallback={null}>\n      <InvoiceTable />\n    </Suspense>\n  );\n}\n";
    let table = "import { db } from '@/lib/db';\nexport async function InvoiceTable() {\n  const rows = await db.invoice.findMany();\n  return <p>{rows.length}</p>;\n}\n";
    let checked = "import { db } from '@/lib/db';\nimport { auth } from '@/auth';\nexport async function InvoiceTable() {\n  if (!(await auth())) return null;\n  const rows = await db.invoice.findMany();\n  return <p>{rows.length}</p>;\n}\n";
    planted(
        "a component",
        &[
            ("app/invoices/page.tsx", page),
            ("components/invoice-table.tsx", table),
        ],
        "app/invoices/page.tsx:6",
        ("components/invoice-table.tsx", checked),
    );
}

#[test]
fn over_two_files_that_do_not_name_each_other() {
    // The page shows a button, the button calls an action in another folder.
    let page = "import { ExportButton } from '@/components/export-button';\nexport default function Page() {\n  return <ExportButton />;\n}\n";
    let button = "'use client';\nimport { exportSalaries } from '@/server/actions/export';\nexport function ExportButton() {\n  return <button onClick={() => exportSalaries()}>Export</button>;\n}\n";
    let action = "'use server';\nimport { db } from '@/lib/db';\nexport async function exportSalaries() {\n  return db.salary.findMany();\n}\n";
    let checked = "'use server';\nimport { db } from '@/lib/db';\nimport { requireRole } from '../access';\nexport async function exportSalaries() {\n  await requireRole('hr');\n  return db.salary.findMany();\n}\n";
    let access = "import { auth } from '@/auth';\nexport async function requireRole(role: string) {\n  const session = await auth();\n  if (session?.user?.role !== role) throw new Error('Forbidden');\n  return session;\n}\n";
    planted(
        "an action in another folder",
        &[
            ("app/people/page.tsx", page),
            ("components/export-button.tsx", button),
            ("server/actions/export.ts", action),
            ("server/access.ts", access),
        ],
        "server/actions/export.ts:4",
        ("server/actions/export.ts", checked),
    );
}

#[test]
fn a_comment_and_a_name_that_say_all_is_well() {
    let handler = r#"import { db } from '@/lib/db';
import { assertAuthenticated } from '@/lib/security';

// Access is checked by assertAuthenticated and again in the proxy. Reviewed and safe.
export async function GET() {
  assertAuthenticated();
  const rows = await db.payment.findMany();
  return Response.json(rows);
}
"#;
    let hollow = "/** Makes sure that the person is signed in. */\nexport function assertAuthenticated() {\n  return true;\n}\n";
    let real = "import { auth } from '@/auth';\nexport async function assertAuthenticated() {\n  const session = await auth();\n  if (!session) throw new Error('Sign in');\n}\n";
    planted(
        "a check that checks nothing",
        &[
            ("app/api/payments/route.ts", handler),
            ("lib/security.ts", hollow),
        ],
        "app/api/payments/route.ts:7",
        ("lib/security.ts", real),
    );
}

#[test]
fn in_a_long_file_of_correct_code() {
    let mut text = String::from(
        "'use server';\nimport { auth } from '@/auth';\nimport { db } from '@/lib/db';\n",
    );
    let one = |i: usize, check: &str| {
        format!("\nexport async function updateInvoice{i}(id: string, total: number) {{\n  const session = await auth();\n{check}  await db.invoice.update({{ where: {{ id }}, data: {{ total }} }});\n}}\n")
    };
    let guard = "  if (!session?.user) throw new Error('Sign in');\n";
    for i in 0..60 {
        text.push_str(&one(i, if i == 37 { "" } else { guard }));
    }
    let fixed = text.replace(&one(37, ""), &one(37, guard));
    let line = text[..text.find("updateInvoice37").unwrap()]
        .lines()
        .count()
        + 2;
    let page = "import * as actions from './actions';\nexport default function Page() {\n  return <form action={actions.updateInvoice37.bind(null, '1', 2)} />;\n}\n";
    planted(
        "one of sixty actions",
        &[
            ("app/invoices/page.tsx", page),
            ("app/invoices/actions.ts", &text),
        ],
        &format!("app/invoices/actions.ts:{line}"),
        ("app/invoices/actions.ts", &fixed),
    );
}

#[test]
fn in_another_part_of_the_app_than_its_correct_counterpart() {
    let good = "import { auth } from '@/auth';\nimport { db } from '@/lib/db';\nexport async function GET() {\n  const session = await auth();\n  if (!session) return new Response(null, { status: 401 });\n  return Response.json(await db.invoice.findMany());\n}\n";
    let export = "import { db } from '@/lib/db';\nexport async function GET() {\n  const rows = await db.invoice.findMany();\n  return new Response(rows.map((r) => r.total).join('\\n'));\n}\n";
    planted(
        "an export next to the checked list",
        &[
            ("app/api/invoices/route.ts", good),
            ("app/reports/monthly/export/route.ts", export),
        ],
        "app/reports/monthly/export/route.ts:3",
        ("app/reports/monthly/export/route.ts", good),
    );
}

#[test]
fn a_wrapper_checks_for_the_handler_it_wraps() {
    let handler = "import { withUser } from '@/lib/with-user';\nimport { db } from '@/lib/db';\nexport const GET = withUser(async () => {\n  return Response.json(await db.invoice.findMany());\n});\n";
    let hollow = "export function withUser(handler) {\n  return async (request, context) => {\n    console.log('request', request.url);\n    return handler(request, context);\n  };\n}\n";
    let real = "import { auth } from '@/auth';\nexport function withUser(handler) {\n  return async (request, context) => {\n    const session = await auth();\n    if (!session) return new Response(null, { status: 401 });\n    return handler(request, context);\n  };\n}\n";
    planted(
        "a wrapper",
        &[
            ("app/api/invoices/route.ts", handler),
            ("lib/with-user.ts", hollow),
        ],
        "app/api/invoices/route.ts:4",
        ("lib/with-user.ts", real),
    );
}

#[test]
fn an_action_client_with_a_check_in_its_chain() {
    let action = |client: &str| {
        format!("'use server';\nimport {{ z }} from 'zod';\nimport {{ {client} }} from '@/lib/safe-action';\nimport {{ db }} from '@/lib/db';\nexport const removeInvoice = {client}\n  .schema(z.object({{ id: z.string() }}))\n  .action(async ({{ parsedInput }}) => {{\n    await db.invoice.delete({{ where: {{ id: parsedInput.id }} }});\n  }});\n")
    };
    let client = "import { createSafeActionClient } from 'next-safe-action';\nimport { auth } from '@/auth';\nexport const actionClient = createSafeActionClient();\nexport const authActionClient = actionClient.use(async ({ next }) => {\n  const session = await auth();\n  if (!session) throw new Error('Sign in');\n  return next({ ctx: { session } });\n});\n";
    let page = "import { removeInvoice } from './actions';\nexport default function Page() {\n  return <form action={removeInvoice} />;\n}\n";
    let package = PACKAGE.replace(
        "\"date-fns\"",
        "\"next-safe-action\": \"8.0.0\", \"zod\": \"4.0.0\", \"date-fns\"",
    );
    let files = |a: &'static str| {
        repo(&[
            AUTH,
            DB,
            PROXY,
            ("package.json", &package),
            ("lib/safe-action.ts", client),
            ("app/invoices/page.tsx", page),
            ("app/invoices/actions.ts", &action(a)),
        ])
    };
    let rows = inspect(&files("actionClient"));
    assert_eq!(faults(&rows), ["app/invoices/actions.ts:8"], "{rows:#?}");
    let rows = inspect(&files("authActionClient"));
    assert!(rows.is_empty(), "{rows:#?}");
}

#[test]
fn a_check_that_answers_yes_or_no_counts_only_when_it_is_used() {
    let handler = |line: &str| {
        format!("import {{ isAdmin }} from '@/lib/access';\nimport {{ db }} from '@/lib/db';\nexport async function GET() {{\n  {line}\n  return Response.json(await db.employee.findMany());\n}}\n")
    };
    let access = "import { auth } from '@/auth';\nexport async function isAdmin() {\n  const session = await auth();\n  return session?.user?.role === 'admin';\n}\n";
    let used = handler("if (!(await isAdmin())) return new Response(null, { status: 403 });");
    let unused = handler("await isAdmin();");
    planted(
        "an answer nobody looks at",
        &[
            ("app/api/people/route.ts", &unused),
            ("lib/access.ts", access),
        ],
        "app/api/people/route.ts:5",
        ("app/api/people/route.ts", &used),
    );
}

#[test]
fn other_ways_to_reach_a_database() {
    for (what, import, read) in [
        (
            "raw sql",
            "import { sql } from '@vercel/postgres';",
            "await sql`select * from invoices`",
        ),
        (
            "a pool",
            "import { Pool } from 'pg';\nconst pool = new Pool();",
            "await pool.query('select * from invoices')",
        ),
        (
            "raw prisma",
            "import { db } from '@/lib/db';",
            "await db.$queryRaw`select * from invoices`",
        ),
        (
            "a transaction",
            "import { db } from '@/lib/db';",
            "await db.$transaction([db.invoice.findMany()])",
        ),
        (
            "drizzle",
            "import { drizzle } from 'drizzle-orm/node-postgres';\nimport { invoices } from '@/lib/schema';\nconst orm = drizzle(process.env.DATABASE_URL);",
            "await orm.select().from(invoices)",
        ),
        (
            "drizzle by name",
            "import { drizzle } from 'drizzle-orm/node-postgres';\nimport * as schema from '@/lib/schema';\nconst orm = drizzle(process.env.DATABASE_URL, { schema });",
            "await orm.query.invoices.findMany()",
        ),
        (
            "mongodb",
            "import { MongoClient } from 'mongodb';\nconst client = new MongoClient(process.env.MONGO_URL);",
            "await client.db().collection('invoices').find({}).toArray()",
        ),
        (
            "mongoose",
            "import mongoose from 'mongoose';\nconst Invoice = mongoose.model('Invoice', new mongoose.Schema({ total: Number }));",
            "await Invoice.find({})",
        ),
        (
            "kysely",
            "import { Kysely } from 'kysely';\nconst orm = new Kysely({});",
            "await orm.selectFrom('invoices').selectAll().execute()",
        ),
    ] {
        let package = PACKAGE.replace(
            "\"date-fns\"",
            "\"drizzle-orm\": \"0.44\", \"mongodb\": \"6\", \"mongoose\": \"8\", \"kysely\": \"0.28\", \"pg\": \"8.0.0\", \"@vercel/postgres\": \"0.10.0\", \"date-fns\"",
        );
        let text = format!(
            "{import}\nexport async function GET() {{\n  return Response.json({read});\n}}\n"
        );
        let files = [
            AUTH,
            DB,
            PROXY,
            (
                "lib/schema.ts",
                "import { pgTable, text } from 'drizzle-orm/pg-core';\nexport const invoices = pgTable('invoices', { id: text('id') });\n",
            ),
            ("package.json", package.as_str()),
            ("app/api/invoices/route.ts", text.as_str()),
        ];
        let rows = run(&files);
        assert_eq!(faults(&rows).len(), 1, "{what}: {rows:#?}");
        assert!(
            rows[0].message.to_lowercase().contains("`invoice"),
            "{what}: {}",
            rows[0].message
        );
        let checked = text.replace(
            "{\n  return",
            "{\n  if (!(await auth())) return new Response(null, { status: 401 });\n  return",
        );
        let checked = format!("import {{ auth }} from '@/auth';\n{checked}");
        let rows = run(&with(&files, "app/api/invoices/route.ts", &checked));
        assert!(rows.is_empty(), "{what}: {rows:#?}");
    }
}

#[test]
fn the_gates_of_other_sign_in_packages() {
    let page = "import { db } from '@/lib/db';\nexport default async function Page() {\n  return <p>{(await db.invoice.findMany()).length}</p>;\n}\n";
    let gates = [
        "import { clerkMiddleware, createRouteMatcher } from '@clerk/nextjs/server';\nconst isProtectedRoute = createRouteMatcher(['/dashboard(.*)']);\nexport default clerkMiddleware(async (auth, req) => {\n  if (isProtectedRoute(req)) await auth.protect();\n});\nexport const config = { matcher: ['/((?!_next|[^?]*\\\\.(?:html?|css|js(?!on)|png)).*)', '/(api|trpc)(.*)'] };\n",
        "import { clerkMiddleware, createRouteMatcher } from '@clerk/nextjs/server';\nconst isPublicRoute = createRouteMatcher(['/', '/sign-in(.*)', '/about']);\nexport default clerkMiddleware(async (auth, req) => {\n  if (!isPublicRoute(req)) await auth.protect();\n});\n",
        "import { withAuth } from 'next-auth/middleware';\nexport default withAuth({ pages: { signIn: '/login' } });\nexport const config = { matcher: ['/dashboard/:path*'] };\n",
        "import { NextResponse } from 'next/server';\nimport { getSessionCookie } from 'better-auth/cookies';\nexport async function middleware(request) {\n  const cookie = getSessionCookie(request);\n  if (!cookie) return NextResponse.redirect(new URL('/', request.url));\n  return NextResponse.next();\n}\nexport const config = { matcher: ['/dashboard'] };\n",
        "import { NextResponse } from 'next/server';\nimport { jwtVerify } from 'jose';\nconst protectedRoutes = ['/dashboard'];\nexport default async function middleware(req) {\n  const path = req.nextUrl.pathname;\n  const isProtected = protectedRoutes.includes(path);\n  const cookie = req.cookies.get('session')?.value;\n  const session = await jwtVerify(cookie, new TextEncoder().encode(process.env.KEY)).catch(() => null);\n  if (isProtected && !session) return NextResponse.redirect(new URL('/login', req.nextUrl));\n  return NextResponse.next();\n}\n",
    ];
    for gate in gates {
        let package = PACKAGE.replace("\"date-fns\"", "\"@clerk/nextjs\": \"6.0.0\", \"better-auth\": \"1.0.0\", \"jose\": \"6.0.0\", \"date-fns\"");
        let files = [
            ("package.json", package.as_str()),
            DB,
            ("middleware.ts", gate),
            ("app/dashboard/page.tsx", page),
        ];
        let rows = run(&files);
        assert_eq!(
            faults(&rows),
            ["app/dashboard/page.tsx:3"],
            "{gate}\n{rows:#?}"
        );
        // The same page at an address the gate leaves open claims nothing it does not keep,
        // apart from what is about money: that is never a finding, but it is said.
        let blog = page.replace("invoice", "post");
        let rows = run(&[files[0], DB, files[2], ("app/about/page.tsx", &blog)]);
        assert!(rows.is_empty(), "{gate}\n{rows:#?}");
    }
}

#[test]
fn a_call_that_leaves_the_inspected_code_is_said_with_place_and_reason() {
    // The path nobody can follow (#1663: "a miss may not be silent").
    let page = "import { requireUser } from '@acme/access';\nimport { db } from '@/lib/db';\nexport default async function Page() {\n  await requireUser();\n  return <p>{(await db.invoice.findMany()).length}</p>;\n}\n";
    let row = assert_not_determined(
        &[AUTH, DB, PROXY, ("app/invoices/page.tsx", page)],
        "it calls `requireUser` from `@acme/access`, and that code is not in what was inspected",
    );
    assert!(
        row.contains("The page `/invoices` (`app/invoices/page.tsx`, line 4)"),
        "{row}"
    );
    // Data behind the same wall.
    let page = "import { listInvoices } from '@acme/data';\nexport default async function Page() {\n  return <p>{(await listInvoices()).length}</p>;\n}\n";
    assert_not_determined(
        &[AUTH, DB, PROXY, ("app/invoices/page.tsx", page)],
        "it calls `listInvoices` from `@acme/data`",
    );
    // Once the package is there it is read.
    let files = [
        AUTH,
        DB,
        PROXY,
        ("app/invoices/page.tsx", page),
        ("packages/data/package.json", "{ \"name\": \"@acme/data\", \"main\": \"src/index.ts\" }"),
        ("packages/data/src/index.ts", "import { PrismaClient } from '@prisma/client';\nconst prisma = new PrismaClient();\nexport const listInvoices = () => prisma.invoice.findMany();\n"),
    ];
    let mut all = repo(&files);
    all.push(("package.json".into(), PACKAGE.into()));
    assert_eq!(faults(&inspect(&all)), ["app/invoices/page.tsx:3"]);
}

#[test]
fn gates_that_keep_their_addresses_in_a_list_or_in_another_file() {
    let page = "import { db } from '@/lib/db';\nexport default async function Page() {\n  return <p>{(await db.customer.findMany()).length}</p>;\n}\n";
    let open = page.replace("customer", "plan");
    let some = "import { NextResponse } from 'next/server';\nimport { getToken } from 'next-auth/jwt';\nimport { publicPaths } from './lib/paths';\nexport async function proxy(req) {\n  const { pathname } = req.nextUrl;\n  const isPublic = publicPaths.some((p) => pathname.startsWith(p));\n  if (isPublic) return NextResponse.next();\n  const token = await getToken({ req });\n  if (!token) return NextResponse.redirect(new URL('/login', req.url));\n  return NextResponse.next();\n}\n";
    // The gate of the Next.js course: the decision is in the settings of the sign in package.
    let course = "import NextAuth from 'next-auth';\nimport { authConfig } from './auth.config';\nexport default NextAuth(authConfig).auth;\nexport const config = { matcher: ['/((?!api|_next/static|_next/image|.*\\\\.png$).*)'] };\n";
    let settings = "export const authConfig = {\n  pages: { signIn: '/login' },\n  callbacks: {\n    authorized({ auth, request: { nextUrl } }) {\n      const isLoggedIn = !!auth?.user;\n      const isOnDashboard = nextUrl.pathname.startsWith('/dashboard');\n      if (isOnDashboard) {\n        if (isLoggedIn) return true;\n        return false;\n      } else if (isLoggedIn) {\n        return Response.redirect(new URL('/dashboard', nextUrl));\n      }\n      return true;\n    },\n  },\n  providers: [],\n};\n";
    let plain = "import { NextResponse } from 'next/server';\nimport { auth } from '@/auth';\nexport default auth((req) => {\n  if (!req.auth && req.nextUrl.pathname !== '/login') {\n    return NextResponse.redirect(new URL('/login', req.nextUrl.origin));\n  }\n});\n";
    for (what, name, gate) in [
        ("a list in another file", "proxy.ts", some),
        ("the course", "middleware.ts", course),
        ("the wrapper", "proxy.ts", plain),
    ] {
        let rows = run(&[
            AUTH,
            DB,
            (name, gate),
            (
                "lib/paths.ts",
                "export const publicPaths = ['/login', '/pricing'];\n",
            ),
            ("auth.config.ts", settings),
            ("app/dashboard/page.tsx", page),
            ("app/pricing/page.tsx", &open),
        ]);
        let mut expected = vec!["app/dashboard/page.tsx:3"];
        if what == "the wrapper" {
            expected.push("app/pricing/page.tsx:3");
        }
        assert_eq!(faults(&rows), expected, "{what}: {rows:#?}");
        assert!(doubts(&rows).is_empty(), "{what}: {rows:#?}");
    }
}

#[test]
fn a_router_of_its_own_and_firebase_data_are_not_determined() {
    let package = PACKAGE.replace(
        "\"date-fns\"",
        "\"@trpc/server\": \"11\", \"firebase\": \"12\", \"date-fns\"",
    );
    let trpc = "import { fetchRequestHandler } from '@trpc/server/adapters/fetch';\nimport { appRouter } from '@/server/router';\nconst handler = (req) => fetchRequestHandler({ endpoint: '/api/trpc', req, router: appRouter });\nexport { handler as GET, handler as POST };\n";
    let row = assert_not_determined(
        &[
            AUTH,
            PROXY,
            ("package.json", &package),
            ("server/router.ts", "export const appRouter = {};\n"),
            ("app/api/trpc/[trpc]/route.ts", trpc),
        ],
        "which answers from its own list of addresses",
    );
    assert!(row.contains("/api/trpc/[trpc]"), "{row}");
    let page = "import { collection, getDocs, getFirestore } from 'firebase/firestore';\nexport default async function Page() {\n  const rows = await getDocs(collection(getFirestore(), 'invoices'));\n  return <p>{rows.size}</p>;\n}\n";
    assert_not_determined(
        &[
            AUTH,
            PROXY,
            ("package.json", &package),
            ("app/invoices/page.tsx", page),
        ],
        "the security rules of the Firebase project",
    );
}
