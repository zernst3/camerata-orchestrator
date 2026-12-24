use camerata_api_types::app_server::Saved;

use super::super::review::test_support::{code, lists, API, WEB};
use super::super::review::RepoCode;
use super::*;

const PACKAGE: &str = r#"{"name": "api", "dependencies": {"express": "4.18.0"}}"#;
const SERVER: &str = "const express = require('express');
const app = express();
app.get('/invoices', (req, res) => res.json([]));
app.patch('/invoices/:id', (req, res) => res.json({}));
app.delete('/invoices/:id', (req, res) => res.json({}));
app.listen(3000);
";
const APP: &str = "export const list = () => fetch('/invoices');
export const change = (id) => fetch(`/invoices/${id}`, { method: 'PATCH' });
export const drop = (id) => fetch(`/invoices/${id}`, { method: 'DELETE' });
export const rate = () => fetch('https://rates.example.com/today');
";

fn entries(what: serde_json::Value) -> Saved<RepoLists> {
    serde_json::from_value(serde_json::json!({ "format": 1, "entries": what })).unwrap()
}

fn call(method: &str, line: usize, address: &str) -> serde_json::Value {
    serde_json::json!({
        "kind": "call", "method": method, "address": address, "base": "same_origin",
        "path": "src/api.js", "line": line, "end_line": line,
        "sends": { "names": [], "all": true }, "reads": { "names": [], "all": true },
    })
}

fn route(method: &str, line: usize, address: &str) -> serde_json::Value {
    serde_json::json!({
        "kind": "route", "method": method, "address": address, "on": "server",
        "path": "server.js", "line": line, "end_line": line,
        "needs": { "names": [], "all": true }, "gives": { "names": [], "all": true },
    })
}

fn checked(calls: Vec<serde_json::Value>, routes: Vec<serde_json::Value>) -> MapCheck {
    let file = |path: &str, text: &str| (path.to_string(), text.to_string());
    let web = [file("src/api.js", APP), file("src/api.py", "x = 1\n")];
    let api = [file("package.json", PACKAGE), file("server.js", SERVER)];
    let lists = BTreeMap::from([
        (WEB.to_string(), entries(calls.into())),
        (API.to_string(), entries(routes.into())),
    ]);
    let code = [(WEB, &web[..]), (API, &api[..])];
    check(&lists, code, HighlightBudget::unhurried())
}

#[test]
fn lists_that_say_what_the_map_reads_are_the_same() {
    let out = checked(
        vec![
            call("GET", 1, "/invoices"),
            call("PATCH", 2, "/invoices/{}"),
            call("DELETE", 3, "/invoices/{}"),
        ],
        vec![
            route("GET", 3, "/invoices"),
            route("PATCH", 4, "/invoices/{}"),
            route("DELETE", 5, "/invoices/{}"),
        ],
    );
    let same = Checked {
        same: 3,
        ..Checked::default()
    };
    // The call to another host is no entry anybody asked for.
    assert_eq!(out.calls, same);
    assert_eq!(out.routes, same);
}

#[test]
fn an_entry_that_is_missing_wrong_or_not_in_the_map_is_named_with_its_place() {
    let mut python = call("GET", 1, "/x");
    python["path"] = serde_json::json!("src/api.py");
    let out = checked(
        vec![
            call("GET", 1, "/invoices"),
            call("PUT", 2, "/invoices/{}"),
            call("GET", 4, "/today"),
            python,
        ],
        vec![
            route("GET", 3, "/invoices"),
            route("PATCH", 4, "/bills/{}"),
            route("GET", 6, "/health"),
        ],
    );
    assert_eq!((out.calls.same, out.calls.not_read), (2, 1));
    let [wrong] = &out.calls.different[..] else {
        panic!("{:?}", out.calls)
    };
    assert_eq!((wrong.repo.as_str(), wrong.place.line), (WEB, 2));
    assert_eq!(wrong.list.method.as_deref(), Some("PUT"));
    assert_eq!(wrong.map.method.as_deref(), Some("PATCH"));
    let lines = |all: &[ReadOnce]| all.iter().map(|o| o.place.line).collect::<Vec<_>>();
    assert_eq!(lines(&out.calls.only_map), [3]);
    assert_eq!(lines(&out.routes.only_map), [5]);
    assert_eq!(lines(&out.routes.only_lists), [6]);
    assert_eq!(
        out.routes.different[0].map.address.as_deref(),
        Some("/invoices/{}")
    );
}

#[test]
fn a_server_the_map_cannot_read_is_counted_as_not_read() {
    // Nothing in this code says which framework it is.
    let code = RepoCode::of_run(code(""));
    let lists = lists(&code, |_, _| {});
    let files = code.iter().map(|c| (c.repo.as_str(), &c.files[..]));
    let out = check(&lists, files, HighlightBudget::unhurried());
    assert_eq!(out.routes.only_lists, []);
    assert_eq!(out.routes.not_read, 6);
}
