//! The Supabase exception: with the visitor's own session and row level security on, the
//! database is the check. A miss here would report many correct apps, so it is planted in every
//! shape a client is made, kept and handed on.

use super::*;

const SERVER: (&str, &str) = (
    "lib/supabase/server.ts",
    r#"import { createServerClient } from '@supabase/ssr';
import { cookies } from 'next/headers';

export async function createClient() {
  const cookieStore = await cookies();
  return createServerClient(
    process.env.NEXT_PUBLIC_SUPABASE_URL!,
    process.env.NEXT_PUBLIC_SUPABASE_ANON_KEY!,
    { cookies: { getAll() { return cookieStore.getAll(); }, setAll() {} } },
  );
}
"#,
);
const ADMIN: (&str, &str) = (
    "lib/supabase/admin.ts",
    "import { createClient } from '@supabase/supabase-js';\nexport const supabaseAdmin = createClient(process.env.NEXT_PUBLIC_SUPABASE_URL!, process.env.SUPABASE_SERVICE_ROLE_KEY!);\n",
);
/// The gate from Supabase's own guide: the work is in a helper.
const GATE: (&str, &str) = (
    "proxy.ts",
    "import { updateSession } from '@/lib/supabase/proxy';\nexport async function proxy(request) {\n  return await updateSession(request);\n}\nexport const config = { matcher: ['/((?!_next/static|_next/image|favicon.ico|.*\\\\.(?:svg|png)$).*)'] };\n",
);
const GATE_HELPER: (&str, &str) = (
    "lib/supabase/proxy.ts",
    r#"import { createServerClient } from '@supabase/ssr';
import { NextResponse } from 'next/server';

export async function updateSession(request) {
  let response = NextResponse.next({ request });
  const supabase = createServerClient(process.env.NEXT_PUBLIC_SUPABASE_URL!, process.env.NEXT_PUBLIC_SUPABASE_ANON_KEY!, {
    cookies: { getAll() { return request.cookies.getAll(); }, setAll() {} },
  });
  const { data: { user } } = await supabase.auth.getUser();
  if (!user && !request.nextUrl.pathname.startsWith('/login') && !request.nextUrl.pathname.startsWith('/auth')) {
    const url = request.nextUrl.clone();
    url.pathname = '/login';
    return NextResponse.redirect(url);
  }
  return response;
}
"#,
);
const OWN_ROWS: (&str, &str) = (
    "supabase/migrations/20260101000000_init.sql",
    "create table public.invoices (id uuid primary key, user_id uuid not null, total int);\nalter table public.invoices enable row level security;\ncreate policy \"own rows\" on public.invoices for select to authenticated using ((select auth.uid()) = user_id);\n",
);
const PAGE: (&str, &str) = (
    "app/invoices/page.tsx",
    "import { createClient } from '@/lib/supabase/server';\nexport default async function Page() {\n  const supabase = await createClient();\n  const { data } = await supabase.from('invoices').select('*');\n  return <p>{data.length}</p>;\n}\n",
);

fn app() -> Vec<(&'static str, &'static str)> {
    vec![SERVER, ADMIN, GATE, GATE_HELPER, OWN_ROWS, PAGE]
}

#[test]
fn the_visitors_session_with_row_level_security_is_the_check() {
    assert_silent(&app());
    // Next.js 15 names the gate differently.
    let mut old = app();
    old.retain(|(p, _)| *p != "proxy.ts");
    let gate = GATE.1.replace("function proxy", "function middleware");
    old.push(("middleware.ts", &gate));
    assert_silent(&old);
}

#[test]
fn the_secret_key_skips_the_policies_and_is_no_check() {
    let page = "import { supabaseAdmin } from '@/lib/supabase/admin';\nexport default async function Page() {\n  const { data } = await supabaseAdmin.from('invoices').select('*');\n  return <p>{data.length}</p>;\n}\n";
    for gate in ["proxy.ts", "middleware.ts"] {
        let text = GATE.1.replace(
            "function proxy",
            &format!("function {}", &gate[..gate.len() - 3]),
        );
        let mut files = with(&app(), "app/invoices/page.tsx", page);
        files.retain(|(p, _)| *p != "proxy.ts");
        files.push((gate, &text));
        let row = assert_fault(&files, "app/invoices/page.tsx:3");
        assert_eq!(row.severity, SEVERITY_HIGH);
        assert!(
            row.message
                .contains("with the secret key, which skips row level security"),
            "{}",
            row.message
        );
    }
    let checked = "import { supabaseAdmin } from '@/lib/supabase/admin';\nimport { createClient } from '@/lib/supabase/server';\nimport { redirect } from 'next/navigation';\nexport default async function Page() {\n  const supabase = await createClient();\n  const { data: { user } } = await supabase.auth.getUser();\n  if (!user) redirect('/login');\n  const { data } = await supabaseAdmin.from('invoices').select('*').eq('user_id', user.id);\n  return <p>{data.length}</p>;\n}\n";
    assert_silent(&with(&app(), "app/invoices/page.tsx", checked));
}

#[test]
fn the_smoke_test_of_the_issue() {
    let handler = "import { createClient } from '@supabase/supabase-js';\n\nexport async function GET() {\n  const supabase = createClient(process.env.SUPABASE_URL!, process.env.SUPABASE_SECRET_KEY!);\n  const { data } = await supabase.from('invoices').select('*');\n  return Response.json(data);\n}\n";
    let mut files = app();
    files.push(("app/api/invoices/route.ts", handler));
    let row = assert_fault(&files, "app/api/invoices/route.ts:5");
    assert!(
        row.message.contains("`GET /api/invoices`"),
        "{}",
        row.message
    );
}

#[test]
fn every_way_a_visitors_client_is_made_and_handed_on_stays_silent() {
    let shapes: &[(&str, &[(&str, &str)])] = &[
        (
            "made in place on one line",
            &[("app/invoices/page.tsx", "import { createClient } from '@/lib/supabase/server';\nexport default async function Page() {\n  const { data } = await (await createClient()).from('invoices').select();\n  return <p>{data.length}</p>;\n}\n")],
        ),
        (
            "handed to a function of the data layer",
            &[
                ("app/invoices/page.tsx", "import { createClient } from '@/lib/supabase/server';\nimport { listInvoices } from '@/lib/invoices';\nexport default async function Page() {\n  const supabase = await createClient();\n  return <p>{(await listInvoices(supabase)).length}</p>;\n}\n"),
                ("lib/invoices.ts", "export async function listInvoices(client) {\n  const { data } = await client.from('invoices').select();\n  return data;\n}\n"),
            ],
        ),
        (
            "handed on by name inside an object, twice",
            &[
                ("app/invoices/page.tsx", "import { createClient } from '@/lib/supabase/server';\nimport { overview } from '@/lib/overview';\nexport default async function Page() {\n  const supabase = await createClient();\n  return <p>{await overview({ supabase, year: 2026 })}</p>;\n}\n"),
                ("lib/overview.ts", "import { listInvoices } from './invoices';\nexport async function overview({ supabase, year }) {\n  return (await listInvoices(supabase, year)).length;\n}\n"),
                ("lib/invoices.ts", "export async function listInvoices(db, year) {\n  const { data } = await db.from('invoices').select().eq('year', year);\n  return data;\n}\n"),
            ],
        ),
        (
            "made by the older helper package",
            &[("app/invoices/page.tsx", "import { createServerComponentClient } from '@supabase/auth-helpers-nextjs';\nimport { cookies } from 'next/headers';\nexport default async function Page() {\n  const supabase = createServerComponentClient({ cookies });\n  const { data } = await supabase.from('invoices').select();\n  return <p>{data.length}</p>;\n}\n")],
        ),
        (
            "with the publishable key and behind a cache",
            &[("lib/supabase/server.ts", "import { cache } from 'react';\nimport { createServerClient } from '@supabase/ssr';\nimport { cookies } from 'next/headers';\nconst key = process.env.NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY!;\nexport const createClient = cache(async () => {\n  const jar = await cookies();\n  return createServerClient(process.env.NEXT_PUBLIC_SUPABASE_URL!, key, { cookies: { getAll: () => jar.getAll(), setAll() {} } });\n});\n")],
        ),
        (
            "through a file that only passes things on, under another name",
            &[
                ("lib/supabase/index.ts", "export { createClient as serverClient } from './server';\n"),
                ("app/invoices/page.tsx", "import { serverClient } from '@/lib/supabase';\nexport default async function Page() {\n  const sb = await serverClient();\n  const { data } = await sb.from('invoices').select();\n  return <p>{data.length}</p>;\n}\n"),
            ],
        ),
        (
            "with the policy in a schema file",
            &[
                ("supabase/migrations/20260101000000_init.sql", "select 1;\n"),
                ("supabase/schemas/invoices.sql", OWN_ROWS.1),
            ],
        ),
        (
            "with a policy that asks for the team",
            &[("supabase/migrations/20260101000000_init.sql", "create table invoices (id uuid, team uuid);\ncreate table team_members (team uuid, user_id uuid);\nalter table invoices enable row level security;\ncreate function my_teams() returns setof uuid language sql security definer as $$ select team from team_members where user_id = auth.uid() $$;\ncreate policy team on invoices for all using (team in (select my_teams()));\n")],
        ),
    ];
    for (what, changes) in shapes {
        let mut files = app();
        for (p, t) in *changes {
            files = with(&files, p, t);
        }
        let rows = run(&files);
        assert!(rows.is_empty(), "{what}: {rows:#?}");
    }
}

#[test]
fn the_same_shapes_with_the_secret_key_are_reported() {
    let layer = ("lib/invoices.ts", "export async function listInvoices(client) {\n  const { data } = await client.from('invoices').select();\n  return data;\n}\n");
    let handed = "import { supabaseAdmin } from '@/lib/supabase/admin';\nimport { listInvoices } from '@/lib/invoices';\nexport default async function Page() {\n  return <p>{(await listInvoices(supabaseAdmin)).length}</p>;\n}\n";
    let mut files = with(&app(), "app/invoices/page.tsx", handed);
    files.push(layer);
    assert_fault(&files, "app/invoices/page.tsx:4");

    // A name and a comment that say all is well, and the secret key behind them.
    let disguised = "import { createServerClient } from '@supabase/ssr';\nimport { cookies } from 'next/headers';\n// Safe: uses the session of the signed in user, row level security applies.\nexport async function createClient() {\n  const jar = await cookies();\n  const key = process.env.SUPABASE_SERVICE_ROLE_KEY!;\n  return createServerClient(process.env.SUPABASE_URL!, key, { cookies: { getAll: () => jar.getAll(), setAll() {} } });\n}\n";
    assert_fault(
        &with(&app(), "lib/supabase/server.ts", disguised),
        "app/invoices/page.tsx:4",
    );
}

#[test]
fn row_level_security_that_the_code_does_not_show_is_never_a_finding() {
    let mut none = app();
    none.retain(|(p, _)| !p.ends_with(".sql"));
    assert_not_determined(&none, "holds no database migrations");

    let other = with(&app(), OWN_ROWS.0, "create table public.notes (id uuid);\n");
    assert_not_determined(&other, "no migration in the code creates `invoices`");

    let looped = with(
        &app(),
        OWN_ROWS.0,
        "create table public.invoices (id uuid);\ndo $$ declare t text; begin for t in select tablename from pg_tables loop execute format('alter table %I enable row level security', t); end loop; end $$;\n",
    );
    assert_not_determined(&looped, "do not show whether row level security is on");

    let cut = with(
        &app(),
        OWN_ROWS.0,
        "create table public.invoices (id uuid);\ncreate function f() returns int as $$ select 1",
    );
    assert_not_determined(&cut, "row level security is on");
}

#[test]
fn row_level_security_that_the_migrations_show_to_be_off_is_reported() {
    let off = with(
        &app(),
        OWN_ROWS.0,
        "create table public.invoices (id uuid, user_id uuid);\n",
    );
    let row = assert_fault(&off, "app/invoices/page.tsx:4");
    assert!(
        row.message
            .contains("row level security is off for `invoices`"),
        "{}",
        row.message
    );
    let open = with(
        &app(),
        OWN_ROWS.0,
        "create table public.invoices (id uuid);\nalter table public.invoices enable row level security;\ncreate policy p on public.invoices for select using (true);\n",
    );
    let row = assert_fault(&open, "app/invoices/page.tsx:4");
    assert!(row.message.contains("lets everybody in"), "{}", row.message);
}

#[test]
fn a_policy_for_everybody_who_is_signed_in_is_not_called_a_fault() {
    let sql = "create table public.invoices (id uuid);\nalter table public.invoices enable row level security;\ncreate policy p on public.invoices for select to authenticated using (true);\n";
    assert_not_determined(&with(&app(), OWN_ROWS.0, sql), "anybody who is signed in");
    // For a table with nothing personal in it that is how it is meant to be.
    let notes = sql.replace("invoices", "countries");
    let page = PAGE.1.replace("'invoices'", "'countries'");
    let files = with(&with(&app(), OWN_ROWS.0, &notes), PAGE.0, &page);
    assert_silent(&files);
}

#[test]
fn a_client_whose_key_the_code_does_not_name_is_not_determined() {
    let server = SERVER
        .1
        .replace("NEXT_PUBLIC_SUPABASE_ANON_KEY", "SUPABASE_KEY");
    assert_not_determined(
        &with(&app(), SERVER.0, &server),
        "which key the database client is made with",
    );
    let mut gone = app();
    gone.retain(|(p, _)| *p != SERVER.0);
    assert_not_determined(&gone, "is not in what was inspected");
}

#[test]
fn a_write_is_judged_by_the_policy_for_writing() {
    let action = "'use server';\nimport { createClient } from '@/lib/supabase/server';\nexport async function addInvoice(total: number) {\n  const supabase = await createClient();\n  await supabase.from('invoices').insert({ total });\n}\n";
    let page = "import { addInvoice } from './actions';\nexport default function Page() { return <form action={addInvoice} />; }\n";
    let mut files = with(&app(), PAGE.0, page);
    files.push(("app/invoices/actions.ts", action));
    // No policy for writing: the database refuses.
    assert_silent(&files);
    let open = format!(
        "{}create policy w on public.invoices for insert with check (true);\n",
        OWN_ROWS.1
    );
    assert_fault(
        &with(&files, OWN_ROWS.0, &open),
        "app/invoices/actions.ts:5",
    );
}

#[test]
fn a_database_function_and_a_file_store() {
    let page = "import { createClient } from '@/lib/supabase/server';\nexport default async function Page() {\n  const supabase = await createClient();\n  const { data } = await supabase.rpc('invoice_totals');\n  return <p>{data}</p>;\n}\n";
    let files = with(&app(), PAGE.0, page);
    assert_not_determined(&files, "the database function `invoice_totals`");
    let sql = format!("{}create function invoice_totals() returns int language sql security definer as $$ select sum(total) from invoices where user_id = auth.uid() $$;\n", OWN_ROWS.1);
    assert_silent(&with(&files, OWN_ROWS.0, &sql));
    let store = page.replace(
        "supabase.rpc('invoice_totals')",
        "supabase.storage.from('receipts').list()",
    );
    assert_not_determined(&with(&app(), PAGE.0, &store), "the file store `receipts`");
}
