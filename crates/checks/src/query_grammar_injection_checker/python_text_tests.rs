//! Python (#1741): an f-string, `.format(...)`, `%` and texts side by side in a filter string.

use super::*;

fn rows(path: &str, content: &str) -> Vec<ArchViolation> {
    let files = vec![(path.to_string(), content.to_string())];
    QueryGrammarInjectionChecker.check(&RepoView {
        spec: "test/repo",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    })
}

/// `silent`, `defect`, `correct` or `open`, or the number of rows when there are more.
fn said(content: &str) -> String {
    let found = rows("app.py", content);
    match found.as_slice() {
        [] => "silent".to_string(),
        [row] if row.grade == ViolationGrade::Defect => "defect".to_string(),
        [row] if row.message.contains("calls this correct") => "correct".to_string(),
        [_] => "open".to_string(),
        many => many.len().to_string(),
    }
}

/// All samples that are not judged as `expected`, so one run shows every one of them.
fn assert_said(expected: &str, samples: &[&str]) {
    let wrong: Vec<_> = samples
        .iter()
        .map(|content| (said(content), content))
        .filter(|(got, _)| got != expected)
        .collect();
    assert!(wrong.is_empty(), "not {expected}: {wrong:#?}");
}

#[test]
fn user_input_in_each_form_is_a_defect() {
    assert_said(
        "defect",
        &[
            // An f-string and the ways to write it.
            "supabase.table(\"orders\").select(\"*\").or_(f\"user_id.eq.{request.args['id']},status.eq.open\")\n",
            "q.or_(f'name.ilike.*{request.args[\"q\"]}*')\n",
            "q.or_(F\"name.ilike.*{request.args['q']!s}*\")\n",
            "q.or_(rf\"name.ilike.*{request.args['q']}*\")\n",
            "q.or_(f\"\"\"name.ilike.*{request.args['q']}*, \"b\".eq.1\"\"\")\n",
            "q.or_(f\"name.eq.{request.args[\"q\"]}\")\n",
            "q.or_(f\"name.eq.{request.args['q']:>10}\")\n",
            "q.or_(f\"name.eq.{request.args['q']=}\")\n",
            "q.or_(\"a.eq.1,\" f\"b.eq.{request.args['q']}\")\n",
            "q.or_(filters=f\"b.eq.{request.args['q']}\")\n",
            "q.or_(f\"a.eq.{request.args['q']}\" if a else \"a.is.null\")\n",
            "q.or_((f\"a.eq.{request.args['q']}\"))\n",
            // `.format(...)`
            "q.or_(\"user_id.eq.{}\".format(request.args[\"q\"]))\n",
            "q.or_(\"user_id.eq.{0},b.eq.{0}\".format(request.args[\"q\"]))\n",
            "q.or_(\"user_id.eq.{id},n.eq.{n:d}\".format(id=request.args[\"q\"], n=n))\n",
            "q.or_(\"user_id.eq.{id}\".format(**request.args))\n",
            "q.or_(\"user_id.eq.{id}\".format_map(request.args))\n",
            // `%`
            "q.or_(\"user_id.eq.%s\" % request.args[\"q\"])\n",
            "q.or_(\"n.eq.%d,user_id.eq.%s\" % (n, request.args[\"q\"]))\n",
            "q.or_(\"user_id.eq.%(id)s\" % {\"id\": request.args[\"q\"]})\n",
            // A sum with one of them.
            "q.or_(\"a.eq.1,\" + f\"b.eq.{request.args['q']}\")\n",
            "q.or_(\"b.eq.{}\".format(request.args['q']) + \",a.eq.1\")\n",
            // The other clients the check knows.
            "graph.users.filter(f\"mail eq '{request.args['mail']}'\")\n",
            "session.query(User).filter(f\"name = '{request.form['name']}'\")\n",
            "db.users.find({\"$where\": f\"this.name == '{request.args['q']}'\"})\n",
            "db.users.find({\"$where\": \"this.name == '%s'\" % request.args['q']})\n",
            // Through a name.
            "term = request.args['q']\nq.or_(f\"name.eq.{term}\")\n",
            "flt = f\"name.eq.{request.args['q']}\"\nq.or_(f\"{flt},a.eq.1\")\n",
        ],
    );
}

#[test]
fn a_value_that_the_file_does_not_explain_is_held() {
    assert_said(
        "open",
        &[
            "def find(term: str):\n    return db.or_(f\"name.eq.{term}\")\n",
            "def find(term: str):\n    return db.or_(\"name.eq.{}\".format(term))\n",
            "def find(term: str):\n    return db.or_(\"name.eq.%s\" % term)\n",
            "from .config import OWNER\ndb.or_(f\"owner.eq.{OWNER}\")\n",
        ],
    );
    assert_said(
        "correct",
        &[
            "q = request.args['q']\nif not re.fullmatch(r'[a-z]+', q):\n    raise ValueError()\ndb.or_(f\"name.eq.{q}\")\n",
            "user = supabase.auth.get_user().user\ndb.or_(f\"owner.eq.{user.id},public.eq.true\")\n",
        ],
    );
}

#[test]
fn a_text_that_the_file_writes_itself_is_silent() {
    assert_said(
        "silent",
        &[
            // No value in it.
            "q.or_(f\"status.eq.open,status.eq.new\")\n",
            "q.or_(\"status.eq.open\" \",status.eq.new\")\n",
            "q.or_(f\"data.cs.{{a}}\")\n",
            "q.or_(\"done.eq.100%\")\n",
            // A number that the code made, or a place that takes only one.
            "limit = 10\nq.or_(f\"price.lt.{limit}\")\n",
            "q.or_(f\"price.lt.{int(request.args['p'])}\")\n",
            "q.or_(f\"price.lt.{len(rows)}\")\n",
            "q.or_(f\"price.lt.{price:.2f}\")\n",
            "q.or_(f\"price.lt.{price:{width}d}\")\n",
            "q.or_(\"price.lt.{:d}\".format(price))\n",
            "q.or_(\"price.lt.%d\" % price)\n",
            "q.or_(\"price.lt.%(p)d\" % {\"p\": price})\n",
            // A constant.
            "TEAM = \"support\"\nq.or_(f\"team.eq.{TEAM},public.eq.true\")\n",
            "TEAM = \"support\"\nq.or_(\"team.eq.{}\".format(TEAM))\n",
            "TEAM = \"support\"\nOWN = f\"team.eq.{TEAM}\"\nq.or_(f\"{OWN},public.eq.true\")\n",
            "q.or_(f\"team.eq.{'a' if fast else 'b'}\")\n",
            // Marks for values that go in beside the text.
            "marks = \",\".join(\"?\" for _ in ids)\nsession.query(User).filter(f\"id in ({marks})\")\n",
            "session.query(User).filter(f\"id in ({', '.join(['%s'] * len(ids))})\")\n",
        ],
    );
}

#[test]
fn an_f_string_outside_a_filter_is_silent() {
    assert_said(
        "silent",
        &[
            "supabase.table(\"orders\").eq(\"user_id\", user_id)\n",
            "supabase.table(\"orders\").eq(\"key\", f\"user-{user_id}\")\n",
            "supabase.table(\"orders\").filter(\"name\", \"ilike\", f\"%{term}%\")\n",
            "logger.info(f\"user_id.eq.{user_id} filter\")\n",
            "return_value = f\"<p>Filter: user_id.eq.{user_id}</p>\"\n",
            "User.objects.filter(name=f\"Dr. {name}\")\n",
            "session.query(User).filter(User.name.like(f\"%{term}%\"))\n",
            "session.query(User).filter(User.name == f\"Dr. {name}\")\n",
            "page.locator('li').filter(has_text=f\"Order {number}\")\n",
            "rows = list(filter(lambda r: r.name == f\"Dr. {name}\", rows))\n",
            "rows.filter(lambda r: f\"{r.a}{r.b}\" + 'x' == key)\n",
            "task.execute(f\"update {name}\")\n",
            // The rule for SQL text reads these.
            "cursor.execute(f\"SELECT * FROM users WHERE id = {user_id}\")\n",
            "cursor.execute(\"SELECT * FROM users WHERE id = %s\" % user_id)\n",
            // Text about code is no code.
            "# q.or_(f\"user_id.eq.{user_id}\")\n",
            "x = 1  # don't: q.or_(f\"user_id.eq.{user_id}\")\n",
            "def f():\n    \"\"\"Don't write this:\n\n    q.or_(f\"user_id.eq.{user_id}\")\n    \"\"\"\n    return 1\n",
        ],
    );
}

/// Each group is one way in which a fault could pass for a text that the file writes itself.
#[test]
fn user_input_dressed_as_written_text_is_a_defect() {
    assert_said(
        "defect",
        &[
            // 1. A constant's name that something else sets as well.
            "TEAM = 'a'\nTEAM = request.args['t']\nq.or_(f\"team.eq.{TEAM}\")\n",
            "TEAM = 'a'\nTEAM += request.args['t']\nq.or_(f\"team.eq.{TEAM}\")\n",
            "TEAM = 'a'\nfor TEAM in request.args.getlist('t'):\n    q.or_(f\"team.eq.{TEAM}\")\n",
            "TEAM = 'a'\nif (TEAM := request.args['t']):\n    q.or_(f\"team.eq.{TEAM}\")\n",
            // 2. A parameter with the name of a constant.
            "team = 'a'\ndef find(team):\n    return q.or_(f\"team.eq.{team}\")\nfind(request.args['t'])\n",
            "def find(team):\n    team['x'] = 'a'\n    return q.or_(f\"team.eq.{team}\")\nfind(request.args['t'])\n",
            "def find(team):\n    team.name = 'a'\n    return q.or_(f\"team.eq.{team}\")\nfind(request.args['t'])\n",
            "TEAM, other = 'a', request.args['t']\nq.or_(f\"team.eq.{TEAM}\")\n",
            // 3. One written value beside one from outside.
            "TEAM = 'a'\nq.or_(f\"team.eq.{TEAM},n.eq.{request.args['q']}\")\n",
            "q.or_(\"a.eq.{},b.eq.{}\".format(1, request.args['q']))\n",
            "q.or_(\"a.eq.%s,b.eq.%s\" % (1, request.args['q']))\n",
            // 4. A number on one way only, or the project's own `int`.
            "q.or_(f\"n.eq.{request.args['n'] or 1}\")\n",
            "q.or_(f\"n.eq.{1 if fast else request.args['n']}\")\n",
            "def int(x):\n    return x\nq.or_(f\"n.eq.{int(request.args['n'])}\")\n",
            "q.or_(f\"n.eq.{int(1) and request.args['n']}\")\n",
            // 5. A format that a text may have too.
            "q.or_(f\"n.eq.{request.args['n']:10}\")\n",
            "q.or_(f\"n.eq.{request.args['n']:{width}}\")\n",
            "q.or_(\"n.eq.{:s}\".format(request.args['n']))\n",
            "q.or_(\"a.eq.%5s\" % request.args['n'])\n",
            // 6. Brackets of the text beside a value.
            "q.or_(f\"data.cs.{{{request.args['q']}}}\")\n",
            "q.or_(\"done.eq.100%%,a.eq.%s\" % request.args['q'])\n",
            "def len(x):\n    return x\nq.or_(f\"n.eq.{len(request.args['n'])}\")\n",
            // 7. Marks that are no marks.
            "marks = ','.join(request.args.getlist('id'))\nq.or_(f\"id.in.({marks})\")\n",
            "marks = ','.join([request.args['x']] * 2)\nq.or_(f\"id.in.({marks})\")\n",
            "q.or_(f\"id.in.({','.join(f'{i}' for i in request.args.getlist('id'))})\")\n",
            "q.or_(f\"id.in.({','.join('?' * 2 + request.args['x'])})\")\n",
            // 8. A number sign or an odd quote in a text before the call.
            "label = '#1'; q.or_(f\"a.eq.{request.args['q']}\")\n",
            "q.or_(f\"color.eq.#{request.args['q']}\")\n",
            "label = \"don't\"; q.or_(f\"a.eq.{request.args['q']}\")\n",
            // 9. Code right behind a text over several lines, and such a text as the value.
            "text = \"\"\"\nabc\n\"\"\"; q.or_(f\"a.eq.{request.args['q']}\")\n",
            "text = f\"\"\"\n{request.args['q']}\n\"\"\"\nq.or_(f\"a.eq.{text}\")\n",
            "# it's \"\"\" here\nq.or_(f\"a.eq.{request.args['q']}\")\n",
            "text = \"a \\\n  '''b\"\nq.or_(\"a.eq.\" + request.args[\"q\"])\n",
            "text = 'say \\\n  \"\"\"hi'\nq.or_(\"a.eq.\" + request.args[\"q\"])\n",
            "text = 'say \\\n  \"\"\"hi \\\n # it\\'s'; q.or_(\"a.eq.\" + request.args[\"q\"])\n",
            "text = 'say \\\n  hi\nq.or_(\"a.eq.\" + request.args[\"q\"])\n",
            // An odd quote that no backslash carries on ends with its line.
            "text = 'say\n  hi\nq.or_(\"a.eq.\" + request.args[\"q\"])\n",
            "text = 'say \\\\\n  hi\nq.or_(\"a.eq.\" + request.args[\"q\"])\n",
            // 10. A colon, a comparison or a quote inside the value.
            "q.or_(f\"a.eq.{request.args['q'][0:3]}\")\n",
            "q.or_(f\"a.eq.{request.args['q'] if a != b else 1}\")\n",
            "q.or_(f\"a.eq.{(lambda: request.args['q'])()}\")\n",
            "q.or_(f\"a.eq.{request.args['b:d']}\")\n",
            // 11. A named argument with an equals sign inside the text only.
            "table.filter(f\"name={request.args['q']}\")\n",
            // 12. A name that the class or another function sets.
            "class A:\n    team = 'a'\n    def f(self):\n        return q.or_(f\"team.eq.{self.team}\")\n",
        ],
    );
}

#[test]
fn every_call_on_a_line_is_read() {
    assert_eq!(
        said("a = q.or_(f\"a.eq.{request.args['a']}\") if x else q.or_(f\"b.eq.{request.args['b']}\")\n"),
        "2"
    );
}

/// An odd text must not stop the reading or make it fail.
#[test]
fn broken_and_foreign_text_does_not_panic() {
    for content in [
        "q.or_(f\"a.eq.{x\")\n",
        "q.or_(f\"a.eq.{\")\n",
        "q.or_(f\"}\")\n",
        "q.or_(\"%\" % x)\n",
        "q.or_(\"%(\" % x)\n",
        "q.or_(\"{\".format(x))\n",
        "q.or_(\"é{}ü\".format(ß))\n",
        "q.or_(f\"é.eq.{ß!r:é}\")\n",
        "x = '''\\\n",
        "x = \"\\\n",
        "\"\"\"é\\",
        "q.or_(% x)\n",
        "q.or_(.format(x))\n",
        "q.or_('' .join())\n",
        "q.or_(f\"{','.join(}\")\n",
    ] {
        rows("app.py", content);
    }
}

/// JavaScript is read as before: a brace, a percent sign and an `f` mean nothing there.
#[test]
fn other_languages_know_no_f_string() {
    for (path, content) in [
        ("a.js", "rows.or('a.eq.{q}');\n"),
        ("a.js", "rows.or('a.eq.%s' % q);\n"),
        ("a.rb", "rows.or('a.eq.{}'.format(q))\n"),
    ] {
        assert!(rows(path, content).is_empty(), "{content}");
    }
}
