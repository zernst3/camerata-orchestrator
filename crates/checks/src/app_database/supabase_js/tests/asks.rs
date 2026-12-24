//! What a query asks for, in each form that the rule lists.

use super::*;

#[test]
fn columns_of_a_select_and_of_every_filter() {
    assert_eq!(
        asked(
            "supabase.from('orders').select('id, total:amount').eq('state', x).not('sent_at', 'is', null)
               .in('kind', all).ilike('name', y).filter('due_on', 'gte', z).order('created_at')
               .limit(10).maybeSingle();"
        ),
        ["orders reads[amount, created_at, due_on, id, kind, name, sent_at, state]"]
    );
    assert_eq!(
        asked("supabase.from('orders').select();"),
        ["orders reads[*]"]
    );
    assert_eq!(
        asked("supabase.from('orders').select('*').eq('id', 1);"),
        ["orders reads[id, *]"]
    );
    assert_eq!(
        asked("supabase.from('orders').delete().match({ id: 1, state: s });"),
        ["orders reads[id, state]"]
    );
}

#[test]
fn a_filter_that_is_a_text_of_its_own_is_not_shown() {
    assert_eq!(
        asked("supabase.from('orders').select('id').or('a.eq.1,b.eq.2');"),
        ["orders reads[id, *]"]
    );
    assert_eq!(
        asked("supabase.from('orders').select('id').eq(column, 1);"),
        ["orders reads[id, *]"]
    );
}

#[test]
fn a_path_into_a_value_asks_for_the_column_only() {
    assert_eq!(
        asked("supabase.from('orders').select('id').eq('meta->>tier', 'a').order('meta->at');"),
        ["orders reads[id, meta]"]
    );
}

#[test]
fn tables_reached_through_the_first_one() {
    assert_eq!(
        asked(
            "supabase.from('orders').select('id, customer:customers!inner(name, cities(title))')
               .eq('customer.tier', 1).eq('customers.cities.code', 2)
               .order('rank', { referencedTable: 'customers' }).not('customers', 'is', null);"
        ),
        ["orders reads[id] customers(name, rank, tier cities(code, title))"]
    );
}

#[test]
fn a_filter_on_a_table_that_was_not_selected_is_not_shown() {
    assert_eq!(
        asked("supabase.from('orders').select('id').eq('customers.tier', 1);"),
        ["orders reads[id, *]"]
    );
}

#[test]
fn writes_name_the_keys_of_their_rows() {
    assert_eq!(
        asked("supabase.from('orders').insert({ id, note: 'x' });"),
        ["orders writes[id, note]"]
    );
    assert_eq!(
        asked("supabase.from('orders').insert([{ id: 1 }, { note: 'x' }]).select('id').single();"),
        ["orders reads[id] writes[id, note]"]
    );
    assert_eq!(
        asked("supabase.from('orders').upsert({ sku: 1, n: 2 }, { onConflict: 'sku, shop_id' });"),
        ["orders reads[shop_id, sku] writes[n, sku]"]
    );
    assert_eq!(
        asked("supabase.from('lines').insert(lines.map((l) => ({ order_id: id, sku: l.sku })));"),
        ["lines writes[order_id, sku]"]
    );
    assert_eq!(
        asked("const row = { note: 'x' }; supabase.from('orders').update(row).eq('id', 1);"),
        ["orders reads[id] writes[note]"]
    );
}

#[test]
fn a_row_that_the_code_does_not_show_is_said() {
    assert_eq!(
        asked("supabase.from('orders').insert(body);"),
        ["orders writes[*]"]
    );
    assert_eq!(
        asked("supabase.from('orders').update({ ...patch, note: 'x' });"),
        ["orders writes[note, *]"]
    );
    assert_eq!(
        asked("const rows = []; rows.push({ a: 1 }); supabase.from('orders').insert(rows);"),
        ["orders writes[*]"]
    );
}

#[test]
fn a_row_that_changes_before_it_is_written() {
    assert_eq!(
        asked("const row = { id: 1 }; row.note = 'x'; supabase.from('orders').insert(row);"),
        ["orders writes[id, note]"]
    );
    assert_eq!(
        asked("const row = { id: 1 }; delete row.id; supabase.from('orders').insert(row);"),
        ["orders writes[*]"]
    );
    assert_eq!(
        asked(
            "supabase.from('orders').insert({ id, ...(note && { note }), ...(a ? { b } : {}) });"
        ),
        ["orders writes[b, id, note]"]
    );
}

#[test]
fn functions_with_their_arguments() {
    assert_eq!(
        asked("supabase.rpc('close_order', { order_id: id });"),
        ["close_order(order_id)"]
    );
    assert_eq!(asked("supabase.rpc('tidy');"), ["tidy()"]);
    assert_eq!(
        asked("supabase.rpc('tidy', undefined, { head: true });"),
        ["tidy()"]
    );
    assert_eq!(asked("supabase.rpc('tidy', options);"), ["tidy(*)"]);
    assert_eq!(asked("supabase.rpc(name, { a: 1 });"), ["?(a)"]);
}

#[test]
fn a_name_from_a_constant_and_one_that_is_put_together() {
    assert_eq!(
        asked("const T = 'orders'; const C = 'id, note'; supabase.from(T).select(`${C}, tags(name)`);"),
        ["orders reads[id, note] tags(name)"]
    );
    assert_eq!(
        asked("supabase.from(`${prefix}_orders`).select('id');"),
        ["? reads[id]"]
    );
    assert_eq!(
        asked("supabase.from('orders').select(all ? 'id, note' : 'id');"),
        ["orders reads[id, note]"]
    );
}

#[test]
fn a_query_that_grows_under_a_name() {
    assert_eq!(
        asked(
            "let query = supabase.from('orders').select('id');
             if (state) { query = query.eq('state', state); }
             const { data } = await query.order('due_on');"
        ),
        ["orders reads[due_on, id, state]"]
    );
    assert_eq!(
        asked(
            "const orders = supabase.from('orders');
             const query = all ? orders.select('id') : orders.select('note');
             await query.order('due_on');"
        ),
        ["orders reads[due_on, id, note]"]
    );
}

#[test]
fn an_answer_is_no_query_any_more() {
    assert_eq!(
        asked(
            "const { data } = await supabase.from('orders').select('id');
             const all = await supabase.from('orders').select('id');
             data.filter('due_on'); all.data.map((o) => o.title);"
        ),
        ["orders reads[id]", "orders reads[id]"]
    );
}

#[test]
fn another_schema_is_part_of_the_name() {
    assert_eq!(
        asked("supabase.schema('billing').from('invoices').select('id');"),
        ["billing.invoices reads[id]"]
    );
    assert_eq!(
        asked("supabase.schema(name).from('invoices').select('id');"),
        ["? reads[id]"]
    );
}

#[test]
fn a_bucket_for_files_is_no_table() {
    assert!(asked("supabase.storage.from('avatars').upload(path, file);").is_empty());
    assert!(asked("const files = supabase.storage; files.from('avatars').list();").is_empty());
}

#[test]
fn a_query_says_where_it_stands() {
    let text =
        format!("{CLIENT}\nconst a = supabase\n  .from('orders')\n  .select('id')\n  .eq('a', 1);");
    let found = read(&[("src/a.ts", &text)]);
    let place = &found.queries[0].place;
    assert_eq!(
        (place.path.as_str(), place.line, place.end_line),
        ("src/a.ts", 5, 7)
    );
}
