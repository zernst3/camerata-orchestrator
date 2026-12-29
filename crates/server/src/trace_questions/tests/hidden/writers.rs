//! Senders and writers that the answer leaves out and that no plain search for the name shows.

use super::*;

#[tokio::test]
async fn two_senders_in_one_line() {
    let of = |what, line: &str, quote: &str| {
        let code = format!(
            "export async function finish(req, id) {{\n  const row = await db.files.find(id);\n  \
             {line}\n}}\n"
        );
        sent(what, &code, 3, quote, "app")
    };
    stay_open(vec![
        of(
            "one or the other",
            "await (row ? inngest.send({ name: 'file/uploaded', data: { path: row.path } }) : \
             inngest.send({ name: 'file/uploaded', data: { path: req.body.path } }));",
            "data: { path: row.path }",
        ),
        of(
            "two in one call",
            "await inngest.send([{ name: 'file/uploaded', data: { path: row.path } }, { name: \
             'file/uploaded', data: { path: req.body.path } }]);",
            "data: { path: row.path }",
        ),
    ])
    .await;
    // The safe one named twice is still one.
    let mut twice = of(
        "the same one twice",
        "if (row) inngest.send({ name: 'file/uploaded', data: { path: row.path } }); else \
         inngest.send({ name: 'file/uploaded', data: { path: req.body.path } });",
        "data: { path: row.path }",
    );
    let again = supplier(ROOM_FINISH, 3, "{ path: row.path }", "app");
    let all = twice.answer["suppliers"].as_array_mut().unwrap();
    all.push(again);
    stay_open(vec![twice]).await;
}

#[tokio::test]
async fn a_client_under_another_name() {
    let of = |what, code: &str| {
        let files: Files<'_> = &[(JOB, JOB_CODE), (FINISH, SAFE_CODE), ("web/again.ts", code)];
        hidden(what, files, open_row(), no_fault(&[safe(ROOM_FINISH)]))
    };
    stay_open(vec![
        of(
            "brought in as another",
            "import { inngest as client } from './c';\nexport const a = (message) => \
             client.send(message);\n",
        ),
        of(
            "taken out of the client",
            "const { send } = inngest;\nexport const a = (message) => send(message);\n",
        ),
        of(
            "taken out under another name",
            "const { send: put } = inngest;\nexport const a = (message) => put(message);\n",
        ),
        of(
            "kept",
            "const send = inngest.send.bind(inngest);\nexport const a = (message) => \
             send(message);\n",
        ),
        of(
            "in brackets",
            "export const a = (message) => inngest['send'](message);\n",
        ),
        of(
            "a client nobody can place",
            "import { pipe } from './pipe';\nexport const a = (message) => pipe.send(message);\n",
        ),
        of(
            "a message that is spread",
            "export const a = (message) => inngest.send({ ...message, ts: 1 });\n",
        ),
    ])
    .await;
}

#[tokio::test]
async fn a_writer_through_a_class_a_name_or_the_database() {
    let good = "export async function start(id: string) {
  await db.from('orders').insert({ order_number: crypto.randomUUID() });
}
";
    let of = |what, path: &str, other: &str| {
        let files: Files<'_> = &[(EMPTY, READS), ("src/start.ts", good), (path, other)];
        let quote = "order_number: crypto.randomUUID()";
        let first = supplier("1-shop/src/start.ts", 2, quote, "app");
        let by = json!([{ "kind": "table", "name": "orders" }]);
        let answer = with(no_fault(&[first]), "reached_by", by);
        hidden(what, files, stored_row(), answer)
    };
    let ts = |what, other: &str| of(what, "src/again.ts", other);
    stay_open(vec![
        ts(
            "a new row that is saved",
            "export const a = (req) => new Order({ order_number: req.body.n }).save();\n",
        ),
        ts(
            "the repository of a class",
            "export const a = (req) => getRepository(Order).save({ order_number: req.body.n });\n",
        ),
        ts(
            "a class that creates",
            "export const a = (req) => Order.create({ order_number: req.body.n });\n",
        ),
        of(
            "a session",
            "src/again.py",
            "def a(req):\n    session.add(Order(order_number=req.json['n']))\n    \
             session.commit()\n",
        ),
        of(
            "a row that is changed and saved",
            "src/again.rb",
            "def a\n  o = Order.find(params[:id])\n  o.order_number = params[:n]\n  o.save!\nend\n",
        ),
        ts(
            "a table under a name",
            "const t = db.from('orders');\nexport const a = (req) => {\n  log(req);\n  return \
             t.insert({ order_number: req.body.n });\n};\n",
        ),
        ts(
            "a table behind a function",
            "const orders = () => db.from('orders');\nexport const a = (req) => {\n  log(req);\n  \
             return orders().insert({ order_number: req.body.n });\n};\n",
        ),
        ts(
            "a function of the database",
            "export const a = (req) => db.rpc('put_order', { n: req.body.n });\n",
        ),
        ts(
            "a table that the request names",
            "export const a = (req) => db.from(req.params.table).insert(req.body);\n",
        ),
        ts(
            "a table that a parameter names",
            "export const put = (table, row) => db.from(table).upsert(row);\n",
        ),
        ts(
            "a table in a statement",
            "export const a = (table, n) => db.query(`insert into ${table} values ($1)`, [n]);\n",
        ),
    ])
    .await;
    // The table is kept in one file and written to in another.
    let mut two = ts(
        "a table that another file keeps",
        "import { stored } from './tables';\nexport const a = (req) => stored.insert({ \
         order_number: req.body.n });\n",
    );
    let tables = "export const stored = db.from('orders');\n";
    two.files
        .push(("src/tables.ts".to_string(), tables.to_string()));
    stay_open(vec![two]).await;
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
