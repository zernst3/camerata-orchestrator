//! Which `.filter(...)` is a query (#1736): ordinary code with a `+` in it is silent, and nothing
//! that may be a query text gets through as ordinary code.

use super::*;

fn rows(path: &str, content: &str) -> Vec<ArchViolation> {
    let files = vec![(path.to_string(), content.to_string())];
    QueryGrammarInjectionChecker.check(&RepoView {
        spec: "test/repo",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    })
}

/// All samples with another number of rows than `expected`, so one run shows every one of them.
fn assert_rows(expected: usize, samples: &[(&str, &str)]) {
    let wrong: Vec<_> = samples
        .iter()
        .map(|(path, content)| (rows(path, content).len(), path, content))
        .filter(|(got, ..)| *got != expected)
        .collect();
    assert!(wrong.is_empty(), "not {expected} rows: {wrong:#?}");
}

#[test]
fn ordinary_code_with_a_plus_is_no_query() {
    assert_rows(
        0,
        &[
            // Functions, as each language writes them.
            ("a.js", "items.filter((x) => x.price + x.tax > 10);\n"),
            ("a.js", "items.filter(x => x.price + x.tax > 10);\n"),
            ("a.js", "items.filter(x => x.price + x.tax);\n"),
            ("a.js", "items.filter(async (x) => x.a + x.b);\n"),
            ("a.js", "items.filter(({ a, b }, i) => a + b > i);\n"),
            ("a.js", "items.filter(function (x) { return x.price + x.tax > 10; });\n"),
            ("a.js", "items.filter((x) => { return x.price + x.tax > 10; });\n"),
            ("a.js", "items.filter(((x) => x.price + x.tax > 10));\n"),
            ("a.ts", "items.filter((x: Item): x is Paid => x.a + x.b > 1);\n"),
            ("a.tsx", "items.filter(<T,>(x: T) => x.a + x.b > 1);\n"),
            ("a.js", "names.filter((n) => 'Hello ' + n !== label);\n"),
            ("a.js", "names.filter((n) => `Hello ${n}` + '!' !== label);\n"),
            ("a.js", "items.filter(all ? (x) => x.a + x.b : (x) => x.a - x.b + 1);\n"),
            ("A.java", "items.stream().filter(x -> x.price() + x.tax() > 10).toList();\n"),
            ("A.java", "items.stream().filter((Item x) -> x.price() + x.tax() > 10);\n"),
            ("A.java", "isOpen.or(x -> x.price() + x.tax() > 10);\n"),
            ("A.cs", "items.filter(x => x.Price + x.Tax > 10);\n"),
            ("a.py", "rows.filter(lambda r: r.price + r.tax > 10)\n"),
            // lodash and data frames.
            ("a.js", "_(items).filter(x => x.a + x.b > 1).value();\n"),
            ("a.js", "_.chain(items).filter('is' + kind).value();\n"),
            ("a.py", "df.filter(pl.col('price') + pl.col('tax') > 10)\n"),
            ("a.py", "df.filter(like='price_' + kind)\n"),
            // A yes or a no, and a number.
            ("a.py", "session.query(User).filter(User.first + ' ' + User.last == name)\n"),
            ("a.ts", "query.filter(a + b > 10 ? 'open.eq.true' : 'open.eq.false');\n"),
            ("a.js", "bits.or(low + 1);\n"),
            // A value for a column.
            ("a.py", "User.objects.filter(name='Dr. ' + name)\n"),
            ("a.py", "User.objects.filter(query='Dr. ' + name)\n"),
            ("a.py", "users.filter(text__startswith='Dr. ' + name)\n"),
            ("a.py", "rows.filter(context='Dr. ' + name)\n"),
            ("a.py", "rows.filter(second_name='Dr. ' + name)\n"),
            ("a.py", "page.locator('li').filter(has_text='Order ' + number)\n"),
            ("a.py", "page.locator('li').filter(has_not_text='Order ' + number)\n"),
            // Elements of a page.
            ("a.js", "$('li').filter('.' + name).show();\n"),
            ("a.ts", "$('li').filter(`.${req.query.tab}`);\n"),
            ("a.js", "$('li').filter(`[data-id=\"${id}\"]`).show();\n"),
            ("a.js", "import $ from 'jquery';\nconst rows = $('tr');\nrows.filter('.' + kind).hide();\n"),
            ("a.js", "import $, {\n  ajax,\n} from 'jquery';\n$('li').filter('.' + kind).hide();\n"),
            ("a.js", "import {\n  $,\n} from 'jquery';\n$('li').filter('.' + kind).hide();\n"),
            ("a.js", "$('li').filter('.' + kind).hide();\nfunction all() {\n  return $\n}\n"),
            ("a.js", "const cheerio = require('cheerio');\nconst $ = cheerio.load(html);\n$('a')\n  .find('b')\n  .filter('.' + kind);\n"),
            ("a.js", "d3.selectAll('circle').data(rows).filter('.' + kind);\n"),
            // The other names the check reads.
            ("a.js", "users.find({ $where: () => this.a + this.b > 3 });\n"),
            ("a.js", "fuse.search(q, { filter: (item) => item.a + item.b > 3 });\n"),
        ],
    );
}

#[test]
fn a_built_text_for_a_filter_stays_reported() {
    assert_rows(
        1,
        &[
            // The text holds the grammar, whatever the receiver is called.
            ("a.ts", "rows.or(`user_id.eq.${id},status.eq.${status}`);\n"),
            ("a.ts", "rows.or('user_id.eq.' + id);\n"),
            ("a.ts", "rows.filter(`name.ilike.*${term}*`);\n"),
            ("a.ts", "rows.filter('name=eq.' + name);\n"),
            ("a.ts", "rows.filter(`${column}.${operator}.${value}`);\n"),
            (
                "a.py",
                "query = query.or_('status.eq.active,user_id.eq.' + user_id)\n",
            ),
            // An unknown receiver.
            ("a.ts", "rows.or(`${first},${second}`);\n"),
            ("a.ts", "rows.or('(' + first + ')');\n"),
            ("a.ts", "rows.filter(first + second);\n"),
            ("a.py", "table.filter(\"name = '\" + name + \"'\")\n"),
            (
                "A.java",
                "graph.users().filter(\"startswith(displayName,'\" + q + \"')\");\n",
            ),
            // The receiver shows the client.
            (
                "a.ts",
                "supabase.from('orders').select('id').filter(first + second);\n",
            ),
            ("a.py", "session.query(User).filter('name = ' + name)\n"),
            ("a.py", "User.objects.filter('name = ' + name)\n"),
            // Spark reads the text for a data frame as SQL.
            ("a.py", "df.filter('price > ' + low)\n"),
            // The other families.
            (
                "a.ts",
                "db.query('SELECT id FROM orders WHERE id = ' + id);\n",
            ),
            (
                "a.ts",
                "orderRepository.query(`select ${columns} ${rest}`);\n",
            ),
            (
                "a.ts",
                "db.execute('select a as b from t where id = ' + id);\n",
            ),
            ("a.js", "users.find({ $where: 'this.name == ' + name });\n"),
            ("a.js", "users.find({ $where: a + b });\n"),
            (
                "a.js",
                "client.search(base, { filter: '(uid=' + name + ')' });\n",
            ),
        ],
    );
}

/// Each group is one way in which a fault could pass for ordinary code.
#[test]
fn a_query_dressed_as_ordinary_code_stays_reported() {
    assert_rows(
        1,
        &[
            // 1. A query inside a function that is passed on.
            ("a.ts", "ids.filter((id) => rows.or(`user_id.eq.${id}`));\n"),
            ("a.ts", "ids.filter((id) => id + 1 > 2 && db.query('SELECT 1 FROM t WHERE i = ' + id));\n"),
            // 2. The function is called at once or joined with a text.
            ("a.ts", "rows.or(((x) => x + 1)(q) + ',a.eq.1');\n"),
            ("a.ts", "rows.or(function () { return q; }() + ',a.eq.1');\n"),
            ("a.ts", "rows.or('a.eq.' + ids.map((x) => x.id));\n"),
            // 3. A function in one branch and a text in the other.
            ("a.ts", "rows.filter(fast ? (x) => x.a + x.b : 'a.eq.' + q);\n"),
            // 4. A comparison that only picks the text, or stands inside it.
            ("a.ts", "rows.or(a == b ? 'a.eq.' + q : 'a.eq.1');\n"),
            ("a.ts", "rows.or(kind === 1 && 'user_id.eq.' + id);\n"),
            ("a.ts", "rows.or(given || 'user_id.eq.' + id);\n"),
            ("a.ts", "rows.or('a.eq.' + (b >= c) + ',n.eq.' + q);\n"),
            ("a.ts", "rows.or(`a.eq.${b == c ? q : 1}`);\n"),
            ("a.ts", "rows.filter('price >= ' + low);\n"),
            ("a.py", "rows = q.or_('a.eq.' + x if a == b else 'a.eq.1')\n"),
            // 5. Arrows and signs that are no function and no comparison.
            ("a.ts", "rows.or('a => ' + q);\n"),
            ("a.ts", "rows.or(build<string>(q) + ',a.eq.1');\n"),
            ("a.ts", "rows.or(<string>q + ',a.eq.1');\n"),
            ("a.ts", "rows.or(text = 'a.eq.' + q);\n"),
            // 6. A named argument that holds the condition.
            ("a.py", "rows = q.or_(filters='user_id.eq.' + user_id)\n"),
            ("a.py", "rows = graph.users.filter(filter=\"mail eq '\" + mail + \"'\")\n"),
            ("a.py", "rows = rel.filter(filter_expr=\"name = '\" + request.args[\"q\"] + \"'\")\n"),
            ("a.py", "rows = rel.filter(filter_expr=f\"name = '{request.args['q']}'\")\n"),
            ("a.py", "rows = rel.filter(filter_expression='name = ' + request.args['q'])\n"),
            ("a.py", "rows = rel.filter(sql='name = ' + request.args['q'])\n"),
            ("a.py", "rows = rel.filter(where_clause='name = ' + request.args['q'])\n"),
            ("a.py", "rows = rel.filter(predicate='name = ' + request.args['q'])\n"),
            ("a.py", "rows = rel.filter(text='name = ' + request.args['q'])\n"),
            ("a.py", "rows = rel.filter(rawCondition='name = ' + request.args['q'])\n"),
            // 7. A name with an equals sign that is no named argument.
            ("a.ts", "rows.filter(name = 'a.eq.' + q);\n"),
            ("a.py", "rows = table.filter('name=' + q)\n"),
            // 8. A number beside a text, or in a file or a chain with a client.
            ("a.ts", "rows.or('a.eq.' + q + 1);\n"),
            ("a.ts", "supabase.from('t').filter(first + 1);\n"),
            ("a.ts", "import { createClient } from '@supabase/supabase-js';\nrows.or(first + 1);\n"),
            ("a.ts", "rows.or(first + '1');\n"),
            // 9. `$`, `_` and `d3` that the file makes itself.
            ("a.js", "import { $ } from './db';\n$('orders').filter(first + second);\n"),
            ("a.js", "const $ = (t) => client.from(t);\n$('orders').filter(first + second);\n"),
            ("a.js", "function list($) {\n  return $('orders').filter(first + second);\n}\n"),
            ("a.js", "import {\n  a,\n  $\n} from './db';\n$('orders').filter(first + second);\n"),
            ("a.js", "import {\n  $,\n} from './db';\n$('users').filter('name = ' + req.query.q);\n"),
            ("a.js", "import {\n  table as $,\n} from './db';\n$('users').filter('name = ' + req.query.q);\n"),
            ("a.js", "import $, {\n  a,\n} from './db';\n$('users').filter('name = ' + req.query.q);\n"),
            ("a.js", "import $ from\n  './db';\n$('users').filter('name = ' + req.query.q);\n"),
            ("a.js", "import{$}from './db';\n$('users').filter('name = ' + req.query.q);\n"),
            ("a.js", "const {\n  $,\n} = require('./db');\n$('users').filter('name = ' + req.query.q);\n"),
            // jQuery has a `filter` and no `or`.
            ("a.js", "$('users').or('role=' + req.query.q);\n"),
            ("a.js", "import $ from 'jquery';\n$('users').or('role=' + req.query.q);\n"),
            ("a.py", "rows = _(items).filter('name = ' + q)\n"),
            // 10. A client behind a name that looks like jQuery, or jQuery's name in its chain.
            ("a.ts", "$supabase.from('orders').filter(first + second);\n"),
            ("a.ts", "$rows.filter('name.eq.' + name);\n"),
            ("a.ts", "$('li').filter('name.eq.' + name);\n"),
            ("a.ts", "$('#x').db.from('orders').filter(first + second);\n"),
            // 11. A name that is set to elements of a page and to something else.
            ("a.js", "let rows = $('tr');\nrows = db.from('t');\nrows.filter(first + second);\n"),
            ("a.js", "const rows = $('tr');\nfunction f(rows) {\n  rows = load();\n  rows.filter(first + second);\n}\n"),
            ("a.js", "const rows = await $('tr');\nrows.filter('.' + kind);\n"),
            // 12. Forms that were not seen before: a text in brackets and in one branch.
            ("a.ts", "query.or(('user_id.eq.' + id));\n"),
            ("a.ts", "query.or(all ? 'a.eq.1' : `user_id.eq.${id}`);\n"),
        ],
    );
}

/// The row keeps its grade: user input is a defect behind a branch and a named argument too.
#[test]
fn user_input_behind_a_branch_or_a_name_is_a_defect() {
    for (path, content) in [
        ("a.ts", "q.or(all ? 'a.eq.1' : `name.eq.${req.query.q}`);\n"),
        ("a.ts", "q.or(('name.eq.' + req.query.q));\n"),
        (
            "a.py",
            "rows = q.or_(filters='name.eq.' + request.args['q'])\n",
        ),
    ] {
        let found = rows(path, content);
        assert_eq!(found.len(), 1, "{content}");
        assert_eq!(found[0].grade, ViolationGrade::Defect, "{content}");
    }
    // The name of the argument is no part of what goes in.
    let held = rows(
        "a.py",
        "TEAM = 'a'\nrows = q.or_(filters='team.eq.' + TEAM)\n",
    );
    assert_eq!(held[0].grade, ViolationGrade::Review, "{held:#?}");
}
