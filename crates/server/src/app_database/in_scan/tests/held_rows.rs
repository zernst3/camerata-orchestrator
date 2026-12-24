//! Which names in two spellings are one row for a database (#1776).

use camerata_api_types::app_database::{Name, SchemaPlace, What, Why};

use super::*;

fn held(what: What, line: usize, schema: Option<(&str, &str)>) -> Confirmed<Difference> {
    let place = |path: &str, line| Place {
        path: path.to_string(),
        line,
        end_line: line,
    };
    Confirmed {
        difference: Difference {
            repo: SHOP.to_string(),
            place: place(APP, line),
            what,
            of: Name::new("public", "orders"),
            name: Some("shippedAt".to_string()),
            why: Why::NeverMade,
            schema: schema.map(|(repo, path)| SchemaPlace {
                repo: repo.to_string(),
                place: place(path, 1),
            }),
            other_spelling: Some("shipped_at".to_string()),
            not_in_types: false,
        },
        severity: "high".to_string(),
        covered_by: None,
        read_at: None,
        held: Some(Default::default()),
        disagrees: None,
    }
}

fn rows_of(confirmed: Vec<Confirmed<Difference>>) -> Vec<Finding> {
    let ends = AppAndDatabase {
        code: Vec::new(),
        differences: Vec::new(),
        schema_files: Vec::new(),
    };
    let confirmed = confirmed.into_iter().map(|one| (one, Vec::new())).collect();
    let added = crate::two_ends::rows::add(&ends, confirmed, &mut []);
    added.rows.into_values().flatten().collect()
}

fn between(rows: &[Finding]) -> Vec<(&str, usize)> {
    let calls = rows.iter().map(|r| r.all_calls.as_ref().unwrap());
    calls.map(|a| (&*a.between, a.calls.len())).collect()
}

/// A mapper for rows does not change the arguments of a function.
#[test]
fn wrong_columns_and_wrong_arguments_are_separate_rows() {
    let there = Some((SHOP, FIRST));
    let rows = rows_of(vec![
        held(What::Column, 3, there),
        held(What::Argument, 7, there),
        held(What::Column, 4, there),
        held(What::Argument, 8, there),
    ]);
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
    for line in [3, 4] {
        let line = format!("\n- `{APP}`, line {line}: `shippedAt` of `orders` and `shipped_at`");
        assert!(text.contains(&line), "{line}: {text}");
    }
}

#[test]
fn rows_of_different_databases_are_never_merged() {
    let column = |line, there| held(What::Column, line, Some(there));
    let rows = rows_of(vec![
        column(1, (SHOP, "supabase/migrations/1_a.sql")),
        // The next migration of the same database.
        column(2, (SHOP, "supabase/migrations/2_b.sql")),
        column(3, (SHOP, "billing/supabase/migrations/1_a.sql")),
        column(4, ("acme/data", "supabase/migrations/1_a.sql")),
        column(5, ("acme/data", "supabase/migrations/2_b/migration.sql")),
    ]);
    let expected = [
        ("acme/shop `supabase`: the names of columns", 2),
        ("acme/shop `billing/supabase`: the names of columns", 1),
        ("acme/data `supabase`: the names of columns", 2),
    ];
    assert_eq!(between(&rows), expected);
}
