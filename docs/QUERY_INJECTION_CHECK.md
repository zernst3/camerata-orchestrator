# What the query injection check reads

The check in code for SEC-NO-QUERY-GRAMMAR-INJECTION-1 looks for a value that is put into the text
of a query. `crates/checks/tests/query_text_forms.rs` runs every row below. `\n` in an example is
the end of a line.

| Answer | When |
|---|---|
| reported | The value visibly comes from outside: a request, the command line, the keyboard or a parameter of a handler, and it goes straight into the query. A high finding. In JavaScript every value in a query text is reported, as before. |
| held | Nothing in the code shows where the value comes from, or the code does something with it on the way, for example checks it one line above. A person looks at it. Never high, and the check doesn't say that it is a fault. |
| silent | The value is fixed: a literal, a number, or a name that this file gives one literal and never changes. In Python also a list of nothing but `%s` or `?`. |
| not read | The check doesn't know this form. Silence says nothing here. |

The check follows no value through the code. A check against a list, a constant of another file or
a list that is filled step by step is held, because telling the right ones from the wrong ones is a
question for a person. The check decides for each call, never for a file.

## The forms, with a value from outside

| What | Language | Answer | Example |
|---|---|---|---|
| PostgREST, template | JavaScript | reported | ``supabase.from('orders').or(`user_id.eq.${id}`)`` |
| PostgREST, sum | JavaScript | reported | `supabase.from('orders').or('user_id.eq.' + id)` |
| PostgREST, template in `filter` | JavaScript | reported | ``rows.filter(`name.ilike.*${term}*`)`` |
| PostgREST, f-string | Python | reported | `supabase.table("orders").or_(f"user_id.eq.{request.args['id']},status.eq.open")` |
| PostgREST, f-string with a conversion | Python | reported | `query.or_(F"name.ilike.*{request.args['q']!s}*")` |
| PostgREST, raw f-string | Python | reported | `query.or_(rf"name.ilike.*{request.args['q']}*")` |
| PostgREST, long f-string | Python | reported | `query.or_(f"""name.ilike.*{request.args['q']}*""")` |
| PostgREST, two texts side by side | Python | reported | `query.or_("a.eq.1," f"b.eq.{request.args['q']}")` |
| PostgREST, named argument | Python | reported | `query.or_(filters=f"b.eq.{request.args['q']}")` |
| PostgREST, one of two texts | Python | reported | `query.or_(f"a.eq.{request.args['q']}" if a else "a.is.null")` |
| PostgREST, `.format` | Python | reported | `query.or_("user_id.eq.{}".format(request.args["q"]))` |
| PostgREST, `.format` with names | Python | reported | `query.or_("user_id.eq.{id},n.eq.{n:d}".format(id=request.args["q"], n=n))` |
| PostgREST, `%` | Python | reported | `query.or_("user_id.eq.%s" % request.args["q"])` |
| PostgREST, `%` with two values | Python | reported | `query.or_("user_id.eq.%s,n.eq.%d" % (request.args["q"], n))` |
| PostgREST, sum | Python | reported | `query.or_("user_id.eq." + request.args["q"])` |
| Microsoft Graph (OData), sum | JavaScript | reported | `graph.api('/users').filter("mail eq '" + mail + "'")` |
| Microsoft Graph (OData), template | JavaScript | reported | ``graph.api('/users').filter(`startswith(displayName,'${q}')`)`` |
| Microsoft Graph (OData), f-string | Python | reported | `graph.users.filter(f"mail eq '{request.args['mail']}'")` |
| Microsoft Graph (OData), sum | Java | reported | `graph.users().buildRequest().filter("startswith(displayName,'" + request.getParameter("q") + "')")` |
| Microsoft Graph (OData), `String.format` | Java | reported | `graph.users().buildRequest().filter(String.format("mail eq '%s'", request.getParameter("q")))` |
| A condition in SQL, f-string | Python | reported | `session.query(User).filter(f"name = '{request.form['name']}'")` |
| A condition in SQL, sum | Python | reported | `session.query(User).filter("name = '" + request.form["name"] + "'")` |
| A condition in SQL, sum | JavaScript | reported | `rows.filter('id in(' + ids + ')')` |
| SQL, template | JavaScript | reported | ``db.query(`SELECT id FROM orders WHERE id = ${id}`)`` |
| SQL, sum | JavaScript | reported | `knex.raw('update orders set state = ' + state)` |
| SQL, f-string | Python | reported | `cursor.execute(f"SELECT * FROM users WHERE email = '{request.form['email']}'")` |
| SQL, `.format` | Python | reported | `cursor.execute("SELECT * FROM users WHERE email = '{0}'".format(request.form["email"]))` |
| SQL, `%` | Python | reported | `cursor.execute("SELECT * FROM users WHERE email = '%s'" % request.form["email"])` |
| SQL, `%` with names | Python | reported | `cursor.execute("SELECT * FROM users WHERE email = '%(e)s'" % {"e": request.form["email"]})` |
| SQL, sum | Python | reported | `cursor.execute("SELECT * FROM users WHERE email = '" + request.form["email"] + "'")` |
| SQL, sum of a text and an f-string | Python | reported | `cursor.execute("SELECT * FROM users " + f"WHERE email = '{request.form['email']}'")` |
| SQL, `#{..}` | Ruby | reported | `db.execute("DELETE FROM notes WHERE id = #{params[:id]}")` |
| SQL, `%` | Ruby | reported | `db.execute("DELETE FROM notes WHERE id = %s" % params[:id])` |
| SQL, `%` with two values | Ruby | reported | `db.execute("DELETE FROM notes WHERE id = %s AND a = %s" % [params[:id], a])` |
| SQL, `format` | Ruby | reported | `db.execute(format("DELETE FROM notes WHERE id = %s", params[:id]))` |
| SQL, `sprintf` | Ruby | reported | `db.execute(sprintf("DELETE FROM notes WHERE id = %s", params[:id]))` |
| SQL, sum | Ruby | reported | `db.execute("DELETE FROM notes WHERE id = " + params[:id])` |
| SQL, sum | Java | reported | `jdbc.query("SELECT * FROM users WHERE email = '" + request.getParameter("email") + "'", mapper)` |
| SQL, `String.format` | Java | reported | `jdbc.query(String.format("SELECT * FROM users WHERE email = '%s'", request.getParameter("email")), mapper)` |
| SQL, `.formatted` | Java | reported | `jdbc.query("SELECT * FROM users WHERE email = '%s'".formatted(request.getParameter("email")), mapper)` |
| MongoDB `$where`, template | JavaScript | reported | ``users.find({ $where: `this.name == '${name}'` })`` |
| MongoDB `$where`, sum | JavaScript | reported | `users.find({ $where: 'this.name == ' + name })` |
| MongoDB `$where`, f-string | Python | reported | `users.find({"$where": f"this.name == '{request.args['name']}'"})` |
| LDAP `filter:`, sum | JavaScript | reported | `client.search(base, { filter: '(uid=' + uid + ')' })` |
| LDAP `filter:`, `#{..}` | Ruby | reported | `ldap.search(base: base, filter: "(uid=#{params[:uid]})")` |

## Where the value comes from

| What | Language | Answer | Example |
|---|---|---|---|
| A part of the request | Python | reported | `q.or_(f"a.eq.{request.args.get('q', '').strip()}")` |
| The whole part of the request | Python | reported | `q.or_(f"a.eq.{request.GET}")` |
| The body of the request | Python | reported | `q.or_(f"a.eq.{request.get_json()['q']}")` |
| The command line | Python | reported | `q.or_(f"a.eq.{sys.argv[1]}")` |
| The keyboard | Python | reported | `q.or_(f"a.eq.{input('name')}")` |
| The command line | Ruby | reported | `db.execute("DELETE FROM notes WHERE id = #{ARGV[0]}")` |
| A name that was given it | Python | reported | `def f():\n    email = request.args["email"]\n    q.or_(f"a.eq.{email}")` |
| A name in capital letters that was given it | Python | reported | `EMAIL = sys.argv[1]\ncur.execute("SELECT * FROM t WHERE a = '" + EMAIL + "'")` |
| A name that was given it | Ruby | reported | `def show\n  id = params[:id]\n  db.execute("DELETE FROM notes WHERE id = #{id}")\nend` |
| A name in capital letters that was given it | Ruby | reported | `ID = ARGV[0]\ndb.execute("DELETE FROM notes WHERE id = #{ID}")` |
| A name that was given it | Java | reported | `public void show(HttpServletRequest request) {\n    String id = request.getParameter("id");\n    jdbc.query("SELECT * FROM t WHERE id = " + id, mapper);\n}` |
| A parameter of a handler, FastAPI | Python | reported | `@app.get("/notes")\ndef notes(sort: str = "id"):\n    db.execute(f"SELECT * FROM notes ORDER BY {sort}")` |
| A parameter of a handler, Flask | Python | reported | `@app.route("/notes/<name>")\ndef notes(name):\n    db.execute(f"SELECT * FROM notes WHERE name = '{name}'")` |
| A parameter of a handler, Spring | Java | reported | `@GetMapping("/notes")\npublic List<Note> notes(@RequestParam String sort) {\n    return jdbc.query("SELECT * FROM notes ORDER BY " + sort, mapper);\n}` |
| Another part of the request is checked above | Python | reported | `def f():\n    if request.args["page"] not in PAGES:\n        abort(400)\n    q.or_(f"a.eq.{request.args['q']}")` |
| The same part twice in the text | Python | reported | `q.or_(f"a.eq.{request.args['q']},b.eq.{request.args['q']}")` |
| One of two values | Python | reported | `q.or_(f"a.eq.{a},b.eq.{request.args['b']}")` |
| A held call and a reported one in one line | Python | reported | `q.or_(f"a.eq.{a}"); q.or_(f"b.eq.{request.args['b']}")` |

## Nothing shows where the value comes from

| What | Language | Answer | Example |
|---|---|---|---|
| A name | Python | held | `supabase.table("orders").or_(f"user_id.eq.{user_id}")` |
| A name, sum | Python | held | `cursor.execute("SELECT * FROM users WHERE email = '" + email + "'")` |
| A name | Ruby | held | `client.query("SELECT * FROM users WHERE email = '#{email}'")` |
| A name | Java | held | `jdbc.query("SELECT * FROM users WHERE email = '" + email + "'", mapper)` |
| A parameter of any function | Python | held | `def f(x):\n    q.or_(f"a.eq.{x}")` |
| A parameter of a handler that is a number | Python | held | `@app.get("/notes/{id}")\ndef note(id: int):\n    db.execute(f"SELECT * FROM notes WHERE id = {id}")` |
| A parameter of a handler that is a number in the address | Python | held | `@app.route("/notes/<int:id>")\ndef note(id):\n    db.execute(f"SELECT * FROM notes WHERE id = {id}")` |
| A parameter of a handler with a pattern | Python | held | `@app.get("/notes")\ndef notes(sort: str = Query("id", pattern="^[a-z]+$")):\n    db.execute(f"SELECT * FROM notes ORDER BY {sort}")` |
| A list that gets a value | Python | held | `def f(a):\n    where = ["1 = 1"]\n    if a: where.append("a = '" + a + "'")\n    cur.execute("SELECT * FROM t WHERE " + " AND ".join(where))` |
| A list that gets a value in a loop | Python | held | `def f(xs):\n    where = ["1 = 1"]\n    [where.append(x) for x in xs]\n    cur.execute("SELECT * FROM t WHERE " + " AND ".join(where))` |
| A list that a helper fills | Python | held | `def f():\n    where = ["1 = 1"]\n    add_filters(where, request.args)\n    cur.execute("SELECT * FROM t WHERE " + " AND ".join(where))` |
| A set that gets a value | Python | held | `def f():\n    cols = {"id"}\n    cols.add(request.args["col"])\n    cur.execute("SELECT * FROM t ORDER BY " + ", ".join(cols))` |
| A list of fixed conditions | Python | held | `def f(a):\n    where = ["1 = 1"]\n    if a:\n        where.append("a = ?")\n    cur.execute(f"SELECT * FROM t WHERE {' AND '.join(where)}", args)` |
| A check that guards another branch | Python | held | `def f(a):\n    sort = request.args["sort"]\n    if a:\n        if sort not in SORTS:\n            raise ValueError(sort)\n    else:\n        cur.execute("SELECT * FROM t ORDER BY " + sort)` |
| A check in a `try` | Python | held | `def f():\n    sort = request.args["sort"]\n    try:\n        if sort not in SORTS:\n            raise ValueError(sort)\n    except ValueError:\n        cur.execute("SELECT * FROM t ORDER BY " + sort)` |
| A check that stops the function | Python | held | `def f(sort):\n    if sort not in SORTS:\n        raise ValueError(sort)\n    cur.execute(f"SELECT * FROM t ORDER BY {sort}")` |
| A check around the query | Python | held | `def f():\n    sort = request.args["sort"]\n    if sort in SORTS:\n        cur.execute(f"SELECT * FROM t ORDER BY {sort}")` |
| A check in the assignment | Python | held | `def f():\n    sort = request.args["sort"]\n    sort = sort if sort in SORTS else "id"\n    cur.execute(f"SELECT * FROM t ORDER BY {sort}")` |
| A check in a function | Python | held | `def f():\n    sort = request.args["sort"]\n    check_sort(sort)\n    cur.execute(f"SELECT * FROM t ORDER BY {sort}")` |
| A constant of another file | Python | held | `cursor.execute(f"SELECT * FROM {TABLE} WHERE id = ?", (id,))` |
| A choice from a list | Python | held | `cursor.execute(f"SELECT * FROM users ORDER BY {SORTS[sort]}")` |
| A choice with an open default | Python | held | `cursor.execute(f"SELECT * FROM t ORDER BY {SORTS.get(sort, sort)}")` |
| A number or another value | Python | held | `query.or_(f"n.gt.{int(a) or b}")` |
| The time now | Python | held | `query.or_(f"until.is.null,until.gt.{datetime.now(timezone.utc).isoformat()}")` |
| A name with two values | Python | held | `def f(a):\n    where = "1 = 1"\n    if a:\n        where += " AND a = '" + a + "'"\n    cur.execute(f"SELECT * FROM t WHERE {where}")` |
| A name that a loop sets again | Python | held | `def f(xs):\n    x = "a"\n    for x in xs:\n        q.or_(f"a.eq.{x}")` |
| A name that a pair sets again | Python | held | `def f(row):\n    x = "a"\n    x, y = row\n    q.or_(f"a.eq.{x}")` |
| A name that another function takes | Python | held | `def g():\n    x = "a"\n    return x\n\ndef f(x):\n    q.or_(f"a.eq.{x}")` |
| A table name that is set again elsewhere | Python | held | `class Orders:\n    table = "orders"\n    def get(self, id):\n        self.db.execute(f"SELECT * FROM {self.table} WHERE id = ?", (id,))\n\ndef use(o, name):\n    o.table = name` |
| A table name that is the default of a parameter | Python | held | `@dataclass\nclass Orders:\n    table: str = "orders"\n    def get(self, id):\n        self.db.execute(f"SELECT * FROM {self.table} WHERE id = ?", (id,))` |
| A list of values | Python | held | `def f(ids):\n    marks = ",".join(ids)\n    cur.execute(f"SELECT * FROM t WHERE id IN ({marks})")` |
| A list of values in quotes | Python | held | `def f(ids):\n    marks = ",".join(f"'{i}'" for i in ids)\n    cur.execute(f"SELECT * FROM t WHERE id IN ({marks})")` |
| A list of marks, or something else | Python | held | `def f(ids):\n    marks = ",".join("?" * len(ids)) or ids\n    cur.execute(f"SELECT * FROM t WHERE id IN ({marks})")` |
| A list of marks with a value behind it | Python | held | `def f(ids, x):\n    marks = ",".join(["?"] * len(ids) + [x])\n    cur.execute(f"SELECT * FROM t WHERE id IN ({marks})")` |
| Letters of more than one byte | Python | held | `def f(é, x):\n    größe, ü = é["ß"], "→"\n    x = größe\n    q.or_(f"ä.eq.{x}→")` |
| A constant of another file | Ruby | held | `db.execute("SELECT * FROM #{Note::TABLE} WHERE id = ?", [id])` |
| A name that is no constant | Java | held | `String table = "orders";\njdbc.query("SELECT * FROM " + table + " WHERE id = ?", mapper, id);` |
| A quoted value | Ruby | held | `db.execute("SELECT * FROM notes WHERE name = #{db.quote(name)}")` |
| A check of the request one line above | Python | held | `def f():\n    if request.args['sort'] not in SORTS:\n        abort(400)\n    cur.execute(f"SELECT * FROM t ORDER BY {request.args['sort']}")` |
| The same check with another reading | Python | held | `def f():\n    if request.args.get('sort') not in SORTS:\n        abort(400)\n    cur.execute("SELECT * FROM t ORDER BY " + request.args["sort"])` |
| A check of the request in the same line | Python | held | `q.or_(f"a.eq.{request.args['a']}" if request.args['a'] in KNOWN else "a.is.null")` |
| A check of the request one line above | Ruby | held | `def index\n  raise unless SORTS.include?(params[:sort])\n  db.execute("SELECT * FROM notes ORDER BY #{params[:sort]}")\nend` |
| A check of the request in the same line | Ruby | held | `db.execute("SELECT * FROM notes ORDER BY #{params[:sort]}") if SORTS.include?(params[:sort])` |
| A check of the request one line above | Java | held | `public void f(HttpServletRequest request) {\n    if (!SORTS.contains(request.getParameter("s"))) throw new BadRequest();\n    jdbc.query("SELECT * FROM t ORDER BY " + request.getParameter("s"), mapper);\n}` |
| A parameter of a handler with a validator | Python | held | `@app.get("/notes")\ndef notes(sort: Annotated[str, AfterValidator(known_sort)]):\n    db.execute(f"SELECT * FROM notes ORDER BY {sort}")` |
| A table name of another class | Python | held | `class Orders:\n    table = "orders"\n\nclass Any:\n    def get(self, id):\n        self.db.execute(f"SELECT * FROM {self.table} WHERE id = ?", (id,))` |
| A table name of another function | Python | held | `def g():\n    table = "orders"\n\ndef f(id):\n    cur.execute(f"SELECT * FROM {table} WHERE id = ?", (id,))` |

## Right by itself

| What | Language | Answer | Example |
|---|---|---|---|
| A fixed text | Python | silent | `query.or_("user_id.eq.1,status.eq.open")` |
| A fixed f-string | Python | silent | `query.or_(f"status.eq.open")` |
| Fixed texts side by side | Python | silent | `query.or_("a.eq.1," "b.eq.2")` |
| A number | Python | silent | `cursor.execute(f"SELECT * FROM users LIMIT {int(limit)} OFFSET {(int(page) - 1) * 20}")` |
| A number from the request | Python | silent | `cursor.execute(f"SELECT * FROM users LIMIT {int(request.args['limit'])}")` |
| A number by its format | Python | silent | `query.or_(f"amount.gt.{amount:.2f}")` |
| A number by its format, `%d` | Python | silent | `query.or_("amount.gt.%d" % amount)` |
| A number as a text | Python | silent | `query.or_("amount.gt." + str(int(amount)))` |
| A length | Python | silent | `query.or_(f"count.gt.{len(items)}")` |
| A number | Ruby | silent | `db.execute("DELETE FROM notes WHERE id = #{params[:id].to_i}")` |
| A number | Ruby | silent | `db.execute("DELETE FROM notes WHERE id = #{Integer(id)}")` |
| A number by its format | Java | silent | `jdbc.query(String.format("SELECT * FROM users LIMIT %d", limit), mapper)` |
| A table name of this file | Python | silent | `TABLE = "orders"\ndef f(id):\n    cur.execute(f"SELECT * FROM {TABLE} WHERE id = ?", (id,))` |
| A table name of this file in small letters | Python | silent | `table = "orders"\ndef f(id):\n    cur.execute("SELECT * FROM " + table + " WHERE id = ?", (id,))` |
| A table name of the class | Python | silent | `class Orders:\n    table = "orders"\n    def get(self, id):\n        self.db.execute(f"SELECT * FROM {self.table} WHERE id = ?", (id,))` |
| The columns of this file | Python | silent | `COLUMNS = (\n    "id, name, "\n    "created_at"\n)\ndef f():\n    cur.execute(f"SELECT {COLUMNS} FROM orders")\n    cur.execute(f"SELECT id FROM t WHERE a IN ({COLUMNS})")` |
| A table name of this file | Ruby | silent | `TABLE = "notes".freeze\ndb.execute("SELECT * FROM #{TABLE} WHERE id = ?", [id])` |
| A table name of this file | Java | silent | `private static final String TABLE = "orders";\njdbc.query("SELECT * FROM " + TABLE + " WHERE id = ?", mapper, id);` |
| A list of marks | Python | silent | `def f(ids):\n    marks = ",".join("?" * len(ids))\n    cur.execute(f"SELECT * FROM t WHERE id IN ({marks})", ids)` |
| A list of marks, `%s` | Python | silent | `def f(ids):\n    marks = ", ".join(["%s"] * len(ids))\n    cur.execute("SELECT * FROM t WHERE id IN (%s)" % marks, ids)` |
| A list of marks from a loop | Python | silent | `def f(ids):\n    marks = ",".join("?" for _ in ids)\n    cur.execute("SELECT * FROM t WHERE id IN ({})".format(marks), ids)` |
| A list of marks in the query | Python | silent | `cur.execute(f"SELECT * FROM t WHERE id IN ({', '.join(['%s'] * len(ids))})", ids)` |
| The safe method of the client | JavaScript | silent | `supabase.from('orders').eq('user_id', id)` |
| The safe method of the client | Python | silent | `supabase.table("orders").eq("key", f"user-{user_id}")` |
| The safe form of `filter` | Python | silent | `supabase.table("orders").filter("name", "ilike", f"%{term}%")` |
| The value beside the text | Python | silent | `cursor.execute("SELECT * FROM users WHERE email = %s", (email,))` |
| The value beside the text | Ruby | silent | `db.execute("SELECT * FROM notes WHERE id = ?", [id])` |
| The value beside the text | Java | silent | `jdbc.query("SELECT * FROM users WHERE id = ?", mapper, id)` |
| A name quoted by psycopg | Python | silent | `cursor.execute(sql.SQL("SELECT * FROM {}").format(sql.Identifier(name)))` |
| A text in single quotes | Ruby | silent | `db.execute('SELECT * FROM notes WHERE tag = "#{tag}"')` |

## No query

| What | Language | Answer | Example |
|---|---|---|---|
| A named argument of Django | Python | silent | `User.objects.filter(name=f"Dr. {name}")` |
| A condition of SQLAlchemy | Python | silent | `session.query(User).filter(User.name.like(f"%{term}%"))` |
| A callback | JavaScript | silent | `items.filter((x) => x.price + x.tax > 10)` |
| A callback | Python | silent | `rows = list(filter(lambda r: r.name == f"Dr. {name}", rows))` |
| A callback | Java | silent | `rows.stream().filter(r -> r.name.equals(String.format("Dr. %s", name)));` |
| A data frame | Python | silent | `df.filter(f"price > {low}")` |
| A selector of a page | JavaScript | silent | `rows.filter('.' + kind)` |
| A selector of a page with `:contains` | JavaScript | silent | `links.filter("a:contains('" + t + "')")` |
| A log line | Python | silent | `logger.info(f"select from the list {name}")` |
| A log line | Java | silent | `log.info(String.format("select from the list %s", name));` |
| A page | Python | silent | `return f"<p>Filter: user_id.eq.{user_id}</p>"` |
| A task | Python | silent | `task.execute(f"update {name}")` |
| A comment | Python | silent | `# query.or_(f"user_id.eq.{user_id}")` |
| An example in a description | Python | silent | `def f():\n    """Don't write this:\n\n    q.or_(f"user_id.eq.{user_id}")\n    """\n    return 1` |

## Forms that are not read

| What | Language | Answer | Example |
|---|---|---|---|
| A second argument beside the text of `or` | JavaScript | not read | ``supabase.from('a').or(`user_id.eq.${id}`, { referencedTable: 'b' })`` |
| A second argument beside the text of `or_` | Python | not read | `supabase.table("a").or_(f"user_id.eq.{user_id}", reference_table="b")` |
| A list that is joined | JavaScript | not read | ``supabase.from('a').or(ids.map((id) => `id.eq.${id}`).join(','))`` |
| A list that is joined | Python | not read | `query.or_("".join(["user_id.eq.", user_id]))` |
| `.concat` | JavaScript | not read | `supabase.from('a').or('user_id.eq.'.concat(id))` |
| `string.Template` | Python | not read | `query.or_(Template("user_id.eq.$id").substitute(id=user_id))` |
| `<<` | Ruby | not read | `db.execute("DELETE FROM notes WHERE id = " << id)` |
| A text in another call, such as `text` of SQLAlchemy | Python | not read | `conn.execute(text(f"SELECT * FROM users WHERE email = '{email}'"))` |
| A text that was put together on an earlier line | Python | not read | `sql = f"SELECT * FROM users WHERE email = '{email}'"\ncursor.execute(sql)` |
| A text in a name above, with `.format` | Python | not read | `QUERY = "SELECT * FROM {}"\ndef f(name):\n    cur.execute(QUERY.format(name))` |
| A call over several lines | Python | not read | `query.or_(\n    f"user_id.eq.{user_id}"\n)` |
| A condition or raw SQL in Rails | Ruby | not read | `User.where("name = '#{name}'")` |
| `executeQuery` of JDBC | Java | not read | `statement.executeQuery("SELECT * FROM users WHERE id = " + id)` |
| An LDAP filter that is no `filter:` | Python | not read | `conn.search(base, f"(uid={uid})")` |
| `$filter` in an address or a query object | JavaScript | not read | ``graph.api('/users').query({ $filter: `mail eq '${mail}'` })`` |
| SQL in small letters without a second word of SQL, on `this` | JavaScript | not read | `this.query('update orders ' + clause)` |
| Any call, because its name starts with a capital letter | Go | not read | `db.Query("SELECT * FROM users WHERE id = " + id)` |
| Any call, for the same reason | C# | not read | `db.Query($"SELECT * FROM users WHERE email = '{email}'")` |
