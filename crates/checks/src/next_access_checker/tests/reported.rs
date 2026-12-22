//! Part 3 of the rule: a place whose only protection stands in front of it.

use super::*;

const LIST_ALL: &str = r#"import { NextResponse } from 'next/server';
import { db } from '@/lib/db';

export async function GET() {
  const invoices = await db.invoice.findMany();
  return NextResponse.json(invoices);
}
"#;
const LIST_OWN: &str = r#"import { NextResponse } from 'next/server';
import { auth } from '@/auth';
import { db } from '@/lib/db';

export async function GET() {
  const session = await auth();
  if (!session) return new NextResponse(null, { status: 401 });
  const invoices = await db.invoice.findMany();
  return NextResponse.json(invoices);
}
"#;

#[test]
fn a_route_handler_behind_the_proxy_only() {
    let app = [AUTH, PROXY, DB, ("app/api/invoices/route.ts", LIST_ALL)];
    let row = assert_fault(&app, "app/api/invoices/route.ts:5");
    assert_eq!(row.severity, SEVERITY_HIGH);
    assert_eq!(row.rule_id, RULE_NEXT_ACCESS);
    assert!(
        row.message.contains("`GET /api/invoices` reads `invoice`"),
        "{}",
        row.message
    );
    assert!(
        row.message.contains("the proxy (`proxy.ts`)"),
        "{}",
        row.message
    );
    assert_eq!(
        row.object.as_deref(),
        Some("const invoices = await db.invoice.findMany();")
    );
    assert_silent(&with(&app, "app/api/invoices/route.ts", LIST_OWN));
}

#[test]
fn a_route_handler_behind_the_middleware_of_next_15_only() {
    let app = [
        AUTH,
        MIDDLEWARE,
        DB,
        ("app/api/invoices/route.ts", LIST_ALL),
    ];
    let row = assert_fault(&app, "app/api/invoices/route.ts:5");
    assert!(
        row.message.contains("the middleware (`middleware.ts`)"),
        "{}",
        row.message
    );
    assert_silent(&with(&app, "app/api/invoices/route.ts", LIST_OWN));
}

#[test]
fn a_page_behind_the_proxy_only_in_a_src_folder() {
    let page = r#"import { db } from '@/lib/db';

export default async function Page({ params }) {
  const { id } = await params;
  const patient = await db.patient.findUnique({ where: { id } });
  return <h1>{patient.name}</h1>;
}
"#;
    let checked = page.replace(
        "  const { id }",
        "  const session = await auth();\n  if (!session) redirect('/login');\n  const { id }",
    );
    let checked = format!("import {{ auth }} from '@/auth';\nimport {{ redirect }} from 'next/navigation';\n{checked}");
    for (gate, text) in [("src/proxy.ts", PROXY.1), ("src/middleware.ts", PROXY.1)] {
        let app = [
            ("src/auth.ts", AUTH.1),
            (gate, text),
            ("src/lib/db.ts", DB.1),
            ("src/app/patients/[id]/page.tsx", page),
        ];
        let row = assert_fault(&app, "src/app/patients/[id]/page.tsx:5");
        assert_eq!(row.severity, SEVERITY_HIGH);
        assert!(
            row.message
                .contains("The page `/patients/[id]` reads `patient`"),
            "{}",
            row.message
        );
        assert_silent(&with(&app, "src/app/patients/[id]/page.tsx", &checked));
    }
}

#[test]
fn a_server_action_behind_a_protected_page() {
    // The page checks for itself. The action it shows is an address of its own.
    let page = r#"import { auth } from '@/auth';
import { redirect } from 'next/navigation';
import { RemoveButton } from './remove-button';

export default async function Page() {
  const session = await auth();
  if (!session) redirect('/login');
  return <RemoveButton id="1" />;
}
"#;
    let button = "'use client';\nimport { removeCustomer } from './actions';\nexport function RemoveButton({ id }) {\n  return <button onClick={() => removeCustomer(id)}>Remove</button>;\n}\n";
    let action = "'use server';\nimport { db } from '@/lib/db';\n\nexport async function removeCustomer(id: string) {\n  await db.customer.delete({ where: { id } });\n}\n";
    let checked = "'use server';\nimport { auth } from '@/auth';\nimport { db } from '@/lib/db';\n\nexport async function removeCustomer(id: string) {\n  const session = await auth();\n  if (!session) throw new Error('Not signed in');\n  await db.customer.delete({ where: { id } });\n}\n";
    let bare = [
        AUTH,
        DB,
        ("app/customers/page.tsx", page),
        ("app/customers/remove-button.tsx", button),
        ("app/customers/actions.ts", action),
    ];
    let row = assert_fault(&bare, "app/customers/actions.ts:5");
    assert!(
        row.message
            .contains("The server action `removeCustomer` changes `customer`"),
        "{}",
        row.message
    );
    assert!(
        row.message.contains("called without its page"),
        "{}",
        row.message
    );
    assert_silent(&with(&bare, "app/customers/actions.ts", checked));

    // The same behind the proxy, for both versions.
    for gate in [PROXY, ("middleware.ts", PROXY.1)] {
        let mut app = bare.to_vec();
        app.push(gate);
        let row = assert_fault(&app, "app/customers/actions.ts:5");
        assert!(
            row.message.contains("The only check in front of it is"),
            "{}",
            row.message
        );
        assert_silent(&with(&app, "app/customers/actions.ts", checked));
    }
}

#[test]
fn an_inline_server_action_is_not_covered_by_the_check_of_its_page() {
    let page = |check: &str| {
        format!(
            r#"import {{ auth }} from '@/auth';
import {{ redirect }} from 'next/navigation';
import {{ db }} from '@/lib/db';

export default async function Page() {{
  const session = await auth();
  if (!session) redirect('/login');
  async function pay(form: FormData) {{
    'use server';
{check}
    await db.payment.create({{ data: {{ amount: Number(form.get('amount')) }} }});
  }}
  return <form action={{pay}}><input name="amount" /></form>;
}}
"#
        )
    };
    let bare = page("");
    let checked = page("    const s = await auth();\n    if (!s) redirect('/login');");
    assert_fault(
        &[AUTH, DB, ("app/pay/page.tsx", &bare)],
        "app/pay/page.tsx:11",
    );
    assert_silent(&[AUTH, DB, ("app/pay/page.tsx", &checked)]);
}

#[test]
fn a_check_that_only_stands_in_a_layout() {
    let layout = r#"import { auth } from '@/auth';
import { redirect } from 'next/navigation';

export default async function Layout({ children }) {
  const session = await auth();
  if (!session) redirect('/login');
  return <main>{children}</main>;
}
"#;
    let page = "import { db } from '@/lib/db';\n\nexport default async function Page() {\n  const orders = await db.order.findMany();\n  return <ul>{orders.map((o) => <li key={o.id}>{o.total}</li>)}</ul>;\n}\n";
    let checked = "import { db } from '@/lib/db';\nimport { auth } from '@/auth';\nimport { redirect } from 'next/navigation';\n\nexport default async function Page() {\n  if (!(await auth())) redirect('/login');\n  const orders = await db.order.findMany();\n  return <ul>{orders.map((o) => <li key={o.id}>{o.total}</li>)}</ul>;\n}\n";
    let app = [
        AUTH,
        DB,
        ("app/(shop)/layout.tsx", layout),
        ("app/(shop)/orders/page.tsx", page),
    ];
    let row = assert_fault(&app, "app/(shop)/orders/page.tsx:4");
    assert!(
        row.message
            .contains("A layout does not run again on every navigation"),
        "{}",
        row.message
    );
    assert!(
        row.message.contains("`app/(shop)/layout.tsx`"),
        "{}",
        row.message
    );
    assert_silent(&with(&app, "app/(shop)/orders/page.tsx", checked));

    // A layout that only shows who is signed in claims nothing.
    let shows = "import { auth } from '@/auth';\nexport default async function Layout({ children }) {\n  const session = await auth();\n  return <main>{session ? <b>{session.user.name}</b> : null}{children}</main>;\n}\n";
    assert_silent(&with(&app, "app/(shop)/layout.tsx", shows));
}

#[test]
fn a_layout_whose_check_runs_in_the_browser() {
    let layout = "import { AuthGuard } from '@/components/auth-guard';\nexport default function Layout({ children }) {\n  return <AuthGuard>{children}</AuthGuard>;\n}\n";
    let guard = "'use client';\nimport { useSession } from 'next-auth/react';\nimport { redirect } from 'next/navigation';\nexport function AuthGuard({ children }) {\n  const { status } = useSession();\n  if (status === 'unauthenticated') redirect('/login');\n  return children;\n}\n";
    let page = "import { db } from '@/lib/db';\nexport default async function Page() {\n  return <pre>{JSON.stringify(await db.employee.findMany())}</pre>;\n}\n";
    let app = [
        AUTH,
        DB,
        ("components/auth-guard.tsx", guard),
        ("app/(staff)/layout.tsx", layout),
        ("app/(staff)/people/page.tsx", page),
    ];
    assert_fault(&app, "app/(staff)/people/page.tsx:3");
    let own = "import { db } from '@/lib/db';\nimport { auth } from '@/auth';\nexport default async function Page() {\n  const s = await auth();\n  if (!s) return null;\n  return <pre>{JSON.stringify(await db.employee.findMany())}</pre>;\n}\n";
    assert_silent(&with(&app, "app/(staff)/people/page.tsx", own));
}

#[test]
fn a_folder_that_only_says_it_is_protected() {
    let page = "import { db } from '@/lib/db';\nexport default async function Page() {\n  const users = await db.user.findMany();\n  return <p>{users.length}</p>;\n}\n";
    for (path, folder) in [
        ("app/(authenticated)/users/page.tsx", "(authenticated)"),
        ("app/admin/users/page.tsx", "admin"),
        ("app/(members-only)/users/page.tsx", "(members-only)"),
    ] {
        let row = assert_fault(&[AUTH, DB, (path, page)], &format!("{path}:3"));
        assert!(
            row.message
                .contains(&format!("Only the name of the folder `{folder}`")),
            "{}",
            row.message
        );
        let checked = page.replace(
            "  const users",
            "  const s = await auth();\n  if (!s) return null;\n  const users",
        );
        let checked = format!("import {{ auth }} from '@/auth';\n{checked}");
        assert_silent(&[AUTH, DB, (path, &checked)]);
    }
    // How pages are grouped is a habit: a folder that says nothing about access is no finding.
    assert_silent(&[AUTH, DB, ("app/(marketing)/users/page.tsx", page)]);
}

#[test]
fn a_matcher_that_leaves_out_one_address() {
    // The matcher many projects start from leaves out `/api`.
    let gate = PROXY.1.replace("(?!_next/static", "(?!api|_next/static");
    let app = [
        AUTH,
        ("proxy.ts", gate.as_str()),
        DB,
        ("app/api/invoices/route.ts", LIST_ALL),
        (
            "app/invoices/page.tsx",
            "import { db } from '@/lib/db';\nimport { auth } from '@/auth';\nexport default async function Page() {\n  const s = await auth();\n  if (!s) return null;\n  const all = await db.invoice.findMany();\n  return <p>{all.length}</p>;\n}\n",
        ),
    ];
    let row = assert_fault(&app, "app/api/invoices/route.ts:5");
    assert!(
        row.message.contains("it leaves this address out"),
        "{}",
        row.message
    );
    assert_silent(&with(&app, "app/api/invoices/route.ts", LIST_OWN));
}

#[test]
fn a_matcher_that_leaves_out_one_page_reports_the_pages_behind_it_only() {
    let page = "import { db } from '@/lib/db';\nexport default async function Page() {\n  const posts = await db.post.findMany();\n  return <p>{posts.length}</p>;\n}\n";
    let report = page.replace("post", "ticket");
    let gate = MIDDLEWARE.1.replace("'/api/invoices/:path*'", "'/tickets'");
    let rows = run(&[
        AUTH,
        ("middleware.ts", &gate),
        DB,
        ("app/dashboard/page.tsx", &report),
        ("app/tickets/page.tsx", &report),
        // Left out by the matcher, and it shows what everybody may read.
        ("app/blog/page.tsx", page),
    ]);
    assert_eq!(
        faults(&rows),
        ["app/dashboard/page.tsx:3", "app/tickets/page.tsx:3"],
        "{rows:#?}"
    );
    assert!(
        rows.iter().all(|r| r.severity == SEVERITY_MEDIUM),
        "{rows:#?}"
    );
}

#[test]
fn every_place_of_one_app_names_the_app_and_the_others() {
    let write = "import { db } from '@/lib/db';\nexport async function DELETE(_req, { params }) {\n  await db.invoice.delete({ where: { id: (await params).id } });\n  return new Response(null);\n}\n";
    let rows = run(&[
        AUTH,
        PROXY,
        DB,
        ("app/api/invoices/route.ts", LIST_ALL),
        ("app/api/invoices/[id]/route.ts", write),
    ]);
    assert_eq!(
        faults(&rows),
        [
            "app/api/invoices/[id]/route.ts:3",
            "app/api/invoices/route.ts:5"
        ]
    );
    for r in &rows {
        assert_eq!(app_named_in(&r.message), Some("at the top of the repo"));
        assert!(
            r.message.contains("1 more place in this app is the same"),
            "{}",
            r.message
        );
    }
    assert!(rows[0].message.contains("`GET /api/invoices`"));
    assert!(rows[1].message.contains("`DELETE /api/invoices/[id]`"));
}

#[test]
fn two_apps_of_one_repository_are_told_apart() {
    let rows = run(&[
        ("apps/web/package.json", PACKAGE),
        ("apps/shop/package.json", PACKAGE),
        ("apps/web/auth.ts", AUTH.1),
        ("apps/web/proxy.ts", PROXY.1),
        ("apps/web/lib/db.ts", DB.1),
        ("apps/web/app/api/invoices/route.ts", LIST_ALL),
        ("apps/shop/auth.ts", AUTH.1),
        ("apps/shop/proxy.ts", PROXY.1),
        ("apps/shop/lib/db.ts", DB.1),
        ("apps/shop/app/api/invoices/route.ts", LIST_OWN),
    ]);
    assert_eq!(faults(&rows), ["apps/web/app/api/invoices/route.ts:5"]);
    assert_eq!(app_named_in(&rows[0].message), Some("in `apps/web`"));
}

#[test]
fn one_method_with_a_check_does_not_cover_the_next_one() {
    let text = r#"import { auth } from '@/auth';
import { db } from '@/lib/db';

export async function GET() {
  const session = await auth();
  if (!session) return new Response(null, { status: 401 });
  return Response.json(await db.contract.findMany({ where: { ownerId: session.user.id } }));
}

export async function DELETE(request: Request) {
  const { id } = await request.json();
  await db.contract.delete({ where: { id } });
  return new Response(null, { status: 204 });
}
"#;
    assert_fault(
        &[AUTH, PROXY, DB, ("app/api/contracts/route.ts", text)],
        "app/api/contracts/route.ts:12",
    );
}

#[test]
fn the_pages_router_is_read_too() {
    let api = "import { db } from '../../lib/db';\nexport default async function handler(req, res) {\n  res.json(await db.customer.findMany());\n}\n";
    let checked = "import { getServerSession } from 'next-auth/next';\nimport { db } from '../../lib/db';\nexport default async function handler(req, res) {\n  const session = await getServerSession(req, res, {});\n  if (!session) { res.status(401).end(); return; }\n  res.json(await db.customer.findMany());\n}\n";
    let gate = (
        "middleware.ts",
        "export { default } from 'next-auth/middleware';\n",
    );
    assert_fault(
        &[gate, DB, ("pages/api/customers.ts", api)],
        "pages/api/customers.ts:3",
    );
    assert_silent(&[gate, DB, ("pages/api/customers.ts", checked)]);
    let page = "import { db } from '../lib/db';\nexport async function getServerSideProps() {\n  return { props: { all: await db.customer.findMany() } };\n}\nexport default function Page({ all }) { return <p>{all.length}</p>; }\n";
    assert_fault(
        &[gate, DB, ("pages/customers.tsx", page)],
        "pages/customers.tsx:3",
    );
}

/// Code that looks like a check and is none. Each text must be a finding.
#[test]
fn what_only_looks_like_a_check_is_reported() {
    let list = "return Response.json(await db.invoice.findMany());";
    let cases: &[(&str, String)] = &[
        ("no check at all, the control", format!("export async function GET() {{\n  {list}\n}}")),
        ("a session that is only logged", format!("import {{ auth }} from '@/auth';\nexport async function GET() {{\n  const session = await auth();\n  if (!session) console.log('nobody');\n  {list}\n}}")),
        ("the wrapper of auth.js that nobody asks", "import { auth } from '@/auth';\nexport const GET = auth(async function GET(req) {\n  return Response.json(await db.invoice.findMany());\n});".into()),
        ("a limit on the number of requests", format!("import {{ limit }} from '@/lib/limit';\nexport async function GET(request) {{\n  const {{ success }} = await limit(request.headers.get('x-forwarded-for'));\n  if (!success) return new Response('slow down', {{ status: 429 }});\n  {list}\n}}")),
        ("a check of the form", format!("import {{ z }} from 'zod';\nexport async function GET(request) {{\n  const parsed = z.object({{ page: z.string() }}).safeParse(await request.json());\n  if (!parsed.success) return new Response('bad', {{ status: 400 }});\n  {list}\n}}")),
        ("a row that is not there", "import { notFound } from 'next/navigation';\nexport async function GET(request, { params }) {\n  const invoice = await db.invoice.findUnique({ where: { id: (await params).id } });\n  if (!invoice) notFound();\n  return Response.json(invoice);\n}".into()),
        ("a switch for the feature", format!("import {{ flags }} from '@/lib/flags';\nexport async function GET() {{\n  if (!flags.invoices) return new Response(null, {{ status: 404 }});\n  {list}\n}}")),
        ("the person's name in the answer", "import { auth } from '@/auth';\nexport async function GET() {\n  const session = await auth();\n  const rows = await db.invoice.findMany();\n  return Response.json({ rows, by: session?.user?.name });\n}".into()),
        ("a person named by the request", "export async function GET(request) {\n  const userId = new URL(request.url).searchParams.get('userId');\n  return Response.json(await db.invoice.findMany({ where: { userId } }));\n}".into()),
        ("a check on one branch only", "import { auth } from '@/auth';\nexport async function GET(request) {\n  const all = new URL(request.url).searchParams.has('all');\n  if (!all) {\n    const session = await auth();\n    return Response.json(await db.invoice.findMany({ where: { userId: session.user.id } }));\n  }\n  return Response.json(await db.invoice.findMany());\n}".into()),
    ];
    let mut wrong = Vec::new();
    for (what, text) in cases {
        let text = format!("import {{ db }} from '@/lib/db';\n{text}\n");
        let package = PACKAGE.replace("\"date-fns\"", "\"zod\": \"4\", \"date-fns\"");
        let rows = run(&[
            AUTH,
            PROXY,
            DB,
            ("package.json", &package),
            ("lib/limit.ts", "const seen = new Map();\nexport async function limit(ip) {\n  const n = (seen.get(ip) ?? 0) + 1;\n  seen.set(ip, n);\n  return { success: n < 100 };\n}\n"),
            ("lib/flags.ts", "export const flags = { invoices: process.env.INVOICES === 'on' };\n"),
            ("app/api/invoices/route.ts", &text),
        ]);
        if faults(&rows).len() != 1 {
            wrong.push(format!("{what}: {rows:#?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_cookie_that_is_only_there_proves_nothing_and_is_said() {
    let text = "import { cookies } from 'next/headers';\nimport { db } from '@/lib/db';\nexport async function GET() {\n  const sid = (await cookies()).get('sid')?.value;\n  if (!sid) return new Response('no', { status: 401 });\n  return Response.json(await db.invoice.findMany());\n}\n";
    assert_not_determined(
        &[AUTH, PROXY, DB, ("app/api/invoices/route.ts", text)],
        "which is no proof of who is asking",
    );
}
