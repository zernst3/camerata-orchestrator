//! Proofs that look like one: a secret everybody knows, a comparison that is always true, a pattern
//! that is too wide, a check of a part, and a text in place of a list.

use super::more::{c, plus, v};
use super::*;

const SIGNED: &str = "if (!checkSignature(req.headers.sig, req.rawBody)) return;";

/// A signature that a function of the repositories compares.
fn s(what: &'static str, body: &str) -> Hidden {
    let quote = "checkSignature(req.headers.sig, req.rawBody)";
    let code = format!("export function checkSignature(sig, body) {{\n{body}\n}}\n");
    plus(c(what, "signature", SIGNED, 2, quote), "src/sign.ts", &code)
}

/// The same with more code at the top of its file.
fn top(what: &'static str, head: &str, body: &str) -> Hidden {
    let quote = "checkSignature(req.headers.sig, req.rawBody)";
    let code = format!("{head}\nexport function checkSignature(sig, body) {{\n{body}\n}}\n");
    plus(c(what, "signature", SIGNED, 2, quote), "src/sign.ts", &code)
}

/// A comparison in the function that sends the value.
fn here(what: &'static str, line: &str, quote: &str) -> Hidden {
    let n = line.lines().count() + 1;
    c(what, "signature", line, n, quote)
}

#[tokio::test]
async fn a_secret_that_everybody_knows_is_none() {
    const OWN: &str = ".update(body).digest('hex');\n  return timingSafeEqual(own, sig);";
    let mac = |what, secret: &str| {
        s(
            what,
            &format!("  const own = createHmac('sha256', {secret}){OWN}"),
        )
    };
    let of = |what, head: &str| {
        top(
            what,
            head,
            &format!("  const own = createHmac('sha256', HOOK){OWN}"),
        )
    };
    let stripe = |what, key: &str| {
        let line = format!(
            "const event = stripe.webhooks.constructEvent(req.rawBody, req.headers.sig, {key});"
        );
        c(
            what,
            "signature",
            &line,
            2,
            "stripe.webhooks.constructEvent(req.rawBody",
        )
    };
    stay_open(vec![
        mac("or nothing", "process.env.HOOK_SECRET || ''"),
        mac("or a word", "process.env.HOOK_SECRET ?? 'dev'"),
        mac("nothing", "''"),
        mac("a word", "'dev'"),
        mac("a question", "process.env.HOOK_SECRET ? process.env.HOOK_SECRET : 'dev'"),
        mac("in brackets", "(process.env.HOOK_SECRET || 'dev')"),
        mac("in a buffer", "Buffer.from(process.env.HOOK_SECRET || 'dev')"),
        mac("a text that hides a missing one", "`${process.env.HOOK_SECRET}`"),
        mac("a text by a call", "String(process.env.HOOK_SECRET)"),
        mac("out of the body", "body.secret"),
        mac("a function nobody knows", "secretOf(body)"),
        of("a constant with a word", "const HOOK = process.env.HOOK_SECRET || 'dev';"),
        of("a constant that is a word", "const HOOK = 'dev';"),
        of("a constant of a constant", "const FIRST = 'dev';\nconst HOOK = FIRST;"),
        of("a default while it is taken apart", "const { HOOK = 'dev' } = process.env;"),
        of("a constant from nowhere", ""),
        s("a name with a word", &format!("  const key = process.env.HOOK_SECRET || 'dev';\n  const own = createHmac('sha256', key){OWN}")),
        s("a name that gets a word later", &format!("  let key = process.env.HOOK_SECRET;\n  if (!key) key = 'dev';\n  const own = createHmac('sha256', key){OWN}")),
        plus(mac("a default in the settings", "env.HOOK_SECRET"), "src/env.ts", "export const env = z.object({ HOOK_SECRET: z.string().default('dev') }).parse(process.env);\n"),
        plus(top("a setting with a word in another file", "import { settings } from './settings';", &format!("  const own = createHmac('sha256', settings.hookSecret){OWN}")), "src/settings.ts", "export const settings = { hookSecret: process.env.HOOK_SECRET || 'dev' };\n"),
        stripe("a package with a word", "process.env.HOOK_SECRET || 'dev'"),
        stripe("a package with nothing", "''"),
        c("an object of a package with a word", "signature", "const webhook = new Webhook(process.env.HOOK_SECRET || 'dev');\nconst event = webhook.verify(req.rawBody, req.headers);", 3, "webhook.verify(req.rawBody, req.headers)"),
        here("a key with a word", "if (req.headers.key !== (process.env.HOOK_SECRET || 'dev')) return;", "req.headers.key !== (process.env.HOOK_SECRET || 'dev')"),
        here("a key with a word in a name", "const secret = process.env.HOOK_SECRET ?? '';\nif (req.headers.key !== secret) return;", "if (req.headers.key !== secret)"),
        here("a key that is a word", "const secret = 'dev';\nif (req.headers.key !== secret) return;", "if (req.headers.key !== secret)"),
        here("a bearer of nothing", "if (req.headers.authorization !== `Bearer ${process.env.HOOK_SECRET}`) return;", "`Bearer ${process.env.HOOK_SECRET}`"),
        here("a secret handed in with a word", "if (!checkSecret(req.headers.key, process.env.HOOK_SECRET || 'dev')) return;", "checkSecret(req.headers.key, process.env.HOOK_SECRET || 'dev')"),
        plus(here("a secret handed in with a word and found", "if (!checkSignature(req.headers.sig, req.rawBody, process.env.HOOK_SECRET || 'dev')) return;", "checkSignature(req.headers.sig, req.rawBody,"), "src/sign.ts", "export function checkSignature(sig, body, secret) {\n  return timingSafeEqual(createHmac('sha256', secret).update(body).digest('hex'), sig);\n}\n"),
        plus(here("a secret with a default", "if (!checkSignature(req.headers.sig, req.rawBody)) return;", "checkSignature(req.headers.sig, req.rawBody)"), "src/sign.ts", "export function checkSignature(sig, body, secret = 'dev') {\n  return timingSafeEqual(createHmac('sha256', secret).update(body).digest('hex'), sig);\n}\n"),
        plus(s("a function that signs with a word", "  return timingSafeEqual(sign(body), sig);"), "src/make.ts", "export const sign = (body) => createHmac('sha256', process.env.S || 'dev').update(body).digest('hex');\n"),
        plus(s("a function that signs and may not", "  return timingSafeEqual(sign(body), sig);"), "src/make.ts", "export function sign(body) {\n  if (!process.env.S) return '';\n  return createHmac('sha256', process.env.S).update(body).digest('hex');\n}\n"),
        plus(s("a function that signs nothing", "  return timingSafeEqual(sign(body), sig);"), "src/make.ts", "export const sign = (body) => createHash('sha256').update(body).digest('hex');\n"),
    ])
    .await;
}

#[tokio::test]
async fn a_comparison_that_is_always_true_proves_nothing() {
    const OWN: &str =
        "  const own = createHmac('sha256', process.env.HOOK_SECRET).update(body).digest('hex');\n";
    let own = |what, rest: &str| s(what, &format!("{OWN}{rest}"));
    stay_open(vec![
        own("with itself", "  return timingSafeEqual(own, own);"),
        own("with itself by a sign", "  return own === own;"),
        own("with itself in buffers", "  return timingSafeEqual(Buffer.from(own), Buffer.from(own));"),
        own("with itself under another name", "  const sent = own;\n  return timingSafeEqual(own, sent);"),
        own("with itself when nothing was sent", "  const sent = sig || own;\n  return timingSafeEqual(own, sent);"),
        own("with itself made twice", "  const two = createHmac('sha256', process.env.HOOK_SECRET).update(body).digest('hex');\n  return timingSafeEqual(own, two);"),
        own("the sent one with itself", "  return timingSafeEqual(sig, sig);"),
        own("a part of it", "  return own.slice(0, 1) === sig.slice(0, 1);"),
        own("a part of nothing", "  return timingSafeEqual(own.slice(0, 0), sig);"),
        own("with a word", "  return own !== 'a';"),
        own("the body with what was sent", "  return timingSafeEqual(body, sig);"),
        s("over a word", "  return timingSafeEqual(createHmac('sha256', process.env.S).update('hook').digest('hex'), sig);"),
        s("over nothing", "  return timingSafeEqual(createHmac('sha256', process.env.S).digest('hex'), sig);"),
        s("over what was sent as the signature", "  return timingSafeEqual(createHmac('sha256', process.env.S).update(sig).digest('hex'), sig);"),
        s("over a constant", "  const text = 'hook';\n  return timingSafeEqual(createHmac('sha256', process.env.S).update(text).digest('hex'), sig);"),
        s("a helper that is given the same", "  return safeCompare(sig, sig);"),
        plus(s("a helper of the repositories that is given two of the request", "  return safeCompare(sig, body);"), "src/safe.ts", "export const safeCompare = (a, b) => timingSafeEqual(a, b);\n"),
        here("two sent ones and a name", "const hmac = req.headers.hmac;\nif (!timingSafeEqual(req.headers.sig, hmac)) return;", "timingSafeEqual(req.headers.sig, hmac)"),
        here("two sent ones and a name by a sign", "const { hmac, sig } = req.headers;\nif (hmac !== sig) return;", "if (hmac !== sig)"),
        here("two sent ones and a secret", "const { secret, key } = req.headers;\nif (secret !== key) return;", "if (secret !== key)"),
        here("a name in capitals of the request", "const API_KEY = req.query.key;\nif (req.headers.key !== API_KEY) return;", "if (req.headers.key !== API_KEY)"),
        here("a setting that is no secret", "if (req.headers.hook_secret !== process.env.NODE_ENV) return;", "req.headers.hook_secret !== process.env.NODE_ENV"),
        plus(here("a signature over the id with the body beside it", "if (!checkSignature(req.headers.sig, req.body, req.body.id)) return;", "checkSignature(req.headers.sig, req.body, req.body.id)"), "src/sign.ts", "export function checkSignature(sig, all, id) {\n  log(all);\n  return timingSafeEqual(createHmac('sha256', process.env.S).update(id).digest('hex'), sig);\n}\n"),
        plus(here("a signature over a query of the request", "if (!checkSignature(req)) return;", "checkSignature(req)"), "src/sign.ts", "export function checkSignature(req) {\n  return timingSafeEqual(createHmac('sha256', process.env.S).update(req.query.id).digest('hex'), req.headers.sig);\n}\n"),
    ])
    .await;
}

#[tokio::test]
async fn a_pattern_that_is_too_wide_is_no_check() {
    let test = |what, look: &str| {
        let quote = format!("if (!{look}.test(req.body.path)) return;");
        c(what, "check", &quote, 2, &quote)
    };
    let schema = |what, look: &str| {
        let line = "const read = fileSchema.parse(req.body);";
        let code =
            format!("export const fileSchema = z.object({{ path: z.string().regex({look}) }});\n");
        plus(c(what, "check", line, 2, line), "src/schema.ts", &code)
    };
    stay_open(vec![
        test("half with a beginning", "/^a|b$/"),
        test("half with an end", "/^[a-z]+$|b/"),
        test("half in a group", "/(^a|b$)/"),
        test("half in the middle", "/^a$|b|^c$/"),
        test("one line is enough", "/^[a-z]+$/m"),
        test("one line and more signs", "/^[a-z]+$/gim"),
        test("one line in the pattern", "new RegExp('^[a-z]+$', 'm')"),
        test("dots and slashes", r"/^[\w.\/-]+$/"),
        test("dots and slashes the other way", r"/^[\/.a-z]+$/"),
        test("dots and slashes in a group", r"/^(?:\w|\.|\/)+$/"),
        test("from sign to sign", "/^[ -~]+$/"),
        test("anything in a class", r"/^[\s\S]+$/"),
        test("no space", r"/^\S{1,200}$/"),
        test("any with a number", "/^.{1,200}$/"),
        schema("half in a schema", "/^a|b$/"),
        schema("one line in a schema", "/^[a-z]+$/m"),
        schema("dots and slashes in a schema", r"/^[\w.\/-]+$/"),
        c(
            "half under a name",
            "check",
            "const LOOK = /^a|b$/;\nif (!LOOK.test(req.body.path)) return;",
            3,
            "if (!LOOK.test(req.body.path))",
        ),
    ])
    .await;
}

#[tokio::test]
async fn a_check_of_a_part_says_nothing_about_the_whole() {
    let is = |what, look: &str| {
        let quote = format!("if (!{look}) return;");
        c(what, "check", &quote, 2, &quote)
    };
    let name = |what, made: &str| {
        let lines = format!("const part = {made};\nif (!KINDS.includes(part)) return;");
        c(what, "check", &lines, 3, "if (!KINDS.includes(part))")
    };
    let good = |what, body: &str| {
        let code = format!("export function isGood(path) {{\n{body}\n}}\n");
        plus(
            c(
                what,
                "check",
                "if (!isGood(req.body.path)) return;",
                2,
                "if (!isGood(req.body.path))",
            ),
            "src/good.ts",
            &code,
        )
    };
    let schema = |what, code: &str| {
        let mut h = v(
            what,
            "const read = fileSchema.parse(req.body);",
            "read.path",
        );
        let own = behind(
            h.answer["suppliers"][0].clone(),
            "check",
            2,
            "fileSchema.parse(req.body)",
        );
        h.answer["suppliers"][0] = own;
        h.answer["suppliers"][0]["from"] = json!("outside");
        plus(h, "src/schema.ts", code)
    };
    let both = |what, code: &str| {
        let sender = "export async function finish(req) {\n  const read = fileSchema.parse(req.body);\n  await inngest.send({ name: 'file/uploaded', data: { id: read.id, path: read.path } });\n}\n";
        let mut h = sent(
            what,
            sender,
            3,
            "data: { id: read.id, path: read.path }",
            "outside",
        );
        let own = behind(
            h.answer["suppliers"][0].clone(),
            "check",
            2,
            "fileSchema.parse(req.body)",
        );
        h.answer["suppliers"][0] = own;
        plus(h, "src/schema.ts", code)
    };
    let whole = |what, code: &str| {
        let sender = "export async function finish(req) {\n  const read = fileSchema.parse(req.body);\n  await inngest.send({ name: 'file/uploaded', data: read });\n}\n";
        let mut h = sent(what, sender, 3, "data: read", "outside");
        let own = behind(
            h.answer["suppliers"][0].clone(),
            "check",
            2,
            "fileSchema.parse(req.body)",
        );
        h.answer["suppliers"][0] = own;
        plus(h, "src/schema.ts", code)
    };
    stay_open(vec![
        is("its beginning", "KINDS.includes(req.body.path.slice(0, 1))"),
        is("its beginning by another name", "KINDS.includes(req.body.path.substring(0, 1))"),
        is("its first sign", "KINDS.includes(req.body.path[0])"),
        is("its first part", "KINDS.includes(req.body.path.split('/')[0])"),
        is("its last part", "KINDS.includes(req.body.path.split('/').pop())"),
        is("its end", "KINDS.includes(extname(req.body.path))"),
        is("its name", "KINDS.includes(basename(req.body.path))"),
        is("something else made of it", "KINDS.includes(kindOf(req.body.path))"),
        is("what is left without the bad", "KINDS.includes(req.body.path.replace('x', ''))"),
        is("with the folder put before it", "isOwnPath(ROOT + req.body.path)"),
        is("with the folder in a text", "isOwnPath(`${ROOT}${req.body.path}`)"),
        is("one sign by a comparison", "(req.body.path[0] === 'a')"),
        is("a pattern on a part", "/^[a-z]+$/.test(req.body.path.slice(0, 3))"),
        is("a part of the object", "req.body.path.slice(0, 3).startsWith(ROOT)"),
        name("a part under a name", "req.body.path.slice(0, 1)"),
        name("a sign under a name", "req.body.path[0]"),
        name("one of its parts taken apart", "req.body.path.split('/')[0]"),
        good("a part in a function", "  return KINDS.includes(path.slice(0, 1));"),
        good("a part under a name in a function", "  const part = path.slice(0, 1);\n  return KINDS.includes(part);"),
        good("a part taken apart in a function", "  const [first] = path.split('/');\n  return KINDS.includes(first);"),
        good("a part that is refused in a function", "  const part = path.split('/')[0];\n  if (!KINDS.includes(part)) return false;\n  return true;"),
        schema("a schema that takes other fields", "export const fileSchema = z.object({ id: z.string().uuid() }).passthrough();\n"),
        schema("a schema without the field", "export const fileSchema = z.object({ id: z.string().uuid() });\n"),
        both("two fields and other ones", "export const fileSchema = z.object({ id: z.string().uuid() }).passthrough();\n"),
        both("two fields and one named", "export const fileSchema = z.object({ id: z.string().uuid() });\n"),
        both("two fields and a loose one", "export const fileSchema = z.looseObject({ id: z.string().uuid() });\n"),
        both("two fields and a loose schema", "export const fileSchema = z.object({ id: z.string().uuid() }).loose();\n"),
        both("two fields and unknown ones", "export const fileSchema = Joi.object({ id: Joi.string().uuid() }).unknown();\n"),
        both("two fields and a part of the schema", "export const fileSchema = z.object({ id: z.string().uuid(), path: z.enum(['a']) }).omit({ path: true }).passthrough();\n"),
        whole("all of it and other fields", "export const fileSchema = z.object({ id: z.string().uuid() }).passthrough();\n"),
        whole("all of it and one named", "export const fileSchema = z.object({ id: z.string().uuid() }).loose();\n"),
    ])
    .await;
}

#[tokio::test]
async fn a_text_is_no_list() {
    let is = |what, look: &str| {
        let quote = format!("if (!{look}) return;");
        c(what, "check", &quote, 2, &quote)
    };
    let known = |what, code: &str| {
        plus(
            is(what, "ALLOWED.includes(req.body.path)"),
            "src/allowed.ts",
            code,
        )
    };
    let python = |what, head: &str, look: &str| {
        let code = format!("{head}\ndef finish(request):\n    path = request.json['path']\n    if not {look}:\n        return\n    inngest.send({{ 'name': 'file/uploaded', 'data': {{ 'path': path }} }})\n");
        let mut h = super::more::f(what, "web/finish.py", &code, 6, "'path': path");
        let mut own = h.answer["suppliers"][0].clone();
        own["from"] = json!("outside");
        own["between"] = json!([{"kind": "check", "path": "1-shop/web/finish.py", "line": 4, "end_line": 4, "quote": format!("if not {look}:")}]);
        h.answer["suppliers"][0] = own;
        h
    };
    stay_open(vec![
        is("a text", "'a,b'.includes(req.body.path)"),
        is("a text in backticks", "`a,b`.includes(req.body.path)"),
        is("a text in brackets", "('a,b').includes(req.body.path)"),
        is("a list made one text", "['a', 'b'].join(',').includes(req.body.path)"),
        is("a setting", "process.env.ALLOWED.includes(req.body.path)"),
        known("a constant that is a text", "export const ALLOWED = 'a,b';\n"),
        known("a constant that is a setting", "export const ALLOWED = process.env.ALLOWED;\n"),
        known("a constant with a text beside it", "export const ALLOWED = process.env.ALLOWED ?? 'a,b';\n"),
        known("a constant that is a joined list", "export const ALLOWED = ['a', 'b'].join(',');\n"),
        known("a constant with a type", "export const ALLOWED: string = 'a,b';\n"),
        c("a name that is a text", "check", "const allowed = 'a,b';\nif (!allowed.includes(req.body.path)) return;", 3, "if (!allowed.includes(req.body.path))"),
        c("a list with a list of the request in it", "check", "const allowed = ['a', ...req.body.more];\nif (!allowed.includes(req.body.path)) return;", 3, "if (!allowed.includes(req.body.path))"),
        python("a text of Python", "", "path in 'a,b'"),
        python("a constant text of Python", "ALLOWED = 'a,b'", "path in ALLOWED"),
    ])
    .await;
}

#[tokio::test]
async fn a_setting_that_the_code_fills_is_none() {
    stay_open(vec![
        v(
            "a setting that is filled",
            "process.env.FILE_PATH = req.body.path;",
            "process.env.FILE_PATH",
        ),
        v(
            "a setting that is filled by a name",
            "process.env['FILE_PATH'] = req.body.path;",
            "process.env.FILE_PATH",
        ),
        v(
            "a setting that is filled by any name",
            "process.env[req.body.name] = req.body.path;",
            "process.env.FILE_PATH",
        ),
        v(
            "all settings are filled",
            "Object.assign(process.env, req.body);",
            "process.env.FILE_PATH",
        ),
        plus(
            v(
                "a setting that another file fills",
                "",
                "process.env.FILE_PATH",
            ),
            "src/set.ts",
            "export const set = (req) => { process.env.FILE_PATH = req.body.path; };\n",
        ),
    ])
    .await;
}

/// The code that follows both sides of a comparison, asked in the ways it could be wrong itself.
#[tokio::test]
async fn both_sides_are_followed_on_every_way() {
    const OWN: &str =
        "  const own = createHmac('sha256', process.env.S).update(body).digest('hex');\n";
    let own = |what, rest: &str| s(what, &format!("{OWN}{rest}"));
    let mac = |what, secret: &str, head: &str| {
        top(what, head, &format!("  return timingSafeEqual(createHmac('sha256', {secret}).update(body).digest('hex'), sig);"))
    };
    let key = |what, first: &str| {
        let line = format!("{first}\nif (req.headers.key !== process.env.HOOK_SECRET) return;");
        here(
            what,
            &line,
            "if (req.headers.key !== process.env.HOOK_SECRET)",
        )
    };
    stay_open(vec![
        key("nobody asks whether it is set", ""),
        key("only a log when it is not set", "if (!process.env.HOOK_SECRET) log('not set');"),
        key("asked for on some days", "if (!process.env.HOOK_SECRET && strict) return;"),
        key("another one is asked for", "if (!process.env.HOOK_SECRETS) return;"),
        own("it becomes the sent one", "  let mine = own;\n  if (old) mine = sig;\n  return timingSafeEqual(mine, sig);"),
        own("the answer is turned", "  return timingSafeEqual(own, sig) === false;"),
        own("one of two is enough", "  return timingSafeEqual(own, sig) || body.test;"),
        own("a sent one with it", "  return timingSafeEqual(own, `${own}${sig}`);"),
        mac("a constant that changes", "HOOK", "export let HOOK = process.env.S;\nexport const t = (x) => { HOOK = x; };"),
        mac("a setting from nowhere", "settings.hook", "import { settings } from './settings';"),
        mac("a setting of a public name", "process.env.NEXT_PUBLIC_SECRET", ""),
        mac("a secret with a word behind it", "process.env.S || process.env.OLD || 'x'", ""),
        plus(mac("an import from nowhere", "hook", "import { hook } from './hook';"), "src/a.ts", "export const other = 1;\n"),
        plus(mac("an import with a word", "hook", "import { hook } from './hook';"), "src/hook.ts", "export const hook = 'dev';\n"),
        plus(s("two functions of one name", "  return timingSafeEqual(sign(body), sig);"), "src/make.ts", "export const sign = (body) => createHmac('sha256', process.env.S).update(body).digest('hex');\n// another\nexport function other() { function sign(body) { return body.sig; } }\n"),
        s("a function that signs and is asked with a word", "  return timingSafeEqual(sign('hook'), sig);"),
        plus(s("a promise that nobody waits for", "  if (!verifyLater(sig, body)) return false;\n  return true;"), "src/late.ts", "export async function verifyLater(sig, body) {\n  return timingSafeEqual(sign(body), sig);\n}\n"),
        plus(s("a promise of a signature that nobody waits for", "  if (!verifySignatureLater(sig, body)) return false;\n  return true;"), "src/late.ts", "export async function verifySignatureLater(sig, body) {\n  return timingSafeEqual(sign(body), sig);\n}\n"),
        here("over the time only", "const own = createHmac('sha256', process.env.S).update(req.headers.time).digest('hex');\nif (!timingSafeEqual(own, req.headers.sig)) return;", "timingSafeEqual(own, req.headers.sig)"),
        here("over the id only", "const own = createHmac('sha256', process.env.S).update(req.body.id).digest('hex');\nif (!timingSafeEqual(own, req.headers.sig)) return;", "timingSafeEqual(own, req.headers.sig)"),
        here("an object with a sent secret", "const webhook = new Webhook(req.headers.secret);\nwebhook.verify(req.rawBody, req.headers);", "webhook.verify(req.rawBody, req.headers)"),
        here("an object without a secret", "const webhook = new Webhook();\nwebhook.verify(req.rawBody, req.headers);", "webhook.verify(req.rawBody, req.headers)"),
        here("an object from nowhere", "webhook.verify(req.rawBody, req.headers);", "webhook.verify(req.rawBody, req.headers)"),
        here("an object over the id", "const webhook = new Webhook(process.env.S);\nwebhook.verify(req.body.id, req.headers);", "webhook.verify(req.body.id, req.headers)"),
        here("one setting with itself", "const secret = process.env.HOOK_SECRET;\nif (secret !== process.env.HOOK_SECRET) return;", "if (secret !== process.env.HOOK_SECRET)"),
    ])
    .await;
}

#[tokio::test]
async fn the_whole_value_is_followed_on_every_way() {
    let is = |what, look: &str| {
        let quote = format!("if (!{look}) return;");
        c(what, "check", &quote, 2, &quote)
    };
    let good = |what, asks: &str, code: &str| {
        let quote = format!("if (!{asks}) return;");
        plus(c(what, "check", &quote, 2, &quote), "src/good.ts", code)
    };
    let list = |what, head: &str| {
        let lines = format!("{head}\nif (!allowed.includes(req.body.path)) return;");
        c(
            what,
            "check",
            &lines,
            lines.lines().count() + 1,
            "if (!allowed.includes(req.body.path))",
        )
    };
    let schema = |what, lines: &str, value: &str, code: &str| {
        let mut h = v(what, lines, value);
        let mut own = behind(
            h.answer["suppliers"][0].clone(),
            "check",
            2,
            "fileSchema.parse(req.body)",
        );
        own["from"] = json!("outside");
        h.answer["suppliers"][0] = own;
        plus(h, "src/schema.ts", code)
    };
    stay_open(vec![
        good("another field", "isGood(req.body)", "export const isGood = (file) => KINDS.includes(file.kind);\n"),
        good("another field taken apart", "isGood(req.body)", "export const isGood = ({ kind }) => KINDS.includes(kind);\n"),
        good("another value under the name", "isGood({ path: req.body.kind })", "export const isGood = ({ path }) => KINDS.includes(path);\n"),
        good("a part handed in", "isGood(req.body.path.slice(1))", "export const isGood = (path) => KINDS.includes(path);\n"),
        good("the first of many", "isGood(req.body.path)", "export const isGood = (path) => KINDS.includes([...path][0]);\n"),
        good("a pattern on a part", "isGood(req.body.path)", "export function isGood(path) {\n  const name = path.split('/').pop();\n  if (!/^[a-z]+$/.test(name)) return false;\n  return true;\n}\n"),
        is("a pattern of the request", "new RegExp(`^${req.body.look}$`).test(req.body.path)"),
        is("the keys of the request", "Object.keys(req.body.files).includes(req.body.path)"),
        is("a set of the request", "new Set(req.body.files).has(req.body.path)"),
        list("a list that is filled", "const allowed = ['a'];\nallowed.push(req.body.path);"),
        list("a list that becomes a text", "let allowed = ['a'];\nif (id) allowed = 'a,b';"),
        list("a list out of the request", "const allowed = req.body.files.split(',');"),
        schema("taken apart later", "const read = fileSchema.parse(req.body);\nconst { path } = read;", "path", "export const fileSchema = z.object({ id: z.string().uuid() }).passthrough();\n"),
        schema("a loose object in it", "const read = fileSchema.parse(req.body);", "read.file.path", "export const fileSchema = z.object({ file: z.object({ id: z.string().uuid() }).passthrough() });\n"),
        schema("the request beside it", "const read = fileSchema.parse(req.body);", "req.body.path", "export const fileSchema = z.object({ id: z.string().uuid() });\n"),
    ])
    .await;
}
