//! Which names in two spellings are one row for a database (#1776), and what makes a call the same
//! one in the next inspection.

use super::*;

const CLIENT: &str = "import { createClient } from '@supabase/supabase-js';
const db = createClient(process.env.SUPABASE_URL, process.env.SUPABASE_KEY);
";
const OTHER: &str = "billing/supabase/migrations/20260101000000_start.sql";
const OTHER_SQL: &str = "create table bills (id uuid primary key, paid_at date);
create function book_bill(p_day date) returns void language sql as $$ select 1 $$;
";

/// The rows about the spelling in an app of these queries, when a person has to decide on each.
async fn rows(queries: &[&str], more: &[(&str, &str)]) -> Vec<Finding> {
    let mut all = files();
    all[0].1 = format!("{CLIENT}{}\n", queries.join("\n"));
    all.extend(more.iter().map(|(p, t)| (p.to_string(), t.to_string())));
    rows_of(all).await
}

async fn rows_of(all: Vec<(String, String)>) -> Vec<Finding> {
    let both = compared(&all).await;
    let ends = AppAndDatabase {
        code: Vec::new(),
        differences: Vec::new(),
        schema_files: Vec::new(),
    };
    let found = done(&both).differences.iter();
    let spelled = found.filter(|d| d.other_spelling.is_some());
    let held = spelled.map(|difference| Confirmed {
        difference: difference.clone(),
        severity: "high".to_string(),
        covered_by: None,
        read_at: None,
        held: Some(Default::default()),
        disagrees: None,
    });
    let held = held.map(|one| (one, Vec::new())).collect();
    let added = crate::two_ends::rows::add(&ends, held, &mut []);
    added.rows.into_values().flatten().collect()
}

fn between(rows: &[Finding]) -> Vec<(&str, usize)> {
    let calls = rows.iter().map(|r| r.all_calls.as_ref().unwrap());
    let mut all: Vec<(&str, usize)> = calls.map(|a| (&*a.between, a.calls.len())).collect();
    all.sort_unstable();
    all
}

/// A mapper for rows does not change the arguments of a function.
#[tokio::test]
async fn wrong_columns_and_wrong_arguments_are_separate_rows() {
    let queries = [
        "db.from('orders').select('shippedAt');",
        "db.rpc('close_day', { pDay: day, p_total: 1 });",
        "db.from('orders').select('id, shippedAt');",
        "db.rpc('close_day', { pDay: day, p_total: 2 });",
    ];
    let rows = rows(&queries, &[]).await;
    let expected = [
        ("acme/shop `supabase`: the names of columns", 2),
        ("acme/shop `supabase`: the names of function arguments", 2),
    ];
    assert_eq!(between(&rows), expected);
    for row in &rows {
        let text = &row.detail;
        assert!(!text.contains("usually changes all of them"), "{text}");
        assert!(text.contains("Nothing shows that one place changes all"));
    }
    let text = &rows[0].detail;
    for line in [3, 5] {
        let line = format!("\n- read in `{APP}`, line {line}: `shippedAt` of `orders` and `ship");
        assert!(text.contains(&line), "{line}: {text}");
    }
}

/// Columns, functions and tables, the ones that no file has ever made too.
#[tokio::test]
async fn rows_of_different_databases_are_never_merged() {
    let queries = [
        "db.from('orders').select('shippedAt');",
        "db.rpc('closeDay', { p_day: day, p_total: 1 });",
        "db.from('Orders').select('id');",
    ];
    let bills = format!(
        "{CLIENT}db.from('bills').select('paidAt');\ndb.rpc('bookBill', {{ p_day: day }});\n"
    );
    // The app beside the second database asks that one.
    let more = [(OTHER, OTHER_SQL), ("billing/src/bills.ts", &bills)];
    let found = rows(&queries, &more).await;
    let expected = [
        ("acme/shop `billing/supabase`: the names of columns", 1),
        ("acme/shop `billing/supabase`: the names of functions", 1),
        ("acme/shop `supabase`: the names of columns", 1),
        ("acme/shop `supabase`: the names of functions", 1),
        ("acme/shop `supabase`: the names of tables", 1),
    ];
    assert_eq!(between(&found), expected);
}

/// The code does not show which database the calls go to, so the names say it.
#[tokio::test]
async fn a_database_that_is_not_shown_is_the_one_that_has_the_name() {
    let of = |second: &str| {
        let mut all = files();
        let calls = "db.rpc('closeDay', { p_day: day });\ndb.rpc('bookBill', { p_day: day });\n";
        all[0].1 = format!("{CLIENT}{calls}");
        for (path, _) in &mut all[1..] {
            path.insert_str(0, "shop/");
        }
        all.push((OTHER.to_string(), format!("{OTHER_SQL}{second}")));
        all
    };
    let found = rows_of(of("")).await;
    let expected = [
        ("acme/shop `billing/supabase`: the names of functions", 1),
        ("acme/shop `shop/supabase`: the names of functions", 1),
    ];
    assert_eq!(between(&found), expected);
    let same = "create function close_day() returns void language sql as $$ select 1 $$;";
    let found = rows_of(of(same)).await;
    let expected = [
        (
            "acme/shop `billing/supabase` or acme/shop `shop/supabase`: the names of functions",
            1,
        ),
        ("acme/shop `billing/supabase`: the names of functions", 1),
    ];
    assert_eq!(between(&found), expected);
}

/// A decision is about what a query does with a name. Another query in the same file that does
/// something else with it is a new one.
#[tokio::test]
async fn a_call_is_known_by_what_it_does_too() {
    let mut seen = std::collections::BTreeSet::new();
    for query in [
        "db.from('orders').select('shippedAt');",
        "db.from('orders').insert({ shippedAt: day, customer: 'a' });",
        "db.from('orders').upsert({ shippedAt: day, customer: 'a' });",
        "db.from('orders').update({ shippedAt: day });",
        "db.from('orders').update({ note: 'a' }).eq('shippedAt', day);",
        "db.from('orders').update({ shippedAt: day }).eq('shippedAt', old);",
        "db.from('orders').delete().eq('shippedAt', day);",
        "db.from('orders').insert({ customer: 'a' }).select('shippedAt');",
    ] {
        let found = rows(&[query], &[]).await;
        let [row] = found.as_slice() else {
            panic!("{query}: {found:?}");
        };
        let all = row.all_calls.as_ref().unwrap();
        assert!(seen.insert(all.fingerprint.clone()), "{query}: {all:?}");
    }
    // The same query on another line, and one that only names more, is the same call.
    let of = |found: Vec<Finding>| found[0].all_calls.clone().unwrap().fingerprint;
    let one = of(rows(&["db.from('orders').select('shippedAt');"], &[]).await);
    let moved = of(rows(&["", "db.from('orders').select('id, shippedAt');"], &[]).await);
    assert_eq!(one, moved);
    assert!(seen.contains(&one));
}
