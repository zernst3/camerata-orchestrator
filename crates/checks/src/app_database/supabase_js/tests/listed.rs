//! Tables that a type, a list, a map or the callers of a function name.

use super::*;

const LISTS: &str = "const TABLES = ['orders', 'lines'] as const;
const PAIRS = [{ table: 'orders', key: 'id' }, { table: 'lines', key: 'no' }];
const TABLE_OF = { order: 'orders', line: 'lines' };
";

#[test]
fn a_table_from_a_list_or_a_map_is_read() {
    for code in [
        "const all = (table: 'orders' | 'lines') => supabase.from(table).select('id');",
        "const all = (table: (typeof TABLES)[number]) => supabase.from(table).select('id');",
        "const all = (kind: keyof typeof TABLE_OF) => supabase.from(TABLE_OF[kind]).select('id');",
        "for (const table of TABLES) await supabase.from(table).select('id');",
        "for (const { table } of PAIRS) await supabase.from(table).select('id');",
        "for (const pair of PAIRS) await supabase.from(pair.table).select('id');",
        "await Promise.all(TABLES.map((table) => supabase.from(table).select('id')));",
        "PAIRS.forEach(async ({ table: name }) => { await supabase.from(name).select('id'); });",
        "for (const table of Object.values(TABLE_OF)) await supabase.from(table).select('id');",
        "const all = (table: string) => supabase.from(table).select('id'); all('orders'); all('lines');",
    ] {
        let mut found = asked(&format!("{LISTS}{code}"));
        found.sort();
        assert_eq!(found, ["lines reads[id]", "orders reads[id]"], "{code}");
    }
}

#[test]
fn a_list_that_is_not_all_in_the_code_shows_no_table() {
    for code in [
        "for (const table of [...TABLES, other]) await supabase.from(table).select('id');",
        "for (const table of names) await supabase.from(table).select('id');",
        "const all = (table: string) => supabase.from(table).select('id'); all('orders'); all(name);",
        "for (const table in TABLES) await supabase.from(table).select('id');",
        "for (const table of TABLES) { const run = (table) => supabase.from(table).select('id'); }",
    ] {
        let text = format!("{CLIENT}{LISTS}{code}");
        let found = read(&[("src/a.ts", &text)]);
        assert_eq!(found.queries.len(), 1, "{code}");
        assert!(format!("{:?}", found.queries[0].asks).contains("NotShown"), "{code}");
    }
}
