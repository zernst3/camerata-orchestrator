//! Answers that are right, in the forms everyday code has. The checks may leave some of them open
//! and cost a person a minute each, so [`OPEN`] says which: a change that opens one more, or
//! settles one again, shows here.

use serde_json::{json, Value};

use super::support::*;
use crate::onboard::Finding;

mod proofs;

struct Good {
    what: &'static str,
    files: Vec<(String, String)>,
    row: Finding,
    answer: Value,
}

/// The good answers that stay open, with what the code can't follow.
const OPEN: &[&str] = &[
    // A text of Python with a value in it is not taken apart.
    "a text of Python",
    // Nothing asks whether the setting is there, and nothing equals nothing.
    "a shared key",
    // What a helper of the repositories gives back is not followed into its code.
    "a helper that makes it",
    // The check stands at the address and the value has another name behind it.
    "the input of a procedure",
    // It comes out of a session, and nothing shows what that holds.
    "the id of who is there",
    // A hash of anything has a safe form, and nothing here says that a form is enough.
    "a hash",
    // Only the functions of a few packages are known to throw.
    "a function of a package that throws",
    // The file that compares doesn't bring in the one that asks, which may belong to another app.
    "a shared key that the start of the app asks for",
];

const FINISH: &str = "web/finish.ts";

fn good(what: &'static str, files: Files<'_>, row: Finding, answer: Value) -> Good {
    Good {
        what,
        files: owned(files),
        row,
        answer,
    }
}

/// The job with a sender whose value comes from `lines`.
fn built(what: &'static str, lines: &[&str], value: &str) -> Good {
    let head = lines.iter().map(|line| format!("  {line}\n"));
    let code = format!(
        "export async function finish(req, id) {{\n{}  await inngest.send({{ name: \
         'file/uploaded', data: {{ path: {value} }} }});\n}}\n",
        head.collect::<String>()
    );
    let place = format!("1-shop/{FINISH}");
    let quote = format!("data: {{ path: {value} }}");
    let sender = supplier(&place, 2 + lines.len(), &quote, "app");
    let files: Files<'_> = &[(JOB, JOB_CODE), (FINISH, &code)];
    good(what, files, open_row(), no_fault(&[sender]))
}

/// The same with a value from a request, behind the check quoted from `line`.
fn checked(what: &'static str, kind: &str, lines: &[&str], value: &str, at: (usize, &str)) -> Good {
    let mut one = built(what, lines, value);
    let mut sender = one.answer["suppliers"][0].clone();
    sender["from"] = json!("outside");
    one.answer["suppliers"][0] = behind(sender, kind, at.0, at.1);
    one
}

fn values() -> Vec<Good> {
    let python = "def finish(id):
    row = File.objects.get(pk=id)
    bus.publish('file/uploaded', path=row.path)
";
    let text = "def finish(id):
    row = File.objects.get(pk=id)
    bus.publish('file/uploaded', path=f'files/{row.path}')
";
    let in_python = |what, code: &str, quote: &str| {
        let files: Files<'_> = &[(JOB, JOB_CODE), ("web/finish.py", code)];
        let sender = supplier("1-shop/web/finish.py", 3, quote, "app");
        good(what, files, open_row(), no_fault(&[sender]))
    };
    vec![
        built(
            "a row by an id",
            &["const row = await db.files.find(id);"],
            "row.path",
        ),
        built(
            "a row by an id of the request",
            &["const row = await db.files.find(req.params.id);"],
            "row.path",
        ),
        built(
            "a chain of a query",
            &["const { data } = await db.from('files').select('path').eq('id', id).single();"],
            "data.path",
        ),
        built(
            "a row of Prisma",
            &["const row = await prisma.file.findUnique({ where: { id } });"],
            "row.path",
        ),
        built(
            "an id made up on the spot",
            &["const path = crypto.randomUUID();"],
            "path",
        ),
        built("a text", &[], "'files/tmp'"),
        built("a constant", &["const path = `${ROOT}/tmp`;"], "path"),
        built(
            "a text made of a row and an id",
            &["const row = await db.files.find(id);"],
            "`${row.folder}/${crypto.randomUUID()}.pdf`",
        ),
        built(
            "a value in lower case",
            &[
                "const row = await db.files.find(id);",
                "const path = row.path.trim().toLowerCase();",
            ],
            "path",
        ),
        built(
            "each row of a list",
            &[
                "const rows = await db.files.findMany();",
                "for (const row of rows)",
            ],
            "row.path",
        ),
        built(
            "one or the other row",
            &["const row = await db.files.find(id);"],
            "row ? row.path : 'files/none'",
        ),
        built("a setting", &[], "process.env.FILES_PATH"),
        built(
            "a row with a default",
            &["const { path = 'files/none' } = await db.files.find(id);"],
            "path",
        ),
        built(
            "one of two texts, chosen by a request",
            &["const path = req.body.big ? 'big.pdf' : 'small.pdf';"],
            "path",
        ),
        built(
            "a setting or a text",
            &[],
            "process.env.FILES_PATH ?? 'files'",
        ),
        built(
            "a store that is made here",
            &[
                "const db = drizzle(process.env.DATABASE_URL);",
                "const row = await db.files.findFirst({ where: eq(files.id, id) });",
            ],
            "row.path",
        ),
        built(
            "a question in SQL",
            &["const { rows } = await pool.query('select path from files where id = $1', [id]);"],
            "rows[0].path",
        ),
        built(
            "a question in SQL with a name",
            &[
                "const LAST = 'select f.path from files f join orders o on o.id = f.order_id where o.id = $1';",
                "const { rows } = await pool.query(LAST, [id]);",
            ],
            "rows[0].path",
        ),
        in_python("a row of Django", python, "path=row.path"),
        in_python("a text of Python", text, "path=f'files/{row.path}'"),
    ]
}

fn checks() -> Vec<Good> {
    let path = "req.body.path";
    let check = |what, lines: &[&str], value: &str, at| checked(what, "check", lines, value, at);
    let mut helper = check(
        "a helper that throws",
        &["assertOwnPath(req.body.path);"],
        path,
        (2, "assertOwnPath(req.body.path)"),
    );
    let code = "export function assertOwnPath(path) {
  if (!path.startsWith(ROOT)) throw new Error('no');
}
";
    helper
        .files
        .push(("src/paths.ts".to_string(), code.to_string()));
    let job = JOB_CODE.replace(
        "    await storage",
        "    if (!isOwnPath(event.data.path)) return;\n    await storage",
    );
    let mut in_the_job = check(
        "in the job",
        &[],
        path,
        (6, "if (!isOwnPath(event.data.path))"),
    );
    in_the_job.answer["suppliers"][0]["between"][0]["path"] = json!(format!("1-shop/{JOB}"));
    in_the_job.files[0].1 = job;
    in_the_job.row.line = 7;
    let signed = |what, body: &str| {
        let mut one = checked(
            what,
            "signature",
            &["if (!checkSignature(req.headers.sig, req.rawBody)) return;"],
            path,
            (2, "checkSignature(req.headers.sig, req.rawBody)"),
        );
        let code = format!("export function checkSignature(sig, body) {{\n{body}\n}}\n");
        one.files.push(("src/sign.ts".to_string(), code));
        one
    };
    vec![
        signed(
            "a signature that is looked at first",
            "  if (!sig || !process.env.SECRET) return false;
  const own = createHmac('sha256', process.env.SECRET).update(body).digest('hex');
  if (own.length !== sig.length) return false;
  return timingSafeEqual(Buffer.from(own), Buffer.from(sig));",
        ),
        signed(
            "a signature with a yes at the end",
            "  const own = createHmac('sha256', process.env.SECRET).update(body).digest('hex');
  if (own !== sig) return false;
  return true;",
        ),
        signed(
            "a signature in a try",
            "  try {
    return timingSafeEqual(sign(body), sig);
  } catch {
    return false;
  }",
        ),
        signed(
            "a signature that throws",
            "  const ok = timingSafeEqual(sign(body), sig);
  if (!ok) throw new Error('no');
  return true;",
        ),
        check(
            "a body that is asked about at once",
            &["if (!bodySchema.safeParse(req.body).success) return;"],
            path,
            (2, "bodySchema.safeParse(req.body).success"),
        ),
        check(
            "a body whose result is taken apart",
            &[
                "const { success, data } = bodySchema.safeParse(req.body);",
                "if (!success) return;",
            ],
            "data.path",
            (2, "bodySchema.safeParse(req.body)"),
        ),
        check(
            "an error handed on with next",
            &["if (!isOwnPath(req.body.path)) return next(new Error('no'));"],
            path,
            (2, "if (!isOwnPath(req.body.path))"),
        ),
        check(
            "a body that is parsed",
            &["const body = bodySchema.parse(await req.json());"],
            "body.path",
            (2, "bodySchema.parse(await req.json())"),
        ),
        check(
            "a body that is parsed and asked about",
            &[
                "const read = bodySchema.safeParse(req.body);",
                "if (!read.success) return;",
            ],
            "read.data.path",
            (2, "bodySchema.safeParse(req.body)"),
        ),
        check(
            "a list of allowed values",
            &[
                "const KINDS = ['a', 'b'];",
                "if (!KINDS.includes(req.body.path)) return;",
            ],
            path,
            (3, "if (!KINDS.includes(req.body.path))"),
        ),
        check(
            "an if that leaves",
            &["if (!isOwnPath(req.body.path)) return;"],
            path,
            (2, "if (!isOwnPath(req.body.path))"),
        ),
        check(
            "an if that throws",
            &[
                "if (!path || !isOwnPath(req.body.path)) {",
                "  throw new Error('no');",
                "}",
            ],
            path,
            (2, "!isOwnPath(req.body.path)"),
        ),
        check(
            "a pattern",
            &["if (!/^[a-z]+$/.test(req.body.path)) return;"],
            path,
            (2, "if (!/^[a-z]+$/.test(req.body.path))"),
        ),
        check(
            "a result kept in a name",
            &[
                "const ok = await isOwnPath(req.body.path);",
                "if (!ok) return;",
            ],
            path,
            (2, "const ok = await isOwnPath(req.body.path)"),
        ),
        check(
            "a number",
            &["const size = Number(req.body.size);"],
            "size",
            (2, "Number(req.body.size)"),
        ),
        check(
            "the owner of a stored row",
            &[
                "const row = await db.files.find(id);",
                "if (row.path !== req.body.path) return;",
            ],
            path,
            (3, "if (row.path !== req.body.path)"),
        ),
        helper,
        in_the_job,
        checked(
            "a signature",
            "signature",
            &["if (!verifySignature(req.headers.sig, req.rawBody)) return;"],
            path,
            (2, "verifySignature(req.headers.sig, req.rawBody)"),
        ),
        checked(
            "a shared key",
            "signature",
            &["if (req.headers.key !== process.env.HOOK_SECRET) return;"],
            path,
            (2, "if (req.headers.key !== process.env.HOOK_SECRET)"),
        ),
        checked(
            "a signature over the body that is taken apart",
            "signature",
            &[
                "const raw = await req.text();",
                "if (!verifySignature(req.headers.sig, raw)) return;",
                "const { path } = JSON.parse(raw);",
            ],
            "path",
            (3, "verifySignature(req.headers.sig, raw)"),
        ),
        checked(
            "what a signature gives back",
            "signature",
            &["const event = stripe.webhooks.constructEvent(req.rawBody, req.headers.sig, KEY);"],
            "event.data.path",
            (2, "stripe.webhooks.constructEvent(req.rawBody"),
        ),
        checked(
            "a signature of a package that throws",
            "signature",
            &["const event = stripe.webhooks.constructEvent(req.rawBody, req.headers.sig, KEY);"],
            path,
            (2, "stripe.webhooks.constructEvent(req.rawBody"),
        ),
    ]
}

/// Forms that are as common and harder to follow.
fn harder() -> Vec<Good> {
    let path = "req.body.path";
    let check = |what, lines: &[&str], value: &str, at| checked(what, "check", lines, value, at);
    let mut listed = check(
        "a list of another file",
        &["if (!kinds.includes(req.body.path)) return;"],
        path,
        (2, "if (!kinds.includes(req.body.path))"),
    );
    listed.files[1]
        .1
        .insert_str(0, "import { kinds } from './kinds'; ");
    let kinds = "export const kinds = ['a', 'b'];\n";
    listed
        .files
        .push(("web/kinds.ts".to_string(), kinds.to_string()));
    let mut made = built(
        "a helper that makes it",
        &["const path = folderOf(id);"],
        "path",
    );
    let helper = "export const folderOf = (id) => `files/${crypto.randomUUID()}`;\n";
    made.files
        .push(("web/folder.ts".to_string(), helper.to_string()));
    let mut named = check(
        "a schema that names another",
        &["const order = orderSchema.parse(req.body);"],
        "order.path",
        (2, "orderSchema.parse(req.body)"),
    );
    let schemas = "const place = z.enum(['a', 'b']);
export const orderSchema = z.object({ note: z.string(), path: place.optional() });
";
    named
        .files
        .push(("src/schemas.ts".to_string(), schemas.to_string()));
    let pydantic = "class Body(BaseModel):
    note: str
    path: Literal['a', 'b']

def finish(raw):
    body = Body.model_validate(raw)
    bus.publish('file/uploaded', path=body.path)
";
    let files: Files<'_> = &[(JOB, JOB_CODE), ("web/finish.py", pydantic)];
    let sender = supplier("1-shop/web/finish.py", 7, "path=body.path", "outside");
    let sender = behind(sender, "check", 6, "Body.model_validate(raw)");
    let of_python = good("a schema of Python", files, open_row(), no_fault(&[sender]));
    let inside = |what, kind: Option<(&str, usize, &str)>, code: &str, line, quote: &str| {
        let files: Files<'_> = &[(JOB, JOB_CODE), (FINISH, code)];
        let mut sender = supplier("1-shop/web/finish.ts", line, quote, "app");
        if let Some((kind, line, quote)) = kind {
            sender["from"] = json!("outside");
            sender = behind(sender, kind, line, quote);
        }
        good(what, files, open_row(), no_fault(&[sender]))
    };
    let send = |value: &str| {
        format!("await inngest.send({{ name: 'file/uploaded', data: {{ path: {value} }} }});")
    };
    let within = format!(
        "export async function finish(req) {{\n  if (isOwnPath(req.body.path)) {{\n    {}\n  }}\n}}\n",
        send(path)
    );
    let procedure = format!(
        "export const finish = protectedProcedure\n  .input(z.object({{ path: z.enum(['a', 'b']) \
         }}))\n  .mutation(async ({{ input }}) => {{\n    {}\n  }});\n",
        send("input.path")
    );
    let each = format!(
        "export async function finish() {{\n  const rows = await db.files.findMany();\n  await \
         Promise.all(rows.map(async (row) => {{\n    {}\n  }}));\n}}\n",
        send("row.path")
    );
    vec![
        listed,
        named,
        of_python,
        made,
        inside(
            "sent only when it is right",
            Some(("check", 2, "if (isOwnPath(req.body.path))")),
            &within,
            3,
            "data: { path: req.body.path }",
        ),
        inside(
            "the input of a procedure",
            Some(("check", 2, "z.object({ path: z.enum(['a', 'b']) })")),
            &procedure,
            4,
            "data: { path: input.path }",
        ),
        inside(
            "each row in a callback",
            None,
            &each,
            4,
            "data: { path: row.path }",
        ),
        built(
            "the id of who is there",
            &["const { user } = await getSession();"],
            "user.id",
        ),
        built(
            "a date",
            &["const path = new Date().toISOString();"],
            "path",
        ),
        built(
            "a hash",
            &["const path = createHash('sha256').update(ROOT).digest('hex');"],
            "path",
        ),
        check(
            "a function of a package that throws",
            &["await schema.validateAsync(req.body.path);"],
            path,
            (2, "schema.validateAsync(req.body.path)"),
        ),
    ]
}

/// A helper in one of the languages, called with what a row holds.
fn helper(what: &'static str, end: &str, code: &str, line: usize, call: &str, quote: &str) -> Good {
    let (own, other) = (format!("src/Paths.{end}"), format!("src/Drop.{end}"));
    let files: Files<'_> = &[(&own, code), (&other, call)];
    let at = call.lines().position(|line| line.contains(quote)).unwrap() + 1;
    let sender = supplier(&format!("1-shop/{other}"), at, quote, "app");
    let by = json!([{ "kind": "function", "name": "removeFile" }]);
    let row = open_at(&own, line, "Whether the callers check the path is open.");
    good(
        what,
        files,
        row,
        with(no_fault(&[sender]), "reached_by", by),
    )
}

fn languages() -> Vec<Good> {
    let java = "public class Paths {
  public void removeFile(String path) {
    Files.delete(path);
  }
}
";
    let java_call = "public class Drop {
  void drop(String id) {
    var row = fileRepository.findById(id);
    paths.removeFile(row.getPath());
  }
}
";
    let declared = "public interface Paths {
  void removeFile(String path);
}
class Disk implements Paths {
  @Override
  public void removeFile(String path) {
    Files.delete(path);
  }
}
";
    let sharp = "public class Paths {
  public async Task removeFile(string path) {
    File.Delete(path);
  }
}
";
    let sharp_call = "public class Drop {
  public async Task Run(Guid id) {
    var row = await fileRepository.FindAsync(id);
    await paths.removeFile(row.Path);
  }
}
";
    let kotlin = "class Paths {
  fun removeFile(path: String) {
    Files.delete(path)
  }
}
";
    let kotlin_call = "class Drop {
  fun drop(id: String) {
    val row = fileRepository.findById(id)
    paths.removeFile(row.path)
  }
}
";
    let part = "export abstract class Paths {
  abstract removeFile(path: string): void;
}
export class Disk extends Paths {
  removeFile(path: string): void {
    fs.unlink(path);
  }
}
";
    let part_call = "export const drop = async (id) => {
  const row = await db.files.find(id);
  paths.removeFile(row.path);
};
";
    let go = "package files

func removeFile(path string) {
  os.Remove(path)
}
";
    let go_call = "package files

func Drop(id string) {
  row := db.FindFile(id)
  removeFile(row.Path)
}
";
    let python = "def removeFile(path):
    os.remove(path)
";
    let python_call = "def drop(id):
    row = File.objects.get(pk=id)
    removeFile(row.path)
";
    let call = "removeFile(row.path)";
    vec![
        helper(
            "Java",
            "java",
            java,
            3,
            java_call,
            "removeFile(row.getPath())",
        ),
        helper(
            "an interface of Java",
            "java",
            declared,
            7,
            java_call,
            "removeFile(row.getPath())",
        ),
        helper("C#", "cs", sharp, 3, sharp_call, "removeFile(row.Path)"),
        helper("Kotlin", "kt", kotlin, 3, kotlin_call, call),
        helper("an abstract method", "ts", part, 6, part_call, call),
        helper("Go", "go", go, 4, go_call, "removeFile(row.Path)"),
        helper("Python", "py", python, 2, python_call, call),
    ]
}

const EMPTY: &str = "src/jobs/empty.ts";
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

fn stored(what: &'static str, path: &str, line: usize, schema: &str, quote: &str) -> Good {
    let mut writer = supplier("1-shop/src/orders.ts", 3, "body.orderNumber", "outside");
    writer["between"] = json!([{ "kind": "column", "path": format!("1-shop/{path}"),
                                 "line": line, "quote": quote }]);
    let by = json!([{ "kind": "table", "name": "orders" }]);
    let files: Files<'_> = &[(EMPTY, READS), ("src/orders.ts", WRITES), (path, schema)];
    let row = open_at(EMPTY, 3, "Where the order number comes from is open.");
    good(
        what,
        files,
        row,
        with(no_fault(&[writer]), "reached_by", by),
    )
}

fn columns() -> Vec<Good> {
    let sql = |what, own: &str| {
        let text = format!("create table orders (\n  id bigint primary key,\n  {own}\n);\n");
        stored(what, "db/1.sql", 3, &text, own)
    };
    let prisma = "model orders {
  id BigInt @id
  order_number String @db.Uuid
}
";
    let django = "class Order(models.Model):
    order_number = models.UUIDField(default=uuid.uuid4)
";
    let drizzle = "export const orders = pgTable('orders', {
  order_number: uuid('order_number').notNull(),
});
";
    vec![
        sql(
            "a uuid",
            "order_number uuid not null default gen_random_uuid()",
        ),
        sql(
            "a number",
            "order_number bigint generated always as identity",
        ),
        sql(
            "a pattern",
            "order_number text check (order_number ~ '^[0-9]+$')",
        ),
        stored(
            "a uuid of Prisma",
            "db/schema.prisma",
            3,
            prisma,
            "order_number String @db.Uuid",
        ),
        stored(
            "a uuid of Django",
            "db/models.py",
            2,
            django,
            "order_number = models.UUIDField(default=uuid.uuid4)",
        ),
        stored(
            "a uuid of Drizzle",
            "db/schema.ts",
            2,
            drizzle,
            "order_number: uuid('order_number').notNull()",
        ),
    ]
}

#[tokio::test]
async fn good_answers_settle_but_for_the_ones_that_are_listed() {
    let more = [proofs::signatures(), proofs::checks()];
    let all: Vec<Good> = [values(), checks(), languages(), columns(), harder()]
        .into_iter()
        .chain(more)
        .flatten()
        .collect();
    assert_eq!(all.len(), 103);
    let mut open = Vec::new();
    for one in all {
        let files: Vec<(&str, &str)> = one
            .files
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str()))
            .collect();
        let after = run(&files, vec![one.row], says(&[one.answer])).await;
        if after.discarded.len() != 1 {
            let left = after.lines[0].rows[0].left.clone();
            open.push((one.what, left.unwrap_or_default()));
        }
    }
    let names: Vec<&str> = open.iter().map(|(what, _)| *what).collect();
    assert_eq!(names, OPEN, "{open:#?}");
}
