# What the query injection check reads

The check in code for SEC-NO-QUERY-GRAMMAR-INJECTION-1 looks for a value that is put into the text
of a query. `crates/checks/tests/query_text_forms.rs` runs every row: each example of the first
table is reported, each one of the other two is silent.

The check decides for each call. A database client in the file can make an unclear text a query.
Nothing in a file makes a query silent.

## Reported

| Client | Language | How the value gets in | Example |
|---|---|---|---|
| Supabase, PostgREST | JavaScript | template | ``supabase.from('orders').or(`user_id.eq.${id}`)`` |
| Supabase, PostgREST | JavaScript | sum | `supabase.from('orders').or('user_id.eq.' + id)` |
| Supabase, PostgREST | JavaScript | template in `filter` | ``rows.filter(`name.ilike.*${term}*`)`` |
| Supabase, PostgREST | Python | f-string | `supabase.table("orders").or_(f"user_id.eq.{user_id}")` |
| Supabase, PostgREST | Python | `.format` | `supabase.table("orders").or_("user_id.eq.{}".format(user_id))` |
| Supabase, PostgREST | Python | `%` | `supabase.table("orders").or_("user_id.eq.%s" % user_id)` |
| Supabase, PostgREST | Python | sum | `supabase.table("orders").or_("user_id.eq." + user_id)` |
| Microsoft Graph (OData) | JavaScript | sum | `graph.api('/users').filter("mail eq '" + mail + "'")` |
| Microsoft Graph (OData) | JavaScript | template | ``graph.api('/users').filter(`startswith(displayName,'${q}')`)`` |
| Microsoft Graph (OData) | Python | f-string | `graph.users.filter(f"mail eq '{mail}'")` |
| Microsoft Graph (OData) | Java | sum | `graph.users().buildRequest().filter("startswith(displayName,'" + q + "')")` |
| Microsoft Graph (OData) | Java | `String.format` | `graph.users().buildRequest().filter(String.format("mail eq '%s'", mail))` |
| A condition in SQL | Python | f-string | `session.query(User).filter(f"name = '{name}'")` |
| A condition in SQL | Python | sum | `session.query(User).filter("name = '" + name + "'")` |
| A condition in SQL | JavaScript | sum | `rows.filter('id in(' + ids + ')')` |
| Raw SQL | JavaScript | template | ``db.query(`SELECT id FROM orders WHERE id = ${id}`)`` |
| Raw SQL | JavaScript | sum | `knex.raw('update orders set state = ' + state)` |
| Raw SQL | Python | f-string | `cursor.execute(f"SELECT * FROM users WHERE email = '{email}'")` |
| Raw SQL | Python | `.format` | `cursor.execute("SELECT * FROM users WHERE email = '{}'".format(email))` |
| Raw SQL | Python | `%` | `cursor.execute("SELECT * FROM users WHERE email = '%s'" % email)` |
| Raw SQL | Python | sum | `cursor.execute("SELECT * FROM users WHERE email = '" + email + "'")` |
| Raw SQL | Ruby | `#{..}` | `db.execute("DELETE FROM notes WHERE id = #{params[:id]}")` |
| Raw SQL | Ruby | `%` | `db.execute("DELETE FROM notes WHERE id = %s" % id)` |
| Raw SQL | Ruby | `format` | `db.execute(format("DELETE FROM notes WHERE id = %s", id))` |
| Raw SQL | Ruby | sum | `db.execute("DELETE FROM notes WHERE id = " + id)` |
| Raw SQL | Java | sum | `jdbc.query("SELECT * FROM users WHERE email = '" + email + "'", mapper)` |
| Raw SQL | Java | `String.format` | `jdbc.query(String.format("SELECT * FROM users WHERE email = '%s'", email), mapper)` |
| Raw SQL | Java | `.formatted` | `jdbc.query("SELECT * FROM users WHERE email = '%s'".formatted(email), mapper)` |
| MongoDB `$where` | JavaScript | template | ``users.find({ $where: `this.name == '${name}'` })`` |
| MongoDB `$where` | JavaScript | sum | `users.find({ $where: 'this.name == ' + name })` |
| MongoDB `$where` | Python | f-string | `users.find({"$where": f"this.name == '{name}'"})` |
| LDAP, `filter:` of a search | JavaScript | sum | `client.search(base, { filter: '(uid=' + uid + ')' })` |
| LDAP, `filter:` of a search | Ruby | `#{..}` | `ldap.search(base: base, filter: "(uid=#{uid})")` |

## Silent, because it is right

| What | Language | Example |
|---|---|---|
| The safe method of the client | JavaScript | `supabase.from('orders').eq('user_id', id)` |
| The safe method of the client | Python | `supabase.table("orders").eq("user_id", user_id)` |
| The value beside the text | Python | `cursor.execute("SELECT * FROM users WHERE email = %s", (email,))` |
| A number the code made | Python | `cursor.execute(f"SELECT * FROM users LIMIT {int(limit)}")` |
| A constant | Python | `cursor.execute(f"SELECT * FROM {TABLE} WHERE id = ?", (id,))` |
| A choice from a constant list | Python | `cursor.execute(f"SELECT * FROM users ORDER BY {SORTS[sort]}")` |
| A callback | JavaScript | `items.filter((x) => x.price + x.tax > 10)` |
| A selector of a page | JavaScript | `rows.filter('.' + kind)` |
| A log line | Python | `logger.info(f"select from the list {name}")` |

In Python, Ruby and Java a number, a constant and the time now are no finding. In Python a name is
followed through its function. In JavaScript every value in a query text is reported, also a
number.

## Not read

| What | Language | Example |
|---|---|---|
| A second argument beside the text of `or` | JavaScript | ``supabase.from('a').or(`user_id.eq.${id}`, { referencedTable: 'b' })`` |
| A second argument beside the text of `or_` | Python | `supabase.table("a").or_(f"user_id.eq.{user_id}", reference_table="b")` |
| A list that is joined | JavaScript | ``supabase.from('a').or(ids.map((id) => `id.eq.${id}`).join(','))`` |
| A list that is joined | Python | `query.or_("".join(["user_id.eq.", user_id]))` |
| `.concat` | JavaScript | `supabase.from('a').or('user_id.eq.'.concat(id))` |
| `string.Template` | Python | `query.or_(Template("user_id.eq.$id").substitute(id=user_id))` |
| `<<` | Ruby | `db.execute("DELETE FROM notes WHERE id = " << id)` |
| A text in another call, such as `text` of SQLAlchemy | Python | `conn.execute(text(f"SELECT * FROM users WHERE email = '{email}'"))` |
| A condition or raw SQL in Rails | Ruby | `User.where("name = '#{name}'")` |
| `executeQuery` of JDBC | Java | `statement.executeQuery("SELECT * FROM users WHERE id = " + id)` |
| An LDAP filter that is no `filter:` | Python | `conn.search(base, f"(uid={uid})")` |
| `$filter` in an address or a query object | JavaScript | ``graph.api('/users').query({ $filter: `mail eq '${mail}'` })`` |
| SQL in small letters without a second word of SQL, on `this` | JavaScript | `this.query('update orders ' + clause)` |
| Any call in Go, because its name starts with a capital letter | Go | `db.Query("SELECT * FROM users WHERE id = " + id)` |
| Any call in C#, for the same reason | C# | `db.Query($"SELECT * FROM users WHERE email = '{email}'")` |

Three more need several lines, so they have no row but a test: a call that goes over several lines, a text that
was put together on an earlier line and a query in a text over several lines.
