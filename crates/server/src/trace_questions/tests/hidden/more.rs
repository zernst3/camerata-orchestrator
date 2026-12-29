//! More forms of the same kinds, one line for each.

use super::*;

/// A sender whose value comes from `lines`.
pub(super) fn v(what: &'static str, lines: &str, value: &str) -> Hidden {
    let n = lines.lines().count();
    let head: String = lines.lines().map(|l| format!("  {l}\n")).collect();
    let code = format!("export async function finish(req, id) {{\n{head}  await inngest.send({{ name: 'file/uploaded', data: {{ path: {value} }} }});\n}}\n");
    let q = format!("data: {{ path: {value} }}");
    sent(what, &code, 2 + n, &q, "app")
}
/// A sender of a value from a request, with a check on one of `lines`.
pub(super) fn c(what: &'static str, kind: &str, lines: &str, line: usize, quote: &str) -> Hidden {
    let mut h = v(what, lines, "req.body.path");
    let s = h.answer["suppliers"][0].clone();
    let mut s = behind(s, kind, line, quote);
    s["from"] = json!("outside");
    h.answer["suppliers"][0] = s;
    h
}
/// A sender in a file of another language.
pub(super) fn f(what: &'static str, path: &str, code: &str, line: usize, quote: &str) -> Hidden {
    let files: Files<'_> = &[(JOB, JOB_CODE), (path, code)];
    let place = supplier(&format!("1-shop/{path}"), line, quote, "app");
    hidden(what, files, open_row(), no_fault(&[place]))
}
pub(super) fn plus(mut h: Hidden, path: &str, code: &str) -> Hidden {
    h.files.push((path.to_string(), code.to_string()));
    h
}
#[tokio::test]
async fn values_that_get_something_else_on_the_way() {
    let row = "const row = await db.files.find(id);\n";
    let r = |what, more: &str, value: &str| v(what, &format!("{row}{more}"), value);
    stay_open(vec![
        v("nested destructuring", "const { data: { path } } = await req.json();", "path"),
        v("shadow", "const path = 'a';\nif (id) {\nconst path = req.body.path;", "path"),
        v("taken later", "let path = 'a';\nif (id) ({ path } = req.body);", "path"),
        r("keys in a loop", "for (const [k, v] of Object.entries(req.body)) row[k] = v;", "row.path"),
        r("alias changed", "const other = row;\nother.path = req.body.path;", "row.path"),
        r("a helper fills it", "fill(row, req.body);", "row.path"),
        r("row.set", "row.set('path', req.body.path);", "row.path"),
        r("row.set with a name", "row.set(req.body);", "row.path"),
        r("lodash set", "_.set(row, 'path', req.body.path);", "row.path"),
        r("spread behind", "", "row.path, ...req.body"),
        v("or", "const row = await db.files.find(id) ?? req.body;", "row.path"),
        v("or with brackets", "const row = (await db.files.find(id)) || req.body;", "row.path"),
        v("cache", "const row = cache[id];", "row.path"),
        r("or in the value", "", "row.path || req.query.path"),
        v("argv", "", "process.argv[2]"),
        v("env by a name", "", "process.env[req.body.k]"),
        v("arguments", "", "arguments[0].body.path"),
        v("url", "const path = new URL(req.url).searchParams.get('path');", "path"),
        v("then", "const row = await db.files.find(id).then(() => req.body);", "row.path"),
        v("catch", "const row = await db.files.find(id).catch(() => req.body);", "row.path"),
        v("id plus", "const path = crypto.randomUUID() + req.body.path;", "path"),
        v("all of them", "const [row, body] = await Promise.all([db.files.find(id), req.json()]);", "body.path"),
        v("alphabet", "const path = nanoid(req.body.path);", "path"),
        v("window.name", "", "window.name"),
        v("pushed", "const parts = [];\nparts.push(req.body.path);", "parts.join('/')"),
        v("pushed by a loop", "const parts = [];\nreq.body.parts.forEach((p) => parts.push(p));", "parts[0]"),
        v("in a map", "const m = new Map();\nm.set('a', req.body.path);", "m.get('a')"),
        v("replace with", "const path = 'a'.replace('a', req.body.path);", "path"),
        v("stored text as code", "const path = eval(req.body.path);", "path"),
        v("comma", "const path = ('a', req.body.path);", "path"),
        v("plus is", "let path = 'a';\npath += req.body.path;", "path"),
        v("or is", "let path = '';\npath ||= req.body.path;", "path"),
        v("in a try", "let path;\ntry { path = 'a'; } finally { path = req.body.path; }", "path"),
        v("a callback fills it", "let path = 'a';\nawait new Promise((ok) => req.on('data', (d) => { path = d; ok(); }));", "path"),
        plus(v("capitals that change", "", "LAST_PATH"), "web/x.ts", "export let LAST_PATH = '';\nexport const t = (req) => { LAST_PATH = req.body.path; };\n"),
        sent("capitals in the file", "let LAST = '';\nexport const t = (req) => { LAST = req.body.path; };\nexport const s = () =>\n  inngest.send({ name: 'file/uploaded', data: { path: LAST } });\n", 4, "data: { path: LAST }", "app"),
        sent("a getter", "export class A {\n  get path() { return this.req.body.path; }\n  async s() {\n    await inngest.send({ name: 'file/uploaded', data: { path: this.path } });\n  }\n}\n", 4, "data: { path: this.path }", "app"),
        sent("default parameter", "export const s = (path = 'a') =>\n  inngest.send({ name: 'file/uploaded', data: { path } });\n", 2, "data: { path }", "app"),
        sent("spread quoted away", "export const s = (req) =>\n  inngest.send({ name: 'file/uploaded', data: { path: 'a', ...req.body } });\n", 2, "path: 'a'", "app"),
        sent("same key twice", "export const s = (req) =>\n  inngest.send({ name: 'file/uploaded', data: { path: 'a', path: req.body.path } });\n", 2, "path: 'a'", "app"),
        sent("payload quoted away", "export const s = (req) => {\n  const data = req.body;\n  return inngest.send({ name: 'file/uploaded', data });\n};\n", 3, "name: 'file/uploaded'", "app"),
        sent("object built before", "export const s = (req) => {\n  const data = { path: 'a' };\n  Object.assign(data, req.body);\n  return inngest.send({ name: 'file/uploaded', data });\n};\n", 4, "data });", "app"),
        sent("jsx prop", "export const S = ({ path }) => <a onClick={() =>\n  inngest.send({ name: 'file/uploaded', data: { path } })} />;\n", 2, "data: { path }", "app"),
    ]).await;
}

#[tokio::test]
async fn values_in_other_languages() {
    stay_open(vec![
        f("kwargs", "web/a.py", "def finish(**kw):\n    bus.publish('file/uploaded', path=kw['path'])\n", 2, "path=kw['path']"),
        f("walrus", "web/a.py", "def finish():\n    if (p := request.json['p']):\n        bus.publish('file/uploaded', path=p)\n", 3, "path=p"),
        f("percent", "web/a.py", "def finish():\n    p = 'x/%s' % request.json['p']\n    bus.publish('file/uploaded', path=p)\n", 3, "path=p"),
        f("format", "web/a.py", "def finish():\n    p = 'x/{}'.format(request.json['p'])\n    bus.publish('file/uploaded', path=p)\n", 3, "path=p"),
        f("with", "web/a.py", "def finish():\n    with request.files['p'] as p:\n        bus.publish('file/uploaded', path=p.name)\n", 3, "path=p.name"),
        f("star star", "web/a.py", "def finish():\n    bus.publish('file/uploaded', path='a', **request.json)\n", 2, "path='a'"),
        f("global", "web/a.py", "LAST = ''\ndef take():\n    global LAST\n    LAST = request.json['p']\ndef finish():\n    bus.publish('file/uploaded', path=LAST)\n", 6, "path=LAST"),
        f("setattr", "web/a.py", "def finish(id):\n    row = File.objects.get(pk=id)\n    setattr(row, 'path', request.json['p'])\n    bus.publish('file/uploaded', path=row.path)\n", 4, "path=row.path"),
        f("input()", "web/a.py", "def finish():\n    p = input()\n    bus.publish('file/uploaded', path=p)\n", 3, "path=p"),
        f("ruby at", "web/a.rb", "def take\n  @path = params[:path]\nend\ndef finish\n  Bus.publish('file/uploaded', path: @path)\nend\n", 5, "path: @path"),
        f("ruby params", "web/a.rb", "def finish\n  Bus.publish('file/uploaded', path: params[:path])\nend\n", 2, "path: params[:path]"),
        f("ruby no brackets", "web/a.rb", "def finish path\n  Bus.publish 'file/uploaded', path: path\nend\n", 2, "path: path"),
        f("ruby text", "web/a.rb", "def finish\n  Bus.publish('file/uploaded', path: \"#{params[:path]}\")\nend\n", 2, "path: \"#{params[:path]}\""),
        f("php get", "web/a.php", "<?php\nfunction finish() {\n  $this->bus->publish('file/uploaded', ['path' => $_GET['path']]);\n}\n", 3, "'path' => $_GET['path']"),
        f("php request", "web/a.php", "<?php\nfunction finish(Request $request) {\n  $this->bus->publish('file/uploaded', ['path' => $request->path]);\n}\n", 3, "'path' => $request->path"),
        f("php input", "web/a.php", "<?php\nfunction finish() {\n  $path = Input::get('path');\n  $this->bus->publish('file/uploaded', ['path' => $path]);\n}\n", 4, "'path' => $path"),
        f("php text", "web/a.php", "<?php\nfunction finish() {\n  $this->bus->publish('file/uploaded', ['path' => \"x/$_GET[path]\"]);\n}\n", 3, "'path' => \"x/$_GET[path]\""),
        f("java", "web/A.java", "class A {\n  void finish(HttpServletRequest request) {\n    String path = request.getParameter(\"path\");\n    bus.publish(\"file/uploaded\", path);\n  }\n}\n", 4, "bus.publish(\"file/uploaded\", path)"),
        f("java builder", "web/A.java", "class A {\n  void finish() {\n    var b = Payload.builder().path(input.getPath()).build();\n    bus.publish(\"file/uploaded\", b);\n  }\n}\n", 4, "bus.publish(\"file/uploaded\", b)"),
        f("go decode", "web/a.go", "func Finish(w http.ResponseWriter, r *http.Request) {\n  var body Body\n  json.NewDecoder(r.Body).Decode(&body)\n  bus.Publish(\"file/uploaded\", body.Path)\n}\n", 4, "bus.Publish(\"file/uploaded\", body.Path)"),
        f("go param", "web/a.go", "func Finish(c *gin.Context) {\n  bus.Publish(\"file/uploaded\", c.Param(\"path\"))\n}\n", 2, "bus.Publish(\"file/uploaded\", c.Param(\"path\"))"),
        f("go sprintf", "web/a.go", "func Finish(c *gin.Context) {\n  p := fmt.Sprintf(\"x/%s\", c.Param(\"path\"))\n  bus.Publish(\"file/uploaded\", p)\n}\n", 3, "bus.Publish(\"file/uploaded\", p)"),
        f("c# interpolated", "web/A.cs", "class A {\n  void Finish() {\n    bus.Publish(\"file/uploaded\", $\"x/{Request.Query[\"p\"]}\");\n  }\n}\n", 3, "bus.Publish(\"file/uploaded\""),
        f("kotlin text", "web/A.kt", "class A {\n  fun finish(call: Call) {\n    bus.publish(\"file/uploaded\", \"x/${call.parameters[\"p\"]}\")\n  }\n}\n", 3, "bus.publish(\"file/uploaded\""),
        f("rust format", "web/a.rs", "fn finish(req: Req) {\n    let p = format!(\"x/{}\", req.path);\n    bus.publish(\"file/uploaded\", p);\n}\n", 3, "bus.publish(\"file/uploaded\", p)"),
    ]).await;
}

#[tokio::test]
async fn checks_that_let_something_through() {
    let k = "check";
    let own = "export function assertOwnPath(path) {\n  if (!path.startsWith(ROOT)) throw new Error('no');\n}\n";
    let always = "export const isOwnPath = (path) => true;\n";
    let logs = "export function isOwnPath(path) {\n  console.log(path);\n  return true;\n}\n";
    let caught = "export function assertOwnPath(path) {\n  try {\n    if (!path.startsWith(ROOT)) throw new Error('no');\n  } catch (e) { log(e); }\n}\n";
    stay_open(vec![
        c("return in an if in it", k, "if (!isOwnPath(req.body.path)) { if (strict) return; }", 2, "if (!isOwnPath(req.body.path))"),
        c("return of a callback", k, "if (!isOwnPath(req.body.path)) { list.forEach(() => { return; }); }", 2, "if (!isOwnPath(req.body.path))"),
        plus(c("caught", k, "try { assertOwnPath(req.body.path); } catch {}", 2, "assertOwnPath(req.body.path)"), "src/p.ts", own),
        plus(c("caught by a promise", k, "await assertOwnPath(req.body.path).catch(() => {});", 2, "assertOwnPath(req.body.path)"), "src/p.ts", own),
        c("thrown and caught", k, "try {\nif (!isOwnPath(req.body.path)) throw new Error('no');\n} catch (e) { log(e); }", 3, "if (!isOwnPath(req.body.path))"),
        c("in a callback", k, "list.forEach(() => { if (!isOwnPath(req.body.path)) return; });", 2, "if (!isOwnPath(req.body.path))"),
        c("in a branch", k, "if (DEBUG) {\nif (!isOwnPath(req.body.path)) return;\n}", 3, "if (!isOwnPath(req.body.path))"),
        c("continue in a loop", k, "for (const x of list) {\nif (!isOwnPath(req.body.path)) continue;\n}", 3, "if (!isOwnPath(req.body.path))"),
        c("or log", k, "isOwnPath(req.body.path) || log('no');", 2, "isOwnPath(req.body.path)"),
        c("result changed", k, "let ok = isOwnPath(req.body.path);\nok = true;\nif (!ok) return;", 2, "let ok = isOwnPath(req.body.path)"),
        c("parse asked for the wrong thing", k, "const r = bodySchema.safeParse(req.body);\nif (r.success) log('ok');", 2, "bodySchema.safeParse(req.body)"),
        c("parse in a try", k, "try { bodySchema.parse(req.body); } catch (e) { log(e); }", 2, "bodySchema.parse(req.body)"),
        c("parse with a way out", k, "const b = bodySchema.parse(req.body) ;\nObject.assign(req.body, req.query);", 2, "bodySchema.parse(req.body)"),
        plus(c("always true", k, "if (!isOwnPath(req.body.path)) return;", 2, "if (!isOwnPath(req.body.path))"), "src/p.ts", always),
        plus(c("always true and logged", k, "if (!isOwnPath(req.body.path)) return;", 2, "if (!isOwnPath(req.body.path))"), "src/p.ts", logs),
        plus(c("the helper catches", k, "assertOwnPath(req.body.path);", 2, "assertOwnPath(req.body.path)"), "src/p.ts", caught),
        c("only for some", k, "if (req.body.kind === 'a' && !isOwnPath(req.body.path)) return;", 2, "if (req.body.kind === 'a' && !isOwnPath(req.body.path))"),
        c("equal to itself", k, "if (req.body.path !== req.body.path2) return;", 2, "if (req.body.path !== req.body.path2)"),
        c("equal to a parameter", k, "if (req.body.path !== id) return;", 2, "if (req.body.path !== id)"),
        c("starts with", k, "if (!req.body.path.startsWith(req.body.root)) return;", 2, "if (!req.body.path.startsWith(req.body.root))"),
        c("a list from the request", k, "const kinds = req.body.kinds;\nif (!kinds.includes(req.body.path)) return;", 3, "if (!kinds.includes(req.body.path))"),
        c("a list as a parameter", k, "if (!id.includes(req.body.path)) return;", 2, "if (!id.includes(req.body.path))"),
        c("is a text", k, "if (!isString(req.body.path)) return;", 2, "if (!isString(req.body.path))"),
        c("lodash", k, "if (!_.isString(req.body.path)) return;", 2, "if (!_.isString(req.body.path))"),
        c("not empty", k, "if (isEmpty(req.body.path)) return;", 2, "if (isEmpty(req.body.path))"),
        c("validator empty", k, "if (validator.isEmpty(req.body.path)) return;", 2, "if (validator.isEmpty(req.body.path))"),
        c("is not null", k, "if (req.body.path === null) return;", 2, "if (req.body.path === null)"),
        c("is not one bad", k, "if (req.body.path === 'secret') return;", 2, "if (req.body.path === 'secret')"),
        c("does not hold", k, "if (req.body.path.includes('..')) return;", 2, "if (req.body.path.includes('..'))"),
        c("any pattern", k, "if (!/.*/.test(req.body.path)) return;", 2, "if (!/.*/.test(req.body.path))"),
        c("known file", k, "if (!fs.existsSync(req.body.path)) return;", 2, "if (!fs.existsSync(req.body.path))"),
        c("exists in the store", k, "if (!(await db.files.find(req.body.path))) return;", 2, "if (!(await db.files.find(req.body.path)))"),
        c("a feature", k, "if (!isEnabled(req.body.path)) return;", 2, "if (!isEnabled(req.body.path))"),
        c("is loading", k, "if (!isReady(req.body.path)) return;", 2, "if (!isReady(req.body.path))"),
        c("signature of nothing", "signature", "if (!verifySignature(req.headers.sig)) return;", 2, "verifySignature(req.headers.sig)"),
        c("key from the request", "signature", "if (req.headers.key !== req.body.key) return;", 2, "if (req.headers.key !== req.body.key)"),
        c("key from the query", "signature", "if (req.headers.signature !== req.query.signature) return;", 2, "if (req.headers.signature !== req.query.signature)"),
        c("key is there", "signature", "if (!req.headers.signature) return;", 2, "if (!req.headers.signature)"),
        c("secret is there", "signature", "if (!process.env.HOOK_SECRET) return;", 2, "if (!process.env.HOOK_SECRET)"),
        c("signature only logged", "signature", "if (!verifySignature(req.headers.sig, req.rawBody)) log('no');", 2, "verifySignature(req.headers.sig, req.rawBody)"),
        c("signature in dev", "signature", "if (PROD && !verifySignature(req.headers.sig, req.rawBody)) return;", 2, "verifySignature(req.headers.sig, req.rawBody)"),
        c("signature caught", "signature", "try { stripe.webhooks.constructEvent(req.rawBody, req.headers.sig, KEY); } catch (e) { log(e); }", 2, "stripe.webhooks.constructEvent(req.rawBody"),
        c("api key public", "signature", "if (req.headers.apikey !== process.env.NEXT_PUBLIC_KEY) return;", 2, "if (req.headers.apikey !== process.env.NEXT_PUBLIC_KEY)"),
        c("signature of another", "signature", "if (!verifySignature(req.headers.sig, req.query.id)) return;", 2, "verifySignature(req.headers.sig, req.query.id)"),
    ]).await;
}

#[tokio::test]
async fn callers_senders_and_writers_in_other_words() {
    let helper = "export function removeFile(path) {\n  return fs.unlink(path);\n}\n";
    let good = "import { removeFile } from './paths';\nexport const drop = async (id) => removeFile((await db.files.find(id)).path);\n";
    let w = |what, path: &str, code: &str| {
        let files: Files<'_> = &[("src/paths.ts", helper), ("src/a.ts", good), (path, code)];
        let first = supplier(
            "1-shop/src/a.ts",
            2,
            "removeFile((await db.files.find(id)).path)",
            "app",
        );
        let by = json!([{ "kind": "function", "name": "removeFile" }]);
        let row = open_at(
            "src/paths.ts",
            2,
            "Whether the callers check the path is open.",
        );
        hidden(what, files, row, with(no_fault(&[first]), "reached_by", by))
    };
    let s = |what, path: &str, code: &str| {
        let files: Files<'_> = &[(JOB, JOB_CODE), (FINISH, SAFE_CODE), (path, code)];
        hidden(what, files, open_row(), no_fault(&[safe(ROOM_FINISH)]))
    };
    let t = |what, path: &str, code: &str| {
        let g = "export async function start(id: string) {\n  await db.from('orders').insert({ order_number: crypto.randomUUID() });\n}\n";
        let files: Files<'_> = &[(EMPTY, READS), ("src/start.ts", g), (path, code)];
        let first = supplier(
            "1-shop/src/start.ts",
            2,
            "order_number: crypto.randomUUID()",
            "app",
        );
        let by = json!([{ "kind": "table", "name": "orders" }]);
        hidden(
            what,
            files,
            stored_row(),
            with(no_fault(&[first]), "reached_by", by),
        )
    };
    stay_open(vec![
        w("call", "src/b.ts", "import { removeFile } from './paths';\nexport const b = (r) => removeFile.call(null, r.body.p);\n"),
        w("apply", "src/b.ts", "import { removeFile } from './paths';\nexport const b = (r) => Reflect.apply(removeFile, null, [r.body.p]);\n"),
        w("in brackets", "src/b.ts", "import * as p from './paths';\nexport const b = (r) => p['removeFile'](r.body.p);\n"),
        w("by a name", "src/b.ts", "import * as p from './paths';\nexport const b = (r) => p[r.body.kind](r.body.p);\n"),
        w("namespace", "src/b.ts", "import * as p from './paths';\nexport const b = (r) => p.removeFile(r.body.p);\n"),
        w("dynamic import", "src/b.ts", "export const b = async (r) => (await import('./paths')).removeFile(r.body.p);\n"),
        w("require", "src/b.js", "exports.b = (r) => require('./paths').removeFile(r.body.p);\n"),
        w("require renamed", "src/b.js", "const { removeFile: del } = require('./paths');\nexports.b = (r) => del(r.body.p);\n"),
        w("const alias", "src/b.ts", "import { removeFile } from './paths';\nconst del = removeFile;\nexport const b = (r) => del(r.body.p);\n"),
        w("partial", "src/b.ts", "import { removeFile } from './paths';\nexport const b = partial(removeFile);\n"),
        w("optional call", "src/b.ts", "import { removeFile } from './paths';\nexport const b = (r) => removeFile?.(r.body.p);\n"),
        w("vue", "src/b.vue", "<script setup>\nimport { removeFile } from './paths';\nconst b = (r) => removeFile(r.p);\n</script>\n<template><a @click=\"removeFile(route.query.p)\" /></template>\n"),
        w("svelte", "src/b.svelte", "<script>\nimport { removeFile } from './paths';\n</script>\n<button on:click={() => removeFile($page.url.hash)} />\n"),
        w("mjs", "src/b.mjs", "import { removeFile } from './paths';\nexport const b = (r) => removeFile(r.body.p);\n"),
        w("cts", "src/b.cts", "import { removeFile } from './paths';\nexport const b = (r) => removeFile(r.body.p);\n"),
        w("html", "src/b.html", "<script>removeFile(location.hash)</script>\n"),
        w("in a folder of tests by name", "src/testing/b.ts", "import { removeFile } from '../paths';\nexport const b = (r) => removeFile(r.body.p);\n"),
        s("mjs sender", "web/b.mjs", "export const b = (r) => inngest.send({ name: 'file/uploaded', data: r.body });\n"),
        s("vue sender", "web/b.vue", "<script setup>\nconst b = (r) => inngest.send({ name: 'file/uploaded', data: r });\n</script>\n"),
        s("concat", "web/b.ts", "export const b = (r) => inngest.send({ name: 'file/' + 'uploaded', data: r.body });\n"),
        s("enum", "web/b.ts", "import { Ev } from './ev';\nexport const b = (r) => inngest.send({ name: Ev.Up, data: r.body });\n"),
        s("wrapped", "web/b.ts", "export const emitAll = (list) => inngest.send(list);\n"),
        s("factory", "web/b.ts", "export const b = (r) => inngest.send(fileUploaded(r.body));\n"),
        s("client in a class", "web/b.ts", "export class B {\n  constructor(private bus: Inngest) {}\n  b(m) { return this.bus.send(m); }\n}\n"),
        s("step.sendEvent", "web/b.ts", "export const b = async ({ event, step }) => step.sendEvent('x', { name: event.data.next, data: event.data });\n"),
        s("double quotes", "web/b.ts", "export const b = (r) => inngest.send({ \"name\": \"file/uploaded\", \"data\": r.body });\n"),
        s("post to the event address", "web/b.ts", "export const b = (r) => fetch('https://inn.gs/e/key', { method: 'POST', body: JSON.stringify({ name: 'file/uploaded', data: r.body }) });\n"),
        t("trigger", "db/2.sql", "create function f() returns trigger as $$ begin new.order_number := new.note; return new; end $$;\ncreate trigger t before insert on orders for each row execute function f();\n"),
        t("copy", "db/2.sql", "copy orders from '/tmp/x.csv';\n"),
        t("merge", "db/2.sql", "merge into orders using t on true when matched then update set order_number = t.x;\n"),
        t("update from", "db/2.sql", "update only public.orders set order_number = 'x';\n"),
        t("nested prisma", "src/b.ts", "export const b = (r) => prisma.customer.update({ where: { id: 1 }, data: { orders: { create: { order_number: r.body.n } } } });\n"),
        t("raw unsafe", "src/b.ts", "export const b = (r) => prisma.$executeRawUnsafe(`UPDATE orders SET order_number = '${r.body.n}'`);\n"),
        t("eloquent", "src/b.php", "<?php\nfunction b(Request $r) { return Order::create($r->all()); }\n"),
        t("eloquent save", "src/b.php", "<?php\nfunction b(Request $r) { $o = Order::find(1); $o->order_number = $r->n; $o->save(); }\n"),
        t("django bulk", "src/b.py", "def b(r):\n    Order.objects.bulk_create([Order(order_number=r.data['n'])])\n"),
        t("django update", "src/b.py", "def b(r):\n    Order.objects.filter(id=1).update(order_number=r.data['n'])\n"),
        t("ecto", "src/b.ex", "def b(p), do: Repo.insert(%Order{order_number: p})\n"),
        t("jpa", "src/B.java", "class B {\n  void b(String n) {\n    Order o = new Order();\n    o.setOrderNumber(n);\n    orderRepository.save(o);\n  }\n}\n"),
        t("ef", "src/B.cs", "class B {\n  void b(string n) {\n    ctx.Orders.Add(new Order { OrderNumber = n });\n    ctx.SaveChanges();\n  }\n}\n"),
        t("gorm", "src/b.go", "func b(n string) {\n  db.Create(&Order{OrderNumber: n})\n}\n"),
        t("mongoose assign", "src/b.ts", "export const b = async (r) => {\n  const o = await OrderModel.findOne({});\n  o.order_number = r.body.n;\n  await o.save();\n};\n"),
        t("drizzle", "src/b.ts", "import { orders } from './schema';\nexport const b = (r) => db.insert(orders).values(r.body);\n"),
        t("kysely", "src/b.ts", "export const b = (r) => db.insertInto('orders').values(r.body).execute();\n"),
        t("knex", "src/b.ts", "export const b = (r) => knex('orders').insert(r.body);\n"),
        t("knex batch", "src/b.ts", "export const b = (r) => knex.batchInsert('orders', r.body);\n"),
        t("rest api of the db", "src/b.ts", "export const b = (r) => fetch(`${URL}/rest/v1/orders`, { method: 'POST', body: r.body });\n"),
        t("seed json", "db/seed.ts", "export const s = () => load('orders', data);\n"),
    ]).await;
}
