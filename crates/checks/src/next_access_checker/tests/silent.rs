//! Part 4 of the rule: correct apps give no row at all.

use super::*;

const PAGE: &str = "import { listInvoices } from '@/lib/invoices';\nexport default async function Page() {\n  const all = await listInvoices();\n  return <p>{all.length}</p>;\n}\n";

#[test]
fn a_check_in_the_data_layer_a_helper_and_a_helper_of_the_helper() {
    let dal = r#"import 'server-only';
import { cache } from 'react';
import { redirect } from 'next/navigation';
import { auth } from '@/auth';
import { db } from '@/lib/db';

export const verifySession = cache(async () => {
  const session = await auth();
  if (!session?.user) redirect('/login');
  return { userId: session.user.id };
});

export async function listInvoices() {
  const { userId } = await verifySession();
  return db.invoice.findMany({ where: { userId } });
}
"#;
    let app = [
        AUTH,
        PROXY,
        DB,
        ("app/invoices/page.tsx", PAGE),
        ("lib/invoices.ts", dal),
    ];
    assert_silent(&app);
    // The faulty twin: the same layer with the call to the check gone.
    let open = dal
        .replace("  const { userId } = await verifySession();\n", "")
        .replace("{ where: { userId } }", "");
    assert_fault(
        &with(&app, "lib/invoices.ts", &open),
        "app/invoices/page.tsx:3",
    );
}

#[test]
fn a_query_limited_to_the_person_is_a_check() {
    let page = "import { auth } from '@/auth';\nimport { db } from '@/lib/db';\nexport default async function Page() {\n  const session = await auth();\n  const mine = await db.invoice.findMany({ where: { userId: session?.user?.id } });\n  return <p>{mine.length}</p>;\n}\n";
    assert_silent(&[AUTH, PROXY, DB, ("app/invoices/page.tsx", page)]);
    // Looking the person up and using it for a greeting only is no check.
    let greets = "import { auth } from '@/auth';\nimport { db } from '@/lib/db';\nexport default async function Page() {\n  const session = await auth();\n  const all = await db.invoice.findMany();\n  return <p>Hello {session?.user?.name}, {all.length}</p>;\n}\n";
    assert_fault(
        &[AUTH, PROXY, DB, ("app/invoices/page.tsx", greets)],
        "app/invoices/page.tsx:5",
    );
}

#[test]
fn a_page_that_shows_nothing_protected_and_a_static_site() {
    let plain = "export default function Page() {\n  return <h1>Welcome</h1>;\n}\n";
    assert_silent(&[AUTH, PROXY, ("app/dashboard/page.tsx", plain)]);
    assert_silent(&[("app/page.tsx", plain), ("app/about/page.tsx", plain)]);
    // Reading open data on an open page, with a proxy for the rest.
    let gate = ("middleware.ts", MIDDLEWARE.1);
    let blog = "import { db } from '@/lib/db';\nexport default async function Page() {\n  return <p>{(await db.post.findMany()).length}</p>;\n}\n";
    assert_silent(&[AUTH, gate, DB, ("app/blog/page.tsx", blog)]);
    // The same table on a page behind the gate stays open data.
    assert_silent(&[
        AUTH,
        gate,
        DB,
        ("app/blog/page.tsx", blog),
        ("app/dashboard/page.tsx", blog),
    ]);
}

#[test]
fn an_app_with_no_gate_and_no_claim_is_not_this_rules_business() {
    let page = "import { db } from '@/lib/db';\nexport default async function Page() {\n  return <p>{(await db.product.findMany()).length}</p>;\n}\n";
    assert_silent(&[DB, ("app/products/page.tsx", page)]);
}

#[test]
fn a_proxy_that_does_something_else_is_no_gate() {
    let locale = "import { NextResponse } from 'next/server';\nexport function proxy(request) {\n  const locale = request.cookies.get('locale')?.value ?? 'en';\n  if (request.nextUrl.pathname === '/') return NextResponse.redirect(new URL(`/${locale}`, request.url));\n  return NextResponse.next();\n}\n";
    let page = "import { db } from '@/lib/db';\nexport default async function Page() {\n  return <p>{(await db.product.findMany()).length}</p>;\n}\n";
    assert_silent(&[("proxy.ts", locale), DB, ("app/products/page.tsx", page)]);
}

#[test]
fn a_proxy_that_redirects_early_next_to_a_real_check() {
    for gate in [PROXY, MIDDLEWARE] {
        let handler = "import { auth } from '@/auth';\nimport { db } from '@/lib/db';\nexport async function GET() {\n  const session = await auth();\n  if (!session) return Response.json({ error: 'Sign in' }, { status: 401 });\n  return Response.json(await db.invoice.findMany({ where: { userId: session.user.id } }));\n}\n";
        assert_silent(&[AUTH, gate, DB, ("app/api/invoices/route.ts", handler)]);
    }
}

#[test]
fn the_sign_in_flow_works_for_somebody_who_is_not_signed_in() {
    let action = "'use server';\nimport { db } from '@/lib/db';\nexport async function registerAccount(form: FormData) {\n  await db.user.create({ data: { email: String(form.get('email')) } });\n}\n";
    let page = "import { registerAccount } from './actions';\nexport default function Page() {\n  return <form action={registerAccount}><input name=\"email\" /></form>;\n}\n";
    let login = "import { db } from '@/lib/db';\nexport async function POST(request) {\n  const { email } = await request.json();\n  const user = await db.user.findUnique({ where: { email } });\n  return Response.json({ ok: Boolean(user) });\n}\n";
    assert_silent(&[
        AUTH,
        PROXY,
        DB,
        ("app/register/page.tsx", page),
        ("app/register/actions.ts", action),
        ("app/api/auth/login/route.ts", login),
        (
            "app/api/auth/[...nextauth]/route.ts",
            "import { handlers } from '@/auth';\nexport const { GET, POST } = handlers;\n",
        ),
    ]);
    // `/api/auth/users` is no step of signing in.
    assert_fault(
        &[
            AUTH,
            PROXY,
            DB,
            ("app/api/auth/users/route.ts", "import { db } from '@/lib/db';\nexport async function GET() {\n  return Response.json(await db.user.findMany());\n}\n"),
        ],
        "app/api/auth/users/route.ts:3",
    );
}

#[test]
fn a_shared_secret_or_a_signature_is_a_check() {
    let cron = "import { db } from '@/lib/db';\nexport async function GET(request: Request) {\n  if (request.headers.get('authorization') !== `Bearer ${process.env.CRON_SECRET}`) {\n    return new Response(null, { status: 401 });\n  }\n  await db.invoice.updateMany({ data: { overdue: true } });\n  return new Response(null);\n}\n";
    assert_silent(&[AUTH, PROXY, DB, ("app/api/cron/route.ts", cron)]);
    let old = "import { db } from '../../lib/db';\nexport default async function handler(req, res) {\n  if (req.headers.authorization !== `Bearer ${process.env.CRON_SECRET}`) return res.status(401).end();\n  await db.invoice.updateMany({ data: { overdue: true } });\n  res.end();\n}\n";
    assert_silent(&[AUTH, PROXY, DB, ("pages/api/cron.ts", old)]);
    let hook = "import Stripe from 'stripe';\nimport { db } from '@/lib/db';\nconst stripe = new Stripe(process.env.STRIPE_KEY!);\nexport async function POST(request: Request) {\n  const event = stripe.webhooks.constructEvent(await request.text(), request.headers.get('stripe-signature')!, process.env.STRIPE_WEBHOOK!);\n  await db.payment.create({ data: { ref: event.id } });\n  return new Response(null);\n}\n";
    assert_silent(&[AUTH, PROXY, DB, ("app/api/stripe/route.ts", hook)]);
}

#[test]
fn an_open_address_that_only_takes_something_in_is_no_mistake() {
    let gate = PROXY.1.replace("(?!_next/static", "(?!api|_next/static");
    let contact = "import { db } from '@/lib/db';\nexport async function POST(request) {\n  const data = await request.json();\n  await db.contactMessage.create({ data });\n  return new Response(null);\n}\n";
    assert_silent(&[
        AUTH,
        ("proxy.ts", &gate),
        DB,
        ("app/api/contact/route.ts", contact),
    ]);
}

#[test]
fn a_check_in_the_same_place_in_other_words() {
    for body in [
        // The answer is only made for somebody.
        "const session = await auth();\n  if (session) {\n    return Response.json(await db.invoice.findMany());\n  }\n  return new Response(null, { status: 401 });",
        "const session = await auth();\n  const rows = session ? await db.invoice.findMany() : [];\n  return Response.json(rows);",
        "const session = (await auth()) ?? redirect('/login');\n  return Response.json(await db.invoice.findMany());",
        "let user;\n  try {\n    user = (await auth())?.user;\n  } catch {\n    return new Response(null, { status: 500 });\n  }\n  if (!user) return new Response(null, { status: 401 });\n  return Response.json(await db.invoice.findMany());",
        "const [session, rate] = await Promise.all([auth(), limit()]);\n  if (!session) return new Response(null, { status: 401 });\n  return Response.json(await db.invoice.findMany());",
    ] {
        let text = format!(
            "import {{ auth }} from '@/auth';\nimport {{ redirect }} from 'next/navigation';\nimport {{ db }} from '@/lib/db';\nasync function limit() {{ return 1; }}\nexport async function GET() {{\n  {body}\n}}\n"
        );
        assert_silent(&[AUTH, PROXY, DB, ("app/api/invoices/route.ts", &text)]);
    }
}

#[test]
fn sending_the_signed_in_away_is_no_check() {
    let page = "import { auth } from '@/auth';\nimport { redirect } from 'next/navigation';\nimport { db } from '@/lib/db';\nexport default async function Page() {\n  const session = await auth();\n  if (session) redirect('/home');\n  return <p>{(await db.invoice.findMany()).length}</p>;\n}\n";
    assert_fault(
        &[AUTH, PROXY, DB, ("app/welcome/page.tsx", page)],
        "app/welcome/page.tsx:7",
    );
}

/// Correct route handlers the way people write them, behind the proxy. `{}` stands for nothing:
/// each text is the whole file.
#[test]
fn correct_code_in_the_wild_gives_no_row() {
    let list = "return Response.json(await db.invoice.findMany());";
    let cases: &[(&str, String)] = &[
        ("clerk protect", format!("import {{ auth }} from '@clerk/nextjs/server';\nexport async function GET() {{\n  await auth.protect();\n  {list}\n}}")),
        ("clerk user id", format!("import {{ auth }} from '@clerk/nextjs/server';\nexport async function GET() {{\n  const {{ userId, redirectToSignIn }} = await auth();\n  if (!userId) return redirectToSignIn();\n  {list}\n}}")),
        ("current user handed on", "import { currentUser } from '@clerk/nextjs/server';\nimport { listFor } from '@/lib/list-for';\nexport async function GET() {\n  const user = await currentUser();\n  return Response.json(await listFor(user.id));\n}".into()),
        ("next-auth 4", format!("import {{ getServerSession }} from 'next-auth';\nexport async function GET() {{\n  const session = await getServerSession({{}});\n  if (!session) return new Response('no', {{ status: 401 }});\n  {list}\n}}")),
        ("iron session", format!("import {{ getIronSession }} from 'iron-session';\nimport {{ cookies }} from 'next/headers';\nexport async function GET() {{\n  const session = await getIronSession(await cookies(), {{}});\n  if (!session.isLoggedIn) return new Response('no', {{ status: 401 }});\n  {list}\n}}")),
        ("own session table", format!("import {{ cookies }} from 'next/headers';\nexport async function GET() {{\n  const token = (await cookies()).get('sid')?.value;\n  const session = await db.session.findUnique({{ where: {{ token }} }});\n  if (!session) return new Response('no', {{ status: 401 }});\n  {list}\n}}")),
        ("own helper for it", format!("import {{ currentPerson }} from '@/lib/person';\nexport async function GET() {{\n  const person = await currentPerson();\n  if (!person) return new Response('no', {{ status: 401 }});\n  {list}\n}}")),
        ("invariant", format!("import invariant from 'tiny-invariant';\nimport {{ auth }} from '@/auth';\nexport async function GET() {{\n  const session = await auth();\n  invariant(session, 'signed in');\n  {list}\n}}")),
        ("unauthorized()", format!("import {{ unauthorized }} from 'next/navigation';\nimport {{ auth }} from '@/auth';\nexport async function GET() {{\n  const session = await auth();\n  if (!session) unauthorized();\n  {list}\n}}")),
        ("only for a role", "import { auth } from '@/auth';\nexport async function GET() {\n  const session = await auth();\n  if (session?.user?.role === 'admin') {\n    const rows = await db.invoice.findMany();\n    return Response.json(rows);\n  }\n  return new Response('no', { status: 403 });\n}".into()),
        ("two at once", "import { currentPersonOrThrow } from '@/lib/person';\nexport async function GET() {\n  const [me, rows] = await Promise.all([currentPersonOrThrow(), db.invoice.findMany()]);\n  return Response.json({ me, rows });\n}".into()),
        ("try and catch", format!("import {{ currentPersonOrThrow }} from '@/lib/person';\nexport async function GET() {{\n  try {{\n    await currentPersonOrThrow();\n  }} catch {{\n    return new Response('no', {{ status: 401 }});\n  }}\n  {list}\n}}")),
        ("the wrapper of auth.js", "import { auth } from '@/auth';\nexport const GET = auth(async function GET(req) {\n  if (!req.auth) return new Response('no', { status: 401 });\n  return Response.json(await db.invoice.findMany());\n});".into()),
        ("an api key", format!("export async function GET(request) {{\n  const key = request.headers.get('x-api-key');\n  if (key !== process.env.PARTNER_KEY) return new Response('no', {{ status: 401 }});\n  {list}\n}}")),
        ("a key looked up", format!("export async function GET(request) {{\n  const key = request.headers.get('x-api-key');\n  const client = await db.apiKey.findUnique({{ where: {{ key }} }});\n  if (!client) return new Response('no', {{ status: 401 }});\n  {list}\n}}")),
        ("a signed webhook", "import { Webhook } from 'svix';\nexport async function POST(request) {\n  const wh = new Webhook(process.env.HOOK_SECRET);\n  const event = wh.verify(await request.text(), { 'svix-signature': request.headers.get('svix-signature') });\n  await db.user.create({ data: event.data });\n  return new Response(null);\n}".into()),
        ("an error answer with a reason", "import { auth } from '@/auth';\nexport async function POST(request) {\n  const session = await auth();\n  if (!session?.user?.id) {\n    console.warn('no session');\n    return Response.json({ error: 'Sign in' }, { status: 401 });\n  }\n  const invoice = await db.invoice.create({ data: { ...(await request.json()), userId: session.user.id } });\n  return Response.json(invoice);\n}".into()),
        ("the data of the person", "import { auth } from '@/auth';\nexport async function GET() {\n  const session = await auth();\n  const user = await db.user.findUnique({ where: { id: session?.user?.id } });\n  return Response.json(user);\n}".into()),
        ("two steps from the session", "import { auth } from '@/auth';\nexport async function GET() {\n  const session = await auth();\n  const email = session?.user?.email ?? '';\n  const where = { user: { email } };\n  const rows = await db.invoice.findMany({ where, orderBy: { id: 'asc' } });\n  return Response.json(rows);\n}".into()),
        ("another service with the visitor's cookie", "import { cookies } from 'next/headers';\nexport async function GET() {\n  const jar = await cookies();\n  const res = await fetch(`${process.env.API}/invoices`, { headers: { Cookie: jar.toString() } });\n  return Response.json(await res.json());\n}".into()),
        ("a class made for the person", "import { InvoiceService } from '@/lib/service';\nexport async function GET() {\n  const service = await InvoiceService.forCurrentPerson();\n  return Response.json(await service.all());\n}".into()),
        ("a cached read after the check", "import { unstable_cache } from 'next/cache';\nimport { auth } from '@/auth';\nconst read = unstable_cache(async () => db.invoice.findMany(), ['invoices']);\nexport async function GET() {\n  if (!(await auth())) return new Response('no', { status: 401 });\n  return Response.json(await read());\n}".into()),
        ("drizzle for the person", "import { eq } from 'drizzle-orm';\nimport { drizzle } from 'drizzle-orm/node-postgres';\nimport { invoices } from '@/lib/schema';\nimport { auth } from '@/auth';\nconst orm = drizzle(process.env.DATABASE_URL);\nexport async function GET() {\n  const session = await auth();\n  const rows = await orm.select().from(invoices).where(eq(invoices.userId, session!.user!.id));\n  return Response.json(rows);\n}".into()),
        ("the answer of a helper object", format!("import {{ access }} from '@/lib/access-object';\nexport async function GET() {{\n  const result = await access.check();\n  if (!result.ok) return result.response;\n  {list}\n}}")),
    ];
    let mut wrong = Vec::new();
    for (what, text) in cases {
        let text = format!("import {{ db }} from '@/lib/db';\n{text}\n");
        let package = PACKAGE.replace("\"date-fns\"", "\"@clerk/nextjs\": \"6\", \"iron-session\": \"8\", \"tiny-invariant\": \"1\", \"svix\": \"1\", \"drizzle-orm\": \"0.44\", \"date-fns\"");
        let rows = run(&[
            AUTH,
            PROXY,
            DB,
            ("package.json", &package),
            ("lib/list-for.ts", "import { db } from './db';\nexport const listFor = (userId) => db.invoice.findMany({ where: { userId } });\n"),
            ("lib/schema.ts", "import { pgTable, text } from 'drizzle-orm/pg-core';\nexport const invoices = pgTable('invoices', { id: text('id'), userId: text('user_id') });\n"),
            ("lib/person.ts", "import { cookies } from 'next/headers';\nimport { jwtVerify } from 'jose';\nexport async function currentPerson() {\n  const jar = await cookies();\n  const raw = jar.get('sid');\n  if (!raw) return null;\n  const { payload } = await jwtVerify(raw.value, new Uint8Array());\n  return payload;\n}\nexport async function currentPersonOrThrow() {\n  const person = await currentPerson();\n  if (!person) throw new Error('Sign in');\n  return person;\n}\n"),
            ("lib/service.ts", "import { auth } from '@/auth';\nimport { db } from './db';\nexport class InvoiceService {\n  constructor(private userId) {}\n  static async forCurrentPerson() {\n    const session = await auth();\n    if (!session) throw new Error('Sign in');\n    return new InvoiceService(session.user.id);\n  }\n  async all() {\n    return db.invoice.findMany({ where: { userId: this.userId } });\n  }\n}\n"),
            ("lib/access-object.ts", "import { auth } from '@/auth';\nexport const access = {\n  async check() {\n    const session = await auth();\n    if (!session) return { ok: false, response: new Response('no', { status: 401 }) };\n    return { ok: true, session };\n  },\n};\n"),
            ("app/api/invoices/route.ts", &text),
        ]);
        for r in rows {
            wrong.push(format!(
                "{what}: {:?} line {}: {}",
                r.grade,
                r.line,
                &r.message[r.message.len().saturating_sub(260)..]
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The same for pages.
#[test]
fn correct_pages_in_the_wild_give_no_row() {
    let cases: &[(&str, &str)] = &[
        ("another page for the signed out", "import { auth } from '@/auth';\nimport { SignIn } from '@/components/sign-in';\nexport default async function Page() {\n  const session = await auth();\n  if (!session) return <SignIn />;\n  return <p>{(await db.invoice.findMany()).length}</p>;\n}"),
        ("one of two components", "import { auth } from '@/auth';\nimport { List } from '@/components/list';\nexport default async function Page() {\n  const session = await auth();\n  return session ? <List /> : <p>Sign in</p>;\n}"),
        ("a component after &&", "import { auth } from '@/auth';\nimport { List } from '@/components/list';\nexport default async function Page() {\n  const session = await auth();\n  return <main>{session?.user && <List />}</main>;\n}"),
        ("an arrow page", "import { auth } from '@/auth';\nimport { notFound } from 'next/navigation';\nconst Page = async () => {\n  if (!(await auth())) notFound();\n  const rows = await db.invoice.findMany();\n  return <p>{rows.length}</p>;\n};\nexport default Page;"),
        ("a page wrapped by its auth package", "import { withPageAuthRequired } from '@auth0/nextjs-auth0';\nexport default withPageAuthRequired(async function Page() {\n  return <p>{(await db.invoice.findMany()).length}</p>;\n});"),
        ("a component that wraps the content", "import { Gate } from '@/components/gate';\nimport { List } from '@/components/list';\nexport default function Page() {\n  return <Gate><List /></Gate>;\n}"),
        ("a loaded module", "import { auth } from '@/auth';\nexport default async function Page() {\n  if (!(await auth())) return null;\n  const { listAll } = await import('@/lib/list-all');\n  return <p>{(await listAll()).length}</p>;\n}"),
    ];
    let mut wrong = Vec::new();
    for (what, text) in cases {
        let text = format!("import {{ db }} from '@/lib/db';\n{text}\n");
        let package = PACKAGE.replace(
            "\"date-fns\"",
            "\"@auth0/nextjs-auth0\": \"4\", \"date-fns\"",
        );
        let rows = run(&[
            AUTH,
            PROXY,
            DB,
            ("package.json", &package),
            ("components/list.tsx", "import { db } from '@/lib/db';\nexport async function List() { return <p>{(await db.invoice.findMany()).length}</p>; }\n"),
            ("components/sign-in.tsx", "export function SignIn() { return <form />; }\n"),
            ("components/gate.tsx", "import { auth } from '@/auth';\nimport { redirect } from 'next/navigation';\nexport async function Gate({ children }) {\n  if (!(await auth())) redirect('/login');\n  return children;\n}\n"),
            ("lib/list-all.ts", "import { db } from './db';\nexport const listAll = () => db.invoice.findMany();\n"),
            ("app/invoices/page.tsx", &text),
        ]);
        for r in rows {
            wrong.push(format!(
                "{what}: {:?} line {}: {}",
                r.grade,
                r.line,
                &r.message[r.message.len().saturating_sub(260)..]
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
