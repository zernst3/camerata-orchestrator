use super::*;
use serde_json::{json, Value};

/// A small app and server in one repository: `src/orders.ts` calls, `server/orders.js` answers.
fn files() -> Vec<(String, String)> {
    [
        (
            "src/orders.ts",
            "import { api } from './client';\n\nexport const cancel = (id: string) =>\n  api(`/api/orders/${id}/cancel`, {\n    method: 'POST',\n  }).then(({ order }) => order.id);\nexport const archive = (id: string) => api(ARCHIVE(id));\n",
        ),
        (
            "src/client.ts",
            "export const ARCHIVE = (id: string) => `/api/orders/${id}/archive`;\n",
        ),
        (
            "server/orders.js",
            "const router = Router();\nrouter.post('/:id/cancel', async (req, res) => {\n  res.json({ order });\n});\nrouter\n  .route('/:id')\n  .get(show)\n  .delete(remove);\n",
        ),
        ("server/main.js", "app.use('/api/orders', orders);\n"),
        ("app/api/health/route.ts", "export async function GET() {\n  return ok();\n}\n"),
        (
            "server/rest.js",
            "import * as all from './all';\nimport { orders } from '/orders';\napp.use(limit);\napp.all('*', all.handle);\nrouter.get('/', list);\nbox.use('/', orders);\n",
        ),
        (
            "server/teams.js",
            "router.post('/:teamId/members/:id', async (req, res) => {\n  const { orgId } = req.params;\n  const { email } = req.body;\n  await add(req.params.tenant, req.body.id);\n});\n",
        ),
        ("vite.config.ts", "export default {\n  server: { proxy: {\n    '/backend': 'http://localhost:4000',\n  } },\n};\n"),
    ]
    .map(|(p, t)| (p.to_string(), t.to_string()))
    .to_vec()
}

fn call() -> Value {
    json!({
        "kind": "call", "method": "post", "address": "/api/orders/${id}/cancel",
        "base": {"setting": "API_URL"}, "path": "./src/orders.ts", "line": 4, "end_line": 6,
        "sends": {"names": [], "all": true}, "reads": {"names": ["order.id", "order.id"], "all": false},
    })
}

fn route() -> Value {
    json!({
        "kind": "route", "method": "POST", "address": "/:id/cancel", "on": "router",
        "path": "server/orders.js", "line": 2, "end_line": 4,
        "needs": {"names": [], "all": true}, "gives": {"names": ["order"], "all": true},
    })
}

fn mount() -> Value {
    json!({
        "kind": "mount", "address": "/api/orders", "file": "server/orders.js", "on": "server",
        "path": "server/main.js", "line": 1,
    })
}

fn with(mut entry: Value, key: &str, value: Value) -> Value {
    entry[key] = value;
    entry
}

fn read_text(text: &str) -> PartLists {
    let files = files();
    let code = Code::new(&files, files.iter().map(|(p, _)| p.as_str()));
    let outputs = [(
        "_camerata/out/app-server-1.json".to_string(),
        text.to_string(),
    )]
    .into();
    read(&outputs, &code)
}

fn read_one(entry: Value) -> PartLists {
    read_text(&json!([entry]).to_string())
}

/// The one reason `entry` is thrown out for, and the kind it is counted under.
fn thrown_out(entry: Value) -> (String, String) {
    let lists = read_one(entry.clone());
    assert!(lists.entries.is_empty(), "{entry}");
    assert_eq!(lists.thrown_out.len(), 1, "{entry}: {lists:?}");
    assert_eq!(lists.thrown_out[0].count, 1);
    let t = &lists.thrown_out[0];
    (t.kind.clone(), t.reason.clone())
}

#[test]
fn a_right_entry_of_each_kind_is_kept_in_the_one_spelling() {
    let lists = read_text(&json!({"entries": [call(), route(), mount()]}).to_string());
    assert_eq!(lists.thrown_out, []);
    assert_eq!(lists.gaps, Vec::<String>::new());
    assert_eq!(lists.to_repair, []);
    let [Entry::Call(c), Entry::Route(r), Entry::Mount(m)] = &lists.entries[..] else {
        panic!("{:?}", lists.entries);
    };
    assert_eq!(c.method.get().unwrap(), "POST");
    assert_eq!(c.address.get().unwrap(), "/api/orders/{}/cancel");
    assert_eq!(c.place.path, "src/orders.ts");
    assert_eq!(c.reads.get().unwrap().names, ["order.id"]);
    assert_eq!(r.address.get().unwrap(), "/{}/cancel");
    assert_eq!(
        (m.place.line, m.place.end_line),
        (1, 1),
        "one line needs no last line"
    );
}

#[test]
fn an_entry_that_does_not_fit_the_code_is_thrown_out_and_counted_by_its_reason() {
    for (entry, kind, reason) in [
        (with(call(), "path", json!("src/gone.ts")), "call", NO_FILE),
        (with(call(), "end_line", json!(80)), "call", NO_LINE),
        (with(call(), "line", json!(0)), "call", NO_LINE),
        (with(call(), "end_line", json!(3)), "call", NO_LINE),
        (
            with(with(call(), "line", json!(2)), "end_line", json!(2)),
            "call",
            LINE_SHOWS_NOTHING,
        ),
        (
            with(call(), "address", json!("/api/invoices")),
            "call",
            NOT_IN_CODE,
        ),
        (
            with(route(), "address", json!("/:id/archive")),
            "route",
            NOT_IN_CODE,
        ),
        (
            with(with(route(), "line", json!(1)), "end_line", json!(1)),
            "route",
            LINE_SHOWS_NOTHING,
        ),
        (
            with(mount(), "file", json!("server/gone.js")),
            "mount",
            NO_ROUTER_FILE,
        ),
        (with(route(), "address", json!("/a/${id")), "route", BROKEN),
        (with(route(), "method", json!("")), "route", BROKEN),
        (
            with(route(), "method", json!({"not_shown": " "})),
            "route",
            BROKEN,
        ),
        (with(call(), "base", json!({"setting": ""})), "call", BROKEN),
        (
            with(call(), "base", json!({"host": "api.example.com"})),
            "call",
            BROKEN,
        ),
        (with(call(), "kind", json!("stream")), "entry", BROKEN),
        (json!("POST /api/orders"), "entry", BROKEN),
    ] {
        assert_eq!(
            thrown_out(entry.clone()),
            (kind.to_string(), reason.to_string()),
            "{entry}"
        );
    }
}

#[test]
fn what_is_missing_from_an_entry_is_named_for_the_agent() {
    for key in ["method", "address", "base", "sends", "reads", "line"] {
        let mut entry = call();
        entry.as_object_mut().unwrap().remove(key);
        let lists = read_one(entry);
        let (file, words) = &lists.to_repair[0];
        assert_eq!(file, "_camerata/out/app-server-1.json");
        assert!(
            words.contains("entry 1") && words.contains(key),
            "{key}: {words}"
        );
    }
}

#[test]
fn an_address_kept_in_another_file_is_in_the_code() {
    let entry = with(
        with(
            with(call(), "address", json!("/api/orders/{}/archive")),
            "line",
            json!(7),
        ),
        "end_line",
        json!(7),
    );
    assert_eq!(read_one(entry).entries.len(), 1);
}

#[test]
fn a_route_is_shown_by_its_method_or_by_the_path_of_its_file() {
    let by_method = with(
        with(
            with(route(), "address", json!("/:id")),
            "method",
            json!("DELETE"),
        ),
        "line",
        json!(8),
    );
    assert_eq!(
        read_one(with(by_method, "end_line", json!(8)))
            .entries
            .len(),
        1
    );
    let by_path = json!({
        "kind": "route", "method": "GET", "address": "/api/health", "on": "server",
        "path": "app/api/health/route.ts", "line": 1, "end_line": 3,
        "needs": {"names": [], "all": true}, "gives": {"not_shown": "made in a helper"},
    });
    assert_eq!(read_one(by_path).entries.len(), 1);
}

#[test]
fn an_entry_of_another_part_is_no_gap_and_is_not_asked_for_again() {
    let files = files();
    let code = Code::new(&files, ["server/orders.js"]);
    let outputs = [("app-server-1.json".to_string(), json!([call()]).to_string())].into();
    let lists = read(&outputs, &code);
    assert_eq!(lists.thrown_out[0].reason, OTHER_PART);
    assert_eq!(lists.to_repair, []);
    assert_eq!(lists.gaps, Vec::<String>::new());
}

#[test]
fn a_list_that_cannot_be_read_is_a_gap_and_is_asked_for_again() {
    for text in ["[{]", "{\"routes\": []}", "7"] {
        let lists = read_text(text);
        assert_eq!(lists.to_repair.len(), 1, "{text}");
        assert_eq!(lists.gaps.len(), 1, "{text}");
        assert!(
            lists.gaps[0].contains("app-server-1.json"),
            "{:?}",
            lists.gaps
        );
    }
    let none = read(&BTreeMap::new(), &Code::new(&files(), []));
    assert_eq!(none.gaps, ["it gave no list"]);
    // An empty list is a list.
    assert_eq!(
        read_text("[]"),
        PartLists {
            files: 1,
            ..PartLists::default()
        }
    );
}

#[test]
fn the_same_entry_twice_is_one() {
    let lists = read_text(&json!([call(), call()]).to_string());
    assert_eq!(lists.entries.len(), 1);
    assert_eq!(lists.thrown_out, []);
}

#[test]
fn a_part_that_writes_without_an_end_is_cut_and_leaves_a_gap() {
    let many: Vec<Value> = (0..MAX_ENTRIES + 5)
        .map(|n| {
            with(
                call(),
                "reads",
                json!({"names": [format!("f{n}")], "all": true}),
            )
        })
        .collect();
    let lists = read_text(&json!(many).to_string());
    assert_eq!(lists.entries.len(), MAX_ENTRIES);
    assert_eq!(lists.gaps.len(), 1);
}

#[test]
fn a_host_keeps_no_name_no_password_and_no_path() {
    let entry = with(
        with(
            call(),
            "base",
            json!({"host": "HTTPS://user:secret@api.example.com:8443/api"}),
        ),
        "address",
        json!("/orders/${id}/cancel"),
    );
    let lists = read_one(entry);
    let Entry::Call(c) = &lists.entries[0] else {
        panic!("{lists:?}");
    };
    assert_eq!(c.base, Base::Host("https://api.example.com:8443".into()));
    assert_eq!(c.address.get().unwrap(), "/api/orders/{}/cancel");
}

#[test]
fn a_secret_value_an_agent_copied_is_replaced() {
    let key = format!("sk_live_{}", "4eC39HqLyjWDarjtT1zdp7dc");
    let entry = with(
        call(),
        "reads",
        json!({"not_shown": format!("it needs {key}")}),
    );
    let saved = serde_json::to_string(&read_one(entry).entries).unwrap();
    assert!(saved.contains("it needs"), "{saved}");
    assert!(!saved.contains(&key), "{saved}");
}

#[test]
fn the_parts_of_a_repository_are_joined_in_the_order_of_the_code() {
    let one = read_one(call());
    let two = read_text(&json!([route(), with(route(), "line", json!(90))]).to_string());
    let three = read_one(with(route(), "path", json!("server/gone.js")));
    let lists = join([
        ("one".to_string(), Some(one)),
        ("two".to_string(), Some(two)),
        ("three".to_string(), Some(three)),
        ("four".to_string(), None),
    ]);
    assert_eq!(
        lists.entries.iter().map(Entry::kind).collect::<Vec<_>>(),
        ["route", "call"]
    );
    assert_eq!(
        lists
            .thrown_out
            .iter()
            .map(|t| (t.reason.as_str(), t.count))
            .collect::<Vec<_>>(),
        [(NO_FILE, 1), (NO_LINE, 1)]
    );
    assert_eq!(
        lists.gaps,
        [Gap {
            part: "four".into(),
            reason: "it was not reviewed".into(),
            only_calls: false,
        }]
    );
}

fn plain(kind: &str, method: &str, address: &str, path: &str, line: usize) -> Value {
    let names = json!({"names": [], "all": true});
    let mut entry = json!({
        "kind": kind, "method": method, "address": address, "path": path, "line": line,
    });
    let keys: [(&str, Value); 3] = match kind {
        "route" => [
            ("on", json!("router")),
            ("needs", names.clone()),
            ("gives", names),
        ],
        _ => [
            ("base", json!("same_origin")),
            ("sends", names.clone()),
            ("reads", names),
        ],
    };
    for (key, value) in keys {
        entry[key] = value;
    }
    entry
}

#[test]
fn an_address_without_a_word_is_kept_only_where_the_line_shows_it() {
    for (method, address, line) in [("*", "/{*}", 1), ("*", "/{*}", 3), ("GET", "/{}", 2)] {
        assert_eq!(
            thrown_out(plain("route", method, address, "server/rest.js", line)).1,
            LINE_SHOWS_NOTHING,
            "line {line}"
        );
    }
    for (method, address, line) in [("*", "/{*}", 4), ("GET", "/", 5), ("*", "/", 6)] {
        let lists = read_one(plain("route", method, address, "server/rest.js", line));
        assert_eq!(lists.entries.len(), 1, "line {line}: {:?}", lists.to_repair);
    }
    let mut by_file = plain("route", "GET", "/{}", "app/api/health/route.ts", 2);
    by_file["end_line"] = json!(2);
    assert_eq!(read_one(by_file).entries.len(), 1);
}

#[test]
fn a_call_stands_where_its_address_or_a_name_that_leads_to_it_stands() {
    let rest = |line| plain("call", "GET", "/orders", "server/rest.js", line);
    assert_eq!(thrown_out(rest(2)).1, LINE_SHOWS_NOTHING, "an import");
    assert_eq!(thrown_out(rest(4)).1, LINE_SHOWS_NOTHING, "another line");
    // `ARCHIVE` is written with the address in another file.
    let named = |line| {
        plain(
            "call",
            "GET",
            "/api/orders/{}/archive",
            "src/orders.ts",
            line,
        )
    };
    assert_eq!(read_one(named(7)).entries.len(), 1);
    assert_eq!(thrown_out(named(5)).1, LINE_SHOWS_NOTHING);
}

#[test]
fn a_part_of_the_address_is_no_field_the_server_needs() {
    let mut entry = plain(
        "route",
        "POST",
        "/:teamId/members/:id",
        "server/teams.js",
        1,
    );
    entry["end_line"] = json!(5);
    entry["needs"] = json!({
        "names": ["teamId", "orgId", "tenant", "email", "id"], "all": true,
    });
    let lists = read_one(entry);
    let Entry::Route(r) = &lists.entries[0] else {
        panic!("{lists:?}");
    };
    // `id` is read from the body as well.
    let needs = r.needs.get().unwrap();
    assert_eq!(needs.names, ["email", "id"]);
    // The lines read a body, so one of the names left out may stand there as well.
    assert!(!needs.all);

    let of = |handler: &str, names: &[&str]| {
        let files = [("server/a.js".to_string(), handler.to_string())];
        let code = Code::new(&files, ["server/a.js"]);
        let entry = with(
            plain("route", "DELETE", "/orders/:id", "server/a.js", 1),
            "needs",
            json!({ "names": names, "all": true }),
        );
        let text = json!([entry]).to_string();
        let lists = read(&[("app-server-1.json".to_string(), text)].into(), &code);
        match &lists.entries[..] {
            [Entry::Route(route)] => route.needs.get().unwrap().clone(),
            other => panic!("{other:?}"),
        }
    };
    let plainly = of(
        "app.delete('/orders/:id', (req, res) => drop(req.params.id));",
        &["id"],
    );
    assert_eq!((plainly.names.len(), plainly.all), (0, true));
    let hidden = of(
        "app.delete('/orders/:id', check(OrderSchema), drop);",
        &["id"],
    );
    assert_eq!((hidden.names.len(), hidden.all), (0, false));
}

#[test]
fn a_rewrite_is_read_and_checked_like_the_others() {
    let rule = json!({
        "kind": "rewrite", "address": "/backend/{*}", "path": "vite.config.ts", "line": 3,
        "base": {"host": "http://localhost:4000/api"}, "to": "/{*}",
    });
    let lists = read_one(rule.clone());
    assert_eq!(lists.thrown_out, [], "{:?}", lists.to_repair);
    let saved = serde_json::to_value(&lists.entries[0]).unwrap();
    assert_eq!(saved["kind"], "rewrite");
    assert_eq!(saved["base"], json!({"host": "http://localhost:4000"}));
    assert_eq!(saved["to"], "/api/{*}");
    assert_eq!(
        thrown_out(with(rule.clone(), "line", json!(1))),
        ("rewrite".to_string(), LINE_SHOWS_NOTHING.to_string())
    );
    assert_eq!(
        thrown_out(with(rule, "address", json!("/other/{*}"))).1,
        NOT_IN_CODE
    );
}

#[test]
fn what_code_asks_of_a_file_is_read_once() {
    let files = files();
    let code = Code::new(&files, files.iter().map(|(p, _)| p.as_str()));
    let file = &code.files["src/orders.ts"];
    let (first, again) = (file.words(), file.words());
    assert!(std::ptr::eq(first, again));
    assert!(std::ptr::eq(file.lines(), file.lines()));
}

#[test]
fn a_call_may_reach_its_address_over_more_than_one_name() {
    let text = "import { get } from '/orders/list';\n\
        const BASE = '/orders';\n\
        const url = `${BASE}?x=1`;\n\
        const options = {\n  method: 'GET',\n};\n\
        get(url, options);\n\
        send(other);\n";
    let files = vec![("src/a.ts".to_string(), text.to_string())];
    let code = Code::new(&files, ["src/a.ts"]);
    let at = |line: usize| {
        let entry = plain("call", "GET", "/orders", "src/a.ts", line);
        let outputs = [("app-server-1.json".to_string(), json!([entry]).to_string())].into();
        read(&outputs, &code).entries.len()
    };
    assert_eq!([1, 3, 5, 7, 8].map(at), [0, 1, 0, 1, 0]);
}

#[test]
fn a_line_that_only_imports_shows_nothing() {
    for line in [
        "import { orders } from '/orders';",
        "} from \"./orders\";",
        "export * from './orders';",
        "export { orders } from './orders';",
        "from app.orders import router",
        "import app.orders",
        "use crate::orders::router;",
        "using Acme.Orders;",
        "const orders = require('./orders');",
        "require_relative 'orders'",
    ] {
        assert!(shown::imports_only(line), "{line}");
    }
    for line in [
        "app.use('/orders', require('./orders'));",
        "const { orders } = await load('/orders');",
        "export const orders = api.get('/orders');",
        "using var client = new HttpClient();",
        "router.get('/orders', list);",
        "import('/orders').then(run);",
    ] {
        assert!(!shown::imports_only(line), "{line}");
    }
}

/// A server whose answer comes from a type of its own, beside an app that reads more.
fn with_an_invented_name(gives: &[&str]) -> Vec<Entry> {
    let files = [
        (
            "server/invoices.ts",
            "import { loadInvoice } from './store';\nrouter.get('/invoices/:id', async (req, res) => {\n  res.json({ invoice: await loadInvoice(req.params.id) });\n});\n",
        ),
        (
            "server/store.ts",
            "import { InvoiceRow } from './rows';\nexport async function loadInvoice(id): Promise<InvoiceRow> {\n  return db.first(id);\n}\n",
        ),
        ("server/rows.ts", "export interface InvoiceRow {\n  id: string;\n  due_on: string;\n}\n"),
        (
            "src/page.ts",
            "const { invoice } = await get(`/invoices/${id}`);\nshow(invoice.paid_at, invoice.due_on);\n",
        ),
    ]
    .map(|(p, t)| (p.to_string(), t.to_string()));
    let code = Code::new(&files, files.iter().map(|(p, _)| p.as_str()));
    let route = with(
        plain("route", "GET", "/invoices/:id", "server/invoices.ts", 2),
        "gives",
        json!({"names": gives, "all": true}),
    );
    let route = with(route, "on", json!("server"));
    let call = with(
        plain("call", "GET", "/invoices/{}", "src/page.ts", 1),
        "reads",
        json!({"names": ["invoice.paid_at"], "all": true}),
    );
    let text = json!([route, call]).to_string();
    let lists = read(&[("app-server-1.json".to_string(), text)].into(), &code);
    assert_eq!(lists.thrown_out, [], "{:?}", lists.to_repair);
    lists.entries
}

#[test]
fn an_invented_name_never_makes_a_call_read_as_compared() {
    let compare = |gives: &[&str]| {
        let lists = RepoLists {
            entries: with_an_invented_name(gives),
            ..RepoLists::default()
        };
        let saved = camerata_api_types::app_server::Saved::Read(lists);
        crate::app_server::pair::compare(&[("acme/shop".to_string(), saved)].into())
    };
    // The app reads `paid_at`, and only the app's own file holds that word.
    let out = compare(&["invoice.id", "invoice.paid_at"]);
    assert_eq!((out.compared, out.fields_compared), (1, 0));
    assert_eq!(out.fields_not_compared.len(), 1);
    // The names that stand in the type the answer has are held.
    let out = compare(&["invoice.id", "invoice.due_on"]);
    assert_eq!(out.fields_compared, 1);
    assert_eq!(out.differences[0].names, ["invoice.paid_at"]);
    // Another spelling is another name, and nobody can say who is right.
    let out = compare(&["invoice.id", "invoice.dueOn"]);
    assert_eq!((out.fields_compared, out.differences.len()), (0, 0));
    let entries = with_an_invented_name(&["invoice.dueOn"]);
    let Entry::Route(route) = &entries[0] else {
        panic!("{entries:?}");
    };
    let Shown::NotShown { not_shown } = &route.gives else {
        panic!("{route:?}");
    };
    assert!(
        not_shown.ends_with("only in another spelling"),
        "{not_shown}"
    );
}

#[test]
fn a_method_that_is_nowhere_in_the_code_is_not_shown() {
    let method = |entry: Value| match &read_one(entry).entries[0] {
        Entry::Call(c) => c.method.get().cloned(),
        Entry::Route(r) => r.method.get().cloned(),
        _ => None,
    };
    assert_eq!(method(call()).as_deref(), Some("POST"));
    assert_eq!(method(with(call(), "method", json!("PATCH"))), None);
    // Its own lines name another one.
    assert_eq!(method(with(call(), "method", json!("GET"))), None);
    assert_eq!(method(with(route(), "method", json!("PUT"))), None);
    // A request that names none is a GET.
    let mut archive = with(call(), "address", json!("/api/orders/{}/archive"));
    archive["line"] = json!(7);
    archive["end_line"] = json!(7);
    assert_eq!(
        method(with(archive, "method", json!("GET"))).as_deref(),
        Some("GET")
    );
}

#[test]
fn the_answer_of_a_controller_is_held_against_the_controller() {
    let own = |path: &str, text: &str| (path.to_string(), text.to_string());
    let body = "async show(req, res) {\n    res.json({ id: 1, dueDate: 2 });\n  }";
    for (routes, controller) in [
        (
            "router.get('/orders/:id', controller.show);",
            "exports.show = async (req, res) => {\n  res.json({ id: 1, dueDate: 2 });\n};"
                .to_string(),
        ),
        (
            "router.get('/orders/:id', controller.show.bind(controller));",
            format!("class Handlers {{\n  {body}\n}}\nmodule.exports = new Handlers();"),
        ),
    ] {
        let routes = format!("const controller = require('../controllers/orders');\n{routes}\n");
        let files = [
            own("routes/orders.js", &routes),
            own("controllers/orders.js", &controller),
            own("lib/other.js", "exports.never = { colour: 1 };"),
        ];
        let code = Code::new(&files, files.iter().map(|(path, _)| path.as_str()));
        let gives = |names: &[&str]| {
            let entry = json!([{
                "kind": "route", "method": "GET", "address": "/orders/{}", "on": "router",
                "path": "routes/orders.js", "line": 2, "end_line": 2,
                "needs": { "names": [], "all": true }, "gives": { "names": names, "all": true },
            }]);
            let text = [("app-server-1.json".to_string(), entry.to_string())].into();
            let lists = read(&text, &code);
            let [Entry::Route(route)] = lists.entries.as_slice() else {
                panic!("{:?}", lists.to_repair);
            };
            route.gives.get().is_some()
        };
        assert!(gives(&["id", "dueDate"]), "{controller}");
        assert!(!gives(&["id", "colour"]), "{controller}");
    }
}
