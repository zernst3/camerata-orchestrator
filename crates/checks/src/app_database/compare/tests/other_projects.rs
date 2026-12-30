//! Clients that may ask another project than the one of the files.

use super::*;

const FILES: &str = "create table orders (id int, total int);
create table shops (id int); create table lines (id int); create table bills (id int);";
const PACKAGE: &str = "import { createClient } from '@supabase/supabase-js';\n";

fn asked(files: &[(&str, &str)]) -> Comparison {
    let mut all = vec![(
        "supabase/migrations/0001_a.sql".to_string(),
        FILES.to_string(),
    )];
    let of_code = files.iter().map(|(path, code)| {
        let package = if path.ends_with(".ts") { PACKAGE } else { "" };
        (path.to_string(), format!("{package}{code}"))
    });
    all.extend(of_code);
    let repo = read(&all, &readers());
    compare(&BTreeMap::from([("shop".to_string(), repo)]))
}

fn is_another(found: &Comparison, address: &str) -> bool {
    let words = format!("the address `{address}`, which may be another project");
    differences(found).is_empty() && found.not_compared.iter().any(|n| n.reason.contains(&words))
}

const WEB: &str = "createClient(process.env.SUPABASE_URL!, k).from('orders').select('id');";

#[test]
fn a_second_app_with_an_address_of_its_own() {
    let apps = |code: &str| {
        asked(&[
            ("package.json", "{\"workspaces\":[\"apps/*\"]}"),
            ("apps/web/package.json", "{\"name\":\"web\"}"),
            ("apps/web/src/a.ts", WEB),
            ("apps/partner/package.json", "{\"name\":\"partner\"}"),
            ("apps/partner/src/a.ts", code),
        ])
    };
    let partner = "createClient(process.env.PARTNER_SUPABASE_URL!, k).from('orders').select('zz');";
    assert!(is_another(&apps(partner), "PARTNER_SUPABASE_URL"));
    // The usual name with the prefix of a framework is the same project.
    let same = partner.replace("PARTNER_", "NEXT_PUBLIC_");
    assert_eq!(differences(&apps(&same)), ["column orders.zz (never made)"]);
}

/// The tables that it asks for say whose client it is.
#[test]
fn an_address_with_the_own_one_in_reserve() {
    let code = |tables: &[&str]| {
        let all = tables
            .iter()
            .map(|t| format!("p.from('{t}').select('id');"));
        let all: String = all.collect();
        format!("const p = createClient(process.env.PARTNER_SUPABASE_URL ?? process.env.SUPABASE_URL!, k); {all}")
    };
    let partner = asked(&[("src/p.ts", &code(&["orders", "partners", "deals"]))]);
    assert!(is_another(&partner, "PARTNER_SUPABASE_URL"));
    let own = code(&["orders"]).replace("select('id')", "select('zz')");
    let own = asked(&[("src/p.ts", &own)]);
    assert_eq!(differences(&own), ["column orders.zz (never made)"]);
    // Most of its tables are there, so only the one that is missing stays open.
    let most = code(&["orders", "shops", "lines", "bills", "deals"]).replacen("'id'", "'zz'", 1);
    let most = asked(&[("src/p.ts", &most)]);
    assert_eq!(differences(&most), ["column orders.zz (never made)"]);
    assert_eq!(most.not_compared.len(), 1);
}

#[test]
fn a_word_that_may_name_a_second_project() {
    let inside =
        "createClient(process.env.INTERNAL_SUPABASE_URL!, k).from('secrets').select('id');";
    let both = asked(&[("src/a.ts", WEB), ("src/i.ts", inside)]);
    assert!(is_another(&both, "INTERNAL_SUPABASE_URL"));
    // Alone it is the only one that the app has.
    let alone = asked(&[("src/i.ts", inside)]);
    assert_eq!(differences(&alone), ["table secrets (never made)"]);
}

/// The package decides what the value is, not the shape that the code writes for it.
#[test]
fn a_shape_by_hand_for_a_value_of_another_package() {
    let shape = "type Box = { from(table: string): any; rpc(name: string): any };";
    let other = format!("import {{ open }} from 'boxes'; {shape} const b: Box = open(); b.from('things').select('id');");
    assert_eq!(
        differences(&asked(&[("src/b.ts", &other)])),
        Vec::<String>::new()
    );
    let own = format!(
        "{shape} export async function f(b: Box) {{ await b.from('things').select('id'); }}
        f(createClient(process.env.SUPABASE_URL!, k));"
    );
    assert_eq!(
        differences(&asked(&[("src/b.ts", &own)])),
        ["table things (never made)"]
    );
}

/// `c.set("db", client)` in a step before.
#[test]
fn a_client_in_what_a_request_carries() {
    let set = "const db = createClient(process.env.SUPABASE_URL!, k);
        app.use(async (c, next) => { c.set('db', db); await next(); });";
    for ask in [
        "await c.var.db.from('orders').select('zz');",
        "const { db } = c.var; await db.from('orders').select('zz');",
    ] {
        let code = format!("{set} app.get('/', async (c) => {{ {ask} }});");
        let found = asked(&[("src/a.ts", &code)]);
        assert_eq!(
            differences(&found),
            ["column orders.zz (never made)"],
            "{ask}"
        );
    }
}

/// `env("SUPABASE_URL")`: the setting is the text that the call gives, and not the parameter.
#[test]
fn a_small_function_that_reads_the_setting() {
    let web = "createClient(import.meta.env.VITE_SUPABASE_URL, k).from('orders').select('id');";
    for helper in [
        "function env(name: string) { const value = process.env[name]; if (!value) throw new Error(name); return value; }",
        "const env = (name: string) => process.env[name]!;",
        "const env = (name: string) => { const v = Deno.env.get(name); if (!v) throw 1; return v; };",
    ] {
        for made in [
            "const db = createClient(env('SUPABASE_URL'), k);",
            "const url = env('SUPABASE_URL'); const db = createClient(url, k);",
            "const db = createClient(env('SUPABASE_URL') || env('VITE_SUPABASE_URL'), k);",
        ] {
            let code = format!("{helper} {made} db.from('orders').select('zz');");
            let found = asked(&[("src/w.ts", web), ("src/a.ts", &code)]);
            assert_eq!(differences(&found), ["column orders.zz (never made)"], "{code}");
        }
        let partner = format!(
            "{helper} createClient(env('SUPABASE_URL'), k).from('orders').select('id');
             createClient(env('PARTNER_SUPABASE_URL'), k).from('orders').select('zz');"
        );
        assert!(is_another(&asked(&[("src/a.ts", &partner)]), "PARTNER_SUPABASE_URL"));
    }
}

/// What a helper does decides whether the text of the call is the setting. Anything but its own
/// parameter, alone and unchanged, as the key of the environment leaves the project open.
#[test]
fn a_function_that_gives_something_else_than_the_setting_it_is_asked_for() {
    let beside = "createClient(process.env.SUPABASE_URL, k).from('orders').select('id');";
    for helper in [
        "const all = { SUPABASE_URL: process.env.PARTNER_SUPABASE_URL }; const env = (name) => all[name];",
        "const env = (name) => process.env.PARTNER_SUPABASE_URL ?? process.env[name];",
        "function env(name) { if (name === 'SUPABASE_URL') return process.env.PARTNER_SUPABASE_URL; return process.env[name]; }",
        "const env = (name) => 'https://abcdefghijklmnopqrst.supabase.co';",
        "const env = (name) => process.env['PARTNER_' + name];",
        "const env = (name) => process.env[tenant + '_' + name];",
        "const env = (name) => process.env[`PARTNER_${name}`];",
        "function env(name) { name = 'PARTNER_' + name; return process.env[name]; }",
        "function env(name) { let v = process.env[name]; v = process.env.OTHER; return v; }",
        "const env = (name) => partner() ?? process.env[name];",
    ] {
        let code = format!(
            "{helper} const db = createClient(env('SUPABASE_URL'), k); db.from('orders').select('zz'); {beside}"
        );
        let found = asked(&[("src/a.ts", &code)]);
        assert_eq!(found.differences, [], "{code}");
        assert!(!found.not_compared.is_empty(), "{code}");
    }
}

/// A line of the app's own `.env` file is the setting of its name, and one of another file is not.
#[test]
fn a_line_of_the_file_of_settings() {
    let with = |file: &str| {
        let code = format!(
            "const env = readFileSync('{file}', 'utf8');
             const get = (k) => env.match(new RegExp(`^${{k}}=(.*)$`, 'm'))?.[1]?.trim();
             createClient(get('SUPABASE_URL'), k).from('orders').select('zz');
             createClient(process.env.SUPABASE_URL, k).from('orders').select('id');"
        );
        asked(&[("src/a.ts", &code)])
    };
    assert_eq!(
        differences(&with(".env.local")),
        ["column orders.zz (never made)"]
    );
    let partner = with(".env.partner");
    assert_eq!(partner.differences, []);
    assert!(!partner.not_compared.is_empty());
}
