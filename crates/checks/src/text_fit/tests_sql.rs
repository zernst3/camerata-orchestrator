use super::*;

/// The fit of a SQL row on the first line that holds a verb of SQL and a joined value.
fn sql(path: &str, source: &str) -> Fit {
    let line = source
        .lines()
        .position(|l| {
            ["SELECT", "INSERT", "UPDATE", "DELETE"]
                .iter()
                .any(|v| l.contains(v))
        })
        .expect("a statement")
        + 1;
    FileText::new(path, source).sql_row(line)
}

fn ts(source: &str) -> Fit {
    sql("src/db.ts", source)
}

fn py(source: &str) -> Fit {
    sql("app/db.py", source)
}

fn is_unclear(fit: Fit) -> bool {
    matches!(fit, Fit::Unclear(_))
}

#[test]
fn typescript_statements_the_text_calls_correct_make_no_row() {
    for correct in [
        "import { sql } from 'kysely';\nconst r = await sql`SELECT * FROM t WHERE id = ${req.params.id}`;",
        "await prisma.$queryRaw`SELECT * FROM t WHERE id = ${req.params.id}`;",
        "const q = Prisma.sql`SELECT * FROM t WHERE id = ${req.params.id}`;",
        "import { sql } from 'kysely';\nconst r = sql<User>`SELECT * FROM t WHERE id = ${Number(id)}`;",
        "db.query(`SELECT * FROM t WHERE id IN (${ids.map(() => '?').join(',')})`, ids);",
        "db.query(`SELECT * FROM t WHERE id IN (${ids.map((_, i) => `$${i + 1}`).join(', ')})`, ids);",
        "const p = Array(n).fill('?').join(',');\ndb.query(`SELECT * FROM t WHERE id IN (${p})`, ids);",
        "const TABLE = 'users';\ndb.query(`SELECT * FROM ${TABLE} WHERE id = $1`, [id]);",
        "db.query(`SELECT * FROM t LIMIT ${Number(req.query.limit)}`);",
        "db.query('SELECT * FROM t WHERE a = $1 ' + (asc ? 'ASC' : 'DESC'), [a]);",
        "const COLS = { name: 'name', age: 'age' } as const;\ndb.query(`SELECT * FROM t ORDER BY ${COLS[req.query.sort]}`);",
        "const parts = [];\nconst params = [];\nif (a) { params.push(a); parts.push(`a = $${params.length}`); }\ndb.query(`SELECT * FROM t WHERE ${parts.join(' AND ')}`, params);",
        "db.query(\"INSERT INTO t (data) VALUES ('{}')\");",
    ] {
        assert!(matches!(ts(correct), Fit::Correct(_)), "{correct}");
    }
}

#[test]
fn python_statements_the_text_calls_correct_make_no_row() {
    for correct in [
        "marks = \", \".join([\"%s\"] * len(ids))\ncur.execute(f\"SELECT * FROM t WHERE id IN ({marks})\", ids)",
        "cur.execute(\"SELECT * FROM t WHERE id IN ({})\".format(\",\".join(\"?\" for _ in ids)), ids)",
        "cur.execute(f\"SELECT * FROM {User._meta.db_table} WHERE id = %s\", [i])",
        "cur.execute(f\"SELECT * FROM t LIMIT {int(request.GET['n'])}\")",
        "cur.execute(\"SELECT * FROM t LIMIT %d\" % n)",
        "cur.execute(f\"SELECT * FROM t LIMIT {n:d}\")",
        "TABLE = \"users\"\ncur.execute(f\"SELECT * FROM {TABLE} WHERE id = %s\", [i])",
        "for table in (\"a\", \"b\"):\n    cur.execute(f\"DELETE FROM {table}\")",
        "from psycopg2 import sql\ncur.execute(sql.SQL(\"SELECT * FROM {}\").format(sql.Identifier(name)))",
        "where = []\nif a:\n    where.append(\"a = %s\")\ncur.execute(\"SELECT * FROM t WHERE \" + \" AND \".join(where), args)",
        "cur.execute(\"INSERT INTO t (data) VALUES ('{}')\")",
        "ORDER = {\"name\": \"name\", \"age\": \"age\"}\ncur.execute(f\"SELECT * FROM t ORDER BY {ORDER[request.GET['by']]}\")",
    ] {
        assert!(matches!(py(correct), Fit::Correct(_)), "{correct}");
    }
}

#[test]
fn a_value_from_a_request_is_a_fault() {
    for fault in [
        "app.get('/x', (req, res) => { db.query(`SELECT * FROM t WHERE id = ${req.params.id}`); });",
        "app.get('/x', (req, res) => { const id = req.query.id; db.query('SELECT * FROM t WHERE id = ' + id); });",
    ] {
        assert_eq!(ts(fault), Fit::Fault, "{fault}");
    }
    for fault in [
        "def v(request):\n    cur.execute(f\"SELECT * FROM t WHERE id = {request.GET['id']}\")",
        "@app.get(\"/x\")\ndef v(name: str):\n    cur.execute(\"SELECT * FROM t WHERE n = '%s'\" % name)",
        "cur.execute(\"SELECT * FROM t WHERE n = '{}'\".format(sys.argv[1]))",
    ] {
        assert_eq!(py(fault), Fit::Fault, "{fault}");
    }
}

#[test]
fn a_value_of_unknown_origin_goes_to_a_reader() {
    assert!(is_unclear(ts(
        "function f(name) { return db.query(`SELECT * FROM t WHERE n = '${name}'`); }"
    )));
    assert!(is_unclear(ts(
        "const r = await q`SELECT * FROM t WHERE id = ${id}`;"
    )));
    assert!(is_unclear(py(
        "def f(cur, name):\n    cur.execute(f\"SELECT * FROM t WHERE n = '{name}'\")"
    )));
    // A binding tag, but the value could be raw text made elsewhere.
    assert!(is_unclear(ts(
        "import { sql } from 'kysely';\nconst r = await sql`SELECT * FROM t WHERE id = ${id}`;"
    )));
    // Compared with a list first: the list may be a fixed one.
    assert!(is_unclear(py("def f(request):\n    by = request.GET['by']\n    if by not in COLUMNS:\n        raise Http404\n    cur.execute(f\"SELECT * FROM t ORDER BY {by}\")")));
    assert_eq!(py("def f(request):\n    by = request.GET['by']\n    cur.execute(f\"SELECT * FROM t ORDER BY {by}\")"), Fit::Fault);
}

/// Each looks like one of the correct cases and is not: none may lose its row.
#[test]
fn a_joined_value_dressed_as_a_safe_one_keeps_its_row() {
    for hostile in [
        // A tag of the file's own, and one that does nothing.
        "function sql(s, ...v) { return s.join(v) }\nsql`SELECT * FROM t WHERE id = ${id}`;",
        "db.query(String.raw`SELECT * FROM t WHERE id = ${id}`);",
        // Raw text inside a binding tag.
        "sql`SELECT * FROM t ORDER BY ${sql.raw(order)}`;",
        "db.execute(sql.raw(`SELECT * FROM t WHERE id = ${id}`));",
        "prisma.$queryRawUnsafe(`SELECT * FROM t WHERE id = ${id}`);",
        // The list holds the values, not placeholders.
        "db.query(`SELECT * FROM t WHERE id IN (${ids.map((id) => id).join(',')})`);",
        "db.query(`SELECT * FROM t WHERE id IN (${ids.map((id) => `'${id}'`).join(',')})`);",
        "db.query(`SELECT * FROM t WHERE id IN (${ids.join(',')})`);",
        // A constant that is assigned again, or shares its name with a parameter.
        "let t = 'a';\nt = other;\ndb.query(`SELECT * FROM ${t}`);",
        "const t = 'a';\nfunction f(t) { db.query(`SELECT * FROM ${t}`); }",
        // A cast is no check at run time.
        "db.query(`SELECT * FROM t LIMIT ${n as number}`);",
        // A fixed list with a way around it, and one that is written to.
        "const COLS = { a: 'a' };\ndb.query(`SELECT * FROM t ORDER BY ${COLS[k] || k}`);",
        "const COLS = { a: 'a' };\nCOLS[k] = v;\ndb.query(`SELECT * FROM t ORDER BY ${COLS[k]}`);",
        // A length that a request body can choose.
        "db.query(`SELECT * FROM t LIMIT ${body.length}`);",
        "function Number(x) { return x }\ndb.query(`SELECT * FROM t LIMIT ${Number(n)}`);",
        "const parts = [];\nparts.push(`a = '${a}'`);\ndb.query(`SELECT * FROM t WHERE ${parts.join(' AND ')}`);",
    ] {
        assert!(!matches!(ts(hostile), Fit::Correct(_)), "{hostile}");
    }
    for hostile in [
        "cur.execute(f\"SELECT * FROM t WHERE id IN ({','.join(ids)})\")",
        "cur.execute(f\"SELECT * FROM t WHERE id IN ({','.join(str(i) for i in ids)})\")",
        "cur.execute(sql.SQL(f\"SELECT * FROM {name}\"))",
        "cur.execute(sql.SQL(\"SELECT * FROM \" + name))",
        "cur.execute(\"SELECT * FROM t WHERE n = '%s' LIMIT %d\" % (name, n))",
        "def f(n):\n    cur.execute(f\"SELECT * FROM t LIMIT {n!r}\")",
        "from settings import TABLE\ncur.execute(f\"SELECT * FROM {TABLE}\")",
        "TABLE = \"a\"\nTABLE = os.environ[\"T\"]\ncur.execute(f\"SELECT * FROM {TABLE}\")",
        "for table in tables:\n    cur.execute(f\"DELETE FROM {table}\")",
        "where = []\nwhere.append(f\"a = '{a}'\")\ncur.execute(\"SELECT * FROM t WHERE \" + \" AND \".join(where))",
        "def int(x):\n    return x\ncur.execute(f\"SELECT * FROM t LIMIT {int(n)}\")",
        "q = \"SELECT * FROM t WHERE n = '{}'\"\ncur.execute(q.format(name))",
        // The keys come from the request, the values are fixed.
        "fields = {}\nfor k in request.json:\n    fields[k] = 1\ncur.execute(\"UPDATE t SET \" + \", \".join(fields))",
        "fields = {request.json['k']: 1}\ncur.execute(\"UPDATE t SET \" + \", \".join(fields.keys()))",
        "with open(p) as TABLE:\n    cur.execute(f\"SELECT * FROM {TABLE}\")",
        "ok, TABLE = load()\ncur.execute(f\"SELECT * FROM {TABLE}\")",
    ] {
        assert!(!matches!(py(hostile), Fit::Correct(_)), "{hostile}");
    }
}

#[test]
fn a_file_without_a_reader_keeps_the_row() {
    assert_eq!(
        sql("q.rb", "\"SELECT * FROM t WHERE id = #{id}\""),
        Fit::Fault
    );
    assert_eq!(sql("q.rs", "format!(\"SELECT * FROM {t}\")"), Fit::Fault);
}

#[test]
fn a_name_that_only_holds_a_number_is_correct_wherever_it_is_handed_to() {
    for source in [
        "n = int(n)\ncur.execute(f\"SELECT * FROM t LIMIT {n}\")",
        "n = int(raw)\nremember(n)\ncur.execute(f\"SELECT * FROM t LIMIT {n}\")",
    ] {
        assert!(matches!(py(source), Fit::Correct(_)), "{source}");
    }
    for hostile in [
        "def int(x):\n    return x\nn = int(n)\ncur.execute(f\"SELECT * FROM t LIMIT {n}\")",
        "from tools import int\nn = int(n)\ncur.execute(f\"SELECT * FROM t LIMIT {n}\")",
        "int = str\nn = int(n)\ncur.execute(f\"SELECT * FROM t LIMIT {n}\")",
        "n = int(n)\nn = name\ncur.execute(f\"SELECT * FROM t LIMIT {n}\")",
    ] {
        assert!(!matches!(py(hostile), Fit::Correct(_)), "{hostile}");
    }
}
