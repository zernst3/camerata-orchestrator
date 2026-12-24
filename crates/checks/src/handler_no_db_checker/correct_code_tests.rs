//! Handler calls that ARCH-STRICT-LAYERING-1 calls correct are quiet, too little code is held,
//! and a handler that goes around the layer of its app is still a defect.

use super::*;

/// A layer with `calls` database calls, and a route with `body`.
fn grades(calls: usize, path: &str, body: &str) -> Vec<ViolationGrade> {
    let repository: String = (0..calls)
        .map(|n| format!("export const q{n} = () => db.query('select * from t{n}');\n"))
        .collect();
    let files = vec![
        ("src/repositories/orders.ts".to_string(), repository),
        (
            path.to_string(),
            format!("router.get('/orders', async (req, res) => {{\n  {body};\n}});\n"),
        ),
    ];
    HandlerNoDbChecker
        .check(&RepoView {
            spec: "test/repo",
            files: &files,
            highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
        })
        .into_iter()
        .map(|v| v.grade)
        .collect()
}

#[test]
fn calls_that_touch_no_table_are_quiet() {
    for body in [
        "db.transaction((t) => orders.place(t, req.body))",
        "db.query('select 1')",
        "tx.send(event)",
        "executor.submit(job)",
        "pool.release(conn)",
    ] {
        assert_eq!(grades(9, "src/routes/orders.ts", body), vec![], "{body}");
    }
}

#[test]
fn scripts_and_tests_are_quiet() {
    let body = "res.json(await db.query('select * from orders'))";
    assert_eq!(grades(9, "scripts/preview.ts", body), vec![]);
    assert_eq!(grades(9, "src/routes/orders.test.ts", body), vec![]);
}

#[test]
fn too_little_code_is_held_and_enough_is_a_defect() {
    let body = "res.json(await db.query('select * from orders'))";
    assert_eq!(
        grades(3, "src/routes/a.ts", body),
        vec![ViolationGrade::Review]
    );
    assert_eq!(
        grades(9, "src/routes/a.ts", body),
        vec![ViolationGrade::Defect]
    );
    // More than a health check, though it starts like one.
    let body = "res.json(await db.query('select 1 from orders where id = $1', [id]))";
    assert_eq!(
        grades(9, "src/routes/a.ts", body),
        vec![ViolationGrade::Defect]
    );
}
