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

#[test]
fn past_the_steps_of_a_repository_nothing_is_compared_or_proven() {
    use crate::client_server::limits::MAX_MATCH_STEPS;
    use crate::client_server::matching::fit::{Hole, TooMany, Tree};
    use crate::client_server::matching::groups::{prove, Key};

    let found = held(&[
        ("package.json", r#"{"name":"server","dependencies":{"express":"5"}}"#),
        ("index.ts", "import express from 'express'; const app = express(); app.get('/a', f); app.get('/b', f); app.get('/c', f); app.listen(3001);"),
        ("web/package.json", r#"{"name":"web"}"#),
        ("web/index.ts", "fetch(process.env.U + '/a'); fetch(process.env.U + '/b'); fetch(process.env.U + '/c');"),
    ]);
    let services = &found.servers.services;
    let paths = found
        .app
        .side
        .calls
        .iter()
        .map(|c| c.addresses[0].path.clone())
        .collect();
    let key = Key {
        folder: "web".to_string(),
        base: "U".to_string(),
    };
    let groups = [(key.clone(), paths)].into_iter().collect();
    let trees = [Tree::new(&services[0].routes, true)];
    assert!(prove(&groups, services, &trees, &mut 0).contains_key(&key));
    assert!(prove(&groups, services, &trees, &mut MAX_MATCH_STEPS.clone()).is_empty());
    let path = &found.app.side.calls[0].addresses[0].path;
    let mut spent = MAX_MATCH_STEPS;
    assert_eq!(
        trees[0].routes(path, Hole::One, false, &mut spent),
        Err(TooMany)
    );
}

#[test]
fn a_list_of_rules_without_end_is_taken_as_not_read() {
    let run = |rules: usize| {
        let lines: String = (0..rules).map(|i| format!("/old{i} /new\n")).collect();
        let found = held(&[
            (
                "package.json",
                r#"{"name":"shop","dependencies":{"next":"16"}}"#,
            ),
            ("src/index.ts", "fetch('/api/orders/list');"),
            ("app/api/orders/route.ts", "export function GET() {}"),
            ("public/_redirects", &lines),
        ]);
        (
            found.counts.missing,
            found.counts.not_compared.get(&Reason::Rewritten).copied(),
        )
    };
    assert_eq!(run(1_000), (1, None));
    assert_eq!(run(1_001), (0, Some(1)));
}
