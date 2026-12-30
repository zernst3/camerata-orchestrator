//! Tables and columns out of a list or a parameter that the code changes or looks at.

use super::*;

const FILES: &str =
    "create table shops (id int, title text); create table orders (id int, total int);";

fn remove(condition: &str) -> String {
    format!(
        "async function remove(table: string, id: string) {{
           const {{ error }} = await supabase.from(table).delete().eq('id', id);
           if ({condition}) {{ await supabase.from(table).update({{ title: now }}).eq('id', id); }}
         }}
         remove('shops', a); remove('orders', b);"
    )
}

/// The condition keeps the other table away.
#[test]
fn a_condition_on_the_name_of_the_table() {
    for condition in [
        "error && (table === 'shows' || table === 'shops')",
        "['shops'].includes(table)",
    ] {
        let found = compared(&[FILES], &remove(condition));
        assert_eq!(differences(&found), Vec::<String>::new(), "{condition}");
        assert_eq!(found.not_compared.len(), 0);
        // It is no sign that the files are behind the database either.
        let code = format!(
            "{} supabase.from('orders').select('title');",
            remove(condition)
        );
        let found = compared(&[FILES], &code);
        assert_eq!(differences(&found), ["column orders.title (never made)"]);
    }
    let found = compared(&[FILES], &remove("error"));
    assert_eq!(differences(&found), ["column orders.title (never made)"]);
    let early = remove("error").replace("const {", "if (table === 'orders') return; const {");
    assert_eq!(compared(&[FILES], &early).differences, []);
}

#[test]
fn a_list_that_changes_after_it_was_made() {
    let joined = "supabase.from('orders').select(COLS.join(', '));";
    let code = |change: &str| format!("const COLS = ['id', 'wrong']; {change} {joined}");
    assert_eq!(
        differences(&compared(&[FILES], &code(""))),
        ["column orders.wrong (never made)"]
    );
    for change in ["COLS.pop();", "COLS.push('more');", "COLS[1] = 'total';"] {
        let found = compared(&[FILES], &code(change));
        assert_eq!(
            (found.differences.len(), found.not_compared.len()),
            (0, 1),
            "{change}"
        );
    }
    let tables = "const ALL = ['orders']; ALL.push('wrongs'); for (const t of ALL) supabase.from(t).select('id');";
    assert_eq!(compared(&[FILES], tables).not_compared.len(), 1);
    let pair = "let [by, value] = ['zz', 1]; if (x) by = 'total'; supabase.from('orders').select('id').eq(by, value);";
    let found = compared(&[FILES], pair);
    assert_eq!((found.differences.len(), found.not_compared.len()), (0, 1));
}

#[test]
fn a_field_that_no_row_ever_has() {
    let code = "import { z } from 'zod';
        const S = z.object({ total: z.number(), odd: z.never().optional() });
        supabase.from('orders').insert(S.parse(b));";
    assert_eq!(compared(&[FILES], code).differences, []);
    let wrong = code.replace("z.never()", "z.string()");
    assert_eq!(
        differences(&compared(&[FILES], &wrong)),
        ["column orders.odd (never made)"]
    );
}

/// The condition right around the query names its tables.
#[test]
fn a_condition_that_names_the_tables() {
    let ask = |condition: &str| {
        format!(
            "async function ask(table: string) {{
               if ({condition}) {{ await supabase.from(table).select('title'); }}
             }}
             ask('shops'); ask('orders');"
        )
    };
    for condition in ["table === 'shops'", "ok && ['shops'].includes(table)"] {
        let found = compared(&[FILES], &ask(condition));
        assert_eq!(
            (found.differences.len(), found.not_compared.len()),
            (0, 0),
            "{condition}"
        );
        let found = compared(&[FILES], &ask(&condition.replace("shops", "orders")));
        assert_eq!(differences(&found), ["column orders.title (never made)"]);
    }
}
