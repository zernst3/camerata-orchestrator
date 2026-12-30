//! What the address of a client says: a host that is no other project, a path of the own one, and
//! one point for all queries of an unclear one.

use super::*;

const TABLES: &str = "create table orders (id int); create table shops (id int);";
const OWN: &str = "createClient(process.env.SUPABASE_URL!, k).from('orders').select('id');";

fn asked(code: &str) -> Comparison {
    let code = format!(
        "import {{ createClient }} from '@supabase/supabase-js';
         import {{ PostgrestClient }} from '@supabase/postgrest-js';\n{OWN}\n{code}"
    );
    compared_by_file(&[
        ("supabase/migrations/0001_a.sql", TABLES),
        ("src/a.ts", &code),
    ])
}

fn compared_by_file(files: &[(&str, &str)]) -> Comparison {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(path, text)| (path.to_string(), text.to_string()))
        .collect();
    compare(&BTreeMap::from([(
        "shop".to_string(),
        read(&files, &readers()),
    )]))
}

#[test]
fn a_reserved_host_or_a_path_is_no_other_project() {
    for made in [
        "createClient('http://shop.local', 'k')",
        "createClient('http://db.shop.test:8000', 'k')",
        "createClient('https://shop.invalid', 'k')",
        "new PostgrestClient(`${process.env.SUPABASE_URL}/rest/v1`)",
    ] {
        let found = asked(&format!(
            "const db = {made}; db.from('orders').select('zz');"
        ));
        assert_eq!(
            differences(&found),
            ["column orders.zz (never made)"],
            "{made}"
        );
        assert_eq!(found.not_compared, [], "{made}");
    }
}

#[test]
fn another_host_and_another_setting_stay_open() {
    for made in [
        "createClient('https://shop.example.com', 'k')",
        "createClient('http://db.shop.svc.cluster.local', 'k')",
        "createClient('https://mylocal', 'k')",
        "new PostgrestClient(`${process.env.PARTNER_SUPABASE_URL}/rest/v1`)",
        "new PostgrestClient(`${process.env.SUPABASE_URL}.partner.com/rest/v1`)",
    ] {
        let found = asked(&format!(
            "const db = {made}; db.from('orders').select('zz');"
        ));
        assert_eq!(found.differences, [], "{made}");
        let open: Vec<_> = found
            .not_compared
            .iter()
            .map(|n| n.name.as_deref())
            .collect();
        assert_eq!(open, [Some("orders")], "{made}");
    }
}

#[test]
fn an_address_that_is_not_known_is_one_point_with_all_its_tables() {
    let found = asked(
        "export const list = (target: any) => {
           const db = createClient(target.url, target.key);
           return Promise.all([
             db.from('orders').select('id'),
             db.from('orders').select('zz'),
             db.from('partners').select('id'),
             db.rpc('count_all'),
           ]);
         };
         createClient(process.env.PARTNER_SUPABASE_URL!, k).from('deals').select('id');",
    );
    assert_eq!(found.differences, []);
    let open: Vec<_> = found
        .not_compared
        .iter()
        .map(|n| (n.name.as_deref().unwrap_or_default(), n.more))
        .collect();
    assert_eq!(open, [("count_all, orders, partners", 3), ("deals", 0)]);
}

/// `typeof db.from === "function"` asks for nothing, and a method that goes on as a value does.
#[test]
fn a_look_whether_the_method_is_there_is_no_query() {
    let not_read = |code: &str| {
        let code = format!(
            "import {{ createClient }} from '@supabase/supabase-js';
             const db = createClient(process.env.SUPABASE_URL!, k);
             export async function f() {{ {code} }}"
        );
        let file = ("src/a.ts".to_string(), code);
        read(&[file], &readers()).queries_not_read.len()
    };
    for look in [
        "if (!db || typeof db.from !== 'function') return null;",
        "if (!db.rpc) return null;",
    ] {
        assert_eq!(not_read(look), 0, "{look}");
    }
    for taken in [
        "const ask = db.from;",
        "run(db.rpc);",
        "const ask = typeof x && db.from;",
    ] {
        assert_eq!(not_read(taken), 1, "{taken}");
    }
}
