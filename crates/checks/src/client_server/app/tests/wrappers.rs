use super::{lines, map, one};

#[test]
fn a_wrapper_in_the_same_file_makes_the_caller_the_call() {
    let source = "async function api(path, options = {}) {
  const res = await fetch(`/api${path}`, { ...options, headers: {} });
  return res.json();
}
api('/orders');
api('/orders', { method: 'POST', body: '{}' });
";
    assert_eq!(
        one(source),
        ["a.ts:5 GET /api/orders", "a.ts:6 POST /api/orders"]
    );
    let map = map(&[("a.ts", source)]);
    let request = map.side.calls[0].request.as_ref().map(|p| p.line);
    assert_eq!(request, Some(2), "the request inside the wrapper is named");
}

#[test]
fn a_wrapper_behind_an_alias_in_another_file_is_followed() {
    let files = [
        (
            "tsconfig.json",
            r#"{ // the alias
              "compilerOptions": { "paths": { "@/*": ["./src/*"], } } }"#,
        ),
        (
            "src/lib/api.ts",
            "const BASE = '/api';\nexport default async function request(method: string, url: string) {\n  return fetch(BASE + url, { method });\n}\n",
        ),
        ("src/lib/index.ts", "export { default as request } from './api';\n"),
        ("src/lib/all.ts", "export * from './index';\n"),
        (
            "src/page.ts",
            "import { request } from '@/lib/all';\nrequest('DELETE', '/orders/7');\n",
        ),
    ];
    assert_eq!(lines(&files), ["src/page.ts:2 DELETE /api/orders/7"]);
}

#[test]
fn an_object_of_methods_gives_each_its_own() {
    let source = "const send = (method, path, body) =>
  fetch('/api' + path, { method, body: JSON.stringify(body) });
export const api = {
  get: (path) => send('GET', path),
  post(path, body) { return send('POST', path, body); },
  orders: { list: () => send('GET', '/orders/list') },
};
api.get('/a');
api.post('/b', { x: 1 });
api.orders.list();
";
    assert_eq!(
        one(source),
        [
            "a.ts:6 GET /api/orders/list",
            "a.ts:8 GET /api/a",
            "a.ts:9 POST /api/b",
        ]
    );
}

#[test]
fn a_wrapper_class_and_its_base_class_are_followed() {
    let source = "class Base {
  prefix = '/api';
  request(path, init) { return fetch(this.prefix + path, init); }
}
class Client extends Base {
  get(path) { return this.request(path, { method: 'GET' }); }
  save(path, body) { return this.request(path, { method: 'PUT', body }); }
}
const client = new Client();
client.get('/orders');
new Client().save('/orders/1', x);
";
    assert_eq!(
        one(source),
        ["a.ts:10 GET /api/orders", "a.ts:11 PUT /api/orders/1"]
    );
}

#[test]
fn a_field_set_in_the_constructor_is_a_setting_and_no_guess() {
    let source = "class Client {
  base = '/api';
  constructor(base) { this.base = base; }
  get(path) { return fetch(`${this.base}${path}`); }
}
new Client('/v2').get('/orders');
";
    assert_eq!(one(source), ["a.ts:6 GET [a.ts:this.base]/orders"]);
}

#[test]
fn a_client_made_by_a_function_is_followed() {
    let source = "function createApi() {
  const get = (path) => fetch('/api' + path);
  return { get, del: (path) => fetch('/api' + path, { method: 'DELETE' }) };
}
const api = createApi();
api.get('/a');
api.del('/b');
";
    assert_eq!(one(source), ["a.ts:6 GET /api/a", "a.ts:7 DELETE /api/b"]);
}

#[test]
fn a_wrapper_of_a_wrapper_is_followed_three_deep_and_no_further() {
    let source = "const a = (p) => fetch('/api' + p);
const b = (p) => a('/v1' + p);
const c = (p) => b('/shop' + p);
c('/orders');
";
    assert_eq!(one(source), ["a.ts:4 GET /api/v1/shop/orders"]);
    let deeper = "const a = (p) => fetch('/api' + p);
const b = (p) => a('/v1' + p);
const c = (p) => b('/shop' + p);
const d = (p) => c('/x' + p);
d('/orders');
";
    // The fourth is not followed: its address keeps the hole, and the text in front of it.
    assert_eq!(one(deeper), ["a.ts:4 GET /api/v1/shop/x{value}"]);
}

#[test]
fn a_value_in_a_path_does_not_make_a_function_a_wrapper() {
    let source = "export function getOrder(id) { return fetch(`/api/orders/${id}`); }
getOrder(order.id);
getOrder(other.id);
";
    // One request, reported where it is written.
    assert_eq!(one(source), ["a.ts:1 GET /api/orders/{value}"]);
    let word = "export function load(name) { return fetch(`/api/${name}`); }
load('orders');
load(`invoices/${x.id}`);
load(x.name);
";
    assert_eq!(
        one(word),
        [
            "a.ts:1 GET /api/{value}",
            "a.ts:2 GET /api/orders",
            "a.ts:3 GET /api/invoices/{value}",
        ]
    );
}

#[test]
fn the_method_of_a_caller_wins_over_the_one_it_replaces() {
    let source = "const a = (p, o) => fetch(p, { method: 'POST', ...o });
const b = (p, o) => fetch(p, { ...o, method: 'POST' });
const c = (p, { method = 'PATCH' } = {}) => fetch(p, { method });
a('/x/1', { method: 'PUT' });
a('/x/2');
b('/x/3', { method: 'PUT' });
c('/x/4');
c('/x/5', { method: 'DELETE' });
";
    assert_eq!(
        one(source),
        [
            "a.ts:4 PUT /x/1",
            "a.ts:5 POST /x/2",
            "a.ts:6 POST /x/3",
            "a.ts:7 PATCH /x/4",
            "a.ts:8 DELETE /x/5",
        ]
    );
}

#[test]
fn a_wrapper_from_a_workspace_package_is_followed() {
    let files = [
        (
            "package.json",
            r#"{ "workspaces": ["packages/*", "apps/*"] }"#,
        ),
        (
            "packages/client/package.json",
            r#"{ "name": "@acme/client", "main": "src/index.ts" }"#,
        ),
        (
            "packages/client/src/index.ts",
            "export const call = (path: string) => fetch('/api' + path);\n",
        ),
        ("apps/web/package.json", r#"{ "name": "web" }"#),
        (
            "apps/web/src/page.ts",
            "import { call } from '@acme/client';\ncall('/orders');\n",
        ),
    ];
    assert_eq!(lines(&files), ["apps/web/src/page.ts:2 GET /api/orders"]);
}

#[test]
fn arguments_handed_on_as_a_list_keep_their_places() {
    let source = "const api = (method, url, data) => axios({ url: `/api${url}`, method, data });
export default { get: (...args) => api('get', ...args), put: (...args) => api('put', ...args) };
";
    let files = [
        ("api.ts", format!("import axios from 'axios';\n{source}")),
        (
            "page.ts",
            "import api from './api';\napi.get('/orders');\napi.put('/orders/1', { a: 1 });\n"
                .to_string(),
        ),
    ];
    let files: Vec<(&str, &str)> = files.iter().map(|(p, s)| (*p, s.as_str())).collect();
    assert_eq!(
        lines(&files),
        ["page.ts:2 GET /api/orders", "page.ts:3 PUT /api/orders/1"]
    );
    // The address may be the second of the list.
    assert_eq!(
        one(
            "const api = (m, headers, u) => fetch(u, { method: m, headers });
const put = (...args) => api('PUT', ...args);
put({}, '/orders/1');"
        ),
        ["a.ts:3 PUT /orders/1"]
    );
    // A list that is built elsewhere shows no place.
    assert_eq!(
        one("const api = (m, u) => fetch(u, { method: m });\napi('GET', ...pick());"),
        ["a.ts:2 GET run time"]
    );
}

#[test]
fn a_function_react_keeps_is_the_function() {
    let hook = |name: &str| {
        one(&format!(
            "import {{ useCallback }} from 'react';
import {{ other }} from 'elsewhere';
function useApi() {{ return {{ get: {name}(async (url) => fetch('/api' + url), []) }}; }}
function Page() {{ const {{ get }} = useApi(); get('/orders'); }}"
        ))
    };
    assert_eq!(hook("useCallback"), ["a.ts:4 GET /api/orders"]);
    assert_eq!(hook("other"), ["a.ts:3 GET /api{value}"]);
}

#[test]
fn options_a_caller_hands_on_only_add_a_base_when_they_hold_one() {
    let source = "import axios from 'axios';
const get = (url, options) => axios.get(url, { ...options });
get('/api/a');
get('/api/b', { signal });
get('/b/c', { baseURL: '/api' });
get('/api/d', pick());
";
    assert_eq!(
        one(source),
        [
            "a.ts:3 GET /api/a",
            "a.ts:4 GET /api/b",
            "a.ts:5 GET /api/b/c",
            "a.ts:6 GET run time",
        ]
    );
}

#[test]
fn a_helper_that_adds_a_query_or_takes_off_a_slash_is_no_change() {
    let source = "function withQuery(path, q) { return q ? `${path}?${q}` : path; }
const join = (a, b) => `${a.replace(/\\/+$/, '')}/${b.replace(/^\\/+/, '')}`;
const get = (path, q) => fetch(withQuery(path, q));
get('/api/orders', s);
fetch(join('/api/', '/orders'));
const cut = (path) => fetch(path.replace(/^\\/v1/, ''));
cut('/v1/orders');
";
    assert_eq!(
        one(source),
        [
            "a.ts:4 GET /api/orders",
            "a.ts:5 GET /api/orders",
            "a.ts:6 GET changed",
        ]
    );
}
