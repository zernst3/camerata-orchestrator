//! A client, a status or a list of fields is known only when every step from where it is made to
//! where it is used is one the reader recognizes. Each row here is a step that once read as
//! "nothing happens"; the twins beside them are steps the reader knows.

use super::fields::list;
use super::{call, map};

/// The clients of one file with `api` in it, one call on it and `setup` behind it.
fn client(setup: &str) -> String {
    one_call(&[("a.tsx", &with(setup))])
}

fn with(setup: &str) -> String {
    format!(
        "import axios from 'axios';\nconst api = axios.create({{ baseURL: '/api' }});\n\
         export async function load() {{ const {{ data }} = await api.post('/a', {{ a: 1 }}); data.b; }}\n\
         {setup}"
    )
}

/// The call on line 3 of the first file with all the map says about it.
fn one_call(files: &[(&str, &str)]) -> String {
    let calls = map(files).side.calls;
    let first = files[0].0;
    let call = calls
        .iter()
        .find(|c| c.place.file == first && c.place.line == 3)
        .unwrap_or_else(|| panic!("{calls:?}"));
    let line = super::line(call);
    let address = line.split_once(' ').map_or("", |(_, rest)| rest);
    format!(
        "{address} sent:{} read:{}",
        list(&call.sent),
        list(&call.read)
    )
}

const PLAIN: &str = "POST /api/a sent:a read:b";

fn hidden(setups: &[&str]) {
    let shown: Vec<&&str> = setups.iter().filter(|s| client(s) == PLAIN).collect();
    assert!(shown.is_empty(), "read as unchanged: {shown:#?}");
}

fn plain(setups: &[&str]) {
    for setup in setups {
        assert_eq!(client(setup), PLAIN, "{setup}");
    }
}

#[test]
fn a_client_behind_a_getter_is_followed() {
    hidden(&[
        "class Backend { get client() { return api; } constructor() { this.client.defaults.baseURL = '/v2'; } }",
        "class Backend { get client() { return api; } }\nconst b = new Backend();\nb.client.interceptors.request.use((q) => { q.url = '/b'; return q; });",
        "class Backend { static get client() { return api; } }\nBackend.client.defaults.baseURL = '/v2';",
        "const backend = { get client() { return api; } };\nbackend.client.defaults.baseURL = '/v2';",
        "const backend = { get client() { return api; } };\nconst { client } = backend;\nclient.defaults.baseURL = '/v2';",
        "class Backend { client() { return api; } setup() { this.client().defaults.baseURL = '/v2'; } }",
        "class Backend { get() { return api; } setup() { this.get().defaults.baseURL = '/v2'; } }",
    ]);
    plain(&[
        "class Backend { get client() { return api; } constructor() { this.client.defaults.timeout = 5; } }",
        "const backend = { get client() { return api; } };\nbackend.client.defaults.timeout = 5;",
        "class Backend { client() { return api; } setup() { this.client().defaults.timeout = 5; } }",
    ]);
}

#[test]
fn a_client_out_of_a_promise_is_followed() {
    let get = "async function getClient() { return api; }\n";
    let row = |rest: &str| format!("{get}{rest}");
    let rows = [
        "getClient().then((c) => c.interceptors.request.use((q) => { q.data = pack(q.data); return q; }));",
        "getClient().then((c) => { c.defaults.baseURL = '/v2'; });",
        "getClient().then(function (c) { c.defaults.baseURL = '/v2'; });",
        "getClient().then((c) => c).then((c) => { c.defaults.baseURL = '/v2'; });",
        "getClient().finally(done).then((c) => { c.defaults.baseURL = '/v2'; });",
        "getClient().catch(stop).then((c) => { c.defaults.baseURL = '/v2'; });",
        "import { setup } from 'x';\ngetClient().then(setup);",
        "const change = (c) => { c.defaults.baseURL = '/v2'; };\ngetClient().then(change);",
        "const p = getClient();\np.then((c) => { c.defaults.baseURL = '/v2'; });",
        "Promise.resolve(api).then((c) => { c.defaults.baseURL = '/v2'; });",
        "async function s() { const c = await getClient(); c.defaults.baseURL = '/v2'; }",
        "async function s() { const [c] = await Promise.all([getClient()]); c.defaults.baseURL = '/v2'; }",
        "const { then } = getClient();\nthen((c) => { c.defaults.baseURL = '/v2'; });",
    ]
    .map(row);
    hidden(&rows.each_ref().map(String::as_str));
    let known = [
        "getClient().then((c) => { c.defaults.timeout = 5; });",
        "getClient().then((c) => c).then((c) => { c.defaults.timeout = 5; });",
        "const change = (c) => { c.defaults.timeout = 5; };\ngetClient().then(change);",
        "getClient().then(() => ready());",
    ]
    .map(row);
    plain(&known.each_ref().map(String::as_str));
}

#[test]
fn a_client_kept_somewhere_is_followed_there() {
    hidden(&[
        // What holds it goes to code that is not read.
        "import { setup } from 'x';\nconst s = {};\ns.api = api;\nsetup(s);",
        "const s = {};\ns.client = api;\nfor (const k in s) s[k].defaults.baseURL = '/v2';",
        "import { setup } from 'x';\nclass S { constructor() { this.api = api; } }\nsetup(new S());",
        "import { setup } from 'x';\nclass S { api = api; start() { setup(this); } }",
        "import { setup } from 'x';\nclass S { static api = api; }\nsetup(S);",
        // A state of React and the name it has there.
        "import { useState } from 'react';\nfunction P() { const [c, setC] = useState(null); setC(api); c.defaults.baseURL = '/v2'; }",
        "import { useState } from 'react';\nfunction P() { const [c, setC] = useState(null); setC(() => api); c.defaults.baseURL = '/v2'; }",
        // An assignment gives its value on.
        "let kept;\nconst get = () => (kept ??= api);\nget().defaults.baseURL = '/v2';",
        "let kept;\nfunction get() { return (kept = kept || api); }\nget().defaults.baseURL = '/v2';",
    ]);
    plain(&[
        "const s = {};\ns.api = api;\ns.api.defaults.timeout = 5;",
        "class S { constructor() { this.api = api; } load() { return this.api.get('/b'); } }\nconst s = new S();\ns.load();",
        "class S { api = api; }\nexport const s = new S();",
        "const s = { api, load() { return this.api.get('/b'); } };\ns.load();",
        "import { useState } from 'react';\nfunction P() { const [c, setC] = useState(null); setC(api); c.defaults.timeout = 5; }",
        "let kept;\nconst get = () => (kept ??= api);\nget().defaults.timeout = 5;",
    ]);
}

#[test]
fn a_client_a_function_hands_to_itself_is_followed_to_its_other_place() {
    hidden(&[
        "const f = (a, b) => { if (!b) return f(null, a); b.defaults.baseURL = '/v2'; };\nf(api);",
        "function f(o, n) { if (n) return f({ inner: o }, n - 1); o.inner.defaults.baseURL = '/v2'; }\nf(api, 1);",
    ]);
    plain(&[
        "const f = (a, n) => { if (n) return f(a, n - 1); a.defaults.timeout = 5; };\nf(api, 3);",
    ]);
}

#[test]
fn a_member_of_a_client_that_is_not_known_may_change_it() {
    hidden(&[
        "export function start(bus) { bus.send(api); }",
        "api.setup({ baseURL: '/v2' });",
        "api.use(sign);",
        "const { change } = api;\nchange('/v2');",
        "axios.toFormData({}, api);",
        "(function () { arguments[0].defaults.baseURL = '/v2'; })(api);",
        "[api].forEach((c, i, all) => { all[0].defaults.baseURL = '/v2'; });",
        "tag`${api}`;",
        "try { throw api; } catch (c) { c.defaults.baseURL = '/v2'; }",
        "function* all() { yield api; }\nfor (const c of all()) c.defaults.baseURL = '/v2';",
        "const more = { ...api.defaults };\nmore.transformRequest.push(pack);",
        "import { Setup } from 'x';\nexport const P = () => <Setup>{api}</Setup>;",
    ]);
    plain(&[
        "api.getUri({ url: '/b' });\naxios.isAxiosError(e);\naxios.isCancel(e);",
        "const more = { ...api.defaults };\nmore.timeout = 5;",
        "const n = `${api}`;",
        "[api].forEach((c, i) => { c.defaults.timeout = i; });",
    ]);
}

#[test]
fn a_client_given_to_a_name_another_file_reads_is_followed_there() {
    let file = |second: &str| {
        one_call(&[
            (
                "src/api.ts",
                "import axios from 'axios';\nexport let api; export async function load() {\nconst { data } = await api0.post('/a', { a: 1 }); data.b; }\nconst api0 = axios.create({ baseURL: '/api' }); export function init() { api = api0; }",
            ),
            ("src/b.ts", second),
        ])
    };
    assert_ne!(
        file("import { api } from './api';\napi.defaults.baseURL = '/v2';"),
        PLAIN
    );
    assert_eq!(
        file("import { api } from './api';\napi.defaults.timeout = 5;"),
        PLAIN
    );
}

#[test]
fn a_client_made_with_options_that_are_not_all_read_is_not_known() {
    let got = |options: &str| {
        super::one(&format!(
            "import got from 'got';\nconst api = got.extend({options});\napi.get('orders');"
        ))
    };
    assert_eq!(got("{ prefixUrl: '/api' }"), ["a.ts:3 GET /api/orders"]);
    assert_eq!(
        got("{ prefixUrl: '/api' }, { retry: 1 }"),
        ["a.ts:3 GET /api/orders"]
    );
    assert_eq!(
        got("{ prefixUrl: '/api' }, { prefixUrl: '/v2' }"),
        ["a.ts:3 GET /v2/orders"]
    );
    assert_ne!(
        got("{ prefixUrl: '/api' }, other"),
        ["a.ts:3 GET /api/orders"]
    );
    for option in [
        "transport: own",
        "socketPath: '/run/other.sock'",
        "env: { fetch: own }",
    ] {
        let call = call(&format!(
            "import axios from 'axios';\nconst api = axios.create({{ baseURL: '/api', {option} }});\napi.get('/a');"
        ));
        assert!(super::line(&call).ends_with("? changed"), "{option}");
    }
}

#[test]
fn a_page_whose_fetch_is_replaced_under_another_name_is_not_read() {
    let line = |setup: &str| super::line(&call(&format!("fetch('/api/a');\n{setup}")));
    for setup in [
        "(window as any).fetch = own;",
        "window['fetch'] = own;",
        "const w = window;\nw.fetch = own;",
        "Reflect.set(window, 'fetch', own);",
        "Object.defineProperties(window, { fetch: { value: own } });",
    ] {
        assert_eq!(line(setup), "a.tsx:1 ? changed", "{setup}");
    }
    for setup in [
        "(window as any).fetcher = own;",
        "const w = window;\nw.title = own;",
        "store.fetch = own;",
    ] {
        assert_eq!(line(setup), "a.tsx:1 GET /api/a", "{setup}");
    }
}

#[test]
fn a_supabase_client_with_a_fetch_of_its_own_changes_its_calls() {
    let line = |options: &str| {
        super::line(&call(&format!(
            "import {{ createClient }} from '@supabase/supabase-js';\nconst db = createClient(u, k{options});\ndb.functions.invoke('send');"
        )))
    };
    for known in [
        "",
        ", { auth: { persistSession: false } }",
        ", { global: { headers: {} } }",
    ] {
        assert_eq!(line(known), "a.tsx:3 POST [function]/send", "{known}");
    }
    for own in [
        ", { global: { fetch: own } }",
        ", options",
        ", { ...options }",
    ] {
        assert_eq!(line(own), "a.tsx:3 ? changed", "{own}");
    }
}

/// The fields read by `code` after `const res = await fetch('/api/a'); const d = await res.json();`.
fn read(code: &str) -> String {
    list(
        &call(&format!(
            "async function f() {{ const res = await fetch('/api/a'); const d = await res.json(); {code} }}"
        ))
        .read,
    )
}

/// Either only the field of the good answer, or a list that says it may hold more.
fn never_whole(rows: &[&str]) {
    let wrong: Vec<(&&str, String)> = rows
        .iter()
        .map(|row| (row, read(row)))
        .filter(|(_, found)| found != "a" && !found.ends_with('+'))
        .collect();
    assert!(wrong.is_empty(), "said to be whole: {wrong:#?}");
}

#[test]
fn a_status_asked_through_a_name_is_the_status() {
    for (code, expected) in [
        ("const { status } = res; if (status >= 400) return d.message; return d.a;", "a"),
        ("const status = res.status; if (status !== 200) return d.message; return d.a;", "a"),
        ("const ok = res.ok; if (!ok) throw new Error(d.message); return d.a;", "a"),
        ("const { ok: fine } = res; if (!fine) throw new Error(d.message); return d.a;", "a"),
        ("const failed = !res.ok; if (failed) return d.message; return d.a;", "a"),
        ("const failed = res.status >= 400; if (failed) return d.message; return d.a;", "a"),
        ("const r = res; if (!r.ok) return d.message; return d.a;", "a"),
        ("!res.ok && show(d.message); return d.a;", "a"),
        ("res.ok || show(d.message); return d.a;", "a"),
        ("res.ok && show(d.a);", "a"),
        ("if (!res.ok) { return d.message; } else { show(1); } return d.a;", "a"),
        ("if (res.ok) { show(1); } else { return d.message; } return d.a;", "a"),
        ("switch (res.status) { case 200: return d.a; case 422: return d.errors; }", "a"),
        ("const { status } = res; switch (status) { case 200: case 201: return d.a; case 404: case 422: return d.errors; }", "a"),
    ] {
        assert_eq!(read(code), expected, "{code}");
    }
}

#[test]
fn a_question_about_the_answer_that_is_not_read_leaves_the_list_open() {
    never_whole(&[
        "const status = res.status; if (status === 404) return d.message; return d.a;",
        "let failed = false; if (!res.ok) failed = true; if (failed) return d.message; return d.a;",
        "const failed = [404, 422].includes(res.status); if (failed) return d.message; return d.a;",
        "const state = { bad: !res.ok }; if (state.bad) return d.message; return d.a;",
        "const state = {}; state.bad = !res.ok; if (state.bad) return d.message; return d.a;",
        "const bad = () => !res.ok; if (bad()) return d.message; return d.a;",
        "const bad = isBad(res); if (bad) return d.message; return d.a;",
        "switch (res.status) { case 200: return d.a; default: return d.message; }",
        "switch (true) { case res.ok: return d.a; default: return d.message; }",
        "switch (res.status) { case 422: return d.errors; } return d.a;",
        "switch (res.ok) { case false: return d.message; } return d.a;",
        "try { if (!res.ok) throw 1; } catch { return d.message; } return d.a;",
        "while (!res.ok) { return d.message; } return d.a;",
        "for (; !res.ok;) { return d.message; } return d.a;",
        "do { if (!res.ok) break; return d.a; } while (false); return d.message;",
        "out: { if (!res.ok) break out; return d.a; } return d.message;",
        "if (late) { if (res.ok) return d.a; } return d.message;",
        "if (!res.ok) { if (late) return d.message; return; } return d.a;",
        "const fail = () => d.message; if (!res.ok) return fail(); return d.a;",
        "function fail() { return d.message; } if (!res.ok) return fail(); return d.a;",
        "const text = res.ok ? '' : d.message; return d.a;",
        "const kind = res.headers.get('x-error'); if (kind) return d.message; return d.a;",
        "const [status] = [res.status]; if (status >= 400) return d.message; return d.a;",
        "const { status = 200 } = res; if (status >= 400) return d.message; return d.a;",
        "if (res.status / 100 !== 2) return d.message; return d.a;",
        "const { text = d.message } = more; return d.a;",
        "with (more) { show(d.message); } return d.a;",
        "if (d.error) return d.message; return d.a;",
        "const { error } = d; if (error) return d.message; return d.a;",
    ]);
}

#[test]
fn a_field_read_before_the_check_belongs_to_either_answer() {
    // Read, then check: the field goes where its value goes.
    for (code, expected) in [
        ("const m = d.message; if (!res.ok) throw new Error(m); return d.a;", "a"),
        ("const { message = 'x' } = d; if (!res.ok) throw new Error(message); return d.a;", "a"),
        ("const m = d.message || 'Something went wrong'; if (!res.ok) throw new Error(m); return d.a;", "a"),
        ("const m = d?.message ?? 'x'; if (!res.ok) { setError(m); return; } return d.a;", "a"),
        ("const m = `Error: ${d.message}`; if (!res.ok) throw new Error(m); return d.a;", "a"),
        ("const m = d.error && d.error.message; if (!res.ok) throw new Error(m); return d.a;", "a"),
        ("const m = d.message ? d.message : 'x'; if (!res.ok) throw new Error(m); return d.a;", "a"),
        ("const m = (d.message as string)!; if (!res.ok) throw new Error(m); return d.a;", "a"),
        ("const v = d.a || 0; if (!res.ok) return; return v;", "a"),
        ("const v = d.a ?? 0; if (!res.ok) throw new Error(`${v}`); return v;", "a"),
        ("const { a } = d; if (!res.ok) return; show(a);", "a"),
    ] {
        assert_eq!(read(code), expected, "{code}");
    }
    // Where the value cannot be followed to one of the two, the list is open.
    never_whole(&[
        "log(d.message); if (!res.ok) throw new Error('x'); return d.a;",
        "const m = d.message; log(m); if (!res.ok) throw new Error(m); return d.a;",
        "const m = String(d.message); if (!res.ok) throw new Error(m); return d.a;",
        "const m = { text: d.message }; if (!res.ok) throw new Error(m.text); return d.a;",
        "let m; m = d.message; if (!res.ok) throw new Error(m); return d.a;",
        "setError(d.message ?? null); if (res.status >= 400) return; return d.a;",
        "const m = d.message || 'x'; const t = m + '!'; if (!res.ok) throw new Error(t); return d.a;",
        "log(d.message); return res.ok ? d.a : null;",
        "log(d.message); switch (res.status) { case 200: return d.a; }",
        "log(d.message); if (isBad(res)) return; return d.a;",
        "log(d.message); res.ok && show(d.a);",
        "if (late) log(d.message); if (!res.ok) return; return d.a;",
        "const { message } = d; if (!res.ok) return; return d.a;",
        "if (d.message && !res.ok) return; return d.a;",
    ]);
    // Check, then read.
    for (code, expected) in [
        ("if (!res.ok) throw new Error('x'); const v = d.a || 0; return v;", "a"),
        ("if (!res.ok) throw new Error('x'); log(d.a); return d.b;", "a b"),
        ("if (!res.ok) throw new Error('x'); log(d.a); if (res.status >= 500) return; show(d.b);", "a b"),
        ("if (res.ok) { log(d.a); }", "a"),
    ] {
        assert_eq!(read(code), expected, "{code}");
    }
    // Read inside the check.
    for (code, expected) in [
        (
            "if (!res.ok) throw new Error(d.message || 'x'); return d.a;",
            "a",
        ),
        (
            "if (!res.ok) { const m = d?.message ?? 'x'; log(m); throw new Error(m); } return d.a;",
            "a",
        ),
        (
            "if (!res.ok) { setError(`Error: ${d.message}`); return; } return d.a;",
            "a",
        ),
        (
            "if (!res.ok && d.message) show(d.message); return res.ok ? d.a : null;",
            "a",
        ),
        ("return res.ok ? d.a : d.message || 'x';", "a"),
    ] {
        assert_eq!(read(code), expected, "{code}");
    }
    // With no check at all every field is read from the answer that comes.
    assert_eq!(read("log(d.b || 'x'); return d.a;"), "a b");
}

#[test]
fn a_case_that_an_error_falls_into_is_not_the_good_answer_alone() {
    for (cases, expected) in [
        ("case 404: return; case 200: show(d.a);", "a"),
        ("case 404: log(1); break; case 200: show(d.a);", "a"),
        ("case 404: case 200: show(d.a);", "a +"),
        ("case 404: log(1); case 200: show(d.a);", "a +"),
        ("case 200: case 404: show(d.a);", "a +"),
    ] {
        assert_eq!(
            read(&format!("switch (res.status) {{ {cases} }}")),
            expected,
            "{cases}"
        );
    }
}

#[test]
fn an_answer_is_read_only_through_steps_that_are_known() {
    never_whole(&[
        "const { json } = res; const e = await json(); return e.b;",
        "const read = res.json.bind(res); const e = await read(); return [e.b, d.a];",
        "const { [key]: x } = d; return d.a;",
        "const { a, ...rest } = d; return rest.b;",
        "return 'b' in d ? 1 : d.a;",
        "res.json = other; return d.a;",
        "tell(res); return d.a;",
        "return { ok: res.ok, d };",
    ]);
    for (code, expected) in [
        ("return d.a;", "a"),
        ("console.log(res.status); return d.a;", "a"),
        (
            "if (!res.ok) throw new Error(`${res.status} ${res.statusText}`); return d.a;",
            "a",
        ),
        (
            "const type = res.headers.get('content-type'); return d.a;",
            "a",
        ),
        (
            "const go = () => save(d.a); return <B onClick={go} />;",
            "a",
        ),
        ("if (late) return null; return d.a;", "a"),
        ("if (!d) return null; return d.a;", "a"),
        ("return d.a ? d.a : null;", "a"),
        ("const e = (log(1), d); return e.a;", "a"),
        ("const copy = (0, d); return copy.b;", "b"),
        ("try { return d.a; } finally { done(); }", "a"),
        ("for (const x of list) { show(x, d.a); }", "a"),
    ] {
        assert_eq!(read(code), expected, "{code}");
    }
}

#[test]
fn an_answer_a_function_gives_to_code_that_is_not_read_may_be_read_further() {
    let read = |source: &str| list(&call(source).read);
    let get = "const getA = async () => (await fetch('/api/a')).json();\n";
    assert_eq!(
        read(&format!(
            "{get}async function x() {{ const d = await getA(); return d.a; }}"
        )),
        "a"
    );
    for other in [
        "import { useQuery } from 'q';\nconst q = () => useQuery({ queryFn: getA });",
        "const all = { getA };\nexport default all;\nstart(all);",
        "register(getA);",
    ] {
        let source =
            format!("{get}async function x() {{ const d = await getA(); return d.a; }}\n{other}");
        assert_eq!(read(&source), "a +", "{other}");
    }
    let then = |code: &str| read(&format!("fetch('/api/a').then((r) => r.json()){code};"));
    assert_eq!(then(".then().then((d) => d.a)"), "a");
    assert_eq!(then(".then(null, stop).then((d) => d.a)"), "a");
    assert_eq!(then(".then((d) => d.a, (e) => e.message)"), "a");
    assert_eq!(then(".then(function () { return arguments[0].a; })"), " +");
}

#[test]
fn an_exported_answer_may_be_read_in_another_file() {
    let read = |source: &str| list(&call(source).read);
    let get = "await (await fetch('/api/a')).json()";
    assert_eq!(read(&format!("const d = {get};\nshow(d.a);")), "a");
    assert_eq!(read(&format!("export const d = {get};\nshow(d.a);")), "a +");
    assert_eq!(
        read(&format!("const d = {get};\nshow(d.a);\nexport {{ d }};")),
        "a +"
    );
}

#[test]
fn a_form_is_whole_only_when_every_use_of_it_is_known() {
    let sent = |uses: &str| {
        list(&call(&format!(
            "const f = new FormData(); f.append('a', x); {uses} fetch('/api/a', {{ method: 'POST', body: f }});"
        )).sent)
    };
    for known in [
        "",
        "f.get('a');",
        "for (const k of f.keys()) show(k);",
        "f.has('b');",
    ] {
        assert_eq!(sent(known), "a", "{known}");
    }
    for other in [
        "f.fill(more);",
        "f['append']('b', y);",
        "const add = f.append; add('b', y);",
        "f.forEach((v, k, all) => all.append('b', v));",
    ] {
        let found = sent(other);
        assert!(found == "a b" || found.ends_with('+'), "{other}: {found}");
    }
}

#[test]
fn an_object_whose_parts_may_be_changed_in_their_place_is_not_whole() {
    let sent = |code: &str| list(&call(code).sent);
    for (code, expected) in [
        ("const o = { data: p || {} }; tell(o.data); fetch('/a', { method: 'POST', body: JSON.stringify(o.data) });", " +"),
        ("function f(p) { const o = { method: 'POST', body: p }; change(o.body); fetch('/a', o); } f({ a: 1 });", " +"),
        ("const o = { a: 1, get() { this.b = 2; } }; o.get(); fetch('/a', { method: 'POST', body: JSON.stringify(o) });", "a +"),
        ("function make() { return { a: 1 }; } const o = make(); change(o); fetch('/a', { method: 'POST', body: JSON.stringify(o) });", " +"),
    ] {
        assert_eq!(sent(code), expected, "{code}");
    }
    let address = |code: &str| super::one(code);
    assert_ne!(
        address("function make() { return { list: '/api/a' }; } const urls = make(); change(urls); fetch(urls.list);"),
        ["a.ts:1 GET /api/a"]
    );
    assert_ne!(
        address("const base = { list: '/api/a' }; const urls = { ...base }; change(urls); fetch(urls.list);"),
        ["a.ts:1 GET /api/a"]
    );
    assert_eq!(
        address("const base = { list: '/api/a' }; const urls = { ...base }; show(urls.list); fetch(urls.list);"),
        ["a.ts:1 GET /api/a"]
    );
}

#[test]
fn hooks_put_on_the_defaults_of_a_client_change_its_calls() {
    let got = |setup: &str| {
        super::line(&call(&format!(
            "import got from 'got';\nconst api = got.extend({{ mutableDefaults: true }});\n{setup}\napi.get('orders');"
        )))
    };
    assert_eq!(got(""), "a.tsx:4 GET run time");
    for setup in [
        "api.defaults.options.hooks.beforeRequest.push((o) => { o.url = move(o.url); });",
        "api.defaults.options.hooks = { beforeRequest: [move] };",
        "api.defaults.handlers.push(move);",
        "api.defaults.options.merge({ prefixUrl: x() });",
    ] {
        assert_eq!(got(setup), "a.tsx:4 ? changed", "{setup}");
    }
}

/// The fields a page reads from `useSWR('/api/a', get, ...)`.
fn read_by_swr(options: &str, code: &str, more: &[(&str, &str)]) -> String {
    let page = format!(
        "import useSWR from 'swr';\nimport useSWRMutation from 'swr/mutation';\nconst get = async (u) => (await fetch(u)).json();\nfunction P({{ go }}) {{ {} }}",
        code.replace("SWR", &format!("useSWR('/api/a', get{options})"))
            .replace("SENDS", &format!("useSWRMutation('/api/a', get{options})"))
    );
    let mut files = vec![("a.tsx", page.as_str())];
    files.extend(more);
    let calls = map(&files).side.calls;
    assert_eq!(calls.len(), 1, "{calls:#?}");
    list(&calls[0].read)
}

#[test]
fn what_swr_does_with_the_answer_is_known_or_leaves_the_list_open() {
    let plain = "const { data } = SWR; return <b>{data.a}</b>;";
    for (options, code) in [
        ("", plain),
        (", { refreshInterval: 5, onError: tell }", plain),
        ("", "const { data, isLoading } = SWR; if (isLoading) return null; return <b>{data.a}</b>;"),
        ("", "const { data, mutate } = SWR; return <b onClick={() => mutate()}>{data.a}</b>;"),
        ("", "const { data, mutate } = SWR; const on = async () => { await mutate(); }; return <b onClick={on}>{data.a}</b>;"),
        ("", "const { data, error } = SWR; return { bad: error, a: data?.a };"),
        ("", "const { trigger } = SENDS; const on = async () => { const d = await trigger({ x: 1 }); show(d.a); }; return on;"),
        ("", "const send = SENDS; const on = () => send.trigger().then((d) => show(d.a)); return on;"),
    ] {
        assert_eq!(read_by_swr(options, code, &[]), "a", "{options} {code}");
    }
    for (options, code) in [
        (", { onSuccess: (d) => show(d.b) }", plain),
        (", { use: [log] }", plain),
        (", { fallbackData: first }", plain),
        (", { ...more }", plain),
        (", options", plain),
        ("", "const { data, mutate } = SWR; mutate({ a: 1, b: 2 }); return <b>{data.a}</b>;"),
        ("", "const { data, mutate } = SWR; mutate((d) => d.b); return <b>{data.a}</b>;"),
        ("", "const { data, mutate } = SWR; mutate().then((d) => show(d.b)); return <b>{data.a}</b>;"),
        ("", "const { data, mutate } = SWR; go(mutate); return <b>{data.a}</b>;"),
        ("", "const { data, mutate } = SWR; return { a: data.a, mutate };"),
        ("", "const { trigger } = SENDS; go(trigger); return async () => { const d = await trigger(); show(d.a); };"),
        ("", "const { trigger } = SENDS; return async () => { const d = await trigger(null, { onSuccess: (d) => show(d.b) }); show(d.a); };"),
        ("", "const { data, error } = SWR; go({ bad: error }); return <b>{data.a}</b>;"),
    ] {
        let found = read_by_swr(options, code, &[]);
        assert!(found.ends_with('+'), "{options} {code}: {found}");
    }
}

#[test]
fn settings_swr_gets_for_every_call_are_read_too() {
    let plain = "const { data } = SWR; return <b>{data.a}</b>;";
    let with = |app: &str| {
        let app = format!("import {{ SWRConfig }} from 'swr';\n{app}");
        read_by_swr("", plain, &[("app.tsx", &app)])
    };
    assert_eq!(
        with("export const App = () => <SWRConfig value={{ refreshInterval: 5, fetcher }}><P /></SWRConfig>;"),
        "a"
    );
    for app in [
        "export const App = () => <SWRConfig value={{ onSuccess: (d) => show(d.b) }}><P /></SWRConfig>;",
        "export const App = () => <SWRConfig value={settings}><P /></SWRConfig>;",
        "export const App = () => <SWRConfig {...settings}><P /></SWRConfig>;",
        "export const App = () => h(SWRConfig, settings);",
        "export { SWRConfig };",
    ] {
        assert!(with(app).ends_with('+'), "{app}: {}", with(app));
    }
}
