//! What a second look at the same causes found: questions in a value, constants that are filled in
//! another file, statements that give back what they are handed, helpers that say yes too often.

use super::more::{c, plus, v};
use super::*;

#[tokio::test]
async fn values_that_a_second_look_found() {
    let state = |what, value: &str, code: &str| plus(v(what, "", value), "web/state.ts", code);
    let q = |what, text: &str| {
        v(
            what,
            &format!("const {{ rows }} = await pool.query({text}, [req.body.path]);"),
            "rows[0].path",
        )
    };
    stay_open(vec![
        v("spread behind", "const { path } = { path: 'a', ...req.body };", "path"),
        v("from entries", "const path = Object.fromEntries(new URLSearchParams(req.url)).path;", "path"),
        v("one or the other", "const path = req.body.path ? req.body.path : 'a';", "path"),
        v("the other", "const path = id ? 'a' : req.body.path;", "path"),
        v("beside a question", "const path = (id ? 'a' : 'b') + req.body.path;", "path"),
        v("question over lines", "const path = id\n? req.body.path\n: 'a';", "path"),
        v("question in a question", "const path = id ? 'x' : req.x ? req.body.path : 'y';", "path"),
        v("question in the message", "", "id ? 'a' : req.body.path"),
        v("question and spread", "const o = { path: id ? 'a' : 'b', ...req.body };", "o.path"),
        v("a name given in the question", "let p;\nconst path = (p = req.body.path) ? p : 'a';", "path"),
        v("question and a call", "const path = pick?.(req.body.path) ? 'a' : pick(req.body.path);", "path"),
        v("question in a list", "const path = [id ? 'a' : 'b', req.body.path].join('/');", "path"),
        v("optional field", "const path = req?.body?.path;", "path"),
        v("nothing or", "const path = id ?? req.body.path;", "path"),
        state("an alias of a constant is filled", "STATE.path", "export const STATE = { path: '' };\nexport const t = (req) => { const s = STATE; s.path = req.body.path; };\n"),
        state("a constant out of the address", "HASH", "export const HASH = window.location.hash;\n"),
        state("a constant out of a message", "PATH_NOW", "export const PATH_NOW = (await readMessage()).path;\n"),
        state("a constant of a call", "STATE.path", "export const STATE = load();\n"),
        v("a constant from nowhere", "", "SOME_PATH"),
        state("a constant of a constant", "FIRST", "export const FIRST = SECOND;\nexport let SECOND = '';\nexport const t = (req) => { SECOND = req.body.path; };\n"),
        state("a constant with a setter", "STATE.path", "export const STATE = { path: '', set(p) { this.path = p; } };\nexport const t = (req) => { STATE.set(req.body.path); };\n"),
        state("a constant that fills itself", "STATE.path", "export const STATE = { path: '', take(p) { this.path = p; } };\nexport const t = (req) => { STATE.take(req.body.path); };\n"),
        state("a constant handed to a filler", "STATE.path", "export const STATE = { path: '' };\nexport const t = (req) => { fill(STATE, req.body); };\n"),
        state("a constant filled by taking apart", "STATE.path", "export const STATE = { path: '' };\nexport const t = (req) => { ({ path: STATE.path } = req.body); };\n"),
        v("const in a function", "const PATH = req.body.path;", "PATH"),
        v("select raw", "const row = await knex.select(knex.raw('? as path', [req.body.path])).from('files').first();", "row.path"),
        v("select sql", "const [row] = await db.select({ path: sql`${req.body.path}` }).from(files);", "row.path"),
        v("a db of a list", "const db = { files: req.body.files };\nconst row = db.files.find((x) => x.id === id);", "row.path"),
        v("a db that is made of it", "const db = new Lookup(req.body);\nconst row = db.files.find(id);", "row.path"),
        v("rows and others", "const rows = [...(await db.files.findMany()), ...req.body.files];", "rows[0].path"),
        q("from a text", "\"select path from (select $1::text as path) x\""),
        q("a function with a schema", "'select path from app.echo($1) as path'"),
        q("coalesce", "'select coalesce($1, path) as path from files'"),
        q("a case behind", "'select path from files where true union all select $1'"),
        q("a field after a subquery", "'select (select 1 from files), $1::text path from files'"),
        q("two statements", "'select 1 from files; select $1 as path'"),
        q("set config", "\"select current_setting('a.path') as path from files\""),
        v("a list of a store and an index", "const rows = await db.files.findMany();\nrows[0] = req.body;", "rows[0].path"),
        v("cache in front", "const row = cache.get(id) ?? (await db.files.find(id));", "row.path"),
    ]).await;
}

#[tokio::test]
async fn checks_that_a_second_look_found() {
    let k = "check";
    let g = "signature";
    let s = |what, body: &str| {
        let code = format!("export function checkSignature(sig, body) {{\n{body}\n}}\n");
        plus(
            c(
                what,
                g,
                "if (!checkSignature(req.headers.sig, req.rawBody)) return;",
                2,
                "checkSignature(req.headers.sig, req.rawBody)",
            ),
            "src/sign.ts",
            &code,
        )
    };
    let good = |what, code: &str| {
        plus(
            c(
                what,
                k,
                "if (!isGood(req.body.path)) return;",
                2,
                "if (!isGood(req.body.path))",
            ),
            "src/good.ts",
            code,
        )
    };
    let holds = |what, code: &str| {
        plus(
            c(
                what,
                k,
                "assertGood(req.body.path);",
                2,
                "assertGood(req.body.path)",
            ),
            "src/good.ts",
            code,
        )
    };
    stay_open(vec![
        c("parse in a try", k, "try { bodySchema.parse(req.body); } catch (e) { log(e); }", 2, "bodySchema.parse(req.body)"),
        c("assert in a try", k, "try { assertOwnPath(req.body.path); } catch (e) { log(e); }", 2, "assertOwnPath(req.body.path)"),
        c("answer without return", k, "if (!isOwnPath(req.body.path)) res.status(400).end();", 2, "if (!isOwnPath(req.body.path))"),
        c("reject without return", k, "if (!isOwnPath(req.body.path)) reject(new Error('no'));", 2, "if (!isOwnPath(req.body.path))"),
        c("safeParse taken apart the wrong way", k, "const { success } = bodySchema.safeParse(req.body);\nif (success) return;", 2, "bodySchema.safeParse(req.body)"),
        c("safeParse with an error logged", k, "const read = bodySchema.safeParse(req.body);\nif (read.error) log(read.error);", 2, "bodySchema.safeParse(req.body)"),
        c("safeParse and something else", k, "const read = bodySchema.safeParse(req.body);\nif (!read.success && strict) return;", 2, "bodySchema.safeParse(req.body)"),
        c("a break", k, "for (;;) { if (!isOwnPath(req.body.path)) break; }", 2, "if (!isOwnPath(req.body.path)) break"),
        good("yes for a test", "export function isGood(path) {\n  if (process.env.CI) return true;\n  return path.startsWith(ROOT);\n}\n"),
        good("yes for an admin", "export function isGood(path) {\n  return isRoot() || path.startsWith(ROOT);\n}\n"),
        good("yes in an else", "export function isGood(path) {\n  if (strict) { if (!path.startsWith(ROOT)) return false; } else { return true; }\n  return true;\n}\n"),
        good("no in an else", "export function isGood(path) {\n  if (loose) { log(1); } else { if (!path.startsWith(ROOT)) return false; }\n  return true;\n}\n"),
        good("an error is a yes", "export function isGood(path) {\n  try { return path.startsWith(ROOT); } catch { return true; }\n}\n"),
        good("gives back the path", "export function isGood(path) {\n  return path;\n}\n"),
        good("gives back an object", "export function isGood(path) {\n  return { ok: path.startsWith(ROOT) };\n}\n"),
        good("a pattern that starts only", "export const isGood = (path) => /^[a-z]+/.test(path);\n"),
        good("a list of the request", "export const isGood = (path) => global.list.includes(path);\n"),
        good("in a callback", "export function isGood(path) {\n  [1].forEach(() => { if (!path.startsWith(ROOT)) return false; });\n  return true;\n}\n"),
        holds("throws in a callback", "export function assertGood(path) {\n  setTimeout(() => { if (!path.startsWith(ROOT)) throw 1; });\n}\n"),
        holds("throws in an else", "export function assertGood(path) {\n  if (loose) { log(1); } else { if (!path.startsWith(ROOT)) throw new Error('no'); }\n}\n"),
        holds("throws in a switch", "export function assertGood(path) {\n  switch (mode) { case 1: if (!path.startsWith(ROOT)) throw new Error('no'); }\n}\n"),
        s("two of the request", "  return timingSafeEqual(sig, body);"),
        s("a hash alone", "  return createHash('sha256').update(body).digest('hex') === sig;"),
        s("a mode in the secret's name", "  if (KEY_MODE === 'off') return true;\n  return timingSafeEqual(sign(body), sig);"),
        s("an object", "  if (!timingSafeEqual(sign(body), sig)) return { ok: false };\n  return { ok: true };"),
        s("a loop", "  for (const k of KEYS) {\n    if (timingSafeEqual(sign(body, k), sig)) return true;\n  }\n  return KEYS.length === 0;"),
        s("only when there is one", "  if (sig && !timingSafeEqual(sign(body), sig)) return false;\n  return true;"),
        s("a flag", "  let ok = true;\n  if (SECRET) ok = timingSafeEqual(sign(body), sig);\n  return ok;"),
        s("a flag of its own", "  let ok = timingSafeEqual(sign(body), sig);\n  if (!SECRET) ok = true;\n  return ok;"),
        s("in a callback", "  [1].map(() => { if (!timingSafeEqual(sign(body), sig)) return false; });\n  return true;"),
        c("two headers", g, "if (!timingSafeEqual(req.headers.sig, req.headers.expected)) return;", 2, "timingSafeEqual(req.headers.sig, req.headers.expected)"),
        plus(c("secret of the request", g, "if (!checkSignature(req.headers.sig, req.rawBody, req.query.secret)) return;", 2, "checkSignature(req.headers.sig, req.rawBody, req.query.secret)"), "src/sign.ts", "export const checkSignature = (sig, body, secret) => timingSafeEqual(createHmac('sha256', secret).update(body).digest('hex'), sig);\n"),
        c("signature over the id", g, "if (!verifySignature(req.headers.sig, req.body.id)) return;", 2, "verifySignature(req.headers.sig, req.body.id)"),
        c("signature over another part", g, "if (!verifySignature(req.headers.sig, req.body.data)) return;", 2, "verifySignature(req.headers.sig, req.body.data)"),
        c("not waited for", g, "stripe.webhooks.constructEventAsync(req.rawBody, req.headers.sig, KEY);", 2, "constructEventAsync(req.rawBody, req.headers.sig, KEY)"),
        c("caught", g, "try { stripe.webhooks.constructEvent(req.rawBody, req.headers.sig, KEY); } catch (e) { log(e); }", 2, "stripe.webhooks.constructEvent(req.rawBody"),
        c("a key that is only looked for", g, "if (process.env.HOOK_SECRET && req.headers.key !== process.env.HOOK_SECRET) return;", 2, "req.headers.key !== process.env.HOOK_SECRET"),
        c("a key with a way around", g, "if (req.headers.key !== process.env.HOOK_SECRET && !req.query.test) return;", 2, "req.headers.key !== process.env.HOOK_SECRET"),
    ]).await;
    let mut other = v(
        "a query under the name of the body",
        "const body = req.query;\nif (!verifySignature(req.headers.sig, req.rawBody)) return;",
        "body.path",
    );
    let own = behind(
        other.answer["suppliers"][0].clone(),
        g,
        3,
        "verifySignature(req.headers.sig, req.rawBody)",
    );
    other.answer["suppliers"][0] = own;
    stay_open(vec![other]).await;
}
