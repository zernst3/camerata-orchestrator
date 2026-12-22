//! What a client changes on every request: the method of an instance, interceptors, hooks and
//! transforms. Each case has a twin whose client changes nothing of the kind.

use super::fields::list;
use super::{call, line, lines};

const AXIOS: &str = "import axios from 'axios';\n";

/// Method, fields sent, query and fields read of the only call.
pub(super) fn shown(source: &str) -> String {
    let call = call(source);
    let methods = call
        .methods
        .as_ref()
        .map_or("?".to_string(), |m| m.join("|"));
    format!(
        "{methods} sent:{} query:{} read:{}",
        list(&call.sent),
        list(&call.query),
        list(&call.read)
    )
}

/// An instance with `options` and `setup` behind it, one POST and its answer.
fn instance(options: &str, setup: &str) -> String {
    shown(&format!(
        "{AXIOS}const api = axios.create({{ {options} }});\n{setup}\n\
         async function f() {{ const {{ data }} = await api.post('/a/b', {{ aB: 1 }}); data.total; }}"
    ))
}

const PLAIN: &str = "POST sent:aB query: read:total";

#[test]
fn the_method_of_an_instance_is_the_method_of_its_calls() {
    let method = |import: &str, make: &str| {
        lines(&[(
            "a.ts",
            &format!("import x from '{import}';\nconst rpc = {make};\nrpc('/list');"),
        )])
    };
    assert_eq!(
        method("axios", "x.create({ baseURL: '/rpc', method: 'post' })"),
        ["a.ts:3 POST /rpc/list"]
    );
    assert_eq!(
        method("got", "x.extend({ method: 'POST' })"),
        ["a.ts:3 POST /list"]
    );
    assert_eq!(
        method("got", "x.extend({ method: 'POST' }).extend({ retry: 1 })"),
        ["a.ts:3 POST /list"]
    );
    assert_eq!(
        method("axios", "x.create({ method: pick() })"),
        ["a.ts:3 ? /list"]
    );
    assert_eq!(
        method("axios", "x.create({ baseURL: '/rpc' })"),
        ["a.ts:3 GET /rpc/list"]
    );
    assert_eq!(
        lines(&[(
            "a.ts",
            "import { ofetch } from 'ofetch';\nconst rpc = ofetch.create({ method: 'POST' });\nrpc('/a');\nrpc('/b', { method: 'PUT' });"
        )]),
        ["a.ts:3 POST /a", "a.ts:4 PUT /b"],
        "the call's own method wins"
    );
    assert_eq!(
        line(&call(&format!(
            "{AXIOS}axios.defaults.method = 'post';\naxios('/a');"
        ))),
        "a.tsx:3 ? /a"
    );
}

#[test]
fn an_interceptor_that_writes_the_method_hides_it() {
    let read = |body: &str| {
        shown(&format!(
            "{AXIOS}axios.interceptors.request.use((c) => {{ {body} return c; }});\naxios.put('/a/b');"
        ))
    };
    assert!(read("if (c.method === 'put') c.method = 'post';").starts_with("? "));
    assert!(read("if (c.method === 'put') c.headers.x = 1;").starts_with("PUT "));
}

#[test]
fn a_client_that_changes_the_body_hides_the_fields_sent() {
    let hidden = "POST sent: + query: read:total";
    for (options, setup) in [
        (
            "",
            "api.interceptors.request.use((c) => ({ ...c, data: { ...c.data, orgId: org() } }));",
        ),
        (
            "",
            "api.interceptors.request.use((c) => { c.data = decamelizeKeys(c.data); return c; });",
        ),
        (
            "",
            "api.interceptors.request.use((c) => { c.data.orgId = org(); return c; });",
        ),
        (
            "",
            "api.interceptors.request.use((c) => { Object.assign(c.data, org()); return c; });",
        ),
        (
            "",
            "api.interceptors.request.use((c) => { sign(c.data); return c; });",
        ),
        (
            "transformRequest: [(d) => JSON.stringify({ ...d, org: 1 })]",
            "",
        ),
        ("", "api.defaults.transformRequest = [add];"),
        ("", "axios.defaults.transformRequest = [add];"),
        ("data: { org: 1 }", ""),
    ] {
        assert_eq!(instance(options, setup), hidden, "{options}{setup}");
    }
    for (options, setup) in [
        ("headers: { a: 1 }, timeout: 5", ""),
        (
            "",
            "api.interceptors.request.use((c) => { c.headers.Authorization = token(); return c; });",
        ),
        (
            "",
            "api.interceptors.request.use((c) => { console.log(c.data); return c; });",
        ),
        ("", "api.interceptors.request.use(undefined, fail);"),
        ("", "api.defaults.headers.common.data = 1;"),
        ("", "other.interceptors.request.use((c) => { c.data = 1; return c; });"),
    ] {
        assert_eq!(instance(options, setup), PLAIN, "{options}{setup}");
    }
}

#[test]
fn a_client_that_hands_its_settings_on_hides_everything_it_may_change() {
    assert_eq!(
        instance("", "api.interceptors.request.use(fromElsewhere);"),
        "? sent: + query: + read:total"
    );
    assert_eq!(
        instance(
            "",
            "api.interceptors.request.use((c) => sign(c));\nfunction sign(c) { c.data = 1; return c; }"
        ),
        "POST sent: + query: read:total",
        "a function of the repository is read"
    );
}

#[test]
fn a_client_that_adds_to_the_query_shows_it_or_hides_the_query() {
    let query = |options: &str, setup: &str| {
        shown(&format!(
            "{AXIOS}const api = axios.create({{ {options} }});\n{setup}\napi.get('/a/b', {{ params: {{ page: 1 }} }});"
        ))
    };
    assert_eq!(
        query("params: { key: 1 }", ""),
        "GET sent: query:key page read:"
    );
    assert_eq!(query("params: all()", ""), "GET sent: query:page + read:");
    assert_eq!(
        query(
            "",
            "api.interceptors.request.use((c) => { c.params = { ...c.params, key: 1 }; return c; });"
        ),
        "GET sent: query: + read:"
    );
    assert_eq!(query("timeout: 1", ""), "GET sent: query:page read:");
}

#[test]
fn a_client_that_changes_the_answer_hides_the_fields_read() {
    let hidden = "POST sent:aB query: read: +";
    for (options, setup) in [
        (
            "",
            "api.interceptors.response.use((r) => { r.data = camelizeKeys(r.data); return r; });",
        ),
        (
            "",
            "api.interceptors.response.use((r) => ({ ...r, data: camel(r.data) }));",
        ),
        ("", "api.interceptors.response.use(fromElsewhere);"),
        (
            "",
            "api.interceptors.response.use((r) => { fix(r); return r; });",
        ),
        ("transformResponse: [(d) => camel(d)]", ""),
    ] {
        assert_eq!(instance(options, setup), hidden, "{options}{setup}");
    }
    for setup in [
        "api.interceptors.response.use((r) => r, (e) => { e.data = 1; return Promise.reject(e); });",
        "api.interceptors.response.use((r) => { console.log(r.data); return Promise.resolve(r); });",
        "api.interceptors.response.use(null, fail);",
    ] {
        assert_eq!(instance("", setup), PLAIN, "{setup}");
    }
}

#[test]
fn an_interceptor_that_gives_the_data_back_is_followed() {
    let read = |response: &str| {
        shown(&format!(
            "{AXIOS}const api = axios.create();\napi.interceptors.response.use({response});\n\
             async function f() {{ const {{ data }} = await api.get('/a/b'); data.first; }}"
        ))
    };
    assert_eq!(read("(r) => r.data"), "GET sent: query: read:data");
    assert_eq!(
        read("(r) => { if (x) { return r.data; } return r.data; }"),
        "GET sent: query: read:data"
    );
    assert_eq!(
        read("(response) => { const { data } = response; return data; }"),
        "GET sent: query: read:data"
    );
    assert_eq!(read("({ data }) => data"), "GET sent: query: read:data");
    assert_eq!(
        read("(r) => { const d = r.data; d.extra = 1; return d; }"),
        "GET sent: query: read: +"
    );
    assert_eq!(
        read("(r) => { if (x) { return r.data; } return r; }"),
        "GET sent: query: read: +",
        "one or the other"
    );
}

#[test]
fn the_hooks_of_ky_got_and_ofetch_are_read_the_same_way() {
    let ky = |hooks: &str| {
        shown(&format!(
            "import ky from 'ky';\nconst api = ky.create({{ hooks: {{ {hooks} }} }});\napi.post('/a/b', {{ json: {{ a: 1 }} }});"
        ))
    };
    assert_eq!(
        ky("beforeRequest: [(request) => { request.headers.set('a', 'b'); }]"),
        "POST sent:a query: read:"
    );
    assert_eq!(
        ky("beforeRequest: [(request) => new Request(request, { body: x })]"),
        "? sent: + query: + read:"
    );
    assert_eq!(ky("afterResponse: [change]"), "POST sent:a query: read: +");
    let ofetch = |hooks: &str| {
        shown(&format!(
            "import {{ ofetch }} from 'ofetch';\nconst api = ofetch.create({{ {hooks} }});\n\
             async function f() {{ const d = await api('/a/b', {{ method: 'POST', body: {{ a: 1 }} }}); d.total; }}"
        ))
    };
    assert_eq!(
        ofetch("onRequest({ options }) { options.headers.set('a', 'b'); }"),
        "POST sent:a query: read:total"
    );
    assert_eq!(
        ofetch("onRequest({ options }) { options.query = { key: 1 }; }"),
        "POST sent:a query: + read:total"
    );
    assert_eq!(
        ofetch("onResponse({ response }) { response._data = camel(response._data); }"),
        "POST sent:a query: read: +"
    );
}

#[test]
fn a_request_that_goes_on_unchanged_is_told_from_one_that_is_made_anew() {
    let post = |handler: &str| {
        shown(&format!(
            "{AXIOS}axios.interceptors.request.use({handler});\naxios.post('/a/b', {{ a: 1 }});"
        ))
    };
    for same in [
        "(c) => c",
        "async (c) => { const t = await token(); return { ...c, headers: { ...c.headers, t } }; }",
        "(c) => token().then((t) => { c.headers.t = t; return c; })",
        "(c) => { const next = { ...c }; next.headers = {}; return next; }",
        "(c) => (c.skip ? c : { ...c, timeout: 1 })",
        "(c) => { Object.assign(c, { timeout: 1 }); return c; }",
        "(c) => { c.headers.data = 1; return Promise.resolve(c); }",
        "(c) => { if (x) return Promise.reject(new Error()); return c; }",
    ] {
        assert_eq!(post(same), "POST sent:a query: read:", "{same}");
    }
    let anew = "? sent: + query: + read:";
    for other in [
        "(c) => build()",
        "(c) => ({ url: '/x' })",
        "(c) => ({ ...c, ...more() })",
        "(c) => ({ ...c, [k]: 1 })",
        "(c) => { Object.assign(c, more()); return c; }",
    ] {
        assert_eq!(post(other), anew, "{other}");
    }
    for body in [
        "(c) => { const next = { ...c }; next.data = 1; return next; }",
        "({ data, ...c }) => ({ ...c, data: { data } })",
        "(c) => { const { data } = c; data.org = 1; return c; }",
        "(c) => { delete c.data.a; return c; }",
        "(c) => { Object.assign(c, { data: 1 }); return c; }",
    ] {
        assert!(post(body).contains("sent: +"), "{body}: {}", post(body));
    }
}

#[test]
fn options_handed_to_a_function_are_known_only_when_it_leaves_them() {
    let with = |change: &str| {
        shown(&format!(
            "function auth(o) {{ o.headers = {{}}; }}\nfunction put(o) {{ o.method = 'PUT'; }}\n\
             const o = {{ method: 'POST', body: JSON.stringify({{ a: 1 }}) }};\n{change}\nfetch('/a/b', o);"
        ))
    };
    assert_eq!(with(""), "POST sent:a query: read:");
    assert_eq!(with("auth(o);"), "POST sent:a query: read:");
    assert_eq!(with("put(o);"), "? sent:a query: read:");
    assert_eq!(with("const p = o; put(p);"), "? sent:a query: read:");
    assert_eq!(with("elsewhere(o);"), "? sent: + query: read:");
}
