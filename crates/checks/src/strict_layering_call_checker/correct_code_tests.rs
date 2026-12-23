//! Calls that ARCH-STRICT-LAYERING-1 calls correct outside the layer are quiet, and a call that
//! reads or writes a table past it is still a defect.

use super::*;

const CONFIG: &str = "version = 1\n[layers]\nhandlers = [\"src/routes/**\"]\n\
    jobs = [\"jobs/**\"]\nservices = [\"src/services/**\"]\n\
    repositories = [\"src/repositories/**\"]\n[db]\nhandles = [\"db\", \"supabase\"]\n\
    allowed_in = [\"repositories\"]\ntx_flow_control_in = [\"services\"]\n";

fn grades(path: &str, content: &str) -> Vec<ViolationGrade> {
    let files = vec![
        (path.to_string(), content.to_string()),
        (
            crate::architecture_config::ARCHITECTURE_CONFIG_PATH.to_string(),
            CONFIG.to_string(),
        ),
    ];
    StrictLayeringCallChecker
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
        "supabase.auth.getClaims()",
        "supabase.storage.from('files').upload(name, file)",
        "supabase.channel('orders')",
        "db.query('select 1')",
        "db.query('SELECT 1;')",
        "db.commit()",
        "db.close()",
    ] {
        let content = format!("export async function h() {{\n  return {body};\n}}\n");
        assert_eq!(grades("src/routes/a.ts", &content), vec![], "{body}");
    }
}

#[test]
fn code_that_is_no_part_of_the_layers_is_quiet() {
    let call = "export async function run() {\n  return db.query('delete from orders');\n}\n";
    for path in [
        "jobs/migrations/001.ts",
        "jobs/scripts/backfill.ts",
        "jobs/seed.ts",
        "src/routes/orders.test.ts",
    ] {
        assert_eq!(grades(path, call), vec![], "{path}");
    }
    let browser =
        "'use client';\nexport function Panel() {\n  return supabase.from('orders').select();\n}\n";
    assert_eq!(grades("src/routes/panel.tsx", browser), vec![]);
}

#[test]
fn a_transaction_opened_outside_the_listed_layers_is_held() {
    let content =
        "export async function h() {\n  return db.transaction((tx) => orders.place(tx));\n}\n";
    assert_eq!(
        grades("src/routes/a.ts", content),
        vec![ViolationGrade::Review]
    );
    assert_eq!(grades("src/services/a.ts", content), vec![]);
}

#[test]
fn a_call_past_the_layer_is_still_a_defect() {
    for (path, body) in [
        ("src/routes/a.ts", "db.query('select * from orders')"),
        ("src/routes/a.ts", "supabase.from('orders').select()"),
        ("jobs/nightly.ts", "db.query('delete from sessions')"),
        // More than a health check, though it starts like one.
        (
            "src/routes/a.ts",
            "db.query('select 1 from orders where id = $1', [id])",
        ),
        ("src/services/a.ts", "db.query('select * from orders')"),
    ] {
        let content = format!("export async function h() {{\n  return {body};\n}}\n");
        assert_eq!(
            grades(path, &content),
            vec![ViolationGrade::Defect],
            "{path}: {body}"
        );
    }
}
