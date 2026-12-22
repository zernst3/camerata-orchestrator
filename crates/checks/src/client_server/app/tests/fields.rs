use super::{call, map};
use crate::client_server::fields::Fields;

fn list(fields: &Fields) -> String {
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
