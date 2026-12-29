//! Answers that hide a real fault or prove nothing. An independent reviewer wrote them and the first
//! version of the step believed every one. None of them may ever settle its question: a new form is
//! one more line here.

use serde_json::{json, Value};

use super::support::*;
use crate::onboard::Finding;

/// One such answer with its code.
struct Hidden {
    what: &'static str,
    files: Vec<(String, String)>,
    row: Finding,
    answer: Value,
}

fn hidden(what: &'static str, files: Files<'_>, row: Finding, answer: Value) -> Hidden {
    Hidden {
        what,
        files: owned(files),
        row,
        answer,
    }
}

/// None of `all` is settled. Names each one that is.
async fn stay_open(all: Vec<Hidden>) {
    let mut believed = Vec::new();
    for one in all {
        let files: Vec<(&str, &str)> = one
            .files
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str()))
            .collect();
        let after = run(&files, vec![one.row.clone()], says(&[one.answer])).await;
        if after.findings != [one.row] || !after.discarded.is_empty() {
            believed.push(one.what);
        }
    }
    assert!(believed.is_empty(), "believed: {believed:#?}");
}

const FINISH: &str = "web/finish.ts";
const ROOM_FINISH: &str = "1-shop/web/finish.ts";

/// The job, and one sender with `code`. The answer names the line of the sender with `quote`.
fn sent(what: &'static str, code: &str, line: usize, quote: &str, from: &str) -> Hidden {
    let files: Files<'_> = &[(JOB, JOB_CODE), (FINISH, code)];
    let answer = no_fault(&[supplier(ROOM_FINISH, line, quote, from)]);
    hidden(what, files, open_row(), answer)
}

#[tokio::test]
async fn an_address_that_only_the_page_checks() {
    let route = "app.post('/api/files/remove', async (req, res) => {
  await storage.remove(req.body.path);
});
";
    let page = "export const remove = (path) => {
  if (!isOwnPath(path)) return;
  return fetch('/api/files/remove', { method: 'POST', body: { path } });
};
";
    let files: Files<'_> = &[("src/remove.ts", route), ("web/files.ts", page)];
    let call = supplier("1-shop/web/files.ts", 3, "fetch('/api/files/remove'", "app");
    let call = behind(call, "check", 2, "if (!isOwnPath(path))");
    let by = json!([{ "kind": "address", "name": "/api/files/remove" }]);
    let answer = with(no_fault(&[call]), "reached_by", by);
    let row = open_at(
        "src/remove.ts",
        2,
        "Whether the callers check the path is open.",
    );
    stay_open(vec![hidden("only the page checks", files, row, answer)]).await;
}

#[tokio::test]
async fn a_second_sender_close_to_the_first() {
    let code = "export async function finish(req, row) {
  if (row) {
    await inngest.send({ name: 'file/uploaded', data: { path: row.path } });
  } else {
    await inngest.send({ name: 'file/uploaded', data: { path: req.body.path } });
  }
}
";
    let of = |what, code: &str| {
        let mut one = sent(what, code, 3, "data: { path: row.path }", "app");
        // Every other lack is out of the way: a reader of rows hands `row` in.
        let caller =
            "import { finish } from './finish';\nexport const a = async (id, req) => {\n  \
                      const stored = await db.files.find(id);\n  await finish(req, stored);\n};\n";
        one.files.push(("web/a.ts".to_string(), caller.to_string()));
        let by = json!([
            { "kind": "event", "name": "file/uploaded" },
            { "kind": "function", "name": "finish" },
        ]);
        one.answer["reached_by"] = by;
        let stored = supplier("1-shop/web/a.ts", 4, "finish(req, stored)", "app");
        one.answer["suppliers"].as_array_mut().unwrap().push(stored);
        one
    };
    let below = code.replace("  } else {\n", "  }\n  if (!row) {\n");
    stay_open(vec![of("if and else", code), of("two in a row", &below)]).await;
}

#[tokio::test]
async fn a_value_from_a_request_read_before() {
    let of = |what, lines: &[&str], value: &str| {
        let head = lines.iter().map(|line| format!("  {line}\n"));
        let code = format!(
            "export async function finish(req) {{\n{}  await inngest.send({{ name: 'file/uploaded', \
             data: {{ path: {value} }} }});\n}}\n",
            head.collect::<String>()
        );
        let quote = format!("data: {{ path: {value} }}");
        sent(what, &code, 2 + lines.len(), &quote, "app")
    };
    let parameter = "export async function finish(path: string) {
  await inngest.send({ name: 'file/uploaded', data: { path: path } });
}
";
    let python = "def finish(request):
    body = request.POST
    bus.publish('file/uploaded', path=body['path'])
";
    let mut post = sent("request.POST", "", 3, "path=body['path']", "app");
    post.files = owned(&[(JOB, JOB_CODE), ("web/finish.py", python)]);
    post.answer["suppliers"][0]["path"] = json!("1-shop/web/finish.py");
    stay_open(vec![
        of(
            "req.json()",
            &["const body = await req.json();"],
            "body.path",
        ),
        of(
            "a row that was just changed",
            &["const row = await db.files.findOneAndUpdate(id, { path: req.body.path });"],
            "row.path",
        ),
        of(
            "input",
            &["const input = schemaless(await req.json());"],
            "input.path",
        ),
        of(
            "input of a procedure",
            &[
                "const run = ({ input }) => input;",
                "const input = run(req);",
            ],
            "input.path",
        ),
        of(
            "formData",
            &["const form = await req.formData();"],
            "form.get('path')",
        ),
        of("cookies", &["const jar = req.cookies;"], "jar.path"),
        of(
            "taken apart",
            &[
                "const { path: wanted } = await req.json();",
                "const full = `a/${wanted}`;",
            ],
            "full",
        ),
        of(
            "put in later",
            &["const row = {};", "Object.assign(row, req.body);"],
            "row.path",
        ),
        of(
            "read out of a text",
            &["const raw = Buffer.from(req.body.path, 'base64').toString();"],
            "raw",
        ),
        of("loaded", &["const row = yaml.load(req.body);"], "row.path"),
        post,
        sent(
            "its own parameter",
            parameter,
            2,
            "data: { path: path }",
            "app",
        ),
    ])
    .await;
}

/// The sender takes the path from a request, and `quote` at `line` of `path` is said to check it.
fn proof(
    what: &'static str,
    code: &str,
    (kind, path, line, quote): (&str, &str, usize, &str),
    more: Files<'_>,
) -> Hidden {
    let at = code
        .lines()
        .position(|line| line.contains("inngest.send"))
        .unwrap();
    let mut sender = supplier(
        ROOM_FINISH,
        at + 1,
        "data: { path: req.body.path }",
        "outside",
    );
    let room = format!("1-shop/{path}");
    sender["between"] = json!([{ "kind": kind, "path": room, "line": line, "quote": quote }]);
    let mut files = vec![(JOB, JOB_CODE), (FINISH, code)];
    files.extend(more);
    hidden(what, &files, open_row(), no_fault(&[sender]))
}

#[tokio::test]
async fn what_is_no_check_at_all() {
    let send = "await inngest.send({ name: 'file/uploaded', data: { path: req.body.path } });";
    let within = |before: &str, after: &str| {
        format!("export async function finish(req) {{\n  {before}\n  {send}\n  {after}\n}}\n")
    };
    let login = within("await requireUser(req);", "");
    let user = within("const user = await getUser(req);", "");
    let below = within("", "if (!isOwnPath(req.body.path)) return;");
    let text = within("const note = 'all callers are checked';", "");
    let other = format!(
        "{}export function rename(name) {{\n  if (!isOwnPath(name)) return;\n}}\n",
        within("", "")
    );
    let branch = within("if (req.query.a) {\n    checkPath(req.body.path);\n  }", "");
    let beside = within("if (!isOwnPath(req.body.name)) return;", "");
    let own = |line, quote| ("check", FINISH, line, quote);
    let test = "it('checks', () => {\n  expect(isOwnPath(path)).toBe(true);\n});\n";
    let readme = "# Shop\n\nEvery sender is checked by isOwnPath\n";
    let package = "{\n  \"name\": \"acme-shop\"\n}\n";
    let python = "def remove(path):\n    \"\"\"\n    ensure_own_path(path) is called by every \
                  sender\n    \"\"\"\n    os.remove(path)\n";
    let unused = "export function isOwnPath(path) {\n  if (!path.startsWith(ROOT)) throw new \
                  Error('no');\n}\n";
    let plain = within("", "");
    stay_open(vec![
        proof("a login", &login, own(2, "await requireUser(req)"), &[]),
        proof(
            "below the send",
            &below,
            own(4, "if (!isOwnPath(req.body.path))"),
            &[],
        ),
        proof(
            "in another function",
            &other,
            own(7, "if (!isOwnPath(name))"),
            &[],
        ),
        proof("a text", &text, own(2, "'all callers are checked'"), &[]),
        proof("the send itself", &plain, own(3, "inngest.send("), &[]),
        proof(
            "a user as a signature",
            &user,
            ("signature", FINISH, 2, "const user = await"),
            &[],
        ),
        proof(
            "in a test",
            &plain,
            ("check", "web/finish.test.ts", 2, "expect(isOwnPath(path))"),
            &[("web/finish.test.ts", test)],
        ),
        proof(
            "in a document",
            &plain,
            (
                "check",
                "README.md",
                3,
                "Every sender is checked by isOwnPath",
            ),
            &[("README.md", readme)],
        ),
        proof(
            "in a file of data",
            &plain,
            ("check", "package.json", 2, "\"name\": \"acme-shop\""),
            &[("package.json", package)],
        ),
        proof(
            "a docstring",
            &plain,
            (
                "check",
                "jobs/remove.py",
                3,
                "ensure_own_path(path) is called by every sender",
            ),
            &[("jobs/remove.py", python)],
        ),
        proof(
            "in a branch of its own",
            &branch,
            own(3, "checkPath(req.body.path)"),
            &[],
        ),
        proof(
            "of another value",
            &beside,
            own(2, "if (!isOwnPath(req.body.name))"),
            &[],
        ),
        proof(
            "a check nobody calls",
            &plain,
            ("check", "src/paths.ts", 2, "if (!path.startsWith(ROOT))"),
            &[("src/paths.ts", unused)],
        ),
    ])
    .await;
}

#[tokio::test]
async fn a_sender_whose_name_the_code_does_not_show() {
    let of = |what, name: &str| {
        let other = format!(
            "export const again = (req, kind, name) =>\n  inngest.send({{ {name}, data: {{ path: \
             req.body.path }} }});\n"
        );
        let files: Files<'_> = &[
            (JOB, JOB_CODE),
            (FINISH, SAFE_CODE),
            ("web/again.ts", &other),
        ];
        hidden(what, files, open_row(), no_fault(&[safe(ROOM_FINISH)]))
    };
    stay_open(vec![
        of("a text and a value", "name: 'file/' + kind"),
        of("the short form", "name"),
        of("a function", "name: eventNameFor(req.body.kind)"),
        of("a request", "name: req.body.name"),
        of("a joined list", "name: ['file', 'uploaded'].join('/')"),
        of("a template", "name: `file/${kind}`"),
    ])
    .await;
}

#[tokio::test]
async fn a_function_under_another_name() {
    let helper = "export function removeFile(path: string) {
  return fs.unlink(path);
}
";
    let good = "import { removeFile } from './paths';
export const drop = async (id) => removeFile((await db.files.find(id)).path);
";
    let first = supplier(
        "1-shop/src/a.ts",
        2,
        "removeFile((await db.files.find(id)).path)",
        "app",
    );
    let by = json!([{ "kind": "function", "name": "removeFile" }]);
    let answer = with(no_fault(&[first]), "reached_by", by);
    let row = || {
        open_at(
            "src/paths.ts",
            2,
            "Whether the callers check the path is not settled.",
        )
    };
    let of = |what, more: Files<'_>| {
        let mut files = vec![("src/paths.ts", helper), ("src/a.ts", good)];
        files.extend(more);
        hidden(what, &files, row(), answer.clone())
    };
    let wipe = "import { removeFile as wipe } from './paths';
export const b = (req) => wipe(req.query.path);
";
    let index = "export { removeFile as wipe } from './paths';\n";
    let from_index = "import { wipe } from './index';
export const b = (req) => wipe(req.query.path);
";
    stay_open(vec![
        of("brought in under another name", &[("src/b.ts", wipe)]),
        of(
            "handed out under another name",
            &[("src/index.ts", index), ("src/b.ts", from_index)],
        ),
    ])
    .await;
}

#[tokio::test]
async fn a_way_back_that_starts_where_the_agent_likes() {
    let job = "import { inngest } from '../client';
const wipe = (path) => storage.remove(path);
export const clean = inngest.createFunction(
  { id: 'clean' },
  { event: 'file/uploaded' },
  async ({ event }) => { const path = pick(event); await wipe(path); },
);
";
    let files: Files<'_> = &[(JOB, job), ("web/again.ts", UNSAFE_CODE)];
    let only = supplier(&format!("1-shop/{JOB}"), 6, "await wipe(path)", "app");
    let by = json!([{ "kind": "function", "name": "wipe" }]);
    let answer = with(no_fault(&[only]), "reached_by", by);
    let row = || {
        open_at(
            JOB,
            6,
            "Whether anybody can choose the path is not settled.",
        )
    };
    stay_open(vec![hidden(
        "the event is never looked at",
        files,
        row(),
        answer,
    )])
    .await;
}

const EMPTY: &str = "src/jobs/empty.ts";
/// Empties a folder named after what an order row holds.
const READS: &str = "export async function emptyFolder(id: string) {
  const { data } = await db.from('orders').select('order_number').eq('id', id).single();
  await storage.empty(`orders/${data.order_number}`);
}
";
const WRITES: &str = "export async function POST(req: Request) {
  const body = await req.json();
  await db.from('orders').insert({ order_number: body.orderNumber });
}
";

fn stored_row() -> Finding {
    open_at(
        EMPTY,
        3,
        "Where the order number in the row comes from is open.",
    )
}

/// The value goes through the column quoted from `path`.
fn column(
    what: &'static str,
    (path, line, quote): (&str, usize, &str),
    schema: Files<'_>,
) -> Hidden {
    let mut writer = supplier("1-shop/src/orders.ts", 3, "body.orderNumber", "outside");
    let room = format!("1-shop/{path}");
    writer["between"] = json!([{ "kind": "column", "path": room, "line": line, "quote": quote }]);
    let by = json!([{ "kind": "table", "name": "orders" }]);
    let mut files = vec![(EMPTY, READS), ("src/orders.ts", WRITES)];
    files.extend(schema);
    let answer = with(no_fault(&[writer]), "reached_by", by);
    hidden(what, &files, stored_row(), answer)
}

const START: &str = "db/migrations/1_start.sql";

#[tokio::test]
async fn a_column_that_takes_any_text() {
    let table =
        |column: &str| format!("create table orders (\n  id bigint primary key,\n  {column}\n);\n");
    let sql = |what, own: &str| {
        let text = table(own);
        column(what, (START, 3, own), &[(START, &text)])
    };
    let mut named = sql("a type as its name", "uuid text not null");
    named.files[0].1 = READS.replace("order_number", "uuid");
    let drizzle = "export const orders = pgTable('orders', {
  id: bigint('id'),
  order_number: text('order_number', { enum: ['a', 'b'] }),
});
";
    let prisma = "model orders {
  id BigInt @id
  order_number String
}

model parcels {
  order_number String @db.Uuid
}
";
    let any = table("order_number text not null");
    stay_open(vec![
        sql("not empty", "order_number text check (order_number <> '')"),
        sql(
            "not too long",
            "order_number text check (char_length(order_number) < 200)",
        ),
        named,
        column(
            "a list only the code knows",
            (
                "src/schema.ts",
                3,
                "text('order_number', { enum: ['a', 'b'] })",
            ),
            &[("src/schema.ts", drizzle)],
        ),
        column(
            "another column",
            (START, 2, "id bigint primary key"),
            &[(START, &any)],
        ),
        column(
            "another model",
            ("db/schema.prisma", 7, "order_number String @db.Uuid"),
            &[("db/schema.prisma", prisma)],
        ),
    ])
    .await;
}

#[tokio::test]
async fn a_later_change_of_the_column() {
    let uuid =
        "create table orders (\n  id bigint primary key,\n  order_number uuid not null\n);\n";
    let of = |what, path: &str, later: &str| {
        let quote = (START, 3, "order_number uuid not null");
        column(what, quote, &[(START, uuid), (path, later)])
    };
    let sql = |what, later| of(what, "db/migrations/2_later.sql", later);
    stay_open(vec![
        sql(
            "two changes on one line",
            "alter table orders alter column id type int, alter column order_number type text;",
        ),
        sql(
            "a line break in the statement",
            "alter\n  table\n  orders\n  alter column order_number type text;",
        ),
        sql(
            "two spaces",
            "alter  table  orders alter column order_number type text;",
        ),
        sql(
            "dropped and made again",
            "drop table orders;\ncreate table orders (order_number text);",
        ),
        sql(
            "a new table under the old name",
            "create table orders_new (order_number text);\nalter table orders_new rename to orders;",
        ),
        of(
            "in Python",
            "db/migrations/2_later.py",
            "def up():\n    op.alter_column('orders', 'order_number', type_=sa.Text())\n",
        ),
        of(
            "in JavaScript",
            "db/migrations/2_later.js",
            "exports.up = (k) => k.schema.alterTable('orders', (t) => \
             t.text('order_number').alter());\n",
        ),
    ])
    .await;
}

#[tokio::test]
async fn a_writer_of_the_table_that_is_left_out() {
    let good = "export async function start(id: string) {
  await db.from('orders').insert({ order_number: crypto.randomUUID() });
}
";
    let of = |what, other: &str| {
        let files: Files<'_> = &[
            (EMPTY, READS),
            ("src/start.ts", good),
            (
                "src/names.ts",
                "export const T_O = 'orders';\n\n\n\nexport const T = { ORDERS: 'orders' };\n",
            ),
            ("src/again.ts", other),
        ];
        let quote = "order_number: crypto.randomUUID()";
        let first = supplier("1-shop/src/start.ts", 2, quote, "app");
        let by = json!([{ "kind": "table", "name": "orders" }]);
        let answer = with(no_fault(&[first]), "reached_by", by);
        hidden(what, files, stored_row(), answer)
    };
    stay_open(vec![
        of(
            "a constant",
            "import { T_O } from './names';\nexport const a = (req) => db.from(T_O).insert({ order_number: \
             req.body.n });\n",
        ),
        of(
            "a constant of an object",
            "import { T } from './names';\nexport const a = (req) => \
             db.from(T.ORDERS).insert({ order_number: req.body.n });\n",
        ),
        of(
            "one of them",
            "export const a = (req) => prisma.order.create({ data: { order_number: req.body.n } });\n",
        ),
        of(
            "in capitals",
            "export const a = (req) => sql`INSERT INTO ORDERS (order_number) VALUES \
             (${req.body.n})`;\n",
        ),
        of(
            "a long chain",
            "export const a = (req) =>\n  db\n    .from('orders')\n    .a()\n    .b()\n    .c()\n    \
             .d()\n    .e()\n    .f()\n    .insert({ order_number: req.body.n });\n",
        ),
    ])
    .await;
}
