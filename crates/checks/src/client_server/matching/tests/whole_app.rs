//! One change on one side of an app of more than 10,000 lines, in ten places each: every change
//! is found and nothing else is (the PO's proof points on #1640).

use std::fmt::Write;

use super::{fields_off, held};
use crate::client_server::matching::Outcome;

/// The parts of the app. Each has its own shape.
const PARTS: usize = 40;

#[derive(Clone, Copy, PartialEq)]
enum Change {
    None,
    Address,
    Method,
    FieldDropped,
    FieldNeeded,
}

/// The change is made in every fourth part, so in ten places.
fn is_changed(part: usize, change: Change, wanted: Change) -> bool {
    change == wanted && part % 4 == 0
}

fn filler(name: &str, lines: usize) -> String {
    let mut out = String::new();
    for i in 0..lines {
        let _ = writeln!(
            out,
            "export function {name}{i}(value) {{ return value + {i}; }}"
        );
    }
    out
}

fn route(part: usize, change: Change) -> String {
    let name = if is_changed(part, change, Change::Method) {
        "PUT"
    } else {
        "POST"
    };
    let guard = if is_changed(part, change, Change::FieldNeeded) {
        "  if (!body.extra) return Response.json({ error: 'extra' }, { status: 400 });\n"
    } else {
        ""
    };
    let gives = if is_changed(part, change, Change::FieldDropped) {
        "sum"
    } else {
        "total"
    };
    format!(
        "{}export async function {name}(request) {{
  const body = await request.json();
  if (!body.name) return Response.json({{ error: 'name' }}, {{ status: 400 }});
{guard}  return Response.json({{ id: 1, {gives}: 2 }});
}}\n",
        filler("check", 120)
    )
}

fn page(part: usize, change: Change) -> String {
    let path = if is_changed(part, change, Change::Address) {
        format!("/api/part{part}/item")
    } else {
        format!("/api/part{part}/items")
    };
    let body = "{ name }";
    let call = match part % 8 {
        0 => format!("  const answer = await fetch('{path}', {{ method: 'POST', body: JSON.stringify({body}) }});\n  const data = await answer.json();"),
        4 => format!("  const {{ data }} = await axios.post('{path}', {body});"),
        2 => format!("  const data = await post('{path}', {body});"),
        _ => format!("  // The address below is right, checked by hand.\n  const answer = await fetch(`{path}`, {{\n    method: 'POST',\n    body: JSON.stringify({body}),\n  }});\n  if (!answer.ok) throw new Error('no');\n  const data = await answer.json();"),
    };
    format!(
        "import axios from 'axios';\nimport {{ post }} from '../lib/post';\n{}export async function save{part}(name) {{\n{call}\n  return data.total;\n}}\n",
        filler("show", 140)
    )
}

fn app(change: Change) -> (Vec<(String, String)>, usize) {
    let mut files = vec![
        ("package.json".to_string(), r#"{"name":"shop","dependencies":{"next":"16","axios":"1"}}"#.to_string()),
        ("src/lib/post.ts".to_string(), "export async function post(path, body) {\n  const answer = await fetch(path, { method: 'POST', body: JSON.stringify(body) });\n  return answer.json();\n}\n".to_string()),
    ];
    let mut start = String::new();
    for part in 0..PARTS {
        files.push((format!("src/parts/part{part}.ts"), page(part, change)));
        files.push((
            format!("app/api/part{part}/items/route.ts"),
            route(part, change),
        ));
        let _ = writeln!(start, "import {{ save{part} }} from './parts/part{part}';");
    }
    files.push(("src/index.ts".to_string(), start));
    let lines = files.iter().map(|(_, text)| text.lines().count()).sum();
    (files, lines)
}

/// Missing addresses, wrong methods and fields that are off.
fn found(change: Change) -> (usize, usize, Vec<String>) {
    let (files, lines) = app(change);
    assert!(lines > 10_000, "{lines} lines");
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(p, c)| (p.as_str(), c.as_str()))
        .collect();
    let found = held(&files);
    assert_eq!(found.counts.found, PARTS);
    assert!(found.counts.not_compared.is_empty(), "{:?}", found.counts);
    for result in &found.results {
        let file = &found.app.side.calls[result.call].place.file;
        let part: usize = file
            .trim_start_matches("src/parts/part")
            .trim_end_matches(".ts")
            .parse()
            .unwrap();
        if matches!(
            result.outcome,
            Outcome::Missing { .. } | Outcome::WrongMethod { .. }
        ) {
            assert_eq!(part % 4, 0, "{file}");
        }
    }
    (
        found.counts.missing,
        found.counts.wrong_method,
        fields_off(&found),
    )
}

#[test]
fn every_change_on_one_side_is_found_and_nothing_else() {
    assert_eq!(found(Change::None), (0, 0, vec![]));
    assert_eq!(found(Change::Address), (10, 0, vec![]));
    assert_eq!(found(Change::Method), (0, 10, vec![]));
    assert_eq!(
        found(Change::FieldDropped),
        (0, 0, vec!["reads total".to_string(); 10])
    );
    assert_eq!(
        found(Change::FieldNeeded),
        (0, 0, vec!["needs extra".to_string(); 10])
    );
}
