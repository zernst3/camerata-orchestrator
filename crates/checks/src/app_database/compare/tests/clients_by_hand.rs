//! Clients whose type or options the app writes itself.

use super::*;

const SHOP: &str = "create table orders (id int);";

fn asked(client: &str, more: &[(&str, &str)]) -> (Comparison, usize) {
    let mut files = vec![
        (
            "supabase/migrations/0001_a.sql".to_string(),
            SHOP.to_string(),
        ),
        ("src/a.ts".to_string(), client.to_string()),
        (
            "package.json".to_string(),
            "{\"dependencies\": {\"@supabase/supabase-js\": \"2\"}}".to_string(),
        ),
    ];
    files.extend(more.iter().map(|(p, t)| (p.to_string(), t.to_string())));
    let repo = read(&files, &readers());
    let not_read = repo.queries_not_read.len();
    (
        compare(&BTreeMap::from([("shop".to_string(), repo)])),
        not_read,
    )
}

#[test]
fn a_type_with_the_tables_of_the_platform_is_a_client() {
    let code = |tables: &str| {
        format!(
            "type Db = {{ from: <T extends keyof {tables}>(table: T) => any; auth: any }};
export const a = (db: Db) => db.from('orders').select('colour');"
        )
    };
    let (found, not_read) = asked(&code("Database['public']['Tables']"), &[]);
    assert_eq!(differences(&found), ["column orders.colour (never made)"]);
    assert_eq!(not_read, 0);
    // Any other type with such a method may be a store of its own.
    let (found, not_read) = asked(&code("Shelves"), &[]);
    assert!(differences(&found).is_empty());
    assert_eq!(not_read, 1);
}

#[test]
fn options_that_are_handed_on_name_no_schema_when_no_options_do() {
    let code = "import { createClient } from '@supabase/supabase-js';
const make = ({ admin, ...rest }) => createClient(url, key, { ...rest, auth });
export const a = () => make({ admin: true }).from('orders').select('colour');";
    let (found, _) = asked(code, &[]);
    assert_eq!(differences(&found), ["column orders.colour (never made)"]);
    let shop = "import { make } from './a';
export const b = make({ db: { schema: 'shop' } });";
    let (found, _) = asked(code, &[("src/b.ts", shop)]);
    assert!(differences(&found).is_empty());
    assert_eq!(found.not_compared.len(), 1);
}
