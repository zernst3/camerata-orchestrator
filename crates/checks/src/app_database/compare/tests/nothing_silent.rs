//! What the comparison does not compare is said: no query and no name goes without a word.

use super::correct_apps::SHOP;
use super::*;

fn read_with(code: &str, more: &[(&str, &str)]) -> (RepoDatabase, Comparison) {
    let mut files = vec![
        (
            "supabase/migrations/0001_a.sql".to_string(),
            SHOP.to_string(),
        ),
        ("src/a.ts".to_string(), format!("{CLIENT}{code}")),
    ];
    files.extend(more.iter().map(|(p, t)| (p.to_string(), t.to_string())));
    let repo = read(&files, &readers());
    let done = compare(&BTreeMap::from([("shop".to_string(), repo.clone())]));
    (repo, done)
}

#[test]
fn every_query_is_compared_or_said() {
    let mut silent = Vec::new();
    let mut say = |name: &str, code: &str, more: &[(&str, &str)], asked: usize| {
        let (repo, done) = read_with(code, more);
        let covered: usize = repo.not_covered.iter().map(|n| n.places).sum();
        let said = repo.queries.len() + repo.queries_not_read.len() + covered;
        let whole =
            done.queries > 0 && done.compared == done.queries && done.not_compared.is_empty();
        let line = format!(
            "{name}: {asked} in the code, {} read, {} said as not read, compared {}/{}, differences {:?}",
            repo.queries.len(), repo.queries_not_read.len(), done.compared, done.queries, differences(&done)
        );
        if said < asked || (whole && done.differences.is_empty()) {
            silent.push(line);
        }
    };
    say(
        "a client that is not traced, the table in a constant",
        "const T = 'orders'; export function a(db) { return db.from(T).select('colour'); }",
        &[],
        1,
    );
    say("a client that is not traced, the table in an object",
        "const TABLES = { orders: 'orders' }; export function a(db) { return db.from(TABLES.orders).select('colour'); }", &[], 1);
    say(
        "a client that is not traced, the function in a constant",
        "const F = 'close'; export function a(db) { return db.rpc(F, { a: 1 }); }",
        &[],
        1,
    );
    say(
        "the query goes into a helper that orders it",
        "const paged = (q) => q.order('colour'); paged(supabase.from('orders').select('id'));",
        &[],
        1,
    );
    say("the query is given to its name twice",
        "let q = supabase.from('orders').select('id'); if (a) { q = supabase.from('orders').select('note'); } q.order('colour');", &[], 2);
    say("a listener on the changes of a table",
        "supabase.channel('a').on('postgres_changes', { event: '*', schema: 'public', table: 'nowhere', filter: 'colour=eq.1' }, f).subscribe();", &[], 1);
    say(
        "the address of the database's API",
        "fetch(`${url}/rest/v1/nowhere?select=colour`, { headers });",
        &[],
        1,
    );
    say(
        "the address without a slash before it",
        "fetch(new URL('rest/v1/nowhere', base));",
        &[],
        1,
    );
    say(
        "GraphQL over the same database",
        "fetch(`${base}/graphql/v1`, { body: '{ nowhereCollection { edges } }' });",
        &[],
        1,
    );
    say(
        "a client that goes into a package",
        "import { dataProvider } from '@refinedev/supabase'; export const p = dataProvider(supabase);",
        &[],
        1,
    );
    say(
        "a client in the options of a package",
        "import { Store } from '@langchain/community/stores'; new Store(model, { client: supabase, tableName: 'nowhere' });",
        &[],
        1,
    );
    say(
        "a client that a part of a package gets",
        "",
        &[(
            "src/grid.tsx",
            "import { createClient } from '@supabase/supabase-js';\nimport { Grid } from '@acme/grid';\nconst db = createClient(url, key);\nexport const Page = () => <div><Grid client={db} table=\"nowhere\" /></div>;",
        )],
        1,
    );
    say(
        "SQL through another package",
        "import postgres from 'postgres'; const sql = postgres(url); await sql`select colour from orders`;",
        &[],
        1,
    );
    say(
        "SQL in an edge function",
        "",
        &[(
            "supabase/functions/a/index.ts",
            "import { Pool } from 'https://deno.land/x/postgres@v0.17.0/mod.ts';\nconst pool = new Pool(url, 1);\nawait pool.queryObject(`select colour from nowhere`);",
        )],
        1,
    );
    say("a Python file with the client of Supabase", "",
        &[("api/main.py", "from supabase import create_client\nsupabase = create_client(url, key)\nsupabase.table('nowhere').select('colour').execute()\n")], 1);
    say("a client from a script of the page", "",
        &[("public/a.js", "const c = window.supabase.createClient(url, key);\nc.from('nowhere').select('colour');\n")], 1);
    say(
        "a call in brackets",
        "supabase['from']('nowhere').select('colour');",
        &[],
        1,
    );
    say(
        "a function that is taken out",
        "const { from } = supabase; from('nowhere').select('colour');",
        &[],
        1,
    );
    say("columns of what a function gives back", "supabase.rpc('search').select('colour').order('nowhere');",
        &[("supabase/migrations/0002_f.sql", "create function search() returns setof orders language sql as $$ select * from orders $$;")], 1);
    say(
        "a drop in a folder whose order is not clear",
        "supabase.from('t').select('gone');",
        &[
            (
                "db/migrations/1_a.sql",
                "create table t (id int, gone int);",
            ),
            ("db/migrations/2_b.sql", "alter table t drop column gone;"),
            ("db/migrations/10_c.sql", "create table u (id int);"),
        ],
        1,
    );
    assert!(
        silent.is_empty(),
        "SILENT {}:\n{}",
        silent.len(),
        silent.join("\n")
    );
}

#[test]
fn a_client_from_a_package_of_the_company_is_said() {
    let page = "import { db } from '@acme/db'; db.from('nowhere').select('colour');".to_string();
    let files = vec![
        ("src/a.ts".to_string(), page),
        ("supabase/migrations/1_a.sql".to_string(), SHOP.to_string()),
    ];
    let repo = read(&files, &readers());
    assert!(
        !repo.queries.is_empty() || !repo.queries_not_read.is_empty(),
        "SILENT: the client comes from a package of the company"
    );
}

#[test]
fn two_wrong_tables_do_not_hide_what_the_files_prove() {
    let code = "supabase.from('order').select('id'); supabase.from('customer').select('id');
        supabase.from('orders').select('colour'); supabase.from('profiles').select('nick');";
    let sql = format!("{SHOP} alter table profiles add column nick text; alter table profiles rename column nick to handle;");
    let found = compared(&[&sql], code);
    assert_eq!(
        differences(&found),
        [
            "column orders.colour (never made)",
            "column profiles.nick (renamed to handle)"
        ]
    );
    for held_back in ["order", "customer"] {
        assert_eq!(reason(&found, held_back), reasons::NOT_DESCRIBED);
    }
}

#[test]
fn odd_input_never_crashes() {
    let sql = "create table \"a\"\"b\" (id int default E'x\\'', \"c d\" text[] default array['a','b'], constraint x check (id > 0));\nalter table a add column b int, drop column c, rename d to e;\ndo $q$ begin execute format('alter table %I add column x int', t); end $q$;\ncreate function f(a int default 1, out b text) returns void language sql as $$ select ')' $$;\nselect set_config('search_path', '', false); -- é ü 漢字\n/* a /* b */ c */ drop table if exists a, b cascade;";
    let ts = "import { createClient } from '@supabase/supabase-js';\nconst s = createClient(u, k, { db: { schema: 'x' } });\nconst q = s.from(`a${b}`).select('id, c:d!e(f, ...g(h)), \"i j\"->>k::text').eq('a->b', 1);\nq.order('é', { referencedTable: 'c' }); s.rpc('f', { a, ...b, ['c']: 1 }); s.schema('x').from('y').insert([{ a: 1 }, ...z]);";
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n.max(1) as u64) as usize
    };
    let odd = [
        '(', ')', '"', '\'', '$', ';', ',', '.', '`', '{', '}', '\\', '\n', '漢', '\0', '%', '-',
        '/',
    ];
    let mut bend = |text: &str, times: usize| {
        let mut all: Vec<char> = text.chars().collect();
        for _ in 0..times {
            if all.is_empty() {
                break;
            }
            let at = next(all.len());
            match next(4) {
                0 => {
                    all.remove(at);
                }
                1 => all.insert(at, odd[next(odd.len())]),
                2 => all.truncate(at.max(1)),
                _ => all[at] = odd[next(odd.len())],
            }
        }
        all.into_iter().collect::<String>()
    };
    for i in 0..1500 {
        let files = vec![
            (
                "supabase/migrations/1_a.sql".to_string(),
                bend(sql, 1 + i % 9),
            ),
            (
                "src/a.ts".to_string(),
                if i % 6 == 0 {
                    bend(ts, 1 + i % 7)
                } else {
                    ts.to_string()
                },
            ),
        ];
        let repo = read(&files, &readers());
        let _ = compare(&BTreeMap::from([("a".to_string(), repo)]));
    }
    // Deep nesting.
    let deep = |open: &str, close: &str| format!("{}{}", open.repeat(3000), close.repeat(3000));
    let asks = |code: String| ("src/a.ts", format!("{CLIENT}supabase.from('a').{code};"));
    let makes = |code: String| {
        let path = "supabase/migrations/1_a.sql";
        (path, format!("create table a (id int check {code}"))
    };
    for (path, text) in [
        makes(format!("{});", deep("(", ")"))),
        makes("(".repeat(20_000)),
        asks(format!("insert({})", deep("[", "]"))),
        asks(format!("select('{}')", deep("a(", ")"))),
        asks(format!(
            "insert({}1{})",
            "a ? {b:1} : (".repeat(1500),
            ")".repeat(1500)
        )),
    ] {
        let _ = read(&[(path.to_string(), text)], &readers());
    }
}

#[test]
fn a_package_that_only_keeps_the_client_is_not_said() {
    let code = "import { createContext, useState } from 'react';
        export const Context = createContext(supabase); useState({ supabase });
        supabase.from('orders').select('id');";
    let (repo, done) = read_with(code, &[]);
    assert!(repo.queries_not_read.is_empty(), "{repo:?}");
    assert_eq!((done.queries, done.compared), (1, 1));
}
