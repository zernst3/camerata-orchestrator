//! An invoice app and its server, their lists, and a reviewer that answers from a script. The
//! lists hold a missing address, a wrong method, a name that is not sent and one that is not given.

use std::collections::BTreeMap;

use camerata_api_types::app_server::{Comparison, RepoLists, Saved};
use serde_json::{json, Value};

use super::sheet::{Sheet, SHEET_PATH};
use super::{room_files, Lists, RepoCode};
use crate::ai_audit::agent_finder::room::Room;
use crate::ai_audit::agent_finder::{Piece, ScriptStep};
use crate::app_server::{entries, pair};

pub const WEB: &str = "acme/web";
pub const API: &str = "acme/api";

const WEB_CODE: &str = "import { http } from './http';
export const list = () => http.get('/invoices');
export const one = (id) => http.get(`/invoices/${id}`).then((i) => [i.id, i.due_on]);
export const remind = (id) => http.post(`/invoices/${id}/remind`);
export const save = (id, total) => http.put(`/invoices/${id}`, { total });
export const create = (total) => http.post('/invoices', { total });
";

const API_CODE: &str = "app.get('/invoices', list);
app.get('/invoices/:id', (req, res) => res.json({ id: 1, due_date: 2 }));
app.patch('/invoices/:id', change);
app.post('/invoices', (req, res) => {
  const { total, customer } = req.body;
  if (!customer) return res.status(400).end();
  res.json({ id: 1 });
});
";

/// Two calls that agree with the server, so that enough calls say which server the setting names.
const WEB_CUSTOMERS: &str = "import { http } from './http';
export const customers = () => http.get('/customers');
export const customer = (id) => http.get(`/customers/${id}`);
";
const API_CUSTOMERS: &str = "app.get('/customers', customers);
app.get('/customers/:id', customer);
";

pub fn code(extra: &str) -> Vec<(String, Vec<(String, String)>)> {
    let file = |path: &str, text: String| (path.to_string(), text);
    vec![
        (
            WEB.to_string(),
            vec![
                file("src/api.ts", WEB_CODE.to_string()),
                file("src/customers.ts", WEB_CUSTOMERS.to_string()),
                file(
                    "src/view.ts",
                    "// The day it is due.\nexport const day = (i) => i.due_on;\n".to_string(),
                ),
            ],
        ),
        (
            API.to_string(),
            vec![
                file("server.js", format!("{API_CODE}{extra}")),
                file("customers.js", API_CUSTOMERS.to_string()),
                file("README.md", "How to remind a customer.\n".to_string()),
            ],
        ),
    ]
}

/// Add files to the app and to its server.
pub fn more_files(
    code: &mut [(String, Vec<(String, String)>)],
    web: &[(&str, &str)],
    api: &[(&str, &str)],
) {
    for (files, more) in code.iter_mut().zip([web, api]) {
        let more = more.iter().map(|(p, t)| (p.to_string(), t.to_string()));
        files.1.extend(more);
    }
}

pub fn names(names: &[&str]) -> Value {
    json!({ "names": names, "all": true })
}

fn call(method: &str, line: usize, address: &str, sends: &[&str], reads: &[&str]) -> Value {
    json!({
        "kind": "call", "method": method, "address": address, "base": { "setting": "API_URL" },
        "path": "src/api.ts", "line": line, "end_line": line,
        "sends": names(sends), "reads": names(reads),
    })
}

fn route(
    method: &str,
    lines: (usize, usize),
    address: &str,
    needs: &[&str],
    gives: &[&str],
) -> Value {
    json!({
        "kind": "route", "method": method, "address": address, "on": "server",
        "path": "server.js", "line": lines.0, "end_line": lines.1,
        "needs": names(needs), "gives": names(gives),
    })
}

/// The lists as the agents wrote them, after `change`.
pub fn lists(
    code: &[RepoCode],
    change: impl Fn(&mut Vec<Value>, &mut Vec<Value>),
) -> BTreeMap<String, Saved<RepoLists>> {
    let mut web = vec![
        call("GET", 2, "/invoices", &[], &[]),
        call("GET", 3, "/invoices/{}", &[], &["id", "due_on"]),
        call("POST", 4, "/invoices/{}/remind", &[], &[]),
        call("PUT", 5, "/invoices/{}", &["total"], &[]),
        call("POST", 6, "/invoices", &["total"], &[]),
    ];
    let mut api = vec![
        route("GET", (1, 1), "/invoices", &[], &[]),
        route("GET", (2, 2), "/invoices/{}", &[], &["id", "due_date"]),
        route("PATCH", (3, 3), "/invoices/{}", &[], &[]),
        route("POST", (4, 8), "/invoices", &["total", "customer"], &["id"]),
    ];
    for (line, address) in [(2, "/customers"), (3, "/customers/{}")] {
        let mut one = call("GET", line, address, &[], &[]);
        one["path"] = json!("src/customers.ts");
        web.push(one);
        let mut one = route("GET", (line - 1, line - 1), address, &[], &[]);
        one["path"] = json!("customers.js");
        api.push(one);
    }
    change(&mut web, &mut api);
    let read = |repo: &str, list: Vec<Value>| {
        let files = &code.iter().find(|c| c.repo == repo).unwrap().files;
        let all = entries::Code::new(files, files.iter().map(|(p, _)| p.as_str()));
        let written = serde_json::to_string(&list).unwrap();
        let outputs = BTreeMap::from([("app-server-1.json".to_string(), written)]);
        let part = entries::read(&outputs, &all);
        assert_eq!(part.to_repair, [], "{repo}: every entry fits its code");
        let whole = entries::join([("part 1 of 1".to_string(), Some(part))]);
        (repo.to_string(), Saved::Read(whole))
    };
    BTreeMap::from([read(WEB, web), read(API, api)])
}

/// What a reviewer that reads the code right writes for each question: missing address, wrong
/// method, not sent, not given.
pub fn right_answers() -> Vec<Value> {
    let server = |lines: (usize, usize), method: &str, address: &str| {
        json!({
            "path": "1-api/server.js", "line": lines.0, "end_line": lines.1, "method": method,
            "address": address,
        })
    };
    let answer = |n: u32, call: Value, server: Value, severity: &str| {
        json!({
            "n": n, "call": call, "server": server, "answer": "differ",
            "why": "the code shows it", "severity": severity,
        })
    };
    let mut needs = server((4, 8), "POST", "/invoices");
    needs["needs"] = names(&["total", "customer"]);
    let mut gives = server((2, 2), "GET", "/invoices/{}");
    gives["gives"] = names(&["id", "due_date"]);
    vec![
        answer(
            1,
            json!({ "method": "POST", "address": "/invoices/{}/remind" }),
            server((2, 2), "GET", "/invoices/{}"),
            "high",
        ),
        answer(
            2,
            json!({ "method": "PUT", "address": "/invoices/{}" }),
            server((3, 3), "PATCH", "/invoices/{}"),
            "high",
        ),
        answer(
            3,
            json!({ "method": "POST", "address": "/invoices", "sends": names(&["total"]) }),
            needs,
            "high",
        ),
        answer(
            4,
            json!({ "method": "GET", "address": "/invoices/{}", "reads": names(&["id", "due_on"]) }),
            gives,
            "low",
        ),
    ]
}

pub fn read(path: &str) -> ScriptStep {
    ScriptStep::Read {
        path: path.to_string(),
        first_line: 1,
        count: 2000,
    }
}

pub fn write(answers: &[Value]) -> ScriptStep {
    ScriptStep::Write {
        path: "_camerata/out/answers-1.json".to_string(),
        text: serde_json::to_string(answers).unwrap(),
    }
}

/// The steps of a careful reviewer that writes `answers`.
pub fn careful(answers: &[Value]) -> Vec<ScriptStep> {
    vec![
        read(SHEET_PATH),
        ScriptStep::Grep("remind".to_string()),
        write(answers),
    ]
}

/// Everything one second look needs.
pub struct Case {
    pub code: Vec<RepoCode>,
    pub repos: BTreeMap<String, Saved<RepoLists>>,
    pub first: Comparison,
}

impl Case {
    pub fn new(extra: &str, change: impl Fn(&mut Vec<Value>, &mut Vec<Value>)) -> Self {
        Case::of(code(extra), change)
    }

    /// The same with one more file of the server.
    pub fn with_file(
        extra: &str,
        file: (&str, &str),
        change: impl Fn(&mut Vec<Value>, &mut Vec<Value>),
    ) -> Self {
        let mut code = code(extra);
        more_files(&mut code, &[], &[file]);
        Case::of(code, change)
    }

    pub fn of(
        code: Vec<(String, Vec<(String, String)>)>,
        change: impl Fn(&mut Vec<Value>, &mut Vec<Value>),
    ) -> Self {
        let code = RepoCode::of_run(code);
        let repos = lists(&code, change);
        let first = pair::compare(&repos);
        Case { code, repos, first }
    }

    pub fn lists(&self) -> Lists<'_> {
        Lists {
            repos: &self.repos,
            code: &self.code,
        }
    }

    pub fn sheet(&self) -> Sheet {
        let all: Vec<usize> = (0..self.first.differences.len()).collect();
        Sheet::of(&all, &self.first, &self.lists(), &[])
    }

    pub fn room(&self, sheet: &Sheet) -> Room {
        let files = room_files(&self.code);
        let piece = Piece {
            key: "compare".to_string(),
            unit: "all".to_string(),
            files: files.iter().map(|(p, _)| p.clone()).collect(),
        };
        let room = Room::build(&piece, &files, "").room;
        let sheet = (SHEET_PATH.to_string(), sheet.text.clone());
        room.with_extra_files(&[sheet]).unwrap()
    }
}
