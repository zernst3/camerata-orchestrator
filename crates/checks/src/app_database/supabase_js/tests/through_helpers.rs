//! Queries that a function of the app adds to and gives back.

use super::*;

const HELPERS: &str = "
    function onlyMine(query, user) { return query.eq('owner_id', user.id); }
    function paged(query, args) { if (args.last) query = query.gt('id', args.last); return query.order('created_at'); }
    const sorted = (query, column) => query.order(column);
";

fn chained(code: &str) -> Vec<String> {
    asked(&format!("{HELPERS}{code}"))
}

#[test]
fn a_name_that_gets_its_own_query_back_keeps_it() {
    let reads = |names: &str| vec![format!("orders reads[{names}]")];
    for (code, names) in [
        ("let q = supabase.from('orders').select('id'); q = onlyMine(q, u); await q;", "id, owner_id"),
        ("let q = supabase.from('orders').select('id'); if (a) q = q.eq('state', a); q = paged(q, args); await q;",
         "created_at, id, state"),
        ("let q = supabase.from('orders').select('id'); q = paged(onlyMine(q, u), args).limit(1); await q;",
         "created_at, id, owner_id"),
    ] {
        assert_eq!(chained(code), reads(names), "{code}");
    }
}

#[test]
fn another_query_under_the_same_name_is_still_said() {
    for code in [
        "let q = supabase.from('orders').select('id'); q = supabase.from('lines').select('no'); await q;",
        "let q = supabase.from('orders').select('id'); q = other(b); await q.eq('x', 1);",
    ] {
        let open = read(&[("src/a.ts", &format!("{CLIENT}{HELPERS}{code}"))]);
        let open = open.queries.iter().filter(|q| q.open.iter().any(|o| o.contains("another query")));
        assert!(open.count() >= 1, "{code}");
    }
    let dynamic = "let q = supabase.from('orders').select('id'); q = sorted(q, column); await q;";
    assert_eq!(chained(dynamic), ["orders reads[id, *]"]);
}

#[test]
fn each_caller_of_a_table_helper_asks_its_own_table() {
    let helper = "const table = (name: string) => supabase.from(name);
        function open(name) { return supabase.from(name).select('id').eq('open', true); }";
    let of = |code: &str| {
        let mut all = asked(&format!("{helper}\n{code}"));
        all.retain(|one| !one.contains('?'));
        all
    };
    let found = of(
        "table('orders').select('id, total'); table('lines').insert({ sku: 1 });
        open('orders'); open('lines').order('no');",
    );
    assert_eq!(
        found,
        [
            "orders reads[id, total]",
            "lines writes[sku]",
            "orders reads[id, open]",
            "lines reads[id, no, open]",
        ]
    );
}

#[test]
fn a_local_function_is_not_every_method_of_its_name() {
    let code = "const update = (fields: { state: string }) => supabase.from('orders').update(fields).eq('id', 1);
        update({ state: 'a' }); other.update({ b: 1 }).eq('elsewhere', 1);";
    let found = read(&[("src/a.ts", &format!("{CLIENT}{code}"))]);
    assert_eq!(found.queries.len(), 1);
    assert!(
        found.queries[0].open.is_empty(),
        "{:?}",
        found.queries[0].open
    );
}

#[test]
fn a_column_that_a_helper_gets_is_the_one_of_the_own_call() {
    let helper =
        "async function all(build: (ids: string[]) => any, options: { orderBy?: string } = {}) {
          let query = build([]); if (options.orderBy) query = query.order(options.orderBy);
          return query.range(0, 9); }\n";
    let code = format!(
        "{CLIENT}{helper} await all((ids) => supabase.from('orders').select('id').in('id', ids), {{ orderBy: 'total' }});
         await all((ids) => supabase.from('lines').select('no').in('no', ids));"
    );
    let found = read(&[("src/a.ts", &code)]);
    let mut all: Vec<String> = found.queries.iter().map(said).collect();
    all.sort();
    assert_eq!(all, ["lines reads[no]", "orders reads[id, total]"]);
    assert!(
        found.queries.iter().all(|q| q.open.is_empty()),
        "{:?}",
        found.queries
    );
}

#[test]
fn a_helper_with_a_name_of_its_own_and_a_query_that_is_answered() {
    let helper = "async function all(build: () => any, options: { by?: string } = {}) {
          const by = options.by ?? 'id'; return build().order(by).range(0, 9); }\n";
    let code = format!(
        "{helper} await all(() => supabase.from('orders').select('no'), {{ by: 'total' }});
         await all(() => supabase.from('lines').select('no'));
         const later = [supabase.from('stock').select('id').then(({{ data }}) => data)];"
    );
    let found = read(&[("src/a.ts", &format!("{CLIENT}{code}"))]);
    let mut all: Vec<String> = found.queries.iter().map(said).collect();
    all.sort();
    let expected = [
        "lines reads[id, no]",
        "orders reads[no, total]",
        "stock reads[id]",
    ];
    assert_eq!(all, expected);
    assert!(
        found.queries.iter().all(|q| q.open.is_empty()),
        "{:?}",
        found.queries
    );
}
