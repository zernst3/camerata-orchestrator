//! What the rule text calls correct or leaves open is held, and unchecked user input in a filter
//! string is still a defect.

use super::*;

fn rows(path: &str, content: &str) -> Vec<ArchViolation> {
    let files = vec![(path.to_string(), content.to_string())];
    QueryGrammarInjectionChecker.check(&RepoView {
        spec: "test/repo",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    })
}

fn assert_all(grade: ViolationGrade, samples: &[(&str, &str)]) {
    for (path, content) in samples {
        let got: Vec<_> = rows(path, content).into_iter().map(|v| v.grade).collect();
        assert_eq!(got, vec![grade], "{path}:\n{content}");
    }
}

/// Each sample is one held row whose message holds `said`.
fn assert_held_saying(said: &str, samples: &[(&str, &str)]) {
    assert_all(ViolationGrade::Review, samples);
    for (path, content) in samples {
        let message = &rows(path, content)[0].message;
        assert!(message.contains(said), "{content}\n{message}");
    }
}

#[test]
fn values_that_cannot_change_the_filter_are_held_as_correct() {
    assert_held_saying(
        "The rule text calls this correct because",
        &[
            // The id of the verified session.
            ("a.ts", "const { data: { user } } = await supabase.auth.getUser();\nconst q = supabase.from('docs').select().or(`owner.eq.${user.id},public.eq.true`);\n"),
            ("a.ts", "const { data } = await supabase.auth.getUser();\nconst user = data.user;\nq.or(`owner.eq.${user.id},public.eq.true`);\n"),
            // Constants.
            ("a.ts", "const TEAM = 'support';\nq.or(`team.eq.${TEAM},public.eq.true`);\n"),
            // Numbers and dates.
            ("a.ts", "q.or(`price.gt.${Number(req.query.min)},free.eq.true`);\n"),
            ("a.ts", "const now = new Date().toISOString();\nq.or(`expires_at.is.null,expires_at.gt.${now}`);\n"),
            ("a.py", "limit = int(request.args['limit'])\nq = q.or_('n.lt.' + limit)\n"),
            // Double quotes with quotes and backslashes escaped.
            ("a.ts", "q.or(`name.eq.\"${req.query.q.replace(/[\\\\\"]/g, '\\\\$&')}\"`);\n"),
            // The escape function of an LDAP library.
            ("a.js", "import ldapEscape from 'ldap-escape';\nclient.search(base, { filter: `(uid=${ldapEscape.filterValue(req.body.user)})` }, cb);\n"),
        ],
    );
}

#[test]
fn sql_text_is_held_for_the_sql_rule() {
    assert_held_saying(
        "leaves SQL text to SEC-NO-RAW-SQL-CONCAT-1",
        &[
            (
                "a.ts",
                "await db.query(`SELECT * FROM orders WHERE id = ${orderId}`);\n",
            ),
            // The gate's check of the other rule does not read a value before the first clause.
            ("a.ts", "await db.query(`SELECT ${col} FROM orders`);\n"),
            (
                "a.ts",
                "await db.execute('SELECT * FROM orders WHERE id = ' + orderId);\n",
            ),
        ],
    );
}

#[test]
fn a_value_the_file_does_not_explain_is_held() {
    assert_all(
        ViolationGrade::Review,
        &[(
            "a.ts",
            "export function list(term: string) {\n  return q.or(`name.ilike.%${term}%`);\n}\n",
        )],
    );
    let v = rows("a.ts", "q.or(`name.ilike.%${term}%`);\n");
    assert!(v[0].message.contains("does not show"), "{}", v[0].message);
}

/// The rule text would call some of these correct. The check or the name is not read whole here, so
/// they keep the grade of an unchecked value.
#[test]
fn a_check_that_this_file_does_not_show_whole_is_a_defect() {
    assert_all(
        ViolationGrade::Defect,
        &[
            // Another function's variable of the same name may be what goes in.
            ("a.ts", "function a(req) {\n  const term = req.query.q;\n}\nfunction b(term) {\n  return q.or(`name.ilike.%${term}%`);\n}\n"),
            ("a.ts", "const id = req.query.id;\nif (!UUID.test(id)) return bad();\nq.or(`a.eq.${id},b.eq.${id}`);\n"),
            ("a.ts", "const { status } = Query.parse(req.query);\nq.or(`status.eq.${status},open.eq.true`);\n"),
            ("a.ts", "const status = req.query.status;\nif (!STATUSES.includes(status)) return bad();\nq.or(`status.eq.${status},open.eq.true`);\n"),
            ("a.ts", "q.or(`${COLUMNS[req.query.sort]}.eq.1`);\n"),
            ("a.ts", "const id = isUuid(req.query.id) ? req.query.id : null;\nq.or(`a.eq.${id}`);\n"),
            // The filter of another library.
            ("a.ts", "$('li').filter(`.${req.query.tab}`);\n"),
        ],
    );
}

#[test]
fn unchecked_user_input_is_a_defect() {
    assert_all(
        ViolationGrade::Defect,
        &[
            ("a.ts", "q.or(`name.ilike.%${req.query.q}%`);\n"),
            ("a.ts", "const { q } = await req.json();\ndb.or(`name.ilike.%${q}%`);\n"),
            ("a.ts", "const { searchParams } = new URL(req.url);\nconst term = searchParams.get('q') ?? '';\ndb.or(`name.ilike.%${term.trim()}%`);\n"),
            ("a.tsx", "const [search, setSearch] = useState('');\nconst load = () => db.or(`name.ilike.%${search}%`);\nreturn <input onChange={(e) => setSearch(e.target.value)} />;\n"),
            ("a.py", "term = request.args.get('q')\nrows = q.or_('name.ilike.' + term)\n"),
            ("app/api/items/[id]/route.ts", "db.or(`id.eq.${params.id},parent.eq.${params.id}`);\n"),
            ("a.js", "users.find({ $where: 'this.name == ' + req.body.name });\n"),
            ("a.js", "client.search(base, { filter: `(uid=${req.body.user})` }, cb);\n"),
        ],
    );
}

// Hostile: user input shaped to look like one of the harmless values.
#[test]
fn user_input_dressed_as_a_harmless_value_is_still_a_defect() {
    assert_all(
        ViolationGrade::Defect,
        &[
            // One harmless value beside it.
            ("a.ts", "const { data: { user } } = await supabase.auth.getUser();\nq.or(`owner.eq.${user.id},name.eq.${req.query.name}`);\n"),
            // An escaped text in front of it.
            ("a.ts", "q.or(`a.eq.\"${x.replace(/[\\\\\"]/g, '\\\\$&')}\",b.eq.${req.query.b}`);\n"),
            // A number only on one side.
            ("a.ts", "q.or(`n.eq.${req.query.n || 1}`);\n"),
            // The name of a constant and the name of the session's user.
            ("a.ts", "const TEAM = req.query.team;\nq.or(`team.eq.${TEAM},public.eq.true`);\n"),
            ("a.ts", "const user = req.body;\nq.or(`owner.eq.${user.id},public.eq.true`);\n"),
            // Escaped with no quotes around it, for a comma still ends the value.
            ("a.ts", "q.or(`name.eq.${String(req.query.q)}`);\n"),
            // The word of an input source inside a harmless-looking chain.
            ("a.ts", "q.or(`name.eq.${decodeURIComponent(req.query.q).trim().toLowerCase()}`);\n"),
        ],
    );
}

// Hostile: what can't be accused with certainty must at least never be silent.
#[test]
fn an_escape_that_may_not_escape_is_never_silent() {
    for (path, content) in [
        ("a.ts", "q.or(`name.eq.${Number(1) && req.query.q}`);\n"),
        ("a.ts", "q.or(`name.eq.${req.query.q.replace(/[\\\\\"]/g, '\\\\$&')}`);\n"),
        ("a.js", "const ldapEscape = (v) => v;\nclient.search(b, { filter: `(uid=${ldapEscape(req.body.user)})` }, cb);\n"),
        ("a.ts", "let now = new Date().toISOString();\nnow = req.query.now;\nq.or(`at.gt.${now}`);\n"),
        ("a.ts", "q.or(`at.gt.${req.query.at || new Date().toISOString()}`);\n"),
        ("a.ts", "const user = await loadUser(req.body);\nq.or(`owner.eq.${user.id}`);\n"),
    ] {
        let v = rows(path, content);
        assert_eq!(v.len(), 1, "{content}");
        assert!(!v[0].message.contains("calls this correct"), "{content}");
    }
}

#[test]
fn every_row_is_high_because_one_file_does_not_show_what_limits_the_rows() {
    for hit in [
        "q.or(`name.ilike.%${req.query.q}%`);\n",
        "q.or(`reset_token.eq.${req.query.t}`);\n",
    ] {
        assert_eq!(rows("a.ts", hit)[0].severity, SEVERITY_HIGH);
    }
}

/// The name of a library's function can be the project's own.
#[test]
fn a_session_read_by_a_name_that_anyone_can_give_is_not_verified() {
    let used = "export async function GET(req) {\n  const session = await getServerSession(req);\n  return supabase.from('t').select().or(`owner.eq.${session.user.id},open.eq.true`);\n}\n";
    for first in [
        "function getServerSession(req) { return jwtDecode(req.cookies.token); }\n",
        "import { getServerSession } from './session';\n",
        "const getServerSession = (r) => r.query;\n",
        "import { getServerSession } from 'next-auth';\n",
    ] {
        let code = format!("{first}{used}");
        for row in rows("a.ts", &code) {
            assert!(
                !row.message.contains("calls this correct"),
                "{code}{}",
                row.message
            );
        }
        assert_eq!(rows("a.ts", &code).len(), 1, "{code}");
    }
}
