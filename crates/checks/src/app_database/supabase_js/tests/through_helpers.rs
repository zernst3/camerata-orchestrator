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
