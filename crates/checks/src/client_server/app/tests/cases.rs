//! Made-up apps and what the map must say of each, in the text files of `cases`. The results were
//! judged one by one; they are no copy of what the code happened to say. What is known to be
//! wrong stands under "Wrong today", with what is true.

use super::{line, map};
use crate::client_server::app::AppCall;
use crate::client_server::fields::Fields;
use crate::client_server::Place;
use crate::ends_shared::{assert_apps, assert_rows};

/// ` sends[a b +]`: two names, and there may be more. Nothing when it is known that there is none.
pub(in crate::client_server) fn listed(word: &str, fields: &Fields) -> String {
    let more = (!fields.complete).then_some("+");
    let names: Vec<&str> = fields
        .names
        .iter()
        .map(String::as_str)
        .chain(more)
        .collect();
    if names.is_empty() {
        return String::new();
    }
    format!(" {word}[{}]", names.join(" "))
}

pub(in crate::client_server) fn place(place: &Place) -> String {
    let Place {
        file,
        line,
        end_line,
    } = place;
    if line == end_line {
        format!("{file}:{line}")
    } else {
        format!("{file}:{line}-{end_line}")
    }
}

/// `a.ts:3 POST /v1/a sends[x] reads[y +] through a.ts:1`.
fn whole(call: &AppCall) -> String {
    let start = line(call);
    let (_, rest) = start.split_once(' ').expect("a place first");
    let through = call
        .request
        .as_ref()
        .map_or(String::new(), |r| format!(" through {}", place(r)));
    format!(
        "{} {rest}{}{}{}{through}\n",
        place(&call.place),
        listed("sends", &call.sent),
        listed("asks", &call.query),
        listed("reads", &call.read),
    )
}

/// All the map says of an app.
fn said(files: &[(&str, &str)]) -> String {
    let map = map(files);
    let mut out: String = map.side.calls.iter().map(whole).collect();
    for (kind, count) in &map.side.typed {
        out += &format!("typed {kind:?} {count}\n");
    }
    for written in &map.side.written {
        out += &format!("written {} {}\n", place(&written.place), written.start);
    }
    if map.side.over_limit > 0 {
        out += &format!("over {}\n", map.side.over_limit);
    }
    for (path, why) in &map.unread {
        out += &format!("unread {path}: {why}\n");
    }
    out
}

/// All the map says of one line of code, without the places.
fn in_one_line(code: &str) -> String {
    let said = said(&[("a.ts", code)]);
    let lines: Vec<String> = said
        .lines()
        .map(|l| l.replace("a.ts:1 ", "").replace(" through a.ts:1", ""))
        .collect();
    if lines.is_empty() {
        return "nothing".to_string();
    }
    lines.join("; ")
}

/// The fields that the last call of a file reads.
fn read(path: &str, source: &str) -> String {
    let map = map(&[(path, source)]);
    let last = map.side.calls.last().map(|c| listed("", &c.read));
    match last.unwrap_or_default().trim() {
        "" => "nothing".to_string(),
        fields => fields.trim_matches(['[', ']']).to_string(),
    }
}

#[test]
fn addresses() {
    assert_apps(include_str!("cases/addresses.txt"), said);
    assert_rows(include_str!("cases/addresses_in_one_line.txt"), in_one_line);
}

#[test]
fn forms_of_code() {
    assert_rows(include_str!("cases/forms_of_code.txt"), in_one_line);
}

#[test]
fn files_that_find_each_other() {
    assert_apps(include_str!("cases/files.txt"), said);
    // What a text file of cases cannot show: Windows line ends and a mark at the start.
    let ends = [
        ("a.ts", "import { P } from './p';\r\n\r\nfetch(P);\r\n// x\r\nfetch('/v1/b',\r\n  { method: 'PUT' });\r\n"),
        ("b.ts", "\u{feff}fetch('/v1/c');"),
        ("p.ts", "export const P = '/v1/a';\r\n"),
    ];
    let read = "a.ts:3 GET /v1/a\na.ts:5-6 PUT /v1/b\nb.ts:1 GET /v1/c\n";
    assert_eq!(said(&ends), read);
}

#[test]
fn a_very_long_line_is_read_to_its_end() {
    let filler = "const unused = [1, 2, 3];".repeat(8_000);
    let source = format!("fetch('/v1/a');{filler}fetch('/v1/b');");
    assert_eq!(
        super::one(&source),
        ["a.ts:1 GET /v1/a", "a.ts:1 GET /v1/b"]
    );
}

#[test]
fn libraries() {
    assert_apps(include_str!("cases/libraries.txt"), said);
}

#[test]
fn clients() {
    assert_apps(include_str!("cases/clients.txt"), said);
}

#[test]
fn hooks() {
    assert_apps(include_str!("cases/hooks.txt"), said);
}

#[test]
fn other_calls() {
    assert_apps(include_str!("cases/other_calls.txt"), said);
}

#[test]
fn settings_that_are_held_by_a_name() {
    assert_rows(include_str!("cases/held_settings.txt"), |code| {
        let made = if code.contains("const o = ") {
            ""
        } else {
            "const o = { method: 'POST' };"
        };
        // `<any>o` is no element of a page.
        let path = if code.contains("/>") || code.contains("</") {
            "a.tsx"
        } else {
            "a.ts"
        };
        let map = map(&[(path, &format!("{code} {made} fetch('/v1/a', o);"))]);
        let call = map.side.calls.last().expect("a call");
        let method = call.methods.as_ref().map_or("?".into(), |m| m.join("|"));
        let body = if call.sent.complete { "" } else { " body" };
        format!("{method}{body}")
    });
}

#[test]
fn a_fetch_that_may_be_replaced() {
    assert_rows(include_str!("cases/replaced_fetch.txt"), |setup| {
        let map = map(&[("a.ts", "fetch('/api/a');"), ("setup.ts", setup)]);
        match line(&map.side.calls[0]).as_str() {
            "a.ts:1 GET /api/a" => "as written".to_string(),
            "a.ts:1 ? changed" => "changed".to_string(),
            other => other.to_string(),
        }
    });
}

#[test]
fn fields_that_are_read_from_an_answer() {
    assert_rows(include_str!("cases/read_from_fetch.txt"), |code| {
        let start = "async function f() { const res = await fetch('/api/x');";
        let path = if code.contains("</") { "a.tsx" } else { "a.ts" };
        read(path, &format!("{start} {code} }}"))
    });
    assert_rows(include_str!("cases/read_from_axios.txt"), |code| {
        let start = "import axios from 'axios'; async function f() {";
        read("a.ts", &format!("{start} {code} }}"))
    });
    assert_rows(include_str!("cases/read_from_swr.txt"), |code| {
        let start = "import useSWR from 'swr'; import useSWRMutation from 'swr/mutation';
            import useSWRImmutable from 'swr/immutable';
            const get = (u) => fetch(u).then((r) => r.json());";
        read("a.tsx", &format!("{start} function P() {{ {code} }}"))
    });
}

#[test]
fn settings_of_swr() {
    assert_rows(include_str!("cases/settings_of_swr.txt"), |settings| {
        let (own, all) = match settings {
            "none" => (String::new(), String::new()),
            all if all.contains("SWRConfig") => (String::new(), format!("const D = () => {all};")),
            own => (format!(", {own}"), String::new()),
        };
        let source = format!(
            "import useSWR, {{ SWRConfig }} from 'swr';
             const f = (u) => fetch(u).then((r) => r.json());
             function C() {{ const {{ data }} = useSWR('/v1/a', f{own}); return data.x; }} {all}"
        );
        read("a.tsx", &source)
    });
}
