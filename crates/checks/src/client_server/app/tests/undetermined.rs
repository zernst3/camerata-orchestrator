use super::{call, lines, map, one};
use crate::client_server::syntax::DAMAGED;
use crate::client_server::COMPONENT_NOT_READ;

#[test]
fn an_address_from_a_variable_is_said_to_be_unknown() {
    assert_eq!(
        one("export function load(url) { return fetch(url); }"),
        ["a.ts:1 GET run time"]
    );
    assert_eq!(one("fetch(settings.url + path);"), ["a.ts:1 GET run time"]);
    assert_eq!(one("fetch(pick());"), ["a.ts:1 GET run time"]);
    assert_eq!(one("fetch('orders');"), ["a.ts:1 GET run time"]);
}

#[test]
fn a_wrapper_that_changes_its_path_says_so() {
    assert_eq!(
        one("const api = (p) => fetch(p.replace('/v1', '/v2'));\napi('/v1/orders');"),
        ["a.ts:1 GET changed"]
    );
}

#[test]
fn a_variable_that_is_assigned_again_has_no_known_value() {
    assert_eq!(
        one("let url = '/api/a';\nif (x) url = '/api/b';\nfetch(url);"),
        ["a.ts:3 GET run time"]
    );
    assert_eq!(
        one("let url = '/api/a';\nfetch(url);"),
        ["a.ts:2 GET /api/a"]
    );
    // Taken out of a list: which item it is, is not read.
    assert_eq!(
        one("const [url] = pair();\nfetch(url);\nconst { a: [b] } = x;\nfetch(b);\nconst [c] = ['/api/a'];\nfetch(c);"),
        [
            "a.ts:2 GET run time",
            "a.ts:4 GET run time",
            "a.ts:6 GET run time"
        ]
    );
    // An object whose key is written later.
    assert_eq!(
        one("const u = { a: '/api/a' };\nu.a = pick();\nfetch(u.a);"),
        ["a.ts:3 GET run time"]
    );
}

#[test]
fn a_base_address_from_a_setting_is_known_by_its_name() {
    let source = "const API = process.env.API_URL;
const B = import.meta.env.VITE_API_URL ?? 'http://localhost:3001/v1';
const C = process.env.NEXT_PUBLIC_X || '';
const { D } = process.env;
const E = import.meta.env.VITE_E;
fetch(`${API}/orders`);
fetch(`${B}/orders`);
fetch(C + '/orders');
fetch(D + '/orders');
fetch(E + '/orders');
fetch(E);
fetch(`${API}${path}`);
fetch('http://127.0.0.1:8000/orders');
fetch(`http://localhost:${process.env.PORT}/orders`);
fetch(`https://${process.env.HOST}/orders`);
";
    assert_eq!(
        one(source),
        [
            "a.ts:6 GET [API_URL]/orders",
            "a.ts:7 GET [VITE_API_URL=local:3001]/v1/orders",
            "a.ts:8 GET [NEXT_PUBLIC_X]/orders",
            "a.ts:9 GET [D]/orders",
            "a.ts:10 GET [VITE_E]/orders",
            "a.ts:11 GET run time",
            "a.ts:12 GET run time",
            "a.ts:13 GET [local:8000]/orders",
            "a.ts:14 GET [local:?]/orders",
            "a.ts:15 GET [HOST]/orders",
        ]
    );
}

#[test]
fn a_host_put_together_from_parts_never_leaks_into_the_path() {
    let source = "const H = process.env.HOST;
fetch(`https://${H}.example.com/orders`);
fetch(`http://[${H}]:${process.env.PORT}/orders`);
fetch(`${H}:${process.env.PORT}/orders`);
fetch(`http://${H}:3000/orders/${id}`);
fetch(`https://${H}.example.com`);
fetch(`${H}orders`);
";
    assert_eq!(
        one(source),
        [
            "a.ts:2 GET [HOST]/orders",
            "a.ts:3 GET [HOST]/orders",
            "a.ts:4 GET [HOST]/orders",
            "a.ts:5 GET [HOST]/orders/{value}",
            "a.ts:6 GET run time",
            "a.ts:7 GET [HOST]/orders",
        ]
    );
}

#[test]
fn a_setting_from_a_file_that_is_not_read_has_the_same_name_everywhere() {
    let call = "import env from '../env.json';\nfetch(env.api + '/x');\n";
    assert_eq!(
        lines(&[("a/b/c.ts", call), ("a/d/e.ts", call), ("f/g.ts", call)]),
        [
            "a/b/c.ts:2 GET [a/env.json:default.api]/x",
            "a/d/e.ts:2 GET [a/env.json:default.api]/x",
            "f/g.ts:2 GET [env.json:default.api]/x",
        ]
    );
}

#[test]
fn a_method_the_code_chooses_between_is_both_and_a_variable_one_is_unknown() {
    assert_eq!(
        one("fetch('/a/b', { method: isNew ? 'POST' : 'PUT' });"),
        ["a.ts:1 POST|PUT /a/b"]
    );
    assert_eq!(one("fetch('/a/b', { method: m });"), ["a.ts:1 ? /a/b"]);
    assert_eq!(one("fetch('/a/b', options());"), ["a.ts:1 ? /a/b"]);
    assert_eq!(
        one("fetch('/a/b', { ...(s ? { signal: s } : {}) });"),
        ["a.ts:1 GET /a/b"]
    );
    assert_eq!(
        one("fetch('/a/b', { ...(s ? { method: s } : {}) });"),
        ["a.ts:1 ? /a/b"]
    );
}

#[test]
fn an_address_the_code_chooses_between_is_both() {
    assert_eq!(
        one("fetch(mine ? '/api/mine' : '/api/all');"),
        ["a.ts:1 GET /api/mine or /api/all"]
    );
    let nine = "fetch(a ? '/1' : b ? '/2' : c ? '/3' : d ? '/4' : e ? '/5' : f ? '/6' : g ? '/7' : h ? '/8' : '/9');";
    assert_eq!(
        one(nine),
        ["a.ts:1 GET /1 or /2 or /3 or /4 or /5 or /6 or /7 or run time"]
    );
}

#[test]
fn encoded_text_is_compared_decoded_and_a_broken_code_is_said() {
    assert_eq!(one("fetch('/api/a%20b');"), ["a.ts:1 GET /api/a b"]);
    assert_eq!(one("fetch('/api/%zz');"), ["a.ts:1 GET undecodable"]);
}

#[test]
fn a_component_file_is_named_and_not_silent() {
    let map = map(&[
        ("src/App.vue", "<script>fetch('/api/x')</script>"),
        ("src/b.svelte", ""),
        ("src/a.ts", ""),
    ]);
    let unread: Vec<_> = map.unread.into_iter().collect();
    assert_eq!(
        unread,
        [
            ("src/App.vue".to_string(), COMPONENT_NOT_READ),
            ("src/b.svelte".to_string(), COMPONENT_NOT_READ),
        ]
    );
}

#[test]
fn a_damaged_file_is_named_and_its_readable_part_is_kept() {
    let damaged = map(&[("a.ts", "fetch('/api/x');\nconst = = {;\n")]);
    assert_eq!(damaged.unread.get("a.ts"), Some(&DAMAGED));
    assert_eq!(damaged.side.calls.len(), 1);
    let sound = map(&[("a.ts", "fetch('/api/x');\n")]);
    assert!(sound.unread.is_empty());
}

#[test]
fn an_address_in_a_form_that_is_not_read_is_listed_and_a_link_is_not() {
    let source = "const live = new EventSource('/api/live');
navigator.sendBeacon(`/api/beacon/${id}`);
xhr.open('GET', '/api/old');
router.push('/orders');
const nav = { href: '/home', path: '/about' };
if (path === '/api/x') {}
fetch('/api/read');
export const Form = () => <form action=\"/api/form\"><a href=\"/api/page\">x</a></form>;
";
    let map = map(&[("a.tsx", source)]);
    let written: Vec<(u32, &str)> = map
        .side
        .written
        .iter()
        .map(|w| (w.place.line, w.start.as_str()))
        .collect();
    assert_eq!(
        written,
        [
            (1, "/api/live"),
            (2, "/api/beacon/"),
            (3, "/api/old"),
            (8, "/api/form"),
        ]
    );
}

#[test]
fn a_key_in_a_body_is_a_name_and_never_a_value() {
    let call = call(
        "fetch('/api/a', { method: 'POST', body: JSON.stringify({ apiKey: 'sk-live-1234' }) });",
    );
    assert!(!format!("{call:?}").contains("sk-live"));
    assert!(call.sent.names.contains("apiKey"));
}
