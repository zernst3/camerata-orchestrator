use super::{call, map};
use crate::client_server::fields::Fields;

pub(super) fn list(fields: &Fields) -> String {
    let names: Vec<&str> = fields.names.iter().map(String::as_str).collect();
    let more = if fields.complete { "" } else { " +" };
    format!("{}{more}", names.join(" "))
}

fn sent(source: &str) -> String {
    list(&call(source).sent)
}

fn read(source: &str) -> String {
    list(&call(source).read)
}

#[test]
fn the_keys_of_a_body_are_the_fields_sent() {
    assert_eq!(
        sent("fetch('/a/b', { method: 'POST', body: JSON.stringify({ email, name: n, 'zip': 1 }) });"),
        "email name zip"
    );
    assert_eq!(
        sent("const base = { a: 1 };\nfetch('/a/b', { body: JSON.stringify({ ...base, b: 2 }) });"),
        "a b"
    );
    assert_eq!(
        sent("import axios from 'axios';\naxios.post('/a/b', { email });"),
        "email"
    );
    assert_eq!(
        sent("import ky from 'ky';\nky.post('/a/b', { json: { email } });"),
        "email"
    );
    assert_eq!(
        sent("supabase.functions.invoke('x', { body: { id: 1 } });"),
        "id"
    );
    assert_eq!(sent("fetch('/a/b');"), "");
}

#[test]
fn a_body_that_is_not_all_shown_says_it_may_hold_more() {
    assert_eq!(
        sent("fetch('/a/b', { body: JSON.stringify({ ...form, email }) });"),
        "email +"
    );
    assert_eq!(sent("fetch('/a/b', { body: JSON.stringify(form) });"), " +");
    assert_eq!(
        sent("const b = { a: 1 };\nb.c = 2;\nfetch('/a/b', { body: JSON.stringify(b) });"),
        "a +"
    );
    assert_eq!(
        sent("fetch('/a/b', { body: JSON.stringify({ [k]: 1 }) });"),
        " +"
    );
}

#[test]
fn a_form_is_read_by_what_is_appended() {
    assert_eq!(
        sent("async function f() { const d = new FormData();\nd.append('file', x);\nd.set('kind', 'a');\nawait fetch('/a/b', { method: 'POST', body: d }); }"),
        "file kind"
    );
    assert_eq!(
        sent("async function f() { const d = new FormData();\nd.append('file', x);\nfill(d);\nawait fetch('/a/b', { method: 'POST', body: d }); }"),
        "file +"
    );
}

#[test]
fn the_query_is_read_from_the_address_and_the_options() {
    let query = |source: &str| list(&call(source).query);
    assert_eq!(query("fetch(`/a/b?status=open&page=${p}`);"), "page status");
    assert_eq!(query("fetch(`/a/b?${q}`);"), " +");
    assert_eq!(query("fetch(`/a/b${q}`);"), " +");
    assert_eq!(
        query("fetch(`/a/b?${new URLSearchParams({ page: '1' })}`);"),
        "page"
    );
    assert_eq!(
        query("import axios from 'axios';\naxios.get('/a/b', { params: { page: 1 } });"),
        "page"
    );
}

#[test]
fn the_fields_read_from_an_answer_are_listed() {
    assert_eq!(
        read("async function f() { const res = await fetch('/a/b');\nconst order = await res.json();\nshow.textContent = order.total; if (order?.paid) {} const { id } = order; }"),
        "id paid total"
    );
}

#[test]
fn the_answer_is_followed_through_then_axios_and_swr() {
    assert_eq!(
        read("fetch('/a/b').then((r) => r.json()).then((d) => { d.total; });"),
        "total"
    );
    assert_eq!(
        read("fetch('/a/b').then((r) => { return r.json(); }).then(({ total, tax = 1 }) => {});"),
        "tax total"
    );
    assert_eq!(
        read("import axios from 'axios';\nasync function f() { const { data } = await axios.get('/a/b'); data.total; }"),
        "total"
    );
    assert_eq!(
        read("import axios from 'axios';\nasync function f() { const res = await axios.get('/a/b'); res.data.total; res.status; }"),
        "total"
    );
    assert_eq!(
        read("import useSWR from 'swr';\nconst g = (u) => fetch(u).then((r) => r.json());\nfunction P() { const { data, error } = useSWR('/a/b', g); return <b>{data.total}</b>; }"),
        "total"
    );
}

#[test]
fn a_wrapper_that_gives_the_answer_back_is_followed_one_step() {
    let source = "async function api(p) { const res = await fetch('/api' + p);
  if (!res.ok) { const problem = await res.json(); throw new Error(problem.message); }
  return res.json(); }
async function page() { const order = await api('/order'); return order.total; }
";
    assert_eq!(read(source), "total", "the error answer is kept apart");
}

#[test]
fn a_function_that_gives_the_answer_back_is_read_by_its_callers() {
    let get = "export const getOrder = (id) => fetch(`/api/orders/${id}`).then((r) => r.json());\n";
    assert_eq!(read(get), " +", "nobody in sight calls it");
    assert_eq!(
        read(&format!(
            "{get}async function a() {{ const o = await getOrder(x.id); o.total; }}\ngetOrder(y.id).then((o) => {{ o.paid; }});"
        )),
        "paid total"
    );
    assert_eq!(
        read(&format!("{get}const again = () => getOrder(x.id);")),
        " +"
    );
}

#[test]
fn an_answer_handed_on_whole_may_be_read_further() {
    assert_eq!(
        read("fetch('/a/b').then((r) => r.json()).then(setOrder);"),
        " +"
    );
    assert_eq!(
        read("async function f() { const d = await (await fetch('/a/b')).json(); show(d); d.id; }"),
        "id +"
    );
    assert_eq!(
        read("async function f() { const d = await (await fetch('/a/b')).json(); return d.map((x) => x.id); }"),
        " +"
    );
    assert_eq!(read("fetch('/a/b');"), "", "an answer nobody reads");
}

#[test]
fn a_list_of_fields_past_the_limit_says_it_may_hold_more() {
    let keys: Vec<String> = (0..60).map(|i| format!("k{i}: 1")).collect();
    let call = call(&format!(
        "fetch('/a/b', {{ body: JSON.stringify({{ {} }}) }});",
        keys.join(", ")
    ));
    assert_eq!(call.sent.names.len(), 40);
    assert!(!call.sent.complete);
    assert!(map(&[]).side.calls.is_empty());
}

#[test]
fn a_body_that_is_changed_on_the_way_may_hold_more() {
    let wrapper = |change: &str| {
        sent(&format!(
            "import axios from 'axios';\nfunction post(path, data) {{ {change} return axios.post(path, data); }}\n\
             function add(d) {{ d.orgId = 1; }}\nfunction look(d) {{ return d.a; }}\npost('/a/b', {{ a: 1 }});"
        ))
    };
    for change in [
        "data.orgId = org();",
        "Object.assign(data, org());",
        "add(data);",
        "elsewhere(data);",
    ] {
        assert_eq!(wrapper(change), " +", "{change}");
    }
    for change in [
        "",
        "look(data);",
        "console.log(data);",
        "Object.keys(data);",
    ] {
        assert_eq!(wrapper(change), "a", "{change}");
    }
    let local = |change: &str| {
        sent(&format!(
            "const d = {{ a: 1 }};\n{change}\nfetch('/a/b', {{ method: 'POST', body: JSON.stringify(d) }});"
        ))
    };
    assert_eq!(local("fill(d);"), "a +");
    assert_eq!(local("console.log(d);"), "a");
}

#[test]
fn a_query_that_is_added_to_is_read_with_the_additions() {
    let query = |change: &str| {
        list(
            &call(&format!(
                "const p = new URLSearchParams({{ page: '1' }});\n{change}\nfetch(`/api/p?${{p}}`);"
            ))
            .query,
        )
    };
    assert_eq!(query("p.set('q', q);"), "page q");
    assert_eq!(query("p.set(name, q);"), "page +");
    assert_eq!(query("fill(p);"), "page +");
    assert_eq!(query("p.delete('page');"), "page +");
    assert_eq!(query("console.log(p);"), "page");
    assert_eq!(query(""), "page");
    assert_eq!(
        list(
            &call("const p = new URLSearchParams();\np.append('q', q);\nfetch(`/a/b?${p}`);").query
        ),
        "q"
    );
}

#[test]
fn a_name_that_holds_two_answers_belongs_to_neither() {
    let reads = |source: &str| -> Vec<String> {
        map(&[("a.ts", source)])
            .side
            .calls
            .iter()
            .map(|c| list(&c.read))
            .collect()
    };
    assert_eq!(
        reads(
            "import axios from 'axios';\nasync function f() {\n\
             let res = await axios.get('/api/user'); setUser(res.data.email);\n\
             res = await axios.get('/api/plan'); setPlan(res.data.price); }"
        ),
        [" +", " +"]
    );
    assert_eq!(
        reads(
            "async function f() { let r = await fetch('/api/user'); let d = await r.json(); d.email;\n\
             r = await fetch('/api/plan'); d = await r.json(); d.price; }"
        ),
        [" +", " +"]
    );
    assert_eq!(
        reads("async function f() { let d = await (await fetch('/a/b')).json(); d.x; d = local(); d.y; }"),
        [" +"]
    );
    assert_eq!(
        reads("fetch('/a/b').then((r) => r.json()).then((d) => { d = other; d.x; });"),
        [" +"]
    );
    assert_eq!(
        reads(
            "function f() { var d = fetch('/a/b').then((r) => r.json()); var d = local(); d.x; }"
        ),
        [" +"]
    );
    for first in ["let d;", "let d = null;", "let d = [];"] {
        assert_eq!(
            reads(&format!(
                "async function f() {{ {first} d = await (await fetch('/a/b')).json(); d.x; }}"
            )),
            ["x"],
            "{first}"
        );
    }
}

#[test]
fn whether_an_object_changes_does_not_depend_on_who_asks_first() {
    // The body is read at `fetch` and at `wrap`: both see the same uses.
    for order in ["save(d);\nkeep(d);", "keep(d);\nsave(d);"] {
        let source = format!(
            "import axios from 'axios';\nconst save = (b) => axios.post('/a', b);\n\
             const keep = (b) => {{ b.c = 1; return axios.post('/b', b); }};\nconst d = {{ a: 1 }};\n{order}"
        );
        let map = map(&[("a.ts", &source)]);
        assert_eq!(map.side.calls.len(), 2);
        for call in &map.side.calls {
            assert!(!call.sent.complete, "{order}: {call:?}");
        }
    }
}
