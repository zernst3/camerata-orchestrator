//! Values and results that are taken for good because of a name or a sign: a default value, a
//! parameter called `settings`, a socket called `connection`, a constant that is SQL, a result that
//! is always there and a signature that lets others pass.

use super::more::{c, f, plus, v};
use super::*;

#[tokio::test]
async fn a_default_value_is_no_source() {
    stay_open(vec![
        v("default", "const { path = 'a.txt' } = req.body;", "path"),
        v("empty default", "const { path = '' } = req.body;", "path"),
        v("default from a query", "const { path = 'a.txt' } = req.query;", "path"),
        v("default beside others", "const { id: own, path = 'a.txt', size } = req.body;", "path"),
        v("default under another name", "const { file: path = 'a.txt' } = req.body;", "path"),
        v("default deeper", "const { data: { path = 'a.txt' } } = req.body;", "path"),
        v("default deeper with its own", "const { data: { path = 'a.txt' } = {} } = req.body;", "path"),
        v("default in a list", "const [path = 'a.txt'] = req.body.paths;", "path"),
        v("default without const", "let path;\n({ path = 'a.txt' } = req.body);", "path"),
        v("default with a type", "const { path = 'a.txt' }: Body = req.body;", "path"),
        v("default over lines", "const {\npath = 'a.txt',\nsize = 1,\n} = req.body;", "path"),
        v("default in a loop", "for (const { path = 'a.txt' } of req.body.files)", "path"),
        v("default that is a row", "const row = await db.files.find(id);\nconst { path = row.path } = req.body;", "path"),
        sent("default in a head", "export const s = ({ path = 'a' }) =>\n  inngest.send({ name: 'file/uploaded', data: { path } });\n", 2, "data: { path }", "app"),
    ])
    .await;
}

#[tokio::test]
async fn a_setting_is_brought_in_and_not_handed_in() {
    let s = |what, head: &str, value: &str| {
        let code = format!("export async function save({head}) {{\n  await inngest.send({{ name: 'file/uploaded', data: {{ path: {value} }} }});\n}}\n");
        sent(what, &code, 2, &format!("data: {{ path: {value} }}"), "app")
    };
    let moved = "import { settings } from './settings';\nexport const s = () =>\n  inngest.send({ name: 'file/uploaded', data: { path: settings.path } });\n";
    stay_open(vec![
        s("settings handed in", "settings", "settings.path"),
        s("env handed in", "request, env", "env.path"),
        s("a prop", "{ settings }", "settings.path"),
        s("a constant handed in", "FILE_PATH", "FILE_PATH"),
        v("settings from nowhere", "", "settings.path"),
        v("env from nowhere", "", "env.path"),
        v("settings of the request", "const settings = req.body;", "settings.path"),
        v("settings taken apart", "const { settings } = req.body;", "settings.path"),
        plus(
            sent("settings that a request fills", moved, 3, "data: { path: settings.path }", "app"),
            "web/settings.ts",
            "export const settings = { path: '' };\nexport const t = (req) => { settings.path = req.body.path; };\n",
        ),
        plus(v("a constant that a request fills", "", "STATE.path"), "web/state.ts", "export const STATE = { path: '' };\nexport const t = (req) => { STATE.path = req.body.path; };\n"),
        plus(v("a constant filled by a name", "", "STATE.path"), "web/state.ts", "export const STATE = {};\nexport const t = (req) => { STATE['path'] = req.body.path; };\n"),
        plus(v("a constant filled deeper", "", "STATE.last.path"), "web/state.ts", "export const STATE = { last: {} };\nexport const t = (req) => { STATE.last.path = req.body.path; };\n"),
        plus(v("a constant filled as a whole", "", "STATE.path"), "web/state.ts", "export const STATE = {};\nexport const t = (req) => { Object.assign(STATE, req.body); };\n"),
        plus(v("a list that grows", "", "PATHS[0]"), "web/state.ts", "export const PATHS = [];\nexport const t = (req) => { PATHS.push(req.body.path); };\n"),
        plus(
            f("a constant of Python that a request fills", "web/finish.py", "from state import STATE\ndef finish():\n    bus.publish('file/uploaded', path=STATE.path)\n", 3, "path=STATE.path"),
            "web/state.py",
            "STATE = State()\ndef take(request):\n    STATE.path = request.json['path']\n",
        ),
        plus(
            c("a list of allowed ones that grows", "check", "if (!KINDS.includes(req.body.path)) return;", 2, "if (!KINDS.includes(req.body.path))"),
            "web/kinds.ts",
            "export const KINDS = [];\nexport const t = (req) => { KINDS.push(req.body.kind); };\n",
        ),
    ])
    .await;
}

#[tokio::test]
async fn a_store_is_more_than_a_name() {
    let sql = |what, code: &str, value: &str| v(what, code, value);
    let of = |what, text: &str| {
        let code = format!("const {{ rows }} = await pool.query({text}, [req.body.path]);");
        v(what, &code, "rows[0].path")
    };
    let from_file = |what, text: &str| {
        plus(
            of(what, "ADD_FILE"),
            "web/sql.ts",
            &format!("export const ADD_FILE = {text};\n"),
        )
    };
    let mut in_file = of("a constant that writes, here", "ADD_FILE");
    in_file.files[1].1.insert_str(
        0,
        "const ADD_FILE = 'insert into files (path) values ($1) returning path'; ",
    );
    let mut made = of("a constant that gives back what it gets", "ONE");
    made.files[1]
        .1
        .insert_str(0, "const ONE = 'select $1::text as path'; ");
    stay_open(vec![
        v("a socket", "const path = connection.get('path');", "path"),
        v("a form", "const formCollection = new FormData(form);\nconst path = formCollection.get('path');", "path"),
        v("a form from nowhere", "const path = formCollection.get('path');", "path"),
        v("a search", "const searchCollection = new URLSearchParams(req.url);\nconst path = searchCollection.get('path');", "path"),
        v("a filter of a form", "const path = formCollection.filter((x) => x);", "path"),
        v("a map called db", "const db = new Map(Object.entries(req.body));\nconst path = db.get('path');", "path"),
        v("a repo of the request", "const repo = req.body.repo;\nconst path = repo.find('path');", "path"),
        v("a list called repo", "const { repo } = req.body;\nconst path = repo.find((x) => x);", "path"),
        of("a constant from nowhere", "INSERT_FILE"),
        from_file("a constant that writes", "'insert into files (path) values ($1) returning path'"),
        from_file("a constant that gives back", "'select $1 as path'"),
        in_file,
        made,
        of("a function behind from", "'select t.path from jsonb_to_recordset($1) as t(path text)'"),
        of("a function without a name", "'select path from unnest($1::text[]) as path'"),
        of("a function beside a table", "'select t.path from files, unnest($1::text[]) as t(path)'"),
        of("a function that is joined", "'select t.path from files join lateral jsonb_to_record($1) as t(path text) on true'"),
        of("a union", "'select path from files where id = 1 union select $1'"),
        of("a field behind a question", "'select (select id from files limit 1), $1 as path'"),
        of("values as a table", "'select path from (values ($1)) as t(path)'"),
        of("a text put into the end", "`select path from files where ${req.body.where}`"),
        of("a text added to the end", "'select path from files where ' + req.body.where"),
        sql("a prepared text", "const row = db.prepare('select ? as path').get(req.body.path);", "row.path"),
        sql("get with a text", "const row = await db.get('select ? as path', req.body.path);", "row.path"),
        f("a cursor", "web/finish.py", "def finish(request):\n    cursor.execute('select %s as path', [request.json['path']])\n    row = cursor.fetchone()\n    bus.publish('file/uploaded', path=row[0])\n", 4, "path=row[0]"),
    ])
    .await;
}

#[tokio::test]
async fn a_result_that_is_always_there_refuses_nothing() {
    let k = "check";
    let read = "const read = bodySchema.safeParse(req.body);\n";
    let r = |what, more: &str| {
        c(
            what,
            k,
            &format!("{read}{more}"),
            2,
            "bodySchema.safeParse(req.body)",
        )
    };
    stay_open(vec![
        c("safeParse in the if", k, "if (!bodySchema.safeParse(req.body)) return;", 2, "if (!bodySchema.safeParse(req.body))"),
        c("safeParse waited for", k, "if (!(await bodySchema.safeParseAsync(req.body))) return;", 2, "bodySchema.safeParseAsync(req.body)"),
        c("safeParse the wrong way", k, "if (bodySchema.safeParse(req.body).success) return;", 2, "bodySchema.safeParse(req.body).success"),
        c("safeParse without an error", k, "if (!bodySchema.safeParse(req.body).error) return;", 2, "bodySchema.safeParse(req.body).error"),
        r("a result that is there", "if (!read) return;"),
        r("a result that is there, thrown", "if (!read) throw new Error('no');"),
        r("next without return", "if (!read.success) next(new Error('no'));"),
        c("next goes on", k, "if (!isOwnPath(req.body.path)) next(new Error('no'));", 2, "if (!isOwnPath(req.body.path))"),
        c("next in a block", k, "if (!isOwnPath(req.body.path)) {\nnext(new Error('no'));\n}", 2, "if (!isOwnPath(req.body.path))"),
        c("redirect of the answer", k, "const { redirect } = res;\nif (!isOwnPath(req.body.path)) redirect('/');", 3, "if (!isOwnPath(req.body.path))"),
        c("all but one sign", k, "if (!/^[^;]*$/.test(req.body.path)) return;", 2, "if (!/^[^;]*$/.test(req.body.path))"),
        plus(c("a helper that only sometimes looks", k, "assertGood(req.body.path);", 2, "assertGood(req.body.path)"), "src/good.ts", "export function assertGood(path) {\n  if (isTest) return;\n  if (!path.startsWith(ROOT)) throw new Error('no');\n}\n"),
        plus(c("a helper that looks in one case", k, "assertGood(req.body.path);", 2, "assertGood(req.body.path)"), "src/good.ts", "export function assertGood(path) {\n  if (strict) {\n    if (!path.startsWith(ROOT)) throw new Error('no');\n  }\n}\n"),
        plus(c("a helper that catches", k, "if (!isGood(req.body.path)) return;", 2, "if (!isGood(req.body.path))"), "src/good.ts", "export function isGood(path) {\n  try {\n    if (!path.startsWith(ROOT)) return false;\n  } catch (e) {}\n  return true;\n}\n"),
        plus(c("a schema that is extended", k, "const b = moreSchema.parse(req.body);", 2, "moreSchema.parse(req.body)"), "src/s.ts", "export const moreSchema = z.object({ path: z.string().uuid() }).extend({ path: z.string() });\n"),
        plus(c("a schema that is merged", k, "const b = moreSchema.parse(req.body);", 2, "moreSchema.parse(req.body)"), "src/s.ts", "const base = z.object({ path: z.string() });\nexport const moreSchema = z.object({ path: z.string().uuid() }).merge(base);\n"),
        plus(c("a schema merged with an unknown one", k, "const b = moreSchema.parse(req.body);", 2, "moreSchema.parse(req.body)"), "src/s.ts", "export const moreSchema = z.object({ path: z.string().uuid() }).merge(base);\n"),
    ])
    .await;
}

#[tokio::test]
async fn a_signature_that_lets_others_pass() {
    let call = "if (!checkSignature(req.headers.sig, req.rawBody)) return;";
    let s = |what, body: &str| {
        let code = format!("export function checkSignature(sig, body) {{\n{body}\n}}\n");
        let one = c(
            what,
            "signature",
            call,
            2,
            "checkSignature(req.headers.sig, req.rawBody)",
        );
        plus(one, "src/sign.ts", &code)
    };
    let same = "  const own = createHmac('sha256', SECRET).update(body).digest('hex');\n  return timingSafeEqual(own, sig);";
    let of = |what, value: &str| {
        let mut one = v(
            what,
            "if (!verifySignature(req.headers.sig, req.rawBody)) return;",
            value,
        );
        let own = one.answer["suppliers"][0].clone();
        let mut own = behind(
            own,
            "signature",
            2,
            "verifySignature(req.headers.sig, req.rawBody)",
        );
        own["from"] = json!("outside");
        one.answer["suppliers"][0] = own;
        one
    };
    let query =
        "const { path } = req.query;\nif (!verifySignature(req.headers.sig, req.rawBody)) return;";
    let mut taken = v("a query taken before", query, "path");
    let own = behind(
        taken.answer["suppliers"][0].clone(),
        "signature",
        3,
        "verifySignature(req.headers.sig, req.rawBody)",
    );
    taken.answer["suppliers"][0] = own;
    stay_open(vec![
        s("no secret set", &format!("  if (!process.env.SECRET) return true;\n{same}")),
        s("a test system", &format!("  if (process.env.NODE_ENV !== 'production') return true;\n{same}")),
        s("no signature", &format!("  if (!sig) return true;\n{same}")),
        s("an error passes", "  try {\n    return timingSafeEqual(sign(body), sig);\n  } catch {\n    return true;\n  }"),
        s("an error passes later", "  try {\n    if (!timingSafeEqual(sign(body), sig)) return false;\n  } catch {}\n  return true;"),
        s("says yes at the end", "  if (timingSafeEqual(sign(body), sig)) return true;\n  log('no');\n  return true;"),
        s("yes when it is wrong", "  if (!timingSafeEqual(sign(body), sig)) return true;\n  return false;"),
        s("yes in a block", &format!("  if (!SECRET) {{\n    log('open');\n    return true;\n  }}\n{same}")),
        s("gives back what is there", &format!("  if (!SECRET) return body;\n{same}")),
        s("or something else", "  return !SECRET || timingSafeEqual(sign(body), sig);"),
        s("compared and forgotten", "  const ok = timingSafeEqual(sign(body), sig);\n  return true;"),
        s("compares the mode", "  if (process.env.MODE === TEST_MODE) return true;\n  return sign(body) === sig;"),
        s("compares the length", "  if (sig.length !== sign(body).length) return false;\n  return true;"),
        s("throws in one case only", "  if (strict) {\n    if (!timingSafeEqual(sign(body), sig)) throw new Error('no');\n  }\n  return true;"),
        of("a query beside the body", "req.query.path"),
        of("a header beside the body", "req.headers.path"),
        of("a param beside the body", "req.params.path"),
        of("a file beside the body", "req.body.folder + req.query.path"),
        taken,
    ])
    .await;
}
