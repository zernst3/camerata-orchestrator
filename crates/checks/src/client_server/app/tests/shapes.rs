use super::{lines, map, one};
use crate::client_server::app::Typed;

#[test]
fn fetch_with_its_method_on_the_same_line_or_the_next_is_read() {
    assert_eq!(one("fetch('/api/orders');"), ["a.ts:1 GET /api/orders"]);
    assert_eq!(
        one("await fetch('/api/orders', { method: 'POST' });"),
        ["a.ts:1 POST /api/orders"]
    );
    assert_eq!(
        one("await fetch('/api/orders', {\n  headers: {},\n  method: \"post\",\n});"),
        ["a.ts:1 POST /api/orders"]
    );
    assert_eq!(
        one("window.fetch('/a/b');\nglobalThis.fetch('/a/c');\nself.fetch('/a/d');"),
        ["a.ts:1 GET /a/b", "a.ts:2 GET /a/c", "a.ts:3 GET /a/d"]
    );
}

#[test]
fn a_function_that_is_only_called_fetch_is_no_request() {
    assert_eq!(
        one("function fetch(x: string) { return x; }\nfetch('/api/orders');"),
        [""; 0]
    );
    assert_eq!(
        one("import { fetch } from './mine';\nfetch('/api/orders');"),
        [""; 0]
    );
    assert_eq!(
        one("// fetch('/api/orders')\nconst s = \"fetch('/x')\";"),
        [""; 0]
    );
}

#[test]
fn a_fetch_package_is_read_and_another_package_is_not() {
    assert_eq!(
        one("import nodeFetch from 'node-fetch';\nnodeFetch('/api/a');"),
        ["a.ts:2 GET /api/a"]
    );
    assert_eq!(
        one("import nodeFetch from 'fetch-of-sticks';\nnodeFetch('/api/a');"),
        [""; 0]
    );
}

#[test]
fn a_template_is_text_with_holes() {
    assert_eq!(
        one("function f(order) { fetch(`/api/orders/${order.id}/lines?page=${order.p}`); }"),
        ["a.ts:1 GET /api/orders/{value}/lines"]
    );
    assert_eq!(
        one("export const f = (q) => fetch('/api/orders' + '/' + q.id + '/lines');"),
        ["a.ts:1 GET /api/orders/{value}/lines"]
    );
    assert_eq!(
        one("export const f = (q) => fetch(['/api', 'orders', q.id].join('/'));"),
        ["a.ts:1 GET /api/orders/{value}"]
    );
}

#[test]
fn a_request_object_is_read_where_it_is_made() {
    assert_eq!(
        one("const r = new Request('/api/a', { method: 'PUT' });\nfetch(r);"),
        ["a.ts:2 PUT /api/a"]
    );
    // Made and never sent: no call.
    assert_eq!(
        one("const r = new Request('/api/a', { method: 'PUT' });"),
        [""; 0]
    );
}

#[test]
fn a_url_object_keeps_its_path() {
    assert_eq!(
        one("const u = new URL('/api/a?x=1', window.location.origin);\nfetch(u.toString());"),
        ["a.ts:2 GET /api/a"]
    );
    assert_eq!(
        one("fetch(new URL('/api/a', 'https://shop.example.com/old/path'));"),
        ["a.ts:1 GET [//shop.example.com]/api/a"]
    );
}

#[test]
fn constants_and_helpers_are_followed_across_files() {
    let files = [
        (
            "src/routes.ts",
            "export const API = '/api';\nexport const PATHS = { list: `${API}/orders`, one: (id: string) => `${API}/orders/${id}` };\nexport enum E { Bin = '/api/bin' }\n",
        ),
        (
            "src/page.ts",
            "import { PATHS, E } from './routes.js';\nfetch(PATHS.list);\nfetch(PATHS.one('7'));\nfetch(PATHS.one(x.id));\nfetch(E.Bin);\n",
        ),
    ];
    assert_eq!(
        lines(&files),
        [
            "src/page.ts:2 GET /api/orders",
            "src/page.ts:3 GET /api/orders/7",
            "src/page.ts:4 GET /api/orders/{value}",
            "src/page.ts:5 GET /api/bin",
        ]
    );
}

#[test]
fn axios_is_read_in_every_form() {
    let source = "import axios from 'axios';
axios.get('/api/a', { params: { page: 1 } });
axios.post('/api/a', { name: 'x' });
axios.delete('/api/a/1');
axios({ url: '/api/b', method: 'patch', data: { a: 1 } });
axios('/api/c');
axios.request({ url: '/api/d', method: 'PUT' });
axios.isAxiosError(e);
other.get('/api/e');
";
    assert_eq!(
        one(source),
        [
            "a.ts:2 GET /api/a",
            "a.ts:3 POST /api/a",
            "a.ts:4 DELETE /api/a/1",
            "a.ts:5 PATCH /api/b",
            "a.ts:6 GET /api/c",
            "a.ts:7 PUT /api/d",
        ]
    );
}

#[test]
fn an_axios_instance_adds_its_base_address_from_another_file() {
    let files = [
        (
            "src/lib/http.ts",
            "import axios from 'axios';\nexport const http = axios.create({ baseURL: '/api/v1/' });\n",
        ),
        (
            "src/page.ts",
            "import { http } from './lib/http';\nhttp.get('/orders');\nhttp.post('orders', {});\nhttp.get('https://pay.example.com/x');\n",
        ),
    ];
    assert_eq!(
        lines(&files),
        [
            "src/page.ts:2 GET /api/v1/orders",
            "src/page.ts:3 POST /api/v1/orders",
            "src/page.ts:4 GET [//pay.example.com]/x",
        ]
    );
}

#[test]
fn a_default_base_address_is_added() {
    assert_eq!(
        one("import axios from 'axios';\naxios.defaults.baseURL = '/api';\naxios.get('/orders');"),
        ["a.ts:3 GET /api/orders"]
    );
    // Two values: the code does not show which one holds.
    assert_eq!(
        one("import axios from 'axios';\naxios.defaults.baseURL = '/a';\naxios.defaults.baseURL = '/b';\naxios.get('/orders');"),
        ["a.ts:4 GET run time"]
    );
}

#[test]
fn an_interceptor_that_writes_the_address_makes_it_unknown() {
    let with = |body: &str| {
        one(&format!(
            "import axios from 'axios';\nconst api = axios.create({{ baseURL: '/api' }});\napi.interceptors.request.use((config) => {{ {body} return config; }});\napi.get('/orders');"
        ))
    };
    assert_eq!(
        with("config.url = '/v2' + config.url;"),
        ["a.ts:4 GET changed"]
    );
    // The common one: it only adds a header.
    assert_eq!(
        with("config.headers.Authorization = token(config.url);"),
        ["a.ts:4 GET /api/orders"]
    );
    assert_eq!(
        with("const url = new URL(config.url, location.href); log({ url: config.url });"),
        ["a.ts:4 GET /api/orders"]
    );
    assert_eq!(
        with("return { ...config, baseURL: pick() };"),
        ["a.ts:4 GET changed"]
    );
    // Handed to a function: that one decides, and one that is not shown may do anything.
    // That includes the method.
    assert_eq!(with("sign(config);"), ["a.ts:4 ? changed"]);
    assert_eq!(
        with("const sign = (c) => { c.headers.a = 1; }; sign(config);"),
        ["a.ts:4 GET /api/orders"]
    );
    assert_eq!(
        with("const sign = (c) => { c.url = '/x'; }; sign(config);"),
        ["a.ts:4 GET changed"]
    );
}

#[test]
fn an_interceptor_changes_its_own_client_and_no_other() {
    let source = "import axios from 'axios';
const signed = axios.create({ baseURL: '/api' });
const plain = axios.create({ baseURL: '/api' });
axios.interceptors.request.use((c) => { c.url = '/v2' + c.url; return c; });
signed.interceptors.request.use((c) => { c.url = '/v2' + c.url; return c; });
axios.get('/a');
signed.get('/b');
plain.get('/c');
fetch('/api/d');
";
    assert_eq!(
        one(source),
        [
            "a.ts:6 GET changed",
            "a.ts:7 GET changed",
            "a.ts:8 GET /api/c",
            "a.ts:9 GET /api/d",
        ]
    );
}

#[test]
fn an_instance_made_beside_a_library_default_has_no_known_base() {
    let source = "import axios from 'axios';
axios.defaults.baseURL = '/api';
const bare = axios.create({ timeout: 1 });
const own = axios.create({ baseURL: '/v1' });
bare.get('/a');
own.get('/b');
";
    assert_eq!(one(source), ["a.ts:5 GET run time", "a.ts:6 GET /v1/b"]);
}

#[test]
fn ky_ofetch_and_got_are_read() {
    let source = "import ky from 'ky';
import { ofetch } from 'ofetch';
import got from 'got';
const a = ky.create({ prefixUrl: '/api' });
const b = ky.create({ prefix: '/api' });
const c = ky.create({ baseUrl: '/api/v2/' });
const d = ofetch.create({ baseURL: '/api' });
a.get('orders');
b.post('orders', { json: { a: 1 } });
c.get('/orders');
c.get('orders');
d('/orders', { method: 'DELETE' });
got.put('https://x.example.com/y');
ky.extend({});
";
    assert_eq!(
        one(source),
        [
            "a.ts:8 GET /api/orders",
            "a.ts:9 POST /api/orders",
            // `baseUrl` follows the rules of a link: a leading slash starts at the root.
            "a.ts:10 GET /orders",
            "a.ts:11 GET /api/v2/orders",
            "a.ts:12 DELETE /api/orders",
            "a.ts:13 PUT [//x.example.com]/y",
        ]
    );
}

#[test]
fn a_supabase_function_call_is_read_by_its_name() {
    let source = "supabase.functions.invoke('send-invoice', { body: { id: 1 } });
createClient().functions.invoke('hello', { method: 'GET' });
supabase.rpc('invoke');
bus.invoke('x');
";
    assert_eq!(
        one(source),
        [
            "a.ts:1 POST [function]/send-invoice",
            "a.ts:2 GET [function]/hello",
        ]
    );
}

#[test]
fn swr_with_a_fetcher_of_the_repository_is_one_call_for_each_key() {
    let files = [
        (
            "src/fetcher.ts",
            "export const fetcher = (url: string) => fetch(url).then((r) => r.json());\n",
        ),
        (
            "src/page.tsx",
            "import useSWR from 'swr';\nimport { fetcher } from './fetcher';\nexport function P({ id }) {\n  const a = useSWR('/api/orders', fetcher);\n  const b = useSWR(id ? `/api/orders/${id}` : null, fetcher);\n  const c = useSWR('/api/x', (u) => fetch(u));\n}\n",
        ),
    ];
    assert_eq!(
        lines(&files),
        [
            "src/page.tsx:4 GET /api/orders",
            "src/page.tsx:5 GET /api/orders/{value}",
            "src/page.tsx:6 GET /api/x",
        ]
    );
    // A hook of the same name from elsewhere calls nothing we know.
    assert_eq!(
        one("import useSWR from './mine';\nconst f = (u) => fetch(u);\nuseSWR('/api/x', f);"),
        ["a.ts:2 GET run time"]
    );
}

#[test]
fn typed_calls_are_counted_and_not_listed() {
    let source = "import createClient from 'openapi-fetch';
import { hc } from 'hono/client';
import { createTRPCReact } from '@trpc/react-query';
import { save } from './actions';
const client = createClient();
const rpc = hc('/');
const trpc = createTRPCReact();
client.GET('/orders');
rpc.api.orders.$get();
rpc.api.orders[':id'].$get();
trpc.orders.list.useQuery();
save({ a: 1 });
db.orders.query('/orders');
";
    let map = map(&[
        ("src/a.ts", source),
        (
            "src/actions.ts",
            "'use server';\nexport async function save(x) { return x; }\n",
        ),
    ]);
    let counted: Vec<(Typed, usize)> = map.side.typed.into_iter().collect();
    assert_eq!(
        counted,
        [
            (Typed::Generated, 1),
            (Typed::Hono, 2),
            (Typed::Trpc, 1),
            (Typed::ServerAction, 1),
        ]
    );
    assert!(map.side.calls.is_empty(), "{:?}", map.side.calls);
}

#[test]
fn test_code_and_built_code_make_no_calls() {
    let source = "fetch('/api/orders');";
    assert_eq!(
        lines(&[
            ("src/a.test.ts", source),
            ("tests/b.ts", source),
            ("dist/c.js", source),
            ("src/d.ts", source),
        ]),
        ["src/d.ts:1 GET /api/orders"]
    );
}
