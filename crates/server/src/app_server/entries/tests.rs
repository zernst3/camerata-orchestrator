use super::*;
use serde_json::{json, Value};

/// A small app and server in one repository: `src/orders.ts` calls, `server/orders.js` answers.
fn files() -> Vec<(String, String)> {
    [
        (
            "src/orders.ts",
            "import { api } from './client';\n\nexport const cancel = (id: string) =>\n  api(`/api/orders/${id}/cancel`, {\n    method: 'POST',\n  });\nexport const archive = (id: string) => api(ARCHIVE(id));\n",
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
        "kind": "mount", "address": "/api/orders", "file": "server/orders.js",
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
            reason: "it was not reviewed".into()
        }]
    );
}
