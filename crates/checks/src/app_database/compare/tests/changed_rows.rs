//! Rows that the code changes, replaces or fills before a query gets them.

use super::*;

const TABLES: &str = "create table shops (id int not null, title text);
create table orders (id int default 1, total int, note text, shop_id int not null);";

fn all(code: &str) -> Vec<String> {
    let found = compared(&[TABLES], code);
    differences(&found)
        .iter()
        .map(ToString::to_string)
        .collect()
}

#[test]
fn a_second_try_without_one_name() {
    let code = "let row = { total: b.t, shop_id: s, note: 'x' };
        const { error } = await supabase.from('orders').insert(row);
        if (error) { const { note, ...rest } = row; row = rest; await supabase.from('orders').insert(row); }";
    assert!(all(code).is_empty());
    let wrong = code.replace("total: b.t", "totl: b.t");
    assert_eq!(all(&wrong).len(), 2);
}

/// Each query gets the value that the name has at its place.
#[test]
fn a_name_that_is_used_twice() {
    let code = "let payload: any;
        payload = { id: 1, title: b.t }; await supabase.from('shops').insert(payload);
        payload = { total: b.t, shop_id: s }; await supabase.from('orders').insert(payload);";
    assert!(all(code).is_empty(), "{:?}", all(code));
    let wrong = code.replace("title: b.t", "titel: b.t");
    assert_eq!(all(&wrong), ["column shops.titel (never made)"]);
    let branches = "let payload: any;
        if (b.x) { payload = { id: 1, title: b.t }; await supabase.from('shops').insert(payload); }
        else { payload = { totl: b.t, shop_id: s }; await supabase.from('orders').insert(payload); }";
    assert_eq!(all(branches), ["column orders.totl (never made)"]);
}

#[test]
fn a_name_that_comes_after_the_query_is_not_in_it() {
    let code = "const row: any = { total: 1, shop_id: s };
        await supabase.from('orders').insert(row); row.shown = true; show(row.shown);";
    assert!(all(code).is_empty());
    let before = "const row: any = { total: 1, shop_id: s }; row.shown = true;
        await supabase.from('orders').insert(row);";
    assert_eq!(all(before), ["column orders.shown (never made)"]);
}

#[test]
fn rows_that_a_loop_changes() {
    for change in [
        "for (const r of rows) r.shop_id = s;",
        "rows.forEach((r) => { r.shop_id = s; });",
        "rows[0].shop_id = s;",
    ] {
        let code = format!(
            "const rows: any[] = []; rows.push({{ total: 1 }}); {change}
             await supabase.from('orders').insert(rows);"
        );
        assert!(all(&code).is_empty(), "{change}");
        let without = code.replace(change, "");
        assert_eq!(all(&without), ["left out orders.shop_id (needed)"]);
    }
}

#[test]
fn the_field_of_an_answer_that_is_changed() {
    let make = "function make(b: any) { return { row: { total: b.t, tmp: 1 }, ok: true }; }
        const r: any = make(b);";
    let ask = "await supabase.from('orders').insert(r.row);";
    let gone = format!("{make} delete r.row.tmp; r.row.shop_id = s; {ask}");
    assert!(all(&gone).is_empty());
    let set = format!("{make} r.row.shop_id = s; {ask}");
    assert_eq!(all(&set), ["column orders.tmp (never made)"]);
}

#[test]
fn a_filter_that_takes_a_name_away() {
    let code = "const rows: any[] = b.map((x: any) => ({ total: x.t, shop_id: s, keep: x.k }));
        await supabase.from('orders').insert(rows.filter((r) => { const k = r.keep; delete r.keep; return k; }));";
    assert!(all(code).is_empty());
    let only = code.replace("delete r.keep; ", "");
    assert_eq!(all(&only), ["column orders.keep (never made)"]);
}
