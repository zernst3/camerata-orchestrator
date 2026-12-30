//! Where a value in a command or a statement comes from. A command whose every part is fixed loses
//! its row, so each way to write a fixed value stands here beside the one that only looks fixed.

use super::*;

fn kind(fit: Fit) -> &'static str {
    match fit {
        Fit::Correct(_) => "fixed",
        Fit::Unclear(_) => "open",
        Fit::Low(_) => "low",
        Fit::Fault => "fault",
    }
}

/// `source` makes a value and hands `X`, an expression of it, to a shell.
fn js(setup: &str, x: &str) -> (&'static str, String) {
    let source = format!("{setup}\nexec(`go ${{{x}}}`);");
    let line = source.lines().count();
    let fit = FileText::new("src/a.ts", &source).semgrep_row("exec-injection-js", line);
    (kind(fit), source)
}

fn py(setup: &str, x: &str) -> (&'static str, String) {
    let source = format!("{setup}\nos.system(\"go \" + {x})");
    let line = source.lines().count();
    let fit = FileText::new("app/a.py", &source).semgrep_row("subprocess-shell-true", line);
    (kind(fit), source)
}

fn all(of: fn(&str, &str) -> (&'static str, String), wanted: &str, values: &[(&str, &str)]) {
    let wrong: Vec<(&str, String)> = values
        .iter()
        .map(|(setup, x)| of(setup, x))
        .filter(|(is, _)| *is != wanted)
        .collect();
    assert!(wrong.is_empty(), "not {wanted}: {wrong:#?}");
}

#[test]
fn a_fixed_value_of_javascript_is_told_from_one_that_only_looks_fixed() {
    all(
        js,
        "fixed",
        &[
            ("", "a - b"),
            ("", "+a"),
            ("", "test ? 'x' : 2"),
            ("const C = { a: 'x', b: 'y' };", "C[k]"),
            ("const C = { a: 'x', b: 'y' };", "C.a"),
            ("const C = { a: 'x' } as const;", "C[k]"),
            ("const C = ['x', 'y'] as const;", "C[k]"),
            ("const C = { 'a': 'x', /* one */ b: 'y' };", "C[k]"),
            ("const C = ['x'];\nC.push('y');", "C.join(' ')"),
            ("const C = ['x'];\nC.map((a, i) => a + i);", "C.join(' ')"),
            ("const C = ['x'];\nconst n = C.length;", "C.join(' ')"),
            ("const L = [];\nL.push(a);", "L.length"),
            ("const L = [];", "L.push(a)"),
            ("", "Array.from(xs, () => 'x').join(' ')"),
            ("", "xs.map(() => 'x').filter(Boolean).join(' ')"),
            ("let a;\na = 'x';", "a"),
            ("const { a } = { a: 'x' };", "a"),
            ("const { b: a } = { b: 'x' };", "a"),
            ("const O = { a: 'x' };\ndelete other.a;", "O.a"),
        ],
    );
    all(
        js,
        "open",
        &[
            ("", "a + b"),
            ("", "test ? 'x' : b"),
            ("", "test ? b : 'x'"),
            // An entry, a key or the holder is not fixed.
            ("const C = { a: 'x', b: y };", "C[k]"),
            ("const C = { [y]: 'x' };", "Object.keys(C)"),
            ("const C = { a: 'x', ...more };", "C[k]"),
            ("const C = { a: 'x', b() {} };", "C[k]"),
            ("const C = f({ a: 'x' });", "C[k]"),
            ("const C = other as { a: string };", "C[k]"),
            ("const C = 'xy';\nlet D = C;", "D[k]"),
            ("", "C[k]"),
            ("", "f({ a: 'x' })[k]"),
            // The list is changed on the way.
            ("const C = ['x'];\nC.push(y);", "C.join(' ')"),
            ("const C = ['x'];\nC.splice(0, 1, y);", "C.join(' ')"),
            ("const C = ['x'];\nC[0] = y;", "C.join(' ')"),
            ("const C = { a: 'x' };\nC.b = y;", "C[k]"),
            ("const C = { a: 'x' };\nfill(C);", "C[k]"),
            ("const C = { a: 'x' };\nObject.assign(C, y);", "C[k]"),
            (
                "const C = ['x'];\nC.forEach((a, i, all) => { all[i] = y; });",
                "C.join(' ')",
            ),
            (
                "const C = { a: { b: 'x' } };\nconst D = C.a;\nD.b = y;",
                "C.a",
            ),
            ("const C = { a: 'x' };\nconst D = C;\nD.a = y;", "C.a"),
            ("const C = { a: 'x' };\nconst D = C || {};\nD.a = y;", "C.a"),
            // A length and a number that the file did not make.
            ("", "L.length"),
            ("const L = f();", "L.length"),
            ("const L = f();", "L.push(a)"),
            ("", "a.b.push(c)"),
            ("function Number(a) { return a; }", "Number(b)"),
            ("function String(a) { return a; }", "String('x')"),
            ("", "String(b)"),
            ("", "[b].join(' ')"),
            ("", "['x'].join(b)"),
            ("", "from(xs, () => 'x').join(' ')"),
            ("", "Array.from(xs, (a) => a).join(' ')"),
            ("", "Array.from(xs, 'x').join(' ')"),
            ("", "xs.filter(Boolean).join(' ')"),
            // The second parameter can be the key of an object.
            ("", "xs.map((a, i) => i).join(' ')"),
            // More than one value, or a name that is given out of sight.
            ("let a = 'x';\na = y;", "a"),
            ("let a = 'x';\nfor (a of ys) {}", "a"),
            ("for (const a of ys) {}", "a"),
            ("const { a } = y;", "a"),
            ("const { b: a } = y;", "a"),
            ("function f({ a }) {}\nconst b = 1;", "a"),
            ("let a = 'x';\n({ a } = y);", "a"),
            ("let a = 'x';\n({ b: a } = y);", "a"),
            // The name of a model is Python's, and a part of a list with an open entry is open.
            ("", "User.__tablename__"),
            ("const C = { a: 'x', b: y };", "C.a"),
            ("const C = { a: 'x' };\nuse(C.b = y);", "C[k]"),
            ("const C = { a: 'x' };\nC.a.b = y;", "C[k]"),
            ("const C = ['x'];\nuse((C));", "C.join(' ')"),
            ("const a = 'x';\nwith (y) {}", "a"),
        ],
    );
}

#[test]
fn a_fixed_value_of_python_is_told_from_one_that_only_looks_fixed() {
    all(
        py,
        "fixed",
        &[
            ("v = \"-v \" * n", "v"),
            ("v = n * \"-v \"", "v"),
            ("", "\" \".join([\"-v\"] * n)"),
            ("", "\" \".join(n * [\"-v\"])"),
            ("", "(\"x\" if test else \"y\")"),
            ("", "(\"x\" or \"y\")"),
            ("C = {\"a\": \"x\"}", "C[k]"),
            ("C = (\"x\", \"y\")", "C[k]"),
            ("C = {\"a\": \"x\"}", "\" \".join(C)"),
            ("", "\" \".join(\"x\" for a in xs)"),
            ("", "str(1)"),
            ("", "str(len(xs))"),
            ("C = \"x\"\ncopy = C", "C"),
            ("C = \"x\"\nmy_globals()", "C"),
            ("C = \"x\"\na.setattr(b)", "C"),
            ("C = \"x\"\nf(C=y)", "C"),
            ("C = \"x\"\nD.C = y", "C"),
            ("C = \"x\"\nC: str", "C"),
            ("C = [\"x\"]\nC.insert(0, \"y\")", "\" \".join(C)"),
            ("C = [\"x\"]\nprint(C)", "\" \".join(C)"),
        ],
    );
    all(
        py,
        "open",
        &[
            ("v = a * n", "v"),
            ("", "[a] * n"),
            ("", "(\"x\" if test else b)"),
            ("", "(b if test else \"y\")"),
            ("", "(\"x\" or b)"),
            ("", "\" \".join(b for a in xs)"),
            ("", "b.join([\"x\"])"),
            ("", "\" \".join(b)"),
            ("", "str(b)"),
            ("def str(a):\n    return a", "str(1)"),
            ("def int(a):\n    return a", "int(b)"),
            ("C = \"xy\"", "C[b].d"),
            ("C = {b: \"x\"}", "\" \".join(C)"),
            ("C = {\"a\": \"x\"}\nC[b] = \"y\"", "\" \".join(C)"),
            ("v = b * 2", "v"),
            ("v = 2 * b", "v"),
            ("v = b - 2", "v"),
            ("v = 2 - b", "v"),
            ("C = {\"a\": \"x\"}\nC.update(b)", "C[k]"),
            ("C = {\"a\": \"x\"}\nfill(C)", "C[k]"),
            ("C = [\"x\"]\nC.insert(0, b)", "\" \".join(C)"),
            ("C = [\"x\"]\nC += b", "\" \".join(C)"),
            // The name is set under another way of writing it.
            ("C = \"x\"\nglobals()[\"C\"] = y", "C"),
            ("C = \"x\"\nsetattr(me, \"C\", y)", "C"),
            ("C = \"x\"\nme.__dict__[\"C\"] = y", "C"),
            ("C = \"x\"\nfor C in ys:\n    pass", "C"),
            ("C = \"x\"\nwith f() as C:\n    pass", "C"),
            ("C = \"x\"\nfrom y import C", "C"),
            ("C = \"x\"\n(C := y)", "C"),
        ],
    );
}

fn sql(path: &str, source: &str) -> &'static str {
    let line = 1 + source.lines().position(|l| l.contains("SELECT")).unwrap();
    kind(FileText::new(path, source).sql_row(line))
}

/// At the top level the statement is open when the origin of its value is, and stays a fault
/// when every part is fixed: what is put into it later is not followed.
#[test]
fn every_value_of_a_statement_is_read() {
    let py = |setup: &str, call: &str| {
        let head = "from psycopg2 import sql\n";
        sql("app/a.py", &format!("{head}{setup}\ncur.execute({call})"))
    };
    let mut wrong = Vec::new();
    for (wanted, setup, call) in [
        ("fault", "", "\"SELECT a FROM t LIMIT %d\" % n"),
        ("fault", "", "\"SELECT a FROM t LIMIT %(n)05d\" % n"),
        ("fault", "", "\"SELECT a FROM t WHERE b LIKE 'x%%' LIMIT %d\" % n"),
        ("fault", "", "f\"SELECT a FROM t LIMIT {n:,d}\""),
        ("fault", "", "f\"SELECT a FROM t LIMIT {n:05d}\""),
        ("open", "", "\"SELECT a FROM t WHERE b = '%s'\" % n"),
        ("open", "", "\"SELECT a FROM t WHERE b LIKE 'x%%' AND c = '%s'\" % n"),
        ("open", "", "\"SELECT a FROM t WHERE b = '%s'\" % (1, n)"),
        ("open", "", "f\"SELECT a FROM t LIMIT {n:x}\""),
        ("open", "", "\"SELECT a FROM t WHERE b = '{}'\".format(n)"),
        ("fault", "", "\"SELECT a FROM t WHERE b = '{}'\".format(1)"),
        // Psycopg's composer quotes a name and binds a value; its own texts have to be fixed.
        ("fault", "", "sql.SQL(\"SELECT {} FROM t\").format(sql.Identifier(n))"),
        ("fault", "", "sql.SQL(\"SELECT {} FROM t\").format(sql.SQL(\", \").join(map(sql.Identifier, n)))"),
        ("fault", "", "sql.SQL(\"SELECT {} FROM t\").format(sql.SQL(\", \").join([sql.Identifier(a) for a in n]))"),
        ("open", "", "sql.SQL(\"SELECT {} FROM t\").format(n)"),
        ("open", "", "sql.SQL(\"SELECT {} FROM t\").format(sql.SQL(n))"),
        ("open", "", "sql.SQL(\"SELECT {} FROM t\").format(sql.SQL(\", \").join(map(f, n)))"),
        ("open", "", "sql.SQL(\"SELECT {} FROM t\").format(sql.SQL(\", \").join(n))"),
        ("open", "", "sql.SQL(\"SELECT {} FROM t\").format(sql.SQL(n).join([]))"),
        ("open", "c = f(n)", "sql.SQL(\"SELECT {} FROM t\").format(c)"),
        ("open", "from psycopg2.extensions import AsIs", "sql.SQL(\"SELECT {} FROM t\").format(sql.Identifier(n))"),
    ] {
        let is = py(setup, call);
        if is != wanted {
            wrong.push(format!("{is}, not {wanted}: {setup}\n{call}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    let ts = |value: &str| {
        let call = format!("db.query(`SELECT a FROM t WHERE b IN (${{{value}}})`);");
        sql("src/a.ts", &call)
    };
    for (wanted, value) in [
        ("fault", "xs.map((_, i) => `$${i + 1}`).join(',')"),
        ("fault", "xs.map((_, i) => i).join(',')"),
        ("open", "xs.map((_, i) => `$${i + n}`).join(',')"),
        ("open", "xs.map((_, i) => f(i)).join(',')"),
        ("open", "xs.map((x, i) => `${x}${i}`).join(',')"),
        ("open", "xs.map((x) => x).join(',')"),
    ] {
        assert_eq!(ts(value), wanted, "{value}");
    }
    // A sentence with one word of SQL in it is no statement.
    let line = "log(`select ${n} of them`); // SELECT";
    assert_eq!(sql("src/a.ts", line), "fault");
    let two = "log(`pick ${n} from the set`); db.query('SELECT a FROM t'); ";
    assert_eq!(sql("src/a.ts", two), "fixed");
}

/// A value from a request that was compared with a list first: a reader sees whether the list is
/// a fixed one. Every other comparison leaves the fault.
#[test]
fn only_a_check_against_an_own_list_that_stops_opens_the_question() {
    let ts = |before: &str| {
        let source = format!(
            "const COLS = ['a', 'b'];\nconst SET = new Set(['a']);\nfunction f(req) {{\n  const by = \
             req.query.by;\n  {before} db.query(`SELECT a FROM t ORDER BY ${{by}}`);\n}}"
        );
        sql("src/a.ts", &source)
    };
    for open in [
        "if (!COLS.includes(by)) throw new Error();",
        "if (!SET.has(by)) return;",
        "if (!by || !COLS.includes(by)) { log(by); return; }",
        "if (!['a', 'b'].includes(by)) return;",
        "if (COLS.includes(by))",
        "if (by && COLS.includes(by))",
    ] {
        assert_eq!(ts(open), "open", "{open}");
    }
    for fault in [
        "",
        "if (COLS.includes(by)) return;",
        "if (!COLS.includes(by))",
        "if (-COLS.includes(by)) return;",
        "if (!COLS.includes(by)) log(by);",
        "if (!COLS.includes(other)) return;",
        "if (!COLS.concat(by)) return;",
        "if (!req.query.cols.includes(by)) return;",
        "if (!new Set(req.query.cols).has(by)) return;",
        "if (!new Map(COLS).has(by)) return;",
        "if (by || COLS.includes(by))",
        "if (!by && !COLS.includes(by)) return;",
        "if (!COLS.includes(by)) return; by = req.query.other;",
        "if (a) { if (!COLS.includes(by)) return; }",
        "const g = () => { if (!COLS.includes(by)) return; };",
    ] {
        assert_eq!(ts(fault), "fault", "{fault}");
    }
    let py = |check: &str| {
        let source = format!(
            "COLS = (\"a\", \"b\")\ndef f(request):\n    by = request.GET[\"by\"]\n    {check}\n    \
             cur.execute(f\"SELECT a FROM t ORDER BY {{by}}\")"
        );
        sql("app/a.py", &source)
    };
    assert_eq!(py("if by not in COLS:\n        raise Http404"), "open");
    for fault in [
        "if by in COLS:\n        raise Http404",
        "if by != COLS:\n        raise Http404",
        "if other not in COLS:\n        raise Http404",
        "if by not in request.GET:\n        raise Http404",
        "if by not in COLS:\n        by.strip()",
    ] {
        assert_eq!(py(fault), "fault", "{fault}");
    }
}

/// A tag that binds its values opens the question; one that joins them, or raw text in it, does
/// not.
#[test]
fn a_template_tag_is_judged_by_what_it_does_with_its_values() {
    let of = |setup: &str, statement: &str| {
        let source = format!("{setup}\nexport async function f(req) {{\n  return {statement};\n}}");
        sql("src/a.ts", &source)
    };
    let kysely = "import { sql } from 'kysely';";
    let raw = "import { sql } from 'kysely';\nconst part = (a) => sql.raw(a);";
    let mut wrong = Vec::new();
    for (wanted, setup, statement) in [
        ("open", kysely, "sql`SELECT a FROM t WHERE b = ${req.query.b}`"),
        ("open", kysely, "sql<Row>`SELECT a FROM t WHERE b = ${req.query.b}`"),
        ("open", "const { sql } = require('kysely');", "sql`SELECT a FROM t WHERE b = ${req.query.b}`"),
        ("open", "import { sql as q } from 'kysely';", "q`SELECT a FROM t WHERE b = ${req.query.b}`"),
        ("open", "", "tag`SELECT a FROM t WHERE b = ${req.query.b}`"),
        ("open", "", "db.sql`SELECT a FROM t WHERE b = ${req.query.b}`"),
        ("open", "const q = make(db);", "q`SELECT a FROM t WHERE b = ${req.query.b}`"),
        ("open", "function q(s, ...v) { return { text: s.join('?'), values: v }; }", "q`SELECT a FROM t WHERE b = ${req.query.b}`"),
        // With raw text somewhere in the file, only what can be no raw text is bound.
        ("open", raw, "sql`SELECT a FROM t WHERE b = ${req.query.b}`"),
        ("open", raw, "sql`SELECT a FROM t WHERE b = ${await req.json()}`"),
        ("open", raw, "sql`SELECT a FROM t WHERE b = ${String(req.query.b)}`"),
        ("open", raw, "sql`SELECT a FROM t WHERE b = ${new Date(req.query.b)}`"),
        ("open", raw, "sql`SELECT a FROM t WHERE b = ${url.searchParams.get('b')}`"),
        ("open", raw, "sql`SELECT a FROM t WHERE b = ${req.query.b ?? 'x'}`"),
        ("open", raw, "sql`SELECT a FROM t WHERE b = ${on ? req.query.b : req.body.b}`"),
        ("open", raw, "sql`SELECT a FROM t WHERE b = ${`%${req.query.b}%`}`"),
        ("fault", raw, "sql`SELECT a FROM t WHERE b = ${part(req.query.b)}`"),
        ("fault", raw, "sql`SELECT a FROM t WHERE b = ${req.query.b ?? part(b)}`"),
        ("fault", raw, "sql`SELECT a FROM t WHERE b = ${part(b) ?? req.query.b}`"),
        ("fault", raw, "sql`SELECT a FROM t WHERE b = ${on ? req.query.b : part(b)}`"),
        ("fault", raw, "sql`SELECT a FROM t WHERE b = ${on ? part(b) : req.query.b}`"),
        ("fault", raw, "sql`SELECT a FROM t WHERE b = ${new Part(req.query.b)}`"),
        ("fault", raw, "sql`SELECT a FROM t WHERE b = ${req.order}`"),
        ("fault", raw, "sql`SELECT a FROM t WHERE b = ${other.query.b}`"),
        ("fault", raw, "sql`SELECT a FROM t WHERE b = ${req.query(part).b}`"),
        ("fault", raw, "sql`SELECT a FROM t WHERE b = ${sql`x = ${part(b)}`}`"),
        ("fault", "import { sql } from 'kysely';\nfunction String(a) { return sql.raw(a); }", "sql`SELECT a FROM t WHERE b = ${String(req.query.b)}`"),
        ("fault", "import { sql } from 'kysely';\nfunction Date(a) { return sql.raw(a); }", "sql`SELECT a FROM t WHERE b = ${new Date(req.query.b)}`"),
        // Raw text at the place itself, under any of its names.
        ("fault", kysely, "sql`SELECT a FROM t ORDER BY ${sql.raw(req.query.b)}`"),
        ("fault", kysely, "sql`SELECT a FROM t ORDER BY ${sql.lit(req.query.b)}`"),
        ("fault", kysely, "sql`SELECT a FROM t ORDER BY ${unsafeText(req.query.b)}`"),
        ("open", kysely, "sql`SELECT a FROM t WHERE b = ${raw_text_of(b)}`"),
        // The finished text is worked on.
        ("fault", kysely, "sql`SELECT a FROM t WHERE b = ?`.sql.replace('?', req.query.b) + `SELECT a FROM t WHERE b = ${req.query.b}`"),
        // Tags that join.
        ("fault", "", "String.raw`SELECT a FROM t WHERE b = ${req.query.b}`"),
        ("fault", "", "sql.raw`SELECT a FROM t WHERE b = ${req.query.b}`"),
        ("fault", "import { raw as sql } from 'kysely';", "sql`SELECT a FROM t WHERE b = ${req.query.b}`"),
        ("fault", "function q(s, ...v) { return s.join(v); }", "q`SELECT a FROM t WHERE b = ${req.query.b}`"),
        ("fault", "const q = (s, ...v) => String.raw(s, ...v);", "q`SELECT a FROM t WHERE b = ${req.query.b}`"),
        ("fault", "", "tag`SELECT a FROM t WHERE b = '${req.query.b}'`"),
        ("fault", "import { sql as q } from 'kysely';", "sql`SELECT a FROM t WHERE b = '${req.query.b}'`"),
        ("fault", "import { sql } from './own';", "sql`SELECT a FROM t WHERE b = '${req.query.b}'`"),
        ("open", kysely, "sql`SELECT a FROM t WHERE b = '${req.query.b}'`"),
    ] {
        let is = of(setup, statement);
        if is != wanted {
            wrong.push(format!("{is}, not {wanted}: {setup}\n{statement}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
