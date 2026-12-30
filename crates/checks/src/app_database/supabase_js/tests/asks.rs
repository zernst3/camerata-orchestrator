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
    assert_eq!(asked("supabase.from('orders').select();"), ["orders"]);
    assert_eq!(
        asked("supabase.from('orders').select('*').eq('id', 1);"),
        ["orders reads[id]"]
    );
    assert_eq!(
        asked("supabase.from('orders').delete().match({ id: 1, state: s });"),
        ["orders reads[id, state]"]
    );
}

#[test]
fn a_filter_shows_its_columns_when_the_code_does() {
    assert_eq!(
        asked("supabase.from('orders').select('id').or('a.eq.1,b.eq.2');"),
        ["orders reads[a, b, id]"]
    );
    assert_eq!(
        asked("supabase.from('orders').select('id').or(which);"),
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
        asked("const rows = []; rows.push(body); supabase.from('orders').insert(rows);"),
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

/// What the queries say of themselves: `all columns`, and why more names may be asked for.
fn told(code: &str, more: &[(&str, &str)]) -> Vec<String> {
    let text = format!("{CLIENT}{code}");
    let mut files = vec![("src/a.ts", text.as_str())];
    files.extend(more);
    let queries = read(&files).queries;
    let told = queries.iter().map(|q| {
        let all = if q.all_columns { " all columns" } else { "" };
        format!("{}{all}{}", said(q), q.open.concat())
    });
    told.collect()
}

#[test]
fn a_query_for_every_column_says_so() {
    let of = |code: &str| told(code, &[]);
    assert_eq!(of("supabase.from('a').select();"), ["a all columns"]);
    assert_eq!(
        of("supabase.from('a').insert({ b }).select('*');"),
        ["a writes[b] all columns"]
    );
    assert_eq!(
        of("supabase.from('a').select('id, c(*)');"),
        ["a reads[id] c() all columns"]
    );
    assert_eq!(of("supabase.from('a').select('id');"), ["a reads[id]"]);
}

#[test]
fn what_is_undefined_is_not_sent() {
    assert_eq!(
        asked("supabase.from('a').insert({ b: 1, c: undefined }); supabase.rpc('f', { d: undefined });"),
        ["a writes[b]", "f()"]
    );
}

#[test]
fn a_query_is_followed_into_a_helper_and_to_the_callers_of_its_function() {
    let lib = "export const paged = (q, page: number) => q.order('late').range(0, page);
        export function build(ask) { return ask().eq('mine', 1); }";
    let import = "import { paged, build } from './lib';\n";
    for code in [
        "await paged(supabase.from('a').select('id'), 1);",
        "const q = supabase.from('a').select('id'); await paged(q, 1);",
        "const base = () => supabase.from('a').select('id'); await base().order('late');",
        "function base() { return supabase.from('a').select('id'); } const q = base(); q.order('late');",
        "class A { base() { return supabase.from('a').select('id'); } b() { return this.base().order('late'); } }",
    ] {
        let found = told(&format!("{import}{code}"), &[("src/lib.ts", lib)]);
        assert_eq!(found, ["a reads[id, late]"], "{code}");
    }
    // The same helper serves another query too, so what it does on a condition may be meant for
    // that one alone.
    let lib = "export function only(q, state) { if (state) { q = q.eq('state', state); }
          return q.order('id'); }
        export function mine(q, all) { if (all) return q; return q.eq('owner', 1); }";
    for (helper, line) in [("only", 1), ("mine", 3)] {
        let code = format!(
            "import {{ {helper} }} from './lib'; {helper}(supabase.from('a').select('b'), c);"
        );
        let text = format!("{CLIENT}{code}");
        let both = format!("{text} {helper}(supabase.from('z').select('b'), c);");
        let one = |code: &str| read(&[("src/a.ts", code), ("src/lib.ts", lib)]).queries[0].clone();
        let name = if line == 1 { "state" } else { "owner" };
        assert_eq!(one(&both).sometimes, [name]);
        assert!(one(&both).open.is_empty());
        // One call alone: it is meant for this query.
        assert_eq!(one(&text).sometimes, Vec::<String>::new());
        assert!(said(&one(&text)).contains(name));
    }
    let lib = "export function only(q, by) { if (by) { q = q.eq(by, 1); } return q; }";
    let code = "import { only } from './lib'; only(supabase.from('a').select('b'), c);
        only(supabase.from('z').select('b'), c);";
    let why = "a condition in src/lib.ts decides whether line 1 adds to it";
    assert!(told(code, &[("src/lib.ts", lib)])[0].ends_with(why));
    let lib = "export function build(ask) { return ask().eq('mine', 1); }";
    let import = "import { build } from './lib';";
    let code = format!("{import}build(() => supabase.from('a').select('id'));");
    assert_eq!(told(&code, &[("src/lib.ts", lib)]), ["a reads[id, mine]"]);
}

#[test]
fn a_query_that_goes_where_nobody_follows_says_so() {
    for (code, why) in [
        (
            "import { paged } from '@acme/lib'; paged(supabase.from('a').select('id'));",
            "`paged`",
        ),
        (
            "const all = []; all.push(supabase.from('a').select('id'));",
            "`all.push`",
        ),
        (
            "const all = { a: supabase.from('a').select('id') };",
            "a field or a list",
        ),
        (
            "state.query = supabase.from('a').select('id');",
            "a field or a list",
        ),
        (
            "let q = supabase.from('a').select('id'); if (b) { q = load(); } q.order('late');",
            "another query",
        ),
        (
            "export const list = { ask() { return supabase.from('a').select('id'); } };
             export const b = (all) => all.ask().order('late');",
            "src/a.ts line 4",
        ),
    ] {
        let found = told(code, &[]);
        assert_eq!(found.len(), 1, "{code}");
        assert!(found[0].contains(why), "{code}: {found:?}");
    }
}

#[test]
fn an_answer_that_is_waited_for_is_whole() {
    for code in [
        "const [a] = await Promise.all([supabase.from('a').select('id'), other()]);",
        "export async function a() { return supabase.from('a').select('id'); }",
        "ids.map((id) => supabase.from('a').select('id'));",
        "export const a = () => supabase.from('a').select('id'); const { data } = await a();",
        "let q = supabase.from('a').select('id'); if (b) q = q.limit(2); await q;",
    ] {
        assert_eq!(told(code, &[]), ["a reads[id]"], "{code}");
    }
}

#[test]
fn a_condition_on_the_table_and_the_columns_leaves_the_columns_open() {
    for code in [
        "supabase.from(all ? 'a' : 'b').select(all ? 'id, c' : 'id, d');",
        "supabase.from(all ? 'a' : 'b').insert(all ? { c } : { d });",
        "const row = {}; if (all) row.c = 1; supabase.from(all ? 'a' : 'b').insert(row);",
    ] {
        let found = told(code, &[]);
        let whole = ["a", "b"].map(|table| format!("{table}{}", reasons::MIXED));
        assert_eq!(found, whole, "{code}");
    }
    // The calls that surely run on both stay, and the ones after a condition go.
    let found = told(
        "let q = supabase.from(all ? 'a' : 'b').select('id'); if (all) q = q.eq('c', 1);",
        &[],
    );
    let both = ["a", "b"].map(|table| format!("{table} reads[id]{}", reasons::MIXED));
    assert_eq!(found, both);
    let found = told(
        "const q = all ? supabase.from('a').select('c') : supabase.from('b').select('d');
         if (all) q.eq('c', 1);",
        &[],
    );
    let each = ["a reads[c]", "b reads[d]"].map(|q| format!("{q}{}", reasons::MIXED));
    assert_eq!(found, each);
    // One table with two lists of columns has them all.
    assert_eq!(
        told("supabase.from('a').select(all ? 'id, c' : 'id');", &[]),
        ["a reads[c, id]"]
    );
}
