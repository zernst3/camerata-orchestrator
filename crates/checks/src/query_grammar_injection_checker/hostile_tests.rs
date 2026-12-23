//! User input in a filter string is a high defect however it gets there, and only a value whose
//! whole origin stands in the file is called correct.

use super::*;

fn rows(path: &str, content: &str) -> Vec<ArchViolation> {
    let files = vec![(path.to_string(), content.to_string())];
    QueryGrammarInjectionChecker.check(&RepoView {
        spec: "test/repo",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    })
}

fn assert_high_defects(samples: &[(&str, &str)]) {
    for (path, content) in samples {
        let v = rows(path, content);
        assert!(!v.is_empty(), "silent: {content}");
        for row in v {
            assert_eq!(
                row.grade,
                ViolationGrade::Defect,
                "{content}\n{}",
                row.message
            );
            assert_eq!(row.severity, SEVERITY_HIGH, "{content}");
        }
    }
}

fn assert_open(samples: &[(&str, &str)]) {
    for (path, content) in samples {
        let v = rows(path, content);
        assert_eq!(v.len(), 1, "{content}");
        assert_eq!(v[0].grade, ViolationGrade::Review, "{content}");
        assert!(!v[0].message.contains("calls this correct"), "{content}");
    }
}

#[test]
fn a_joined_text_with_a_quote_at_both_ends_is_no_constant() {
    assert_high_defects(&[
        ("a.ts", "const like = '%' + req.query.term + '%';\ndb.from('books').select().or(`title.ilike.${like}`);\n"),
        ("a.ts", "db.from('books').select().or(`title.ilike.${'%' + req.query.term + '%'}`);\n"),
        ("a.ts", "const like = \"%\" + req.query.term + \"%\";\ndb.or(`title.ilike.${like},author.ilike.${like}`);\n"),
        ("a.ts", "const like = `%${req.query.term}%`;\ndb.or(`title.ilike.${like}`);\n"),
        ("a.ts", "const inner = '%' + req.query.term;\nconst like = '' + inner + '%';\ndb.or(`title.ilike.${like}`);\n"),
        ("a.ts", "db.or('title.ilike.%' + req.query.term + '%');\n"),
        ("a.ts", "const like = ('%' + req.query.term + '%');\ndb.or(`title.ilike.${like}`);\n"),
        ("a.py", "term = request.args.get('term')\nlike = '%' + term + '%'\nrows = db.or_('title.ilike.' + like)\n"),
        ("a.tsx", "const [term, setTerm] = useState('');\nconst like = '%' + term + '%';\ndb.or(`title.ilike.${like}`);\nreturn <input onChange={(e) => setTerm(e.target.value)} />;\n"),
        ("a.js", "const name = \"'\" + req.query.name + \"'\";\nusers.find({ $where: `this.name == ${name}` });\n"),
        ("a.js", "client.search(base, { filter: `(cn=${'*' + req.body.name + '*'})` }, cb);\n"),
        ("a.ts", "db.or(`title.ilike.${req.query.term.trim('{')}`);\n"),
        ("a.ts", "db.or(`title.ilike.${req.query.term.trim('}')}`);\n"),
        ("a.ts", "db.or(`a.eq.${`%${req.query.term}%`}`);\n"),
        ("a.ts", "db.or(`a` + req.query.term + `b`);\n"),
        ("a.ts", "const x = 'a' == mode ? req.query.x : 'b';\ndb.or(`x.eq.${x}`);\n"),
    ]);
}

#[test]
fn one_harmless_way_does_not_make_the_other_harmless() {
    assert_high_defects(&[
        ("a.ts", "const n = Number(req.query.n) || req.query.n;\ndb.or(`n.eq.${n}`);\n"),
        ("a.ts", "const n = Number.isInteger(+req.query.n) ? 1 : req.query.n;\ndb.or(`n.eq.${n}`);\n"),
        ("a.ts", "let col = 'name';\nif (req.query.col) {\n  col = req.query.col;\n}\ndb.or(`${col}.eq.1`);\n"),
        ("a.ts", "let f = 'open.eq.true';\nf += ',owner.eq.' + req.query.owner;\ndb.or(`${f},x.eq.1`);\n"),
        ("a.py", "n = 1 if fast else request.args['n']\nrows = db.or_('n.eq.' + n)\n"),
        ("a.ts", "const at =\n  req.query.at;\ndb.or(`at.gt.${at}`);\n"),
        ("a.ts", "db.or(`n.eq.\"${req.query.q.replace(/[\\\\\"]/g, '\\\\$&') + req.query.n}\"`);\n"),
    ]);
}

#[test]
fn a_line_that_only_names_the_value_is_no_check() {
    assert_high_defects(&[
        (
            "a.ts",
            "const q = req.query.q;\nif (q !== '') track(q);\ndb.or(`name.eq.${q}`);\n",
        ),
        (
            "a.ts",
            "const q = req.query.q;\nif (LOGGED.includes(q)) log(q);\ndb.or(`name.eq.${q}`);\n",
        ),
        (
            "a.ts",
            "const q = req.query.q;\nconst isValid = q.length > 2;\ndb.or(`name.eq.${q}`);\n",
        ),
        (
            "a.ts",
            "const q = req.query.q;\nif (KNOWN.has(q)) {\n  count();\n}\ndb.or(`name.eq.${q}`);\n",
        ),
        (
            "a.ts",
            "const q = req.query.q;\nif (KNOWN.has(q)) return cached;\ndb.or(`name.eq.${q}`);\n",
        ),
        (
            "a.py",
            "q = request.args['q']\nif q in LOGGED:\n    log(q)\nrows = db.or_('name.eq.' + q)\n",
        ),
    ]);
}

#[test]
fn a_check_that_stops_other_values_leaves_the_place_open() {
    assert_open(&[
        ("a.ts", "const q = req.query.q;\nif (!KNOWN.has(q)) return bad();\ndb.or(`name.eq.${q}`);\n"),
        ("a.ts", "const q = req.query.q;\nif (!KNOWN.includes(q)) {\n  throw new Error('no');\n}\ndb.or(`name.eq.${q}`);\n"),
        ("a.ts", "const q = req.query.q;\nif (KNOWN.includes(q)) {\n  db.or(`name.eq.${q}`);\n}\n"),
        ("a.py", "q = request.args['q']\nif q not in KNOWN:\n    raise ValueError()\nrows = db.or_('name.eq.' + q)\n"),
        ("a.py", "q = request.args['q']\nif q in KNOWN:\n    rows = db.or_('name.eq.' + q)\n"),
        ("a.ts", "const id = req.params.id;\nif (!isUuid(id)) return bad();\ndb.or(`a.eq.${id}`);\n"),
    ]);
}

#[test]
fn a_name_that_says_escape_is_no_proof() {
    assert_high_defects(&[
        ("a.js", "const escapeLdap = (s) => s;\nclient.search(b, { filter: `(cn=${escapeLdap(req.body.name)})` });\n"),
        ("a.js", "import { escapeHtml } from './html';\nclient.search(b, { filter: `(cn=${escapeHtml(req.body.name)})` });\n"),
    ]);
    assert_open(&[(
        "a.js",
        "import { escapeFilter } from './ldap';\nclient.search(b, { filter: `(cn=${escapeFilter(req.body.name)})` });\n",
    )]);
}

#[test]
fn a_session_that_is_only_one_of_two_ways_is_no_proof() {
    for content in [
        "const user = req.body.user ?? (await sb.auth.getUser()).data.user;\ndb.or(`owner.eq.${user.id}`);\n",
        "const { user } = await auth();\ndb.or(`owner.eq.${user.id}`);\n",
    ] {
        let v = rows("a.ts", content);
        assert_eq!(v.len(), 1, "{content}");
        assert!(!v[0].message.contains("calls this correct"), "{content}");
    }
}

#[test]
fn user_input_in_sql_text_or_an_unnamed_filter_is_a_high_defect() {
    assert_high_defects(&[
        (
            "a.js",
            "db.query(`select * from t where n = '${req.query.n}'`);\n",
        ),
        (
            "a.js",
            "db.execute('delete from t where n = ' + req.body.n);\n",
        ),
        ("a.ts", "db.from('t').select().filter(`${req.query.f}`);\n"),
    ]);
}

#[test]
fn a_second_filter_on_the_line_is_read_too() {
    assert_high_defects(&[(
        "a.ts",
        "q = open ? db.or(`a.eq.${req.query.a}`) : db.or(`b.eq.${req.query.b}`);\n",
    )]);
    let v = rows(
        "a.ts",
        "q = open ? db.or(`a.eq.${1}`) : db.or(`b.eq.${req.query.b}`);\n",
    );
    assert!(v.iter().any(|r| r.grade == ViolationGrade::Defect), "{v:?}");
}

#[test]
fn a_replacement_that_leaves_the_separators_is_no_check() {
    assert_high_defects(&[
        (
            "a.ts",
            "db.or(`name.eq.${encodeURIComponent(req.query.q)}`);\n",
        ),
        (
            "a.ts",
            "db.or(`name.eq.${req.query.q.replace(/\\s+/g, ' ')}`);\n",
        ),
        (
            "a.ts",
            "db.or(`name.eq.\"${req.query.q.replace(/\"/g, '')}\"`);\n",
        ),
        (
            "a.ts",
            "db.or(`name.eq.${req.query.q.replaceAll(',', '')}`);\n",
        ),
        (
            "a.py",
            "q = re.sub(r'\\s+', ' ', request.args['q'])\nrows = db.or_('name.eq.' + q)\n",
        ),
    ]);
    assert_open(&[
        (
            "a.ts",
            "db.or(`name.eq.${req.query.q.replace(/[,()]/g, '')}`);\n",
        ),
        (
            "a.ts",
            "db.or(`name.eq.${req.query.q.replace(/[^a-z0-9]/gi, '')}`);\n",
        ),
        (
            "a.py",
            "q = re.sub(r'[^a-z]', '', request.args['q'])\nrows = db.or_('name.eq.' + q)\n",
        ),
    ]);
}

#[test]
fn input_from_a_loop_a_callback_or_a_second_declaration_is_followed() {
    assert_high_defects(&[
        ("a.ts", "let kind = 'a', term = req.query.term;\ndb.or(`title.eq.${term}`);\n"),
        ("a.ts", "for (const id of req.body.ids) {\n  db.or(`id.eq.${id}`);\n}\n"),
        ("a.ts", "for (const id of req.body.ids) db.or(`id.eq.${id}`);\n"),
        ("a.ts", "req.body.ids.map((id) => db.or(`id.eq.${id}`));\n"),
        ("a.ts", "const ids = req.body.ids;\nconst all = ids.map((id) => {\n  return db.or(`id.eq.${id}`);\n});\n"),
        ("a.ts", "(req.body.ids || []).forEach(id => db.or(`id.eq.${id}`));\n"),
        ("a.py", "for term in request.json['terms']:\n    db.or_('title.eq.' + term)\n"),
    ]);
    assert_open(&[
        (
            "a.ts",
            "const id = 5;\nitems.map((id) => db.or(`id.eq.${id}`));\n",
        ),
        (
            "a.ts",
            "const id = 5;\nconst find = (id) => db.or(`id.eq.${id}`);\n",
        ),
        (
            "a.ts",
            "for (const id of ids) {\n  db.or(`id.eq.${id}`);\n}\n",
        ),
    ]);
}
