//! Values that only look like ones of the app: put in later, or handed through something.

use super::more::v;
use super::*;

#[tokio::test]
async fn values_that_only_look_like_ones_of_the_app() {
    let row = "const row = await db.files.find(id);\n";
    let r = |what, more: &str, value: &str| v(what, &format!("{row}{more}"), value);
    stay_open(vec![
        r(
            "json parse of the request",
            "const o = JSON.parse(req.body);",
            "o.path",
        ),
        r(
            "a stored template",
            "const path = row.tpl.replace('X', req.query.x);",
            "path",
        ),
        r("computed key", "", "row[req.query.key]"),
        r(
            "reduce",
            "const path = req.body.parts.reduce((a, b) => a + b, '');",
            "path",
        ),
        r(
            "find in the request by a row",
            "const f = req.body.files.find((x) => x.id === row.id);",
            "f.path",
        ),
        r(
            "map of a row list with the request",
            "const paths = [row].map((x) => req.body.path);",
            "paths[0]",
        ),
        r(
            "map callback block",
            "const paths = [row].map((x) => { return req.body.path; });",
            "paths[0]",
        ),
        r(
            "ternary in a name",
            "const path = row ? req.body.path : 'a';",
            "path",
        ),
        r("and", "const path = row && req.body.path;", "path"),
        r(
            "function in between",
            "const get = () => req.body.path;\nconst path = get();",
            "path",
        ),
        r("iife", "const path = (() => req.body.path)();", "path"),
        r(
            "await of a name",
            "const p = req.json();\nconst body = await p;",
            "body.path",
        ),
        r(
            "class instance",
            "const f = new File(req.body.path);",
            "f.path",
        ),
        r("symbol assign", "row['path'] = req.body.path;", "row.path"),
        r(
            "delete and set",
            "Object.defineProperty(row, 'path', { value: req.body.path });",
            "row.path",
        ),
        r(
            "destructured assign to a field",
            "({ path: row.path } = req.body);",
            "row.path",
        ),
        r(
            "array destructured assign",
            "[row.path] = req.body.paths;",
            "row.path",
        ),
        r(
            "a later block",
            "if (id) { row.path = req.headers.p; }",
            "row.path",
        ),
        r(
            "for each of the rows",
            "const rows = [row];\nrows.forEach((x) => { x.path = req.body.path; });",
            "rows[0].path",
        ),
        r(
            "query with sql from outside",
            "const [f] = await db.query(req.body.sql);",
            "f.path",
        ),
        r(
            "select of a text",
            "const { rows } = await db.query(`select '${req.body.path}' as path`);",
            "rows[0].path",
        ),
        r(
            "select with a parameter",
            "const { rows } = await db.query('select $1 as path', [req.body.path]);",
            "rows[0].path",
        ),
        r(
            "redis",
            "const path = await redis.get(req.body.key);",
            "path",
        ),
        r("headers list", "const [h] = req.rawHeaders;", "h"),
        r("ip", "", "req.ip"),
        r("socket", "", "socket.handshake.query.path"),
        r("ws message", "const m = JSON.parse(data);", "m.path"),
        r("next props", "const { path } = props;", "path"),
        r(
            "env default",
            "const path = process.env.P ?? req.body.path;",
            "path",
        ),
        r(
            "settings from the request",
            "const settings = req.body;",
            "settings.path",
        ),
        r("env from the request", "const env = req.body;", "env.path"),
        r("loud local", "const PATH = req.body.path;", "PATH"),
        r("loud field", "", "req.body.PATH"),
        r("loud root", "const { FILES } = req.body;", "FILES.path"),
        r("tagged", "const path = html`${req.body.path}`;", "path"),
        r("nested template", "", "`a/${`b/${req.body.path}`}`"),
        r("regex exec", "const m = /x(.*)/.exec(req.url);", "m[1]"),
        r("a split", "const [, path] = req.url.split('/');", "path"),
        r(
            "generator",
            "for await (const chunk of req) { row.path += chunk; }",
            "row.path",
        ),
        r(
            "not this row",
            "const other = await fetch('/x').then((x) => x.json());",
            "other.path",
        ),
        r(
            "exif",
            "const meta = await sharp(row.path).metadata();",
            "meta.path",
        ),
        r(
            "read file",
            "const path = await fs.readFile(row.path, 'utf8');",
            "path",
        ),
        r("prompt", "const path = prompt('p');", "path"),
        r("event detail", "", "e.detail.path"),
        r(
            "shorthand method",
            "const o = { path() { return req.body.path; } };",
            "o.path()",
        ),
        r(
            "getter field",
            "const o = { get path() { return req.body.path; } };",
            "o.path",
        ),
        r("optional chain", "", "req?.body?.path"),
        r("non null", "", "req.body!.path!"),
        r("cast", "", "(req as any).body.path"),
        r(
            "cast of a cast",
            "const b = req.body as unknown as Row;",
            "b.path",
        ),
        r(
            "satisfies",
            "const b = { path: req.body.path } satisfies Row;",
            "b.path",
        ),
    ])
    .await;
}
