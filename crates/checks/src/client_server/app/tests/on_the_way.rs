//! Everything between a call and the server that may change the address, the method or the
//! fields. One test for each way, each with a twin that looks the same and changes nothing: the
//! list of ways is in section 2.5 of `docs/design/2026-12-22_client-server-contract.md`. A way
//! that is not followed is "not shown" and never "unchanged".

use super::clients::shown;
use super::fields::list;
use super::{call, lines, one};

const AXIOS: &str = "import axios from 'axios';\n";
/// What the call says when nothing changes it.
const PLAIN: &str = "POST /api/a sent:a query:p read:firstName";
/// What is left of it when everything may be changed.
const NOTHING: &str = "? changed sent: + query: + read: +";

/// The only call of the files, with everything the map says about it.
fn all(files: &[(&str, &str)]) -> String {
    let mut calls = super::map(files).side.calls;
    // `src/setup.ts` may send requests of its own.
    calls.retain(|c| c.place.file != "src/setup.ts");
    assert_eq!(calls.len(), 1, "{calls:?}");
    let call = &calls[0];
    let line = super::line(call);
    let address = line.split_once(' ').map_or("", |(_, rest)| rest);
    format!(
        "{address} sent:{} query:{} read:{}",
        list(&call.sent),
        list(&call.query),
        list(&call.read)
    )
}

/// One client, `setup` behind it and one call.
fn with(setup: &str) -> String {
    all(&[("a.tsx", &client(setup))])
}

fn client(setup: &str) -> String {
    format!(
        "{AXIOS}const api = axios.create({{ baseURL: '/api' }});\n{setup}\n\
         export async function load() {{\n\
         const {{ data }} = await api.post('/a', {{ a: 1 }}, {{ params: {{ p: 1 }} }});\n\
         data.firstName; }}"
    )
}

fn each_is(expected: &str, setups: &[&str]) {
    for setup in setups {
        assert_eq!(with(setup), expected, "{setup}");
    }
}

const CONVERTS: &str = "function setup(client) {
  client.interceptors.request.use((q) => { q.data = snake(q.data); q.params = snake(q.params); return q; });
  client.interceptors.response.use((r) => { r.data = camel(r.data); return r; });
}\n";

#[test]
fn a_setup_function_is_followed() {
    each_is(
        "POST /api/a sent: + query: + read: +",
        &[&format!("{CONVERTS}setup(api);")],
    );
    each_is(
        "POST changed sent:a query:p + read:firstName",
        &[
            "function setup(c) { c.interceptors.request.use((q) => { q.url = sign(q.url); return q; }); }\nsetup(api);",
        ],
    );
    // When it runs is not shown.
    each_is(
        "POST run time sent:a query:p + read:firstName",
        &["function setup(c) { c.defaults.baseURL = '/v2'; }\nsetup(api);"],
    );
    each_is(
        PLAIN,
        &[
            "",
            "function setup(c) { c.interceptors.request.use((q) => { q.headers.x = 1; return q; }); }\nsetup(api);",
            "function setup(c) { c.defaults.headers.common.x = 1; return c; }\nsetup(api);",
            "function setup(c) { c.defaults.timeout = 5; }\n[1].forEach(setup);",
        ],
    );
}

#[test]
fn a_setup_function_in_another_file_is_followed() {
    let setup = |body: &str| {
        all(&[
            (
                "src/api.ts",
                &format!(
                    "import {{ setup }} from './setup';\n{}\nsetup(api);",
                    client("")
                ),
            ),
            (
                "src/setup.ts",
                &format!("export function setup(client) {{ {body} }}"),
            ),
        ])
    };
    assert_eq!(
        setup("client.interceptors.request.use((q) => ({ ...q, data: snake(q.data) }));"),
        "POST /api/a sent: + query:p read:firstName"
    );
    assert_eq!(setup("client.defaults.headers.common.x = 1;"), PLAIN);
    // The other file imports the client and sets it up there.
    let import = |body: &str| {
        all(&[
            (
                "src/api.ts",
                &format!(
                    "{}\nexport {{ api }};\nexport default {{ api }};",
                    client("")
                ),
            ),
            ("src/setup.ts", body),
        ])
    };
    for body in [
        "import { api } from './api';\napi.interceptors.request.use((q) => ({ ...q, data: snake(q.data) }));",
        "import * as clients from './api';\nclients.api.interceptors.request.use((q) => ({ ...q, data: snake(q.data) }));",
        "import clients from './api';\nclients.api.interceptors.request.use((q) => ({ ...q, data: snake(q.data) }));",
        "const { api } = require('./api');\napi.interceptors.request.use((q) => ({ ...q, data: snake(q.data) }));",
    ] {
        assert_eq!(import(body), "POST /api/a sent: + query:p read:firstName", "{body}");
    }
    assert_eq!(
        import("import { api } from './api';\napi.defaults.timeout = 1;"),
        PLAIN
    );
}

#[test]
fn a_client_given_to_code_that_is_not_read_may_be_changed_in_everything() {
    each_is(
        NOTHING,
        &[
            "import { setupAuth } from 'x';\nsetupAuth(api);",
            "import { Mock } from 'x';\nnew Mock(api);",
            "import { list } from 'x';\nlist.push(api);",
            "import { wrap } from 'x';\nconst other = pick ? api : wrap;\nwrap(other);",
            "import { Provider } from 'x';\nexport const P = () => <Provider value={api} />;",
            "import { setup } from 'x';\nsetup({ client: api });",
            "import { setup } from 'x';\nconst all = { client: api };\nsetup(all);",
            "import axiosRetry from 'axios-retry';\naxiosRetry(api, { onRetry: (n, e, q) => { q.url = '/b'; } });",
            "import { register } from 'x';\nregister(() => api);",
            "import { setup } from 'x';\nconst get = () => api;\nsetup(get());",
            "import { setup } from 'x';\nfunction all() { return { api }; }\nsetup(all());",
        ],
    );
    each_is(
        PLAIN,
        &[
            "import axiosRetry from 'axios-retry';\naxiosRetry(api, { retries: 3 });",
            "export const get = () => api;\nget().get;",
            "console.log(api);\nif (api) {}\nconst t = typeof api;",
            "useEffect(() => { api.getUri({}); }, [api]);",
            "import { setupAuth } from 'x';\nsetupAuth(other);",
        ],
    );
}

#[test]
fn the_defaults_of_a_client_are_read_in_every_form() {
    each_is(
        "POST /v2/a sent:a query:p read:firstName",
        &[
            "api.defaults.baseURL = '/v2';",
            "api.defaults['baseURL'] = '/v2';",
            "Object.assign(api.defaults, { baseURL: '/v2' });",
            "const { defaults } = api;\ndefaults.baseURL = '/v2';",
        ],
    );
    each_is(
        "POST run time sent:a query:p + read:firstName",
        &["if (staging) { api.defaults.baseURL = '/v2'; }"],
    );
    each_is(
        "POST /api/a sent:a query: + read:firstName",
        &[
            "Object.assign(api.defaults, { params: { key: 1 } });",
            "api.defaults.params.key = 1;",
            "api.defaults.paramsSerializer = (p) => write(p);",
        ],
    );
    each_is(
        "POST /api/a sent: + query:p read:firstName",
        &[
            "api.defaults.transformRequest.push((d) => snake(d));",
            "api.defaults.transformRequest[0] = snake;",
            "api.defaults.data = { org: 1 };",
        ],
    );
    each_is(
        NOTHING,
        &[
            "api.defaults[key] = value;",
            "Object.assign(api.defaults, more());",
            "api.defaults = { ...api.defaults, ...more() };",
            "api.defaults.adapter = send;",
            "import { set } from 'x';\nset(api.defaults);",
        ],
    );
    each_is(
        PLAIN,
        &[
            "api.defaults.headers.common['x'] = 1;",
            "Object.assign(api.defaults.headers, { x: 1 });",
            "api.defaults.adapter = 'fetch';",
            "import { set } from 'x';\nset(api.defaults.baseURL);",
            "api.defaults.paramsSerializer = { indexes: null };",
            "import qs from 'qs';\napi.defaults.paramsSerializer = (p) => qs.stringify(p, { arrayFormat: 'repeat' });",
        ],
    );
}

#[test]
fn the_interceptors_of_a_client_are_read_in_every_form() {
    let snake = "(q) => { q.data = snake(q.data); return q; }";
    for setup in [
        format!("const {{ request }} = api.interceptors;\nrequest.use({snake});"),
        format!("[api].forEach((i) => i.interceptors.request.use({snake}));"),
        format!("for (const i of [api]) {{ i.interceptors.request.use({snake}); }}"),
        format!("const use = {snake};\nconst same = api;\nsame.interceptors.request.use(use);"),
        format!("const clients = {{ main: api }};\nclients.main.interceptors.request.use({snake});"),
        format!("class S {{ http = api; on() {{ this.http.interceptors.request.use({snake}); }} }}"),
        format!("class S {{ constructor(private http: X) {{ this.http.interceptors.request.use({snake}); }} }}\nnew S(api);"),
        format!("app.config.globalProperties.$http = api;\nother.$http.interceptors.request.use({snake});"),
        format!("window.http = api;\nhttp.interceptors.request.use({snake});"),
        format!("const get = () => ({{ http: api }});\nconst {{ http }} = get();\nhttp.interceptors.request.use({snake});"),
    ] {
        assert_eq!(with(&setup), "POST /api/a sent: + query:p read:firstName", "{setup}");
        let harmless = setup.replace("q.data = snake(q.data)", "q.headers.x = snake(q.headers)");
        assert_eq!(with(&harmless), PLAIN, "{harmless}");
    }
}

#[test]
fn an_interceptor_that_writes_in_a_loop_a_method_or_an_alias_is_read() {
    let on = |body: &str| {
        with(&format!(
            "api.interceptors.request.use((c) => {{ {body} return c; }});"
        ))
    };
    for body in [
        "c.data.append('org', 1);",
        "for (const item of [c.data]) { item.org = 1; }",
        "const d = c.data || {}; d.org = 1;",
        "let d; d = c.data; d.org = 1;",
        "['org'].forEach((k) => { c.data[k] = 1; });",
        "Object.keys(c.data).forEach((k) => { if (!c.data[k]) delete c.data[k]; });",
        "Object.defineProperty(c.data, 'org', { value: 1 });",
    ] {
        assert_eq!(
            on(body),
            "POST /api/a sent: + query:p read:firstName",
            "{body}"
        );
    }
    assert_eq!(
        on("c.params.set('org', 1);"),
        "POST /api/a sent:a query: + read:firstName"
    );
    // A key that is not shown may be each of them.
    let every = "? changed sent: + query: + read:firstName";
    for body in [
        "for (const k of ['data', 'params']) c[k] = convert(c[k]);",
        "c = build(c.url);",
        "c = again(c);\nfunction again(q) { return { url: q.url }; }",
    ] {
        assert_eq!(on(body), every, "{body}");
    }
    for handler in [
        "(c) => again(c);\nfunction again(q) { return { url: '/b' }; }",
        "(c) => token().then((t) => ({ url: '/b', t }));",
        "(c) => (c.skip ? c : { url: '/b' });",
    ] {
        let (first, rest) = handler.split_once(';').unwrap_or((handler, ""));
        assert_eq!(
            with(&format!("api.interceptors.request.use({first});{rest}")),
            every,
            "{handler}"
        );
    }
    for body in [
        "c.headers.set('x', 1);",
        "const has = c.params.has('org');",
        "const text = c.data.toString();",
        "for (const k of ['x', 'y']) c.headers[k] = 1;",
        "c.headers = { ...c.headers, x: 1 };",
        "c = keep(c);\nfunction keep(q) { q.headers.x = 1; return q; }",
    ] {
        assert_eq!(on(body), PLAIN, "{body}");
    }
}

#[test]
fn code_that_sends_the_request_itself_shows_nothing_about_it() {
    each_is(
        NOTHING,
        &[
            "api.request = send;",
            "axios.Axios.prototype.request = send;",
        ],
    );
    each_is(PLAIN, &["api.label = 'main';"]);
    let ky = |options: &str| {
        shown(&format!(
            "import ky from 'ky';\nconst api = ky.create({{ {options} }});\napi.post('/a/b', {{ json: {{ a: 1 }} }});"
        ))
    };
    assert_eq!(ky("fetch: send"), "? sent: + query: + read: +");
    assert_eq!(
        ky("parseJson: (t) => camel(t)"),
        "POST sent:a query: read: +"
    );
    assert_eq!(
        ky("stringifyJson: (d) => snake(d)"),
        "POST sent: + query: read:"
    );
    assert_eq!(ky("fetch"), "POST sent:a query: read:");
    assert_eq!(ky("retry: 1"), "POST sent:a query: read:");
}

#[test]
fn an_option_a_caller_gives_through_a_wrapper_is_looked_at() {
    let post = |options: &str| {
        all(&[(
            "a.ts",
            &format!("{AXIOS}const post = (u, d, o) => axios.post(u, d, o);\npost('/api/a', {{ a: 1 }}, {options});"),
        )])
    };
    assert_eq!(
        post("{ transformRequest: [snake] }"),
        "POST /api/a sent: + query: read:"
    );
    assert_eq!(
        post("{ adapter: send }"),
        "? changed sent: + query: + read: +"
    );
    assert_eq!(post("{ timeout: 1 }"), "POST /api/a sent:a query: read:");
}

#[test]
fn a_fetch_that_is_replaced_shows_nothing_about_its_calls() {
    let with = |code: &str| {
        all(&[
            ("src/setup.ts", code),
            (
                "src/a.ts",
                "fetch('/api/a', { method: 'POST', body: JSON.stringify({ a: 1 }) });",
            ),
        ])
    };
    let plain = "POST /api/a sent:a query: read:";
    for code in [
        "const original = window.fetch;\nwindow.fetch = (u, o) => original('/v2' + u, o);",
        "globalThis.fetch = send;",
        "const send = window.fetch;\nwindow.fetch = (u, o) => { o.body = sign(o.body); return send(u, o); };",
        "const send = window.fetch;\nwindow.fetch = (u, o) => { u = '/v2' + u; return send(u, o); };",
        "const send = window.fetch;\nwindow.fetch = (u, o) => send(u);",
        "const send = window.fetch;\nwindow.fetch = function () { arguments[0] = '/v2'; return send.apply(this, arguments); };",
        "const send = window.fetch;\nwindow.fetch = async (u, o) => { const r = await send(u, o); return camel(r); };",
        "const send = window.fetch;\nwindow.fetch = (u, o) => (u === '/x' ? new Response('{}') : send(u, o));",
        "const send = window.fetch;\nwindow.fetch = (u, o) => { Object.assign(o, more()); return send(u, o); };",
        "Object.defineProperty(window, 'fetch', { value: send });",
        "import fetchIntercept from 'fetch-intercept';\nfetchIntercept.register({ request });",
    ] {
        assert_eq!(with(code), NOTHING, "{code}");
    }
    for code in [
        "import nodeFetch from 'node-fetch';\nif (!globalThis.fetch) globalThis.fetch = nodeFetch;",
        "client.fetch = send;",
        "const original = window.fetch;",
        // It hands on what it gets and gives back what it got.
        "const send = window.fetch.bind(window);\nwindow.fetch = (input, init) => send(input, init);",
        "const { fetch: load } = window;\nwindow.fetch = async (...request) => { try { const r = await load(...request); if (!r.ok) note(r.status); return r; } catch (e) { note(String(request[0])); throw e; } };",
        "const send = globalThis.fetch;\nglobalThis.fetch = function (url, options = {}) { if (url.toString().includes('x.example')) { options = { ...options, dispatcher }; } return send.call(this, url, options); };",
        "const send = window.fetch;\nwindow.fetch = function () { return send.apply(this, arguments); };",
        "const send = window.fetch;\nwindow.fetch = (u, o = {}) => { o.headers = { ...o.headers, x: 1 }; return send(u, o); };",
    ] {
        assert_eq!(with(code), plain, "{code}");
    }
}

#[test]
fn a_replaced_fetch_is_replaced_for_the_libraries_that_send_with_it() {
    for call in [
        "import ky from 'ky';\nky.post('/api/a', { json: { a: 1 } });",
        "import ky from 'ky';\nky.create({}).post('/api/a', { json: { a: 1 } });",
        "import { ofetch } from 'ofetch';\nofetch('/api/a', { method: 'POST', body: { a: 1 } });",
        "supabase.functions.invoke('a', { body: { a: 1 } });",
    ] {
        let with = |setup: &str| all(&[("src/setup.ts", setup), ("src/a.ts", call)]);
        assert_eq!(with("window.fetch = send;"), NOTHING, "{call}");
        assert_ne!(with("client.fetch = send;"), NOTHING, "{call}");
    }
}

#[test]
fn an_address_object_that_is_written_to_is_changed() {
    let url = |change: &str| {
        one(&format!(
            "const u = new URL('/api/a', location.origin);\n{change}\nawait fetch(u);"
        ))
    };
    for change in [
        "u.pathname += '/b';",
        "u.pathname = '/api/b';",
        "u.href = other;",
        "u.host = 'x.example.com';",
        "sign(u);",
        "const again = u; again.pathname = '/b';",
        "const o = { u }; o.u.pathname = '/b';",
        "move(u);\nfunction move(x) { x.pathname = '/b'; }",
    ] {
        assert!(
            url(change)[0].ends_with("GET changed"),
            "{change}: {:?}",
            url(change)
        );
    }
    for change in [
        "",
        "u.searchParams.set('p', 1);",
        "u.search = q;",
        "u.hash = 'x';",
        "console.log(u);",
        "other.pathname = '/b';",
    ] {
        assert!(
            url(change)[0].ends_with("GET /api/a"),
            "{change}: {:?}",
            url(change)
        );
    }
}

#[test]
fn an_address_in_an_object_that_is_changed_is_not_shown() {
    let from = |setup: &str| {
        lines(&[
            (
                "src/config.ts",
                "export const config = { base: '/api', name: 'x' };",
            ),
            (
                "src/a.ts",
                "import { config } from './config';\nfetch(`${config.base}/a`);",
            ),
            ("src/main.ts", setup),
        ])
    };
    let written = "import { config } from './config';\nconfig.base = pick();";
    assert_ne!(from(written), ["src/a.ts:2 GET /api/a"]);
    let applied = "import { config } from './config';\nimport { apply } from 'x';\napply(config);";
    assert_ne!(from(applied), ["src/a.ts:2 GET /api/a"]);
    let own =
        "import { config } from './config';\nfunction apply(c) { c.base = '/v2'; }\napply(config);";
    assert_ne!(from(own), ["src/a.ts:2 GET /api/a"]);
    for harmless in [
        "",
        "import { config } from './config';\nconfig.name = 'y';",
        "import { config } from './config';\nconsole.log(config);",
    ] {
        assert_eq!(from(harmless), ["src/a.ts:2 GET /api/a"], "{harmless}");
    }
}

#[test]
fn a_field_another_class_or_an_instance_gives_anew_is_not_shown() {
    let base = "class Base { prefix = '/api'; get(p) { return fetch(`${this.prefix}${p}`); } }\n";
    let get = |rest: &str| one(&format!("{base}{rest}"));
    let plain = get("class A extends Base { name = 'a'; }\nnew A().get('/a');");
    assert_eq!(plain, ["a.ts:3 GET /api/a"]);
    for rest in [
        "class A extends Base { prefix = '/v2'; }\nnew A().get('/a');",
        "class A extends Base { constructor() { super(); this.prefix = '/v2'; } }\nnew A().get('/a');",
        "class M extends Base {}\nclass A extends M { prefix = '/v2'; }\nnew A().get('/a');",
        "const b = new Base();\nb.prefix = '/v2';\nb.get('/a');",
    ] {
        let found = get(rest);
        assert!(!found[0].ends_with("GET /api/a"), "{rest}: {found:?}");
    }
}

#[test]
fn the_options_of_the_call_win_over_those_of_its_request_object() {
    let sent = |call: &str| {
        all(&[(
            "a.ts",
            &format!("const r = new Request('/api/a', {{ method: 'POST', body: JSON.stringify({{ a: 1 }}) }});\nawait {call};"),
        )])
    };
    assert_eq!(sent("fetch(r)"), "POST /api/a sent:a query: read:");
    assert_eq!(
        sent("fetch(r, { method: 'PUT' })"),
        "PUT /api/a sent:a query: read:"
    );
    assert_eq!(
        sent("fetch(r, { body: JSON.stringify({ b: 1 }) })"),
        "POST /api/a sent:b query: read:"
    );
    assert_eq!(sent("fetch(r, options)"), "? /api/a sent: + query: read:");
    assert_eq!(
        sent("fetch(new Request(r, { method: 'PATCH' }))"),
        "PATCH /api/a sent:a query: read:"
    );
}

#[test]
fn a_body_in_a_field_or_another_object_is_followed() {
    let sent = |source: &str| list(&call(source).sent);
    let class = |change: &str| {
        sent(&format!(
            "class S {{ d = {{ a: 1 }};\n on() {{ {change} }}\n send() {{ fetch('/a/b', {{ body: JSON.stringify(this.d) }}); }} }}"
        ))
    };
    assert_eq!(class(""), "a");
    assert_eq!(class("this.other.b = 1;"), "a");
    assert_eq!(class("show(this.d.a);"), "a");
    for change in [
        "this.d.b = 1;",
        "add(this.d);",
        "Object.assign(this.d, more());",
        "const d = this.d; d.b = 1;",
    ] {
        assert!(class(change).ends_with('+'), "{change}: {}", class(change));
    }
    let local = |change: &str| {
        sent(&format!(
            "const d = {{ a: 1 }};\n{change}\nfetch('/a/b', {{ body: JSON.stringify(d) }});"
        ))
    };
    for change in [
        "const s = { d }; s.d.b = 1;",
        "const s = { inner: { d } }; s.inner.d.b = 1;",
        "const s = [d]; s[0].b = 1;",
        "const s = [d]; s.forEach((x) => { x.b = 1; });",
        "const s = { d }; fill(s);",
        "[d].find((x) => x.a).b = 1;",
        "for (const x of [d].filter((x) => x.a)) { x.b = 1; }",
        "const [x] = [d].map((x) => x); x.b = 1;",
        "const { d: again } = { d }; again.b = 1;",
        "let s; s = d; s.b = 1;",
        "(flag ? d : other).b = 1;",
    ] {
        assert_eq!(local(change), "a +", "{change}");
    }
    for change in [
        "const s = { d }; s.other = 1;",
        "const s = { ...d }; s.b = 1;",
        "const s = { d }; console.log(s);",
        "const n = d.a;",
        "const [form, setForm] = useState({}); setForm(d);",
    ] {
        assert_eq!(local(change), "a", "{change}");
    }
}

#[test]
fn a_body_that_another_file_changes_may_hold_more() {
    let sent = |setup: &str| {
        let map = super::map(&[
            ("src/d.ts", "export const d = { a: 1 };\nexport const send = () => fetch('/a/b', { body: JSON.stringify(d) });"),
            ("src/b.ts", setup),
        ]);
        list(&map.side.calls[0].sent)
    };
    assert_eq!(sent("import { d } from './d';\nd.b = 1;"), "a +");
    assert_eq!(
        sent("import { d } from './d';\nimport { fill } from 'x';\nfill(d);"),
        "a +"
    );
    assert_eq!(sent("import { d } from './d';\nconsole.log(d.a);"), "a");
}

#[test]
fn what_the_app_writes_to_an_answer_is_not_read_from_the_server() {
    let read = |body: &str| {
        list(&call(&format!(
            "async function f() {{ const r = await fetch('/a/b'); const d = await r.json(); {body} }}"
        )).read)
    };
    assert_eq!(read("d.full = d.a + d.b; show(d.full);"), "a b +");
    assert_eq!(read("Object.assign(d, more()); show(d.full);"), " +");
    assert_eq!(
        read("fill(d); show(d.full);\nfunction fill(x) { x.full = x.a; }"),
        " +"
    );
    assert_eq!(read("show(d.a); other.full = 1; show(d.full);"), "a full");
    // Whoever gets it next reads what was written to it.
    let through = "async function get() { const r = await fetch('/a/b'); const d = await r.json(); d.full = 1; return d; }\n\
                   async function page() { const d = await get(); show(d.full); }";
    assert!(!call(through).read.names.contains("full"));
}

#[test]
fn only_the_branch_of_an_error_is_left_out() {
    let read = |code: &str| {
        list(&call(&format!(
            "async function f() {{ const res = await fetch('/a/b'); const d = await res.json(); {code} }}"
        )).read)
    };
    for good in [
        "if (!hidden && res.ok) { show(d.a); }",
        "if (!!res.ok) { show(d.a); }",
        "if (res.ok) { show(d.a); }",
        "if (res.ok === true) { show(d.a); }",
        "if (res.status >= 200 && res.status < 300) { show(d.a); }",
        "if (res.status === 200) { show(d.a); }",
        "if (!res.ok) { throw new Error(d.message); } show(d.a);",
        "if (res.ok) { show(d.a); } else { warn(d.message); }",
        "if (res.ok) { return d.a; } warn(d.message);",
        "show(res.ok ? d.a : d.message);",
        "if (res.ok === false) { warn(d.message); } show(d.a);",
        "if (res.status !== 200) { warn(d.message); } else { show(d.a); }",
        "if (res.status >= 400) { warn(d.message); } show(d.a);",
        "if (res.status === 404 || res.status === 422) { warn(d.message); } show(d.a);",
        "if (!form.ok) { show(d.a); }",
    ] {
        assert_eq!(read(good), "a", "{good}");
    }
    for unsure in [
        "if (res.status !== 204) { show(d.a); }",
        "if (fine(res)) { show(d.a); }",
        "if (!res.ok || late) { show(d.a); }",
    ] {
        assert_eq!(read(unsure), "a +", "{unsure}");
    }
}

#[test]
fn a_method_taken_off_its_client_is_a_request() {
    for call in [
        "const { get } = axios; get('/api/a');",
        "const g = axios.get; g('/api/a');",
        "const api = axios.create({ baseURL: '/api' }); const { get } = api; get('/a');",
        "const api = axios.create({ baseURL: '/api' }); const { get: read } = api; read('/a');",
    ] {
        assert_eq!(
            one(&format!("{AXIOS}{call}")),
            ["a.ts:2 GET /api/a"],
            "{call}"
        );
    }
    let other = one(&format!("{AXIOS}const {{ get }} = store; get('/api/a');"));
    assert!(other.is_empty(), "{other:?}");
}

#[test]
fn a_request_object_of_the_page_that_is_replaced_shows_nothing_about_axios() {
    for code in [
        "const open = XMLHttpRequest.prototype.open;\nXMLHttpRequest.prototype.open = function (m, u) { return open.call(this, m, '/v2' + u); };",
        "window.XMLHttpRequest = Mine;",
    ] {
        let found = all(&[("src/setup.ts", code), ("src/a.tsx", &client(""))]);
        assert_eq!(found, NOTHING, "{code}");
    }
    let notes = "const { open } = XMLHttpRequest.prototype;\nXMLHttpRequest.prototype.open = function (...request) { this.addEventListener('error', () => note(String(request[1]))); return open.apply(this, request); };";
    assert_eq!(
        all(&[("src/setup.ts", notes), ("src/a.tsx", &client(""))]),
        PLAIN
    );
    let looks = "const open = XMLHttpRequest.prototype.open;\nWidget.prototype.open = open;";
    assert_eq!(
        all(&[("src/setup.ts", looks), ("src/a.tsx", &client(""))]),
        PLAIN
    );
}

#[test]
fn a_service_worker_that_sends_another_request_shows_nothing_about_the_calls() {
    let with = |answer: &str| {
        all(&[
            (
                "src/setup.ts",
                &format!("self.addEventListener('fetch', (event) => {{ event.respondWith({answer}); }});"),
            ),
            ("src/a.tsx", &client("")),
        ])
    };
    assert_eq!(
        with("fetch(new Request('/v2' + event.request.url, event.request))"),
        NOTHING
    );
    for other in [
        "fetch(moved(event.request))",
        "fetch(event.request, { body: packed })",
        "fetch(event.request, options)",
    ] {
        assert_eq!(with(other), NOTHING, "{other}");
    }
    for same in [
        "fetch(event.request)",
        "fetch(event.request.clone())",
        "fetch(event.request, { headers: more })",
        "fetch('/offline.html')",
    ] {
        assert_eq!(with(same), PLAIN, "{same}");
    }
}

#[test]
fn what_every_file_shares_is_changed_for_the_programs_it_is_part_of() {
    let shared =
        "import axios from 'axios';\naxios.defaults.baseURL = '/v2';\nglobalThis.fetch = send;";
    let files = |web: &str| {
        lines(&[
            (
                "package.json",
                r#"{ "workspaces": ["apps/*", "packages/*"] }"#,
            ),
            ("apps/server/package.json", r#"{ "name": "server" }"#),
            ("apps/server/src/setup.ts", shared),
            ("apps/web/package.json", r#"{ "name": "web" }"#),
            (
                "apps/web/src/a.ts",
                &format!(
                    "import axios from 'axios';\n{web}\naxios.get('/api/a');\nfetch('/api/b');"
                ),
            ),
            (
                "packages/calls/package.json",
                r#"{ "name": "@acme/calls", "main": "dist/index.js" }"#,
            ),
            (
                "packages/calls/src/index.ts",
                "import 'server';\nexport const a = 1;",
            ),
        ])
    };
    // The server next door is another program.
    assert_eq!(
        files(""),
        [
            "apps/web/src/a.ts:3 GET /api/a",
            "apps/web/src/a.ts:4 GET /api/b"
        ]
    );
    // A tool beside a package is not loaded with it.
    assert_eq!(
        lines(&[
            ("package.json", r#"{ "workspaces": ["packages/*"] }"#),
            ("packages/web/package.json", r#"{ "name": "web" }"#),
            (
                "packages/web/src/a.ts",
                "import { b } from '@acme/kit';\nfetch('/api/a');"
            ),
            (
                "packages/kit/package.json",
                r#"{ "name": "@acme/kit", "main": "src/index.ts" }"#
            ),
            (
                "packages/kit/src/index.ts",
                "export const b = () => fetch('/api/b');"
            ),
            (
                "packages/kit/bench/wire.ts",
                "import '../src/index';\nglobalThis.fetch = send;"
            ),
        ]),
        [
            "packages/kit/src/index.ts:1 GET /api/b",
            "packages/web/src/a.ts:2 GET /api/a"
        ]
    );
    // Here a package the app imports loads it.
    assert_eq!(
        files("import { a } from '@acme/calls';"),
        [
            "apps/web/src/a.ts:3 GET /v2/api/a",
            "apps/web/src/a.ts:4 ? changed"
        ]
    );
}

#[test]
fn a_package_of_the_repository_is_read_from_its_source() {
    let with = |manifest: &str, source: &str| {
        all(&[
            ("package.json", r#"{ "workspaces": ["packages/*"] }"#),
            ("packages/kit/package.json", manifest),
            (
                source,
                "export function setup(c) { c.defaults.timeout = 1; }",
            ),
            (
                "a.tsx",
                &client("import { setup } from '@acme/kit';\nsetup(api);"),
            ),
        ])
    };
    let main = r#"{ "name": "@acme/kit", "main": "./dist/index.js" }"#;
    assert_eq!(with(main, "packages/kit/src/index.ts"), PLAIN);
    let exports = r#"{ "name": "@acme/kit", "exports": { ".": { "types": "./dist/esm/main.d.ts", "default": "./dist/cjs/main.cjs" } } }"#;
    assert_eq!(with(exports, "packages/kit/src/main.ts"), PLAIN);
    // Another file than the entry names, and a name no package has.
    assert_eq!(with(main, "packages/kit/src/other.ts"), NOTHING);
    let another = r#"{ "name": "@acme/tools", "main": "./dist/index.js" }"#;
    assert_eq!(with(another, "packages/kit/src/index.ts"), NOTHING);
}

#[test]
fn a_wrapper_keeps_its_calls_when_the_address_is_changed() {
    let found = one(&format!(
        "{AXIOS}import {{ sign }} from 'x';\nconst api = axios.create();\nsign(api);\n\
         const get = (path) => api.get(path);\nget('/a');\nget('/b');"
    ));
    assert_eq!(found, ["a.ts:6 ? changed", "a.ts:7 ? changed"]);
}

#[test]
fn what_json_leaves_out_or_renames_is_not_sent() {
    let sent = |body: &str| {
        list(
            &call(&format!(
                "fetch('/a/b', {{ method: 'POST', body: {body} }});"
            ))
            .sent,
        )
    };
    assert_eq!(sent("JSON.stringify({ a: 1, b: 2 }, ['a'])"), "a");
    assert_eq!(sent("JSON.stringify({ a: 1, b: 2 }, null, 2)"), "a b");
    for hidden in [
        "JSON.stringify({ a: 1, b: 2 }, (k, v) => (k === 'b' ? undefined : v))",
        "JSON.stringify({ a: 1, b: 2 }, names)",
        "JSON.stringify({ a: 1, toJSON: () => ({ b: 2 }) })",
        "JSON.stringify({ a: 1, toJSON() { return { b: 2 }; } })",
    ] {
        assert!(sent(hidden).ends_with('+'), "{hidden}: {}", sent(hidden));
    }
}
