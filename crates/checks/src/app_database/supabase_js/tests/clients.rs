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
    let other = "import { knex } from 'knex'; import { from } from 'rxjs';
        knex.from('orders').select('id'); from('orders').subscribe(f);
        const db = knex(url); db.from('orders').select('id');
        Array.from('abc'); Buffer.from('abc');";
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

/// The tables that are asked, a `?` for each query that goes to another database or may.
fn tables(code: &str) -> Vec<String> {
    let found = read(&[("src/a.ts", &format!("{MAKE}{code}"))]);
    found.queries.iter().map(said).collect()
}

const ASK: &str = "a.from('orders').select('id'); b.from('orders').select('id');";

#[test]
fn a_client_of_another_project_is_not_compared() {
    let (own, open) = ("orders reads[id]", "?");
    for (a, b, expected) in [
        // One project under the names of two frameworks, or in one constant.
        (
            "process.env.NEXT_PUBLIC_SUPABASE_URL!",
            "Deno.env.get('SUPABASE_URL') ?? ''",
            [own, own],
        ),
        (
            "import.meta.env.VITE_SHOP_URL",
            "process.env.SHOP_URL",
            [own, own],
        ),
        ("env.SUPABASE_URL", "process.env.SUPABASE_URL", [own, own]),
        // The command line tool names the project of the files.
        (
            "process.env.SUPABASE_URL",
            "process.env.LEGACY_URL",
            [own, open],
        ),
        (
            "process.env.SUPABASE_URL",
            "'https://abc.supabase.co'",
            [own, open],
        ),
        (
            "process.env.SUPABASE_URL",
            "old ? process.env.LEGACY_URL : process.env.SUPABASE_URL",
            [own, open],
        ),
        // Nothing points to a second project.
        ("process.env.SUPABASE_URL", "load().url", [own, own]),
        ("process.env.SUPABASE_URL", "load().legacyUrl", [own, open]),
        (
            "'http://127.0.0.1:54321'",
            "process.env.SHOP_URL",
            [own, own],
        ),
        // Nothing shows which one is the project of the files.
        (
            "process.env.SHOP_URL",
            "process.env.LEGACY_URL",
            [open, open],
        ),
        ("load().url", "load().other", [open, open]),
    ] {
        let code = format!("const a = make({a}, key); const b = make({b}, key);\n{ASK}");
        assert_eq!(tables(&code), expected, "{a} and {b}");
    }
}

#[test]
fn one_client_with_an_address_that_is_not_shown_is_the_own_one() {
    assert_eq!(
        tables("const a = make(load().url, key); a.from('orders').select('id');"),
        ["orders reads[id]"]
    );
}

#[test]
fn a_function_that_makes_clients_of_two_projects() {
    let of = |second: &str| {
        tables(&format!(
            "const open = (url, key) => make(url, key);
             const a = open(process.env.SUPABASE_URL, k); const b = open({second}, k);\n{ASK}"
        ))
    };
    assert_eq!(of("process.env.SUPABASE_URL"), ["orders reads[id]"; 2]);
    assert_eq!(of("process.env.LEGACY_URL"), ["?"; 2]);
}

#[test]
fn a_client_that_is_one_of_two() {
    let code =
        "const a = make(process.env.SUPABASE_URL, k); const o = make(process.env.OLD_URL, k);
        const b = old ? o : a;\n";
    assert_eq!(tables(&format!("{code}{ASK}")), ["orders reads[id]", "?"]);
}

/// `line 3: reason` for every place that is not read.
fn not_read(files: &[(&str, &str)]) -> Vec<(usize, String)> {
    let found = read(files).queries_not_read.into_iter();
    found.map(|n| (n.place.line, n.reason)).collect()
}

#[test]
fn every_way_around_the_client_is_said_with_its_line() {
    for (code, line, why) in [
        (
            "const T = 'a';\nexport const f = (db) => db.from(T).select('b');",
            3,
            reasons::CLIENT,
        ),
        (
            "import { db } from '@acme/db';\ndb.from('a').select('b');",
            3,
            reasons::CLIENT,
        ),
        (
            "const db = make(url, key);\nconst { from } = db; from('a').select('b');",
            3,
            reasons::TAKEN_OUT,
        ),
        (
            "const db = make(url, key);\nconst ask = db.from;",
            3,
            reasons::TAKEN_OUT,
        ),
        (
            "c.on('postgres_changes', { table: 'a' }, f);",
            2,
            reasons::CLIENT,
        ),
    ] {
        let text = format!("{MAKE}{code}");
        let found = not_read(&[("src/a.ts", &text)]);
        assert_eq!(found, [(line, why.to_string())], "{code}");
    }
    let quiet = format!("{MAKE}// '/rest/v1/a'\nconst db = make(url, key);\ndb.auth.signOut();");
    assert_eq!(not_read(&[("src/a.ts", &quiet)]), []);
}

#[test]
fn every_query_in_another_language_is_said_with_its_line() {
    let python = "from supabase import create_client\ndb = create_client(url, key)\n
db.table('a').select('b').execute()\n# db.table('c')\nitems = Set.from(x)\ndb.rpc('f', {})\n";
    let own = "def load(db):\n    return (db.table('a')\n        .select('b'))\nTABLE = meta.table('x')\n";
    let found = not_read(&[("api/db.py", python), ("api/load.py", own)]);
    let lines: Vec<usize> = found.iter().map(|(line, _)| *line).collect();
    assert_eq!(lines, [4, 7, 2]);
    let dart = "import 'package:supabase_flutter/supabase_flutter.dart';\nfinal a = db.from('a').select();\nfinal b = List.from(a);";
    assert_eq!(not_read(&[("lib/a.dart", dart)]).len(), 1);
}

#[test]
fn a_client_from_a_script_of_the_page_is_read() {
    let page = "const c = window.supabase.createClient(url, key);\nc.from('orders').select('id');";
    let found = read(&[("public/a.js", page)]);
    assert_eq!(
        found.queries.iter().map(said).collect::<Vec<_>>(),
        ["orders reads[id]"]
    );
}

/// One function gives every client its address, and checks the shape of what it gives.
const KEYS: &str = "import { z } from 'zod';
export function keys() {
  return z.object({ url: z.string(), key: z.string() }).parse({
    url: process.env.NEXT_PUBLIC_SUPABASE_URL, key: process.env.KEY });
}";

#[test]
fn clients_whose_address_goes_through_a_check_are_the_own_ones() {
    let browser = "import { createBrowserClient } from '@supabase/ssr';
import { keys } from './keys';
export function browser() { const all = keys(); return createBrowserClient(all.url, all.key); }";
    let admin = "import { createClient } from '@supabase/supabase-js';
import { keys } from './keys';
export function admin() { const url = keys().url; return createClient(url, 'x'); }";
    let code = "import { browser } from './browser';\nimport { admin } from './admin';
browser().from('a').select('id');\nadmin().from('b').select('id');
export class Api { constructor(private readonly client: SupabaseClient) {}
  all() { return this.client.from('c').select('id'); } }
import { SupabaseClient } from '@supabase/supabase-js';";
    let found = read(&[
        ("src/keys.ts", KEYS),
        ("src/browser.ts", browser),
        ("src/admin.ts", admin),
        ("src/a.ts", code),
    ]);
    assert_eq!(found.queries.len(), 3);
    assert!(!format!("{found:?}").contains("address"), "{found:?}");
    assert!(
        found.queries.iter().all(|q| q.open.is_empty()),
        "{:?}",
        found.queries
    );
}

#[test]
fn a_client_that_is_built_on_first_use_is_followed() {
    let browser = "import { createBrowserClient } from '@supabase/ssr';
export function browser<Schema = Database>() { return createBrowserClient<Schema>(url, key); }";
    let hook = "import { useMemo } from 'react';\nimport { browser } from './browser';
function lazy<Db>() {
  return new Proxy({} as ReturnType<typeof browser<Db>>, { get(_t, key) { return browser()[key]; } });
}
export function useSupabase<Db = Database>() { return useMemo(() => lazy<Db>(), []); }";
    let code = "import { useSupabase } from './hook';
export function usePage() { const client = useSupabase(); return client.from('orders').select('id'); }";
    assert_eq!(
        found(&[
            ("src/browser.ts", browser),
            ("src/hook.ts", hook),
            ("src/a.ts", code)
        ]),
        1
    );
}

#[test]
fn a_class_with_an_rpc_of_its_own_is_no_client() {
    let class = "import { supabase } from './db';
        class Tunnel {
            rpc(method, params) { return this.socket.ask(method, params); }
            async open(method, params) { return this.rpc(method, params); }
        }";
    let found = read(&[("src/a.ts", class)]);
    assert_eq!((found.queries.len(), found.queries_not_read.len()), (0, 0));
    // A class that takes what it has from another one may be a client.
    let more = "import { SupabaseClient } from '@supabase/supabase-js';
        class Own extends SupabaseClient { all() { return this.rpc('all_orders'); } }";
    let found = read(&[("src/a.ts", more)]);
    assert_eq!(found.queries.len() + found.queries_not_read.len(), 1);
}
