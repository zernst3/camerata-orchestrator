//! The work of the matching is counted in steps and grows with the code and not faster.

use std::fmt::Write;

use super::held;
use crate::client_server::matching::Reason;

fn steps(calls: usize, routes: usize) -> u64 {
    let mut server = "import express from 'express'; const app = express();\n".to_string();
    for i in 0..routes {
        let _ = writeln!(server, "app.get('/api/r{}/part{i}/:id', f);", i % 50);
    }
    server.push_str("app.listen(3001);\n");
    let mut page = String::new();
    for i in 0..calls {
        let at = i % routes;
        let _ = writeln!(
            page,
            "fetch(process.env.API_URL + `/api/r{}/part{at}/${{id}}`);",
            at % 50
        );
    }
    let found = held(&[
        (
            "web/package.json",
            r#"{"name":"web","dependencies":{"react":"19"}}"#,
        ),
        ("web/src/index.ts", &page),
        (
            "server/package.json",
            r#"{"name":"server","dependencies":{"express":"5"}}"#,
        ),
        ("server/index.ts", &server),
    ]);
    assert_eq!(found.counts.compared, calls, "{:?}", found.counts);
    found.steps
}

#[test]
fn ten_thousand_calls_to_five_thousand_addresses_take_steps_for_each_call_only() {
    let small = steps(1_000, 500);
    let large = steps(10_000, 5_000);
    assert!(large <= small * 12, "{small} steps, then {large}");
}

#[test]
fn a_call_that_fits_too_much_is_counted_and_not_followed() {
    let mut files: Vec<(String, String)> = vec![
        (
            "package.json".into(),
            r#"{"name":"shop","dependencies":{"next":"16"}}"#.into(),
        ),
        (
            "src/index.ts".into(),
            "fetch(`/api/${a}/${b}/${c}`); fetch('/api/x1');".into(),
        ),
    ];
    for i in 0..1_500 {
        files.push((
            format!("app/api/x{i}/route.ts"),
            "export function GET() {}".into(),
        ));
    }
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(p, c)| (p.as_str(), c.as_str()))
        .collect();
    let found = held(&files);
    assert_eq!(
        found.counts.not_compared.get(&Reason::TooManySteps),
        Some(&1)
    );
    assert_eq!(found.counts.compared, 1);
}
