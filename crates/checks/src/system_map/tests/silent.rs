//! Nothing is left out in silence: what a reader does not read is said, with its kind and place.

use camerata_api_types::system_map::PartKind;

use super::*;

/// The gaps of one kind.
fn said(map: &SystemMap, kind: &str) -> Vec<String> {
    let all = gaps(map).into_iter();
    all.filter(|g| g.split(' ').nth(1) == Some(kind)).collect()
}

fn package(depends_on: &str) -> String {
    format!("{{\n\"dependencies\": {{\n\"{depends_on}\": \"1\"\n}} }}")
}

pub(super) fn ids_of(files: &[(&str, &str)], kind: &PartKind) -> Vec<(String, String)> {
    let parts = map_of(files).parts.into_iter();
    let of_kind = parts.filter(|p| p.kind == *kind);
    of_kind.map(|p| (p.name, p.id.to_string())).collect()
}

// ─── Parts that are named in code ───────────────────────────────────────────────────────

#[test]
fn a_library_that_names_tables_jobs_or_buckets_in_code_is_said_from_its_package() {
    for (package_name, kind, name) in [
        ("drizzle-orm", "store", "Drizzle"),
        ("mongoose", "store", "Mongoose"),
        ("firebase", "store", "Firestore"),
        ("ioredis", "store", "Redis"),
        ("node-cron", "job", "node-cron"),
        ("bullmq", "job", "BullMQ"),
        ("@aws-sdk/client-s3", "bucket", "Amazon S3"),
        ("@vercel/blob", "bucket", "Vercel Blob"),
    ] {
        let text = package(package_name);
        let map = map_of(&[("package.json", &text), ("a.ts", "export const a = 1;")]);
        assert_eq!(
            said(&map, kind),
            [format!(
                "framework_not_read {kind} {name} @ package.json:3 x1"
            )]
        );
    }
    for (package_name, kind, name) in [
        ("Django", "store", "Django"),
        ("SQLAlchemy", "store", "SQLAlchemy"),
        ("celery", "job", "Celery"),
        ("django-storages", "bucket", "django-storages"),
    ] {
        let text = format!("# packages\n{package_name}>=1\n");
        let map = map_of(&[("requirements.txt", &text), ("a.py", "a = 1")]);
        assert_eq!(
            said(&map, kind),
            [format!(
                "framework_not_read {kind} {name} @ requirements.txt:2 x1"
            )]
        );
    }
}

#[test]
fn a_library_that_no_package_file_names_is_said_from_its_import() {
    let map = map_of(&[
        ("requirements/base.txt", "django\nsqlalchemy\n"),
        (
            "shop/models.py",
            "from django.db import models\nclass Order(models.Model):\n    pass\n",
        ),
        (
            "shop/other.py",
            "import os\nfrom sqlalchemy.orm import declarative_base\n",
        ),
        ("web/t.ts", "import cron from 'node-cron';"),
        ("web/f.ts", "import { getStorage } from 'firebase/storage';"),
    ]);
    assert_eq!(
        said(&map, "store"),
        [
            "framework_not_read store Django @ shop/models.py:1 x1",
            "framework_not_read store Firestore @ web/f.ts:1 x1",
            "framework_not_read store SQLAlchemy @ shop/other.py:2 x1",
        ]
    );
    assert_eq!(
        said(&map, "endpoint"),
        ["framework_not_read endpoint Django @ shop/models.py:1 x1"]
    );
    assert_eq!(
        said(&map, "job"),
        ["framework_not_read job node-cron @ web/t.ts:1 x1"]
    );
    assert_eq!(
        said(&map, "bucket"),
        ["framework_not_read bucket Firebase Storage @ web/f.ts:1 x1"]
    );
}

#[test]
fn a_database_client_is_said_when_no_file_names_its_tables() {
    let client = package("@supabase/supabase-js");
    let code = ("a.ts", "export const a = 1;");
    let without = map_of(&[("package.json", &client), code]);
    assert_eq!(
        said(&without, "store"),
        ["framework_not_read store Supabase @ package.json:3 x1"]
    );
    let table = ("supabase/migrations/1.sql", "create table orders (id int);");
    let with = map_of(&[("package.json", &client), code, table]);
    assert_eq!(said(&with, "store"), [""; 0]);
    // The inspection may not be given the schema.
    let prisma = map_of(&[("package.json", &package("@prisma/client")), code]);
    assert_eq!(
        said(&prisma, "store"),
        ["framework_not_read store Prisma @ package.json:3 x1"]
    );
}

#[test]
fn tables_and_buckets_that_code_makes_or_uses_are_said() {
    let map = map_of(&[
        (
            "a.ts",
            "// storage.from('no')\nawait sb.storage.createBucket('avatars');\nawait sb.storage\n  .from('files').upload('a');",
        ),
        (
            "b.py",
            "import boto3\ns3 = boto3.client('s3')\nt = boto3.resource(\"dynamodb\")\n\
             db.execute('''CREATE TABLE notes (id int)''')\n",
        ),
    ]);
    assert_eq!(
        said(&map, "bucket"),
        [
            "framework_not_read bucket Amazon S3 @ b.py:2 x1",
            "framework_not_read bucket Supabase Storage @ a.ts:2 x2",
        ]
    );
    assert_eq!(
        said(&map, "store"),
        [
            "framework_not_read store DynamoDB @ b.py:3 x1",
            "framework_not_read store SQL in the code @ b.py:4 x1",
        ]
    );
}

#[test]
fn a_schedule_of_a_workflow_is_a_job_and_one_of_another_platform_is_said() {
    let map = map_of(&[
        (
            ".github/workflows/nightly.yml",
            "name: Nightly report\non:\n  schedule:\n    # - cron: '1 1 1 1 1'\n    - cron: '0 3 * * *'\n    - cron: '0 4 * * *'\n",
        ),
        (
            ".github/workflows/clean.yaml",
            "on:\n  schedule:\n    - cron: \"0 1 * * *\"\njobs: {}\n",
        ),
        (".github/workflows/test.yml", "on: [push]\n"),
        ("render.yaml", "services:\n  - type: cron\n    name: a\n"),
        ("k8s/job.yaml", "apiVersion: batch/v1\nkind: CronJob\n"),
        ("netlify.toml", "[functions.\"a\"]\nschedule = \"@daily\"\n"),
        ("infra/main.tf", "resource \"aws_s3_bucket\" \"a\" {}\n"),
    ]);
    assert_eq!(
        named(&map, PartKind::Job),
        [
            "Nightly report @ .github/workflows/nightly.yml:5",
            "clean @ .github/workflows/clean.yaml:3",
        ]
    );
    assert_eq!(
        said(&map, "job"),
        [
            "framework_not_read job Kubernetes @ k8s/job.yaml:2 x1",
            "framework_not_read job Netlify @ netlify.toml:2 x1",
            "framework_not_read job Render @ render.yaml:2 x1",
        ]
    );
    assert_eq!(
        said(&map, "bucket"),
        ["framework_not_read bucket Terraform @ infra/main.tf:1 x1"]
    );
}

#[test]
fn an_address_in_a_request_names_the_service_or_its_host() {
    let key = format!("sk_live_{}", "4eC39HqLyjWDarjtT1zdp7dc");
    let js = format!(
        "// fetch('https://comment.example')\nfetch('https://api.resend.com/emails');\n\
         fetch(`https://ledger.example/${{id}}`);\naxios.get<Order>(\n  'https://user:{key}@pay.example:8080/v1');\n\
         const api = axios.create({{ timeout: 1, baseURL: 'https://base.example' }});\n\
         fetch('/api/own'); fetch('http://localhost:3000/a'); fetch('http://api:80');\nfetch(url);\naxios.post(`https://${{host}}/x`);\nconst text = \"fetch('https://text.example')\";\n\
         window.fetch('https://api.stripe.com/v1');\nprefetch('https://other.example');"
    );
    let py = "import requests, httpx\n# requests.get('https://comment.example')\n\
              requests.post(\"https://api.openai.com/v1\", json={})\nhttpx.get(f\"https://hook.example/{a}\")\n\
              requests.get(URL)\nclient = httpx.AsyncClient(base_url='https://client.example')\n";
    let map = map_of(&[("a.ts", &js), ("b.py", py)]);
    assert_eq!(
        named(&map, PartKind::OutsideService),
        [
            "OpenAI @ b.py:3",
            "Resend @ a.ts:2",
            "Stripe @ a.ts:11",
            "base.example @ a.ts:6",
            "client.example @ b.py:6",
            "hook.example @ b.py:4",
            "ledger.example @ a.ts:3",
            "pay.example @ a.ts:4",
        ]
    );
    assert_eq!(
        said(&map, "outside_service"),
        [
            "address_built_at_run_time outside_service - @ b.py:5 x1",
            "action_not_shown outside_service - @ a.ts:6 x1",
            "caller_not_shown outside_service - @ a.ts:3 x1",
            "caller_not_shown outside_service - @ a.ts:11 x1",
            "caller_not_shown outside_service - @ a.ts:2 x1",
            "caller_not_shown outside_service - @ a.ts:4 x1",
        ]
    );
    // Where these go may be a server of the app as well as a company.
    assert_eq!(
        said(&map, "endpoint"),
        [
            "address_built_at_run_time endpoint - @ a.ts:8 x2",
            "no_code_for_target endpoint GET /a @ a.ts:7 x1",
            "no_code_for_target endpoint GET /api/own @ a.ts:7 x1",
            "no_code_for_target endpoint api @ a.ts:7 x1",
        ]
    );
    assert!(!serde_json::to_string(&map).unwrap().contains(&key));
}

#[test]
fn a_host_that_the_code_goes_on_with_names_no_service() {
    let js = "fetch('https://region.' + name);\nfetch(\"https://shop\" + region + '.example/x');\n\
              fetch('https://whole.example/' + id);\nfetch('https://alone.example', {});\n";
    let py = "requests.get('https://api.' + region)\nrequests.get('https://%s.example/x' % region)\n\
              requests.get('https://{}.example/x'.format(region))\nrequests.get('https://part'\n  '.example/x')\n";
    let map = map_of(&[("a.ts", js), ("b.py", py)]);
    assert_eq!(
        named(&map, PartKind::OutsideService),
        ["alone.example @ a.ts:4", "whole.example @ a.ts:3"]
    );
    assert_eq!(
        said(&map, "outside_service"),
        [
            "address_built_at_run_time outside_service - @ b.py:1 x4",
            "caller_not_shown outside_service - @ a.ts:4 x1",
            "caller_not_shown outside_service - @ a.ts:3 x1",
        ]
    );
    assert_eq!(
        said(&map, "endpoint"),
        ["address_built_at_run_time endpoint - @ a.ts:1 x2"]
    );
}

#[test]
fn a_request_in_any_of_its_forms_names_its_host() {
    let js = "axios({ method: 'get', url: 'https://a.example/x' });\nnew WebSocket('wss://b.example');\n\
              xhr.open(\"GET\", 'https://c.example');\nclient.post('https://d.example/x', {});\n\
              cache.get('key'); window.open(url); map.get(id);\n$.ajax({ curl: 1, url: `https://e.example/${id}` });";
    let py = "requests.request(\"POST\", 'https://f.example')\nawait session.get('https://g.example/y')\n";
    let map = map_of(&[("a.ts", js), ("b.py", py)]);
    assert_eq!(
        named(&map, PartKind::OutsideService),
        [
            "a.example @ a.ts:1",
            "b.example @ a.ts:2",
            "c.example @ a.ts:3",
            "d.example @ a.ts:4",
            "e.example @ a.ts:6",
            "f.example @ b.py:1",
            "g.example @ b.py:2",
        ]
    );
    // Which of them the file calls, and from where, is said for each.
    assert_eq!(
        said(&map, "outside_service"),
        [
            "action_not_shown outside_service - @ a.ts:3 x1",
            "action_not_shown outside_service - @ a.ts:4 x1",
            "action_not_shown outside_service - @ a.ts:6 x1",
            "caller_not_shown outside_service - @ a.ts:2 x1",
            "caller_not_shown outside_service - @ a.ts:1 x1",
        ]
    );
}

// ─── Prisma ─────────────────────────────────────────────────────────────────────────────

#[test]
fn a_prisma_table_has_the_name_of_its_own_schema_and_none_from_a_comment() {
    let schema = "datasource db {\n  provider = \"postgresql\" // provider = \"mysql\"\n  schemas = [\"billing\"]\n}\n\
                  model Invoice {\n  id Int @id\n  @@map(\"invoices\")\n  @@schema(\"billing\")\n}\n\
                  model User {\n  id Int @id\n  // @@map(\"old_users\")\n  url String @default(\"https://a.example\")\n  @@schema(\"public\")\n}\n\
                  /* model Gone {\n} */\n/// model Gone2 {\nview Report {\n  id Int\n}\n";
    let map = map_of(&[
        ("prisma/schema.prisma", schema),
        (
            "prisma/migrations/1/migration.sql",
            "create table \"billing\".\"invoices\" (id int);",
        ),
    ]);
    assert_eq!(
        named(&map, PartKind::Store),
        [
            "User @ prisma/schema.prisma:10",
            "billing.invoices @ prisma/migrations/1/migration.sql:1",
        ]
    );
}

// ─── Screens ────────────────────────────────────────────────────────────────────────────

const PAGE: &str = "export default function Page() { return null; }";

#[test]
fn the_apps_of_a_monorepo_with_one_package_file_have_their_screens() {
    let map = map_of(&[
        ("package.json", &package("next")),
        ("apps/web/app/orders/page.tsx", PAGE),
        ("apps/web/app/about/page.mdx", "# About"),
        ("apps/shop/pages/index.tsx", PAGE),
        ("apps/shop/pages/orders.tsx", PAGE),
        ("apps/admin/src/app/page.tsx", PAGE),
        // Folders of components that happen to have the name.
        ("apps/web/src/components/pages/Home.tsx", PAGE),
        ("apps/web/src/components/pages/index.tsx", PAGE),
        ("libs/ui/pages/Button.tsx", PAGE),
        // No page of a router stands beside it.
        ("tools/mail/pages/Welcome.tsx", PAGE),
    ]);
    assert_eq!(
        named(&map, PartKind::Screen),
        [
            "/ @ apps/admin/src/app/page.tsx:1",
            "/ @ apps/shop/pages/index.tsx:1",
            "/about @ apps/web/app/about/page.mdx:1",
            "/orders @ apps/shop/pages/orders.tsx:1",
            "/orders @ apps/web/app/orders/page.tsx:1",
        ]
    );
    assert_eq!(said(&map, "screen"), [""; 0]);
}

#[test]
fn next_in_the_package_file_above_counts_for_the_app_below() {
    let web = r#"{ "name": "web", "dependencies": { "react": "19" } }"#;
    let vite = r#"{ "name": "admin", "devDependencies": { "vite": "6" } }"#;
    let files: &[(&str, &str)] = &[
        ("package.json", &package("next")),
        ("apps/web/package.json", web),
        ("apps/web/app/page.tsx", PAGE),
        ("apps/admin/package.json", vite),
        ("apps/admin/src/pages/index.tsx", PAGE),
    ];
    let map = map_of(files);
    assert_eq!(
        named(&map, PartKind::Screen),
        ["/ @ apps/web/app/page.tsx:1"]
    );
    // One file more, and the id stays.
    let without: Vec<_> = files
        .iter()
        .filter(|(p, _)| *p != "apps/web/package.json")
        .copied()
        .collect();
    assert_eq!(
        ids_of(&without, &PartKind::Screen),
        ids_of(files, &PartKind::Screen)
    );
}

#[test]
fn an_app_of_next_with_no_screen_that_is_read_is_said() {
    let map = map_of(&[("package.json", &package("next")), ("a.ts", "export {};")]);
    assert_eq!(
        said(&map, "screen"),
        ["framework_not_read screen Next.js @ package.json:3 x1"]
    );
    // The names of its pages are settings.
    let map = map_of(&[
        ("package.json", &package("next")),
        (
            "next.config.js",
            "module.exports = {\n  pageExtensions: ['page.tsx'],\n};",
        ),
        ("pages/index.page.tsx", PAGE),
    ]);
    assert_eq!(
        said(&map, "screen"),
        ["framework_not_read screen Next.js @ next.config.js:2 x1"]
    );
}

// ─── Settings and imports ───────────────────────────────────────────────────────────────

#[test]
fn the_schedules_of_each_environment_of_a_worker_are_jobs() {
    let toml = "[triggers]\ncrons = [\"0 1 * * *\"]\n[env.production.triggers]\ncrons = [\"0 2 * * *\"]\n[env.staging]\nname = \"s\"\n";
    let map = map_of(&[("wrangler.toml", toml)]);
    assert_eq!(
        named(&map, PartKind::Job),
        ["0 1 * * * @ wrangler.toml:2", "0 2 * * * @ wrangler.toml:4"]
    );
}

#[test]
fn a_python_import_is_joined_with_the_name_it_takes() {
    let map = map_of(&[(
        "a.py",
        "from google import genai\nfrom google import auth\nfrom google.cloud import storage\n",
    )]);
    assert_eq!(
        named(&map, PartKind::OutsideService),
        ["Google AI @ a.py:1"]
    );
    assert_eq!(
        said(&map, "bucket"),
        ["framework_not_read bucket Google Cloud Storage @ a.py:3 x1"]
    );
}

#[test]
fn a_module_of_the_repository_is_no_company() {
    let square = "def area(a):\n    return a * a\n";
    let own = map_of(&[
        ("square.py", square),
        ("segment/__init__.py", ""),
        ("main.py", "import square\nfrom segment import cut\n"),
        ("src/github.ts", "export const a = 1;"),
        ("src/b.ts", "import { a } from 'loops';"),
        ("src/loops.ts", "export const a = 1;"),
    ]);
    assert_eq!(named(&own, PartKind::OutsideService), [""; 0]);
    assert_eq!(gaps(&own), ["language_not_read - Python @ main.py:1 x3"]);
    // The package file names the library, and the file of that name is what uses it.
    let theirs = map_of(&[
        ("requirements.txt", "stripe\nsquareup\n"),
        ("app/services/stripe.py", "import stripe\n"),
        ("app/services/square.py", "import square\n"),
    ]);
    assert_eq!(
        named(&theirs, PartKind::OutsideService),
        [
            "Square @ app/services/square.py:1",
            "Stripe @ app/services/stripe.py:1"
        ]
    );
    // No package file says which one it is.
    let either = map_of(&[
        ("app/shapes/square.py", square),
        ("app/shapes/draw.py", "import square\n"),
    ]);
    assert_eq!(named(&either, PartKind::OutsideService), [""; 0]);
    assert_eq!(
        gaps(&either),
        [
            "more_than_one_fits outside_service Square @ app/shapes/draw.py:1 x1",
            "language_not_read - Python @ app/shapes/draw.py:1 x2",
        ]
    );
}

#[test]
fn an_app_beside_one_with_a_similar_name_is_still_said_to_have_no_screen() {
    let next = package("next");
    let map = map_of(&[
        ("apps/web/package.json", &next),
        ("apps/web-shop/package.json", &next),
        ("apps/web-shop/app/page.tsx", PAGE),
    ]);
    assert_eq!(
        said(&map, "screen"),
        ["framework_not_read screen Next.js @ apps/web/package.json:3 x1"]
    );
}

#[test]
fn a_library_that_only_another_service_declares_is_said_for_both() {
    let start = r#""scripts": { "start": "node a.js" }"#;
    let api = format!("{{ {start}, \n\"dependencies\": {{ \"mongoose\": \"8\" }} }}");
    let web = format!("{{ {start} }}");
    let map = map_of(&[
        ("api/package.json", &api),
        ("api/a.ts", "import mongoose from 'mongoose';"),
        ("web/package.json", &web),
        ("web/a.ts", "import mongoose from 'mongoose';"),
    ]);
    assert_eq!(
        said(&map, "store"),
        [
            "framework_not_read store Mongoose @ api/package.json:2 x1",
            "framework_not_read store Mongoose @ web/a.ts:1 x1",
        ]
    );
}

#[test]
fn open_quotes_and_brackets_end_and_cost_no_more_than_their_length() {
    let steps = |n: usize| {
        let sql = format!(
            "create table {} (id int);\n{}",
            "[a, ".repeat(n),
            "`".repeat(n + 1)
        );
        let js = format!("{}{}", "fetch(".repeat(n), "`${".repeat(n));
        let py = format!("{}\n{}'''", "requests.get(f\"".repeat(n), "x(".repeat(n));
        let (map, work) = counted(&[
            ("db/migrations/1.sql".to_string(), sql),
            ("a.ts".to_string(), js),
            ("b.ts".to_string(), "axios.create({".repeat(n)),
            ("c.ts".to_string(), format!("fetch{}(", ">".repeat(n))),
            ("d.py".to_string(), py),
            ("e.prisma".to_string(), "/*\"".repeat(n)),
        ]);
        assert_eq!(map.parts.len(), 0);
        work.0
    };
    let (few, many) = (steps(300), steps(3_000));
    assert!(many <= few * 10, "{few} {many}");
}
