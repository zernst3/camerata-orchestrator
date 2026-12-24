//! From where a client may come, and what is no client.

use super::*;

const MAKE: &str = "import { createClient as make } from \"@supabase/supabase-js\";\n";

/// How many queries on `orders` the last file has, all others being there to be imported.
fn found(files: &[(&str, &str)]) -> usize {
    let found = read(files);
    let is_it = |q: &&Query| said(q).starts_with("orders reads[id]");
    found.queries.iter().filter(is_it).count()
}

#[test]
fn a_client_of_another_file() {
    let lib = format!("{MAKE}export const db = make(url, key);\nexport default db;");
    for import in [
        "import { db } from './lib';",
        "import db from './lib';",
        "import * as lib from './lib'; const { db } = lib;",
    ] {
        let page = format!("{import}\nawait db.from('orders').select('id');");
        assert_eq!(
            found(&[("src/lib.ts", &lib), ("src/page.ts", &page)]),
            1,
            "{import}"
        );
    }
}

#[test]
fn a_client_that_a_function_gives_back() {
    let lib = "import { createServerClient } from '@supabase/ssr';
        export async function createClient() {
          const store = await cookies();
          return createServerClient(url, key, { cookies: store });
        }";
    let page = "import { createClient } from '@/lib';
        export default async function Page() {
          const supabase = await createClient();
          await supabase.from('orders').select('id');
          await (await createClient()).from('orders').select('id');
        }";
    let paths = r#"{ "compilerOptions": { "paths": { "@/*": ["./src/*"] } } }"#;
    let files = [
        ("tsconfig.json", paths),
        ("src/lib.ts", lib),
        ("src/page.tsx", page),
    ];
    assert_eq!(found(&files), 2);
}

#[test]
fn a_client_that_is_made_once_and_kept() {
    let lib = format!(
        "{MAKE}let client;
         export function getClient() {{ if (!client) {{ client = make(url, key); }} return client; }}"
    );
    let page = "import { getClient } from './lib';\ngetClient().from('orders').select('id');";
    assert_eq!(found(&[("src/lib.ts", &lib), ("src/page.ts", page)]), 1);
}

#[test]
fn a_client_in_a_component() {
    for make_it in [
        "const supabase = useMemo(() => make(url, key), []);",
        "const [supabase] = useState(() => make(url, key));",
    ] {
        let page = format!(
            "{MAKE}import {{ useMemo, useState }} from 'react';
             export function Orders() {{ {make_it} supabase.from('orders').select('id'); }}"
        );
        assert_eq!(found(&[("src/a.tsx", &page)]), 1, "{make_it}");
    }
}

#[test]
fn a_client_that_is_handed_over() {
    let types = "import type { SupabaseClient } from '@supabase/supabase-js';
        import type { Database } from './types';\n";
    for code in [
        "export async function a(db: SupabaseClient<Database>) { db.from('orders').select('id'); }",
        "export async function a({ db }: { db: SupabaseClient }) { db.from('orders').select('id'); }",
        "type Db = SupabaseClient<Database>; const a = (db: Db) => db.from('orders').select('id');",
        "class Orders { constructor(private db: SupabaseClient) {} a() { this.db.from('orders').select('id'); } }",
        "class Orders { private db: SupabaseClient; a() { this.db.from('orders').select('id'); } }",
    ] {
        assert_eq!(found(&[("src/a.ts", &format!("{types}{code}"))]), 1, "{code}");
    }
}

#[test]
fn a_client_with_a_schema_of_its_own() {
    let of = |options: &str| {
        let text =
            format!("{MAKE}const db = make(url, key, {options});\ndb.from('orders').select('id');");
        let found = read(&[("src/a.ts", &text)]);
        found.queries.iter().map(said).collect::<Vec<_>>()
    };
    assert_eq!(
        of("{ db: { schema: 'billing' } }"),
        ["billing.orders reads[id]"]
    );
    assert_eq!(
        of("{ auth: { persistSession: false } }"),
        ["orders reads[id]"]
    );
    assert_eq!(of("{ db: { schema: name } }"), ["? reads[id]"]);
}

#[test]
fn what_only_looks_like_a_client_is_said_and_not_read() {
    let found = read(&[(
        "src/a.ts",
        &format!("{MAKE}export function a(db) {{ return db.from('orders').select('id'); }}"),
    )]);
    assert!(found.queries.is_empty());
    assert_eq!(found.queries_not_read.len(), 1);
    assert_eq!(found.queries_not_read[0].reason, reasons::CLIENT);
}

#[test]
fn calls_of_the_language_and_of_other_packages_are_no_queries() {
    let other = "import { createClient } from '@acme/db'; import { knex } from 'knex';
        const db = createClient(); db.from('orders').select('id');
        knex.from('orders').select('id'); Array.from('abc'); Buffer.from('abc');";
    let found = read(&[("src/a.ts", other)]);
    assert_eq!(
        found,
        RepoDatabase::default(),
        "the app has no package of Supabase"
    );
    let found = read(&[(
        "src/a.ts",
        &format!("{MAKE}Array.from('abc').map(f); Buffer.from('abc');"),
    )]);
    assert_eq!(found, RepoDatabase::default());
}

#[test]
fn a_file_type_that_is_not_read_is_said() {
    let page = "<script>supabase.from('orders').select('id')</script>";
    let found = read(&[("src/a.ts", MAKE), ("src/b.svelte", page)]);
    assert_eq!(found.queries_not_read.len(), 1);
    assert_eq!(found.queries_not_read[0].place.path, "src/b.svelte");
}
