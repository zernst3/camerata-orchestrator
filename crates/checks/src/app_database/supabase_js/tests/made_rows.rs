//! Rows that a function of the app makes.

use super::*;

const MAKES: &str = "
    function toRow(body) { const row = { id: body.id }; if (body.note) row.note = body.note; return row; }
    async function build(body) { if (!body) return { error: 'x' }; return { row: { id: 1, sku: body.sku } }; }
    const hidden = (body) => body.row;
    const half = (body) => body ? { row: { id: 1 } } : body;
    const open = (body) => ({ row: { id: 1 }, ...body });
";

fn row(code: &str) -> Vec<String> {
    asked(&format!("{MAKES}{code}"))
}

#[test]
fn the_names_of_a_row_that_a_function_gives_are_known() {
    let own = |names: &str| vec![format!("orders writes[{names}]")];
    for (code, names) in [
        ("supabase.from('orders').insert(toRow(b));", "id, note"),
        ("supabase.from('orders').insert(all.map(toRow));", "id, note"),
        ("supabase.from('orders').insert(all.map(toRow).filter(Boolean));", "id, note"),
        ("const r = await build(b); supabase.from('orders').insert(r.row);", "id, sku"),
        ("const { row } = await build(b); supabase.from('orders').insert(row);", "id, sku"),
        ("supabase.from('orders').insert({ ...toRow(b), total: 1 });", "id, note, total"),
        ("function all(b) { const rows = []; for (const o of b) rows.push({ id: o }); return { rows, n: 1 }; }
          const { rows } = all(b); supabase.from('orders').insert(rows);", "id"),
        ("const rows = []; for (const b of all) rows.push(toRow(b)); supabase.from('orders').insert(rows);",
         "id, note"),
    ] {
        assert_eq!(row(code), own(names), "{code}");
    }
}

#[test]
fn a_row_that_is_not_shown_everywhere_stays_open() {
    for code in [
        "supabase.from('orders').insert(hidden(b));",
        "supabase.from('orders').insert(hidden(b).row);",
        "supabase.from('orders').insert(half(b).row);",
        "supabase.from('orders').insert(open(b).row);",
        "const rows = []; rows.push(hidden(b)); supabase.from('orders').insert(rows);",
        "supabase.from('orders').insert(theirs(b));",
        "const rows = []; fill(all, rows); supabase.from('orders').insert(rows);",
        "const lists = { rows: [] }; supabase.from('orders').insert(lists.rows);",
    ] {
        let found = row(code);
        assert!(
            found.len() == 1 && found[0].contains('*'),
            "{code}: {found:?}"
        );
    }
}

#[test]
fn an_item_of_a_list_has_the_names_of_the_list() {
    let code = "const rows = [{ id: 1, sku: 'a' }];
        supabase.from('lines').insert(rows.map((row, at) => ({ ...row, at })));
        supabase.from('lines').insert(rows.map((row) => row));";
    assert_eq!(
        asked(code),
        ["lines writes[at, id, sku]", "lines writes[id, sku]"]
    );
}
