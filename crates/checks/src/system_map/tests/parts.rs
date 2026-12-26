//! One planted app for each kind of part, with what must not become one beside it.

use camerata_api_types::system_map::PartKind;

use super::{gaps, map_of, named};

const NEXT: (&str, &str) = (
    "package.json",
    "{\n  \"name\": \"shop\",\n  \"dependencies\": {\n    \"next\": \"15.0.0\"\n  }\n}\n",
);

#[test]
fn screens_of_the_app_router_have_the_address_a_visitor_sees() {
    let page = "export default function Page() { return null; }";
    let map = map_of(&[
        NEXT,
        ("app/page.tsx", page),
        ("app/(shop)/checkout/page.tsx", page),
        ("app/orders/[id]/page.tsx", page),
        ("app/help/[[...slug]]/page.jsx", page),
        // A slot and an intercepted route show the page they stand for.
        ("app/orders/@panel/[id]/page.tsx", page),
        ("app/feed/(..)orders/[id]/page.tsx", page),
        // No screens.
        ("app/_lib/page.tsx", page),
        ("app/orders/layout.tsx", page),
        ("app/orders/page.test.tsx", page),
        ("components/page.tsx", page),
    ]);
    assert_eq!(
        named(&map, PartKind::Screen),
        [
            "/ @ app/page.tsx:1",
            "/checkout @ app/(shop)/checkout/page.tsx:1",
            "/help/[[...slug]] @ app/help/[[...slug]]/page.jsx:1",
            "/orders/[id] @ app/feed/(..)orders/[id]/page.tsx:1",
        ]
    );
}

#[test]
fn screens_of_the_pages_router_leave_out_the_server_and_the_frame() {
    let page = "export default function Page() { return null; }";
    let map = map_of(&[
        NEXT,
        ("src/pages/index.tsx", page),
        ("src/pages/cart/index.tsx", page),
        ("src/pages/orders/[id].tsx", page),
        ("src/pages/_app.tsx", page),
        ("src/pages/api/orders.ts", page),
        ("src/pages/api/index.ts", page),
    ]);
    assert_eq!(
        named(&map, PartKind::Screen),
        [
            "/ @ src/pages/index.tsx:1",
            "/cart @ src/pages/cart/index.tsx:1",
            "/orders/[id] @ src/pages/orders/[id].tsx:1",
        ]
    );
}

#[test]
fn a_pages_folder_of_another_framework_makes_no_screen_and_is_said() {
    let map = map_of(&[
        (
            "package.json",
            "{ \"dependencies\": {\n\"vite\": \"6\",\n\"react-router-dom\": \"6\",\n\"react-router\": \"6\" } }",
        ),
        ("src/pages/Home.tsx", "export const Home = () => null;"),
    ]);
    assert_eq!(named(&map, PartKind::Screen), Vec::<String>::new());
    assert_eq!(
        gaps(&map),
        ["framework_not_read screen React Router @ package.json:4 x1"]
    );
}

#[test]
fn tables_come_from_the_end_of_the_migrations_at_the_line_that_makes_them() {
    let map = map_of(&[
        (
            "supabase/migrations/001_init.sql",
            "create table public.orders (id uuid);\ncreate table carts (id uuid);\n\
             create table \"billing\".\"invoices\" (id uuid);\ncreate table old_items (id uuid);\n",
        ),
        (
            "supabase/migrations/002_more.sql",
            "alter table orders enable row level security;\ndrop table carts;\n\
             alter table old_items rename to items;\n",
        ),
        // Supabase runs every file forward, whatever its name.
        ("supabase/migrations/003_undo.sql", "drop table orders;"),
        (
            "supabase/migrations/004_slow_down_mail.sql",
            "create table mails (id int);",
        ),
    ]);
    assert_eq!(
        named(&map, PartKind::Store),
        [
            "billing.invoices @ supabase/migrations/001_init.sql:3",
            "items @ supabase/migrations/001_init.sql:4",
            "mails @ supabase/migrations/004_slow_down_mail.sql:1",
        ]
    );
    assert!(map
        .parts
        .iter()
        .all(|p| p.system.as_deref() == Some("Supabase")));
}

#[test]
fn a_table_of_the_platform_is_not_a_table_of_the_app() {
    let map = map_of(&[(
        "supabase/migrations/001_a.sql",
        "create policy p on storage.objects for select using (true);\n\
         create policy q on public.notes for select using (true);",
    )]);
    let tables = named(&map, PartKind::Store);
    assert_eq!(tables, ["notes @ supabase/migrations/001_a.sql:2"]);
}

#[test]
fn a_prisma_schema_gives_its_tables_under_their_real_names() {
    let map = map_of(&[(
        "prisma/schema.prisma",
        "datasource db {\n  provider = \"postgresql\"\n}\n\nmodel Order {\n  id String @id\n\n  \
         @@map(\"shop_orders\")\n}\n\nmodel Cart {\n  id String @id\n}\n",
    )]);
    assert_eq!(
        named(&map, PartKind::Store),
        [
            "Cart @ prisma/schema.prisma:11",
            "shop_orders @ prisma/schema.prisma:5"
        ]
    );
    assert!(map
        .parts
        .iter()
        .all(|p| p.system.as_deref() == Some("Postgres")));
}

#[test]
fn buckets_come_from_the_migrations_and_the_settings() {
    let map = map_of(&[
        (
            "supabase/migrations/001_files.sql",
            "-- files\ninsert into storage.buckets (name, id, public)\nvalues ('Avatars', 'avatars', true),\n\
             ('It''s', 'it''s', false);\ninsert into \"storage\".\"buckets\" values ('bills');\n\
             insert into storage.objects (id) values ('x');",
        ),
        (
            "supabase/config.toml",
            "[storage]\nenabled = true\n\n[storage.buckets.photos]\npublic = false\n",
        ),
    ]);
    assert_eq!(
        named(&map, PartKind::Bucket),
        [
            "avatars @ supabase/migrations/001_files.sql:2",
            "bills @ supabase/migrations/001_files.sql:5",
            "it's @ supabase/migrations/001_files.sql:2",
            "photos @ supabase/config.toml:4",
        ]
    );
    assert_eq!(gaps(&map), Vec::<String>::new());
}

/// The same settings in each format name the same buckets (#1638).
#[test]
fn buckets_come_from_the_settings_in_json_too() {
    let json = "// made by the command line\n{\n  \"storage\": {\n    \"enabled\": true,\n    \
                \"buckets\": {\n      \"photos\": { \"public\": false },\n    },\n  },\n}\n";
    for file in ["supabase/config.jsonc", "apps/web/supabase/config.json"] {
        let map = map_of(&[(file, json)]);
        assert_eq!(
            named(&map, PartKind::Bucket),
            [format!("photos @ {file}:6")]
        );
        assert_eq!(gaps(&map), Vec::<String>::new());
    }
}

/// The command line reads a file in JSON in place of `config.toml`, and refuses two of them.
#[test]
fn only_the_settings_file_in_force_names_buckets() {
    let old = ("supabase/config.toml", "[storage.buckets.old]\n");
    let new = (
        "supabase/config.jsonc",
        "{ \"storage\": { \"buckets\": { \"new\": {} } } }",
    );
    let map = map_of(&[old, new]);
    assert_eq!(
        named(&map, PartKind::Bucket),
        ["new @ supabase/config.jsonc:1"]
    );
    let map = map_of(&[new, ("supabase/config.json", "{}")]);
    assert_eq!(named(&map, PartKind::Bucket), Vec::<String>::new());
    assert_eq!(
        gaps(&map),
        ["file_not_read bucket - @ supabase/config.json:1 x2"]
    );
}

#[test]
fn a_bucket_with_a_name_from_elsewhere_is_said_and_not_named() {
    let map = map_of(&[(
        "supabase/migrations/001_files.sql",
        "insert into storage.buckets (id) select name from tenants;\n\
         insert into storage.buckets (id) values (gen_random_uuid());",
    )]);
    assert_eq!(named(&map, PartKind::Bucket), Vec::<String>::new());
    assert_eq!(
        gaps(&map),
        ["name_built_at_run_time bucket - @ supabase/migrations/001_files.sql:1 x2"]
    );
}

#[test]
fn jobs_come_from_the_schedules_of_the_platforms() {
    let map = map_of(&[
        (
            "vercel.json",
            "{\n  \"crons\": [\n    { \"path\": \"/api/cron/remind\", \"schedule\": \"0 9 * * *\" }\n  ]\n}",
        ),
        (
            "wrangler.toml",
            "name = \"mailer\"\n[triggers]\ncrons = [\"*/5 * * * *\"]\n",
        ),
        (
            "supabase/migrations/001_cron.sql",
            "select cron.schedule('nightly', '0 3 * * *', $$ delete from carts; $$);\n\
             select cron.schedule(job_name, '0 3 * * *', 'select 1');\nselect cron.unschedule('x');",
        ),
    ]);
    assert_eq!(
        named(&map, PartKind::Job),
        [
            "*/5 * * * * @ wrangler.toml:3",
            "/api/cron/remind @ vercel.json:3",
            "nightly @ supabase/migrations/001_cron.sql:1",
        ]
    );
    let systems: Vec<_> = map
        .parts
        .iter()
        .filter_map(|p| p.system.as_deref())
        .collect();
    assert_eq!(
        systems,
        ["Cloudflare Cron Triggers", "Vercel Cron", "Postgres cron"]
    );
    assert_eq!(
        gaps(&map),
        ["name_built_at_run_time job Postgres cron @ supabase/migrations/001_cron.sql:2 x1"]
    );
}

#[test]
fn a_damaged_settings_file_is_said() {
    let map = map_of(&[
        ("a/vercel.json", "{ \"crons\": [ "),
        ("b/wrangler.toml", "[triggers\ncrons = "),
        ("supabase/config.toml", "[storage.buckets"),
        ("web/supabase/config.jsonc", "{ \"storage\": "),
    ]);
    assert_eq!(
        gaps(&map),
        [
            "file_not_read job - @ a/vercel.json:1 x2",
            "file_not_read bucket - @ supabase/config.toml:1 x2",
        ]
    );
}

#[test]
fn cloudflare_settings_in_json_hold_comments_and_are_read() {
    let settings = "{\n  // Every hour.\n  \"main\": \"src/index.ts\", /* \"x\" */\n  \
                    \"triggers\": { \"crons\": [\"0 * * * *\",] },\n  \"site\": \"https://a.example\",\n}";
    let map = map_of(&[("wrangler.jsonc", settings), ("b/wrangler.json", "{ \"a\"")]);
    assert_eq!(named(&map, PartKind::Job), ["0 * * * * @ wrangler.jsonc:4"]);
    assert_eq!(gaps(&map), ["file_not_read job - @ b/wrangler.json:1 x1"]);
}

#[test]
fn a_schedule_with_no_address_is_said() {
    let map = map_of(&[(
        "vercel.json",
        "{ \"crons\": [{ \"schedule\": \"0 9 * * *\" }] }",
    )]);
    assert_eq!(
        gaps(&map),
        ["name_built_at_run_time job Vercel Cron @ vercel.json:1 x1"]
    );
}

#[test]
fn a_table_made_by_a_block_that_runs_is_said() {
    let map = map_of(&[(
        "supabase/migrations/001.sql",
        "create table orders (id uuid);\n\
         do $$ begin\n  execute format('create table %I (id uuid)', name);\nend $$;\n\
         do $$ begin raise notice 'done'; end $$;",
    )]);
    assert_eq!(named(&map, PartKind::Store).len(), 1);
    assert_eq!(
        gaps(&map),
        ["name_built_at_run_time store - @ supabase/migrations/001.sql:2 x1"]
    );
}

#[test]
fn outside_services_are_named_from_the_library_in_each_language() {
    let map = map_of(&[
        (
            "lib/pay.ts",
            "import type { Stripe as T } from 'stripe';\nimport Stripe from 'stripe';\nimport { Resend } from \"resend\";\n",
        ),
        (
            "supabase/functions/mail/index.ts",
            "import Stripe from 'https://esm.sh/stripe@14.0.0?target=deno';\nimport { SMTPClient } from 'npm:nodemailer@6';\n",
        ),
        (
            "worker/main.py",
            "import os\nimport boto3\nfrom google.genai import types\nfrom openai import OpenAI\n",
        ),
        // The name starts like one in the table and is another library.
        ("lib/other.ts", "import x from 'stripes-pattern';\nimport y from '@/lib/resend';\n"),
        ("lib/pay.test.ts", "import twilio from 'twilio';\n"),
    ]);
    assert_eq!(
        named(&map, PartKind::OutsideService),
        [
            "Amazon Web Services @ worker/main.py:2",
            "Google AI @ worker/main.py:3",
            "Mail server (SMTP) @ supabase/functions/mail/index.ts:2",
            "OpenAI @ worker/main.py:4",
            "Resend @ lib/pay.ts:3",
            "Stripe @ lib/pay.ts:2",
        ]
    );
}

#[test]
fn a_type_only_import_uses_no_service() {
    let map = map_of(&[("a.ts", "import type { Stripe } from 'stripe';")]);
    assert_eq!(named(&map, PartKind::OutsideService), Vec::<String>::new());
}
