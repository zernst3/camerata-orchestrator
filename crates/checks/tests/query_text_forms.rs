//! Every way to put a value into the text of a query, in Python, Ruby and Java (#1741).

use camerata_checks::arch_checker::{ArchChecker, RepoView};
use camerata_checks::query_grammar_injection_checker::QueryGrammarInjectionChecker;

/// The lines that are reported in a file of this name.
fn reported(path: &str, content: &str) -> Vec<usize> {
    let files = vec![(path.to_string(), content.to_string())];
    let view = RepoView {
        spec: "acme/app",
        files: &files,
    };
    let found = QueryGrammarInjectionChecker.check(&view);
    found.into_iter().map(|v| v.line).collect()
}

/// Each code is a file of its own. Returns the ones that don't give `count` findings.
fn wrong<'a>(path: &str, codes: &[&'a str], count: usize) -> Vec<&'a str> {
    let differs = |code: &&&str| reported(path, code).len() != count;
    codes.iter().filter(differs).copied().collect()
}

#[test]
fn a_value_in_the_text_of_a_python_query_is_reported() {
    let codes = [
        // f-string
        r#"supabase.table("orders").select("*").or_(f"user_id.eq.{user_id},status.eq.open")"#,
        r#"supabase.table("orders").select("*").or_(f'user_id.eq.{user_id}')"#,
        r#"supabase.table("orders").select("*").or_(F"name.ilike.*{term!s}*")"#,
        r#"supabase.table("orders").select("*").or_(rf"name.ilike.*{term}*")"#,
        r#"supabase.table("orders").select("*").or_(f"""user_id.eq.{user_id}""")"#,
        r#"supabase.table("orders").select("*").or_("a.eq.1," f"b.eq.{b}")"#,
        r#"supabase.table("orders").select("*").or_(filters=f"user_id.eq.{user_id}")"#,
        r#"supabase.table("orders").select("*").or_(f"a.eq.{a}" if a else "a.is.null")"#,
        r##"supabase.table("orders").select("*").or_(f"tag.eq.#{tag}")"##,
        r#"table.filter(f"name.ilike.*{request.args['q']}*")"#,
        r#"cursor.execute(f"SELECT * FROM users WHERE email = '{email}'")"#,
        r#"db.execute(f"delete from notes where id = {note_id}")"#,
        r#"db.notes.find({"$where": f"this.owner == '{owner}'"})"#,
        // format
        r#"query.or_("user_id.eq.{}".format(user_id))"#,
        r#"query.or_("user_id.eq.{id},n.eq.{n:d}".format(id=user_id, n=n))"#,
        r#"cursor.execute("SELECT * FROM users WHERE email = '{0}'".format(email))"#,
        r#"cursor.execute("SELECT * FROM users WHERE email = '{e}'".format(**form))"#,
        // percent
        r#"query.or_("user_id.eq.%s" % user_id)"#,
        r#"query.or_("user_id.eq.%s,n.eq.%d" % (user_id, n))"#,
        r#"cursor.execute("SELECT * FROM users WHERE email = '%s'" % email)"#,
        r#"cursor.execute("SELECT * FROM users WHERE email = '%(e)s'" % {"e": email})"#,
        // sum
        r#"query.or_("user_id.eq." + user_id)"#,
        r#"query.or_("user_id.eq." + str(user_id) + ",a.eq.1")"#,
        r#"cursor.execute("SELECT * FROM users WHERE email = '" + email + "'")"#,
        r#"cursor.execute("SELECT * FROM users " + f"WHERE email = '{email}'")"#,
        // a value that only looks safe
        r#"query.or_(f"n.gt.{int(a) or b}")"#,
        r#"query.or_(f"n.gt.{request.GET}")"#,
        r#"cursor.execute(f"SELECT * FROM t ORDER BY {SORTS.get(sort, sort)}")"#,
    ];
    assert_eq!(wrong("app/orders.py", &codes, 1), Vec::<&str>::new());
}

#[test]
fn a_python_query_without_a_foreign_value_is_silent() {
    let codes = [
        // fixed
        r#"query.or_("user_id.eq.1,status.eq.open")"#,
        r#"query.or_(f"status.eq.open")"#,
        r#"query.or_("a.eq.1," "b.eq.2")"#,
        r#"query.or_("status.eq.{{open}}".format())"#,
        // a number that the code made
        r#"query.or_(f"amount.gt.{int(amount)}")"#,
        r#"query.or_(f"amount.gt.{amount:.2f}")"#,
        r#"query.or_(f"count.gt.{len(items)}")"#,
        r#"query.or_("amount.gt.{}".format(int(amount)))"#,
        r#"query.or_("amount.gt.%d" % amount)"#,
        r#"query.or_("amount.gt.%s" % float(amount))"#,
        r#"query.or_("amount.gt." + str(int(amount)))"#,
        r#"cursor.execute(f"SELECT * FROM t LIMIT {int(limit)} OFFSET {int(page) * 20}")"#,
        r#"query.or_(f"until.is.null,until.gt.{datetime.now(timezone.utc).isoformat()}")"#,
        // a constant, and a choice from a constant list
        r#"cursor.execute(f"SELECT * FROM {TABLE} WHERE id = ?", (id,))"#,
        r#"cursor.execute(f"SELECT * FROM t ORDER BY {SORTS[sort]}")"#,
        r#"cursor.execute(f"SELECT * FROM t ORDER BY {SORTS.get(sort, 'id')}")"#,
        // the safe methods of the clients
        r#"supabase.table("orders").select("*").eq("user_id", user_id)"#,
        r#"supabase.table("orders").select("*").eq("key", f"user-{user_id}")"#,
        r#"supabase.table("orders").select("*").filter("name", "ilike", f"%{term}%")"#,
        r#"cursor.execute("SELECT * FROM users WHERE email = %s", (email,))"#,
        r#"cursor.execute("SELECT * FROM users WHERE name LIKE %s", (f"%{term}%",))"#,
        r#"cursor.execute(sql.SQL("SELECT * FROM {}").format(sql.Identifier(name)))"#,
        r#"User.objects.filter(name=f"Dr. {name}")"#,
        r#"session.query(User).filter(User.name.like(f"%{term}%"))"#,
        r#"rows = list(filter(lambda r: r.name == f"Dr. {name}", rows))"#,
        r#"df.filter(f"price > {low}")"#,
        // no query at all
        r#"logger.info(f"select from the list for user_id.eq.{user_id}")"#,
        r#"return f"<p>Filter: user_id.eq.{user_id}</p>""#,
        r#"task.execute(f"update {name}")"#,
        r#"# query.or_(f"user_id.eq.{user_id}")"#,
    ];
    assert_eq!(wrong("app/orders.py", &codes, 0), Vec::<&str>::new());
}

#[test]
fn a_name_in_python_is_followed_to_the_fixed_text_it_holds() {
    let silent = [
        // the marks for a list
        "def f(ids):\n    marks = \",\".join(\"?\" * len(ids))\n    cur.execute(f\"SELECT * FROM t WHERE id IN ({marks})\", ids)\n",
        "def f(ids):\n    marks = \", \".join([\"%s\"] * len(ids))\n    cur.execute(\"SELECT * FROM t WHERE id IN (%s)\" % marks, ids)\n",
        "def f(ids):\n    marks = \",\".join(\"?\" for _ in ids)\n    cur.execute(\"SELECT * FROM t WHERE id IN ({})\".format(marks), ids)\n",
        "def f(ids):\n    marks = \",\".join(f\"${i}\" for i in range(1, len(ids) + 1))\n    db.execute(f\"SELECT * FROM t WHERE id IN ({marks})\", *ids)\n",
        // conditions that are collected
        "def f(a):\n    where = [\"1 = 1\"]\n    if a:\n        where.append(\"a = ?\")\n    cur.execute(f\"SELECT * FROM t WHERE {' AND '.join(where)}\", args)\n",
        // now
        "def f():\n    now = datetime.now(timezone.utc).isoformat()\n    q.or_(f\"until.is.null,until.gt.{now}\")\n",
        // checked against a list
        "def f(sort):\n    if sort not in SORTS:\n        raise ValueError(sort)\n    cur.execute(f\"SELECT * FROM t ORDER BY {sort}\")\n",
        // an example in a description
        "def f():\n    \"\"\"Don't write this:\n\n    q.or_(f\"user_id.eq.{user_id}\")\n    \"\"\"\n    return 1\n",
        "def f():\n    \"\"\"Not q.or_(f\"user_id.eq.{user_id}\").\"\"\"\n    return 1\n",
    ];
    assert_eq!(wrong("app/orders.py", &silent, 0), Vec::<&str>::new());
    let unsafe_ones = [
        // a parameter with a default that the code made
        "def f(now=None):\n    if now is None:\n        now = datetime.now().isoformat()\n    q.or_(f\"until.gt.{now}\")\n",
        "def f(\n    now: str | None = None,\n) -> None:\n    if now is None:\n        now = datetime.now().isoformat()\n    q.or_(f\"until.gt.{now}\")\n",
        // one of two values comes from outside
        "def f(a):\n    where = \"1 = 1\"\n    if a:\n        where += \" AND a = '\" + a + \"'\"\n    cur.execute(f\"SELECT * FROM t WHERE {where}\")\n",
        "def f(a):\n    where = [\"1 = 1\"]\n    where.append(f\"a = '{a}'\")\n    cur.execute(f\"SELECT * FROM t WHERE {' AND '.join(where)}\")\n",
        "def f(xs):\n    x = \"a\"\n    for x in xs:\n        q.or_(f\"a.eq.{x}\")\n",
        "def f(row):\n    x = \"a\"\n    x, y = row\n    q.or_(f\"a.eq.{x}\")\n",
        // another function has a name of the same kind
        "def g():\n    x = \"a\"\n    return x\n\ndef f(x):\n    q.or_(f\"a.eq.{x}\")\n",
        // looked at, but not refused
        "def f(sort):\n    if sort not in SORTS:\n        log(sort)\n    cur.execute(f\"SELECT * FROM t ORDER BY {sort}\")\n",
        // the marks are fixed, the values are not
        // letters of more than one byte
        "def f(é, x):\n    größe, ü = é[\"ß\"], \"→\"\n    x = größe\n    q.or_(f\"ä.eq.{x}→\")\n",
        "def f(ids):\n    marks = \",\".join(ids)\n    cur.execute(f\"SELECT * FROM t WHERE id IN ({marks})\")\n",
        "def f(ids):\n    marks = \",\".join(f\"'{i}'\" for i in ids)\n    cur.execute(f\"SELECT * FROM t WHERE id IN ({marks})\")\n",
    ];
    assert_eq!(wrong("app/orders.py", &unsafe_ones, 1), Vec::<&str>::new());
}

#[test]
fn a_value_in_the_text_of_a_ruby_query_is_reported() {
    let codes = [
        r##"client.query("SELECT * FROM users WHERE email = '#{email}'")"##,
        r##"db.execute("DELETE FROM notes WHERE id = #{params[:id]}")"##,
        r#"db.execute("DELETE FROM notes WHERE id = %s" % id)"#,
        r#"db.execute("DELETE FROM notes WHERE id = %s AND a = %s" % [id, a])"#,
        r#"db.execute(format("DELETE FROM notes WHERE id = %s", id))"#,
        r#"db.execute(sprintf("DELETE FROM notes WHERE id = %s", id))"#,
        r##"ldap.search(base: base, filter: "(uid=#{uid})")"##,
    ];
    assert_eq!(wrong("app/orders.rb", &codes, 1), Vec::<&str>::new());
    let silent = [
        r##"db.execute("DELETE FROM notes WHERE id = #{id.to_i}")"##,
        r##"db.execute("DELETE FROM notes WHERE id = #{Integer(id)}")"##,
        r##"db.execute("SELECT * FROM #{TABLE} WHERE id = ?", [id])"##,
        r##"db.execute('SELECT * FROM notes WHERE tag = "#{tag}"')"##,
        r#"db.execute("SELECT * FROM notes WHERE id = ?", [id])"#,
        r##"logger.info("select from the list #{name}")"##,
        r##"# db.execute("DELETE FROM notes WHERE id = #{id}")"##,
    ];
    assert_eq!(wrong("app/orders.rb", &silent, 0), Vec::<&str>::new());
}

#[test]
fn a_value_in_the_text_of_a_java_query_is_reported() {
    let codes = [
        r#"jdbc.query(String.format("SELECT * FROM users WHERE email = '%s'", email), mapper);"#,
        r#"jdbc.query("SELECT * FROM users WHERE email = '%s'".formatted(email), mapper);"#,
        r#"jdbc.query("SELECT * FROM users WHERE email = '" + email + "'", mapper);"#,
    ];
    assert_eq!(wrong("src/Orders.java", &codes, 1), Vec::<&str>::new());
    let silent = [
        r#"jdbc.query(String.format("SELECT * FROM users LIMIT %d", limit), mapper);"#,
        r#"jdbc.query("SELECT * FROM " + TABLE + " WHERE id = ?", mapper, id);"#,
        r#"jdbc.query("SELECT * FROM users WHERE id = ?", mapper, id);"#,
        r#"log.info(String.format("select from the list %s", name));"#,
        r#"rows.stream().filter(r -> r.name.equals(String.format("Dr. %s", name)));"#,
    ];
    assert_eq!(wrong("src/Orders.java", &silent, 0), Vec::<&str>::new());
}

/// The forms that the check does not read. When one of them is read, it moves to a list above.
#[test]
fn the_forms_that_are_not_read() {
    let python = [
        "query.or_(\"\".join([\"user_id.eq.\", user_id]))",
        "query.or_(Template(\"user_id.eq.$id\").substitute(id=user_id))",
        "conn.execute(text(f\"SELECT * FROM users WHERE email = '{email}'\"))",
        "sql = f\"SELECT * FROM users WHERE email = '{email}'\"\ncursor.execute(sql)",
        "query.or_(\n    f\"user_id.eq.{user_id}\"\n)",
        "conn.search(base, f\"(uid={uid})\")",
    ];
    assert_eq!(wrong("app/orders.py", &python, 0), Vec::<&str>::new());
    let javascript = [
        "supabase.from('a').or('user_id.eq.'.concat(userId))",
        "supabase.from('a').or(['user_id.eq.', userId].join(''))",
    ];
    assert_eq!(wrong("a.ts", &javascript, 0), Vec::<&str>::new());
    assert!(reported("a.rb", "db.execute(\"DELETE FROM a WHERE id = \" << id)").is_empty());
    let go = "db.Query(fmt.Sprintf(\"SELECT * FROM users WHERE email = '%s'\", email))";
    assert!(reported("a.go", go).is_empty());
    let csharp = "db.Query($\"SELECT * FROM users WHERE email = '{email}'\")";
    assert!(reported("a.cs", csharp).is_empty());
}

/// `docs/QUERY_INJECTION_CHECK.md` says what the check reads. Every row is run here, so the page
/// can't promise more than the check does, and a form that is read one day has to move up.
#[test]
fn every_row_of_the_page_is_true() {
    let page = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/QUERY_INJECTION_CHECK.md"
    );
    let text = std::fs::read_to_string(page).expect("the page");
    let mut count = 0;
    let mut rows = [0; 3];
    let mut false_rows = Vec::new();
    for line in text.lines() {
        match line {
            "## Reported" => count = 1,
            "## Silent, because it is right" => count = 2,
            "## Not read" => count = 3,
            _ => {}
        }
        let is_row = line.starts_with("| ") && line.ends_with("` |");
        if count == 0 || !is_row {
            continue;
        }
        let cells: Vec<&str> = line.trim_matches('|').split(" | ").map(str::trim).collect();
        let file = match cells[1] {
            "JavaScript" => "a.ts",
            "Python" => "a.py",
            "Ruby" => "a.rb",
            "Java" => "A.java",
            "Go" => "a.go",
            "C#" => "A.cs",
            other => panic!("unknown language {other}: {line}"),
        };
        let last = cells[cells.len() - 1];
        let code = last
            .strip_prefix("``")
            .and_then(|code| code.strip_suffix("``"))
            .unwrap_or_else(|| last.trim_matches('`'));
        rows[count - 1] += 1;
        if reported(file, code).len() != usize::from(count == 1) {
            false_rows.push(line);
        }
    }
    assert_eq!(false_rows, Vec::<&str>::new());
    assert_eq!(rows, [33, 9, 15], "a row that is not read by this test");
}
