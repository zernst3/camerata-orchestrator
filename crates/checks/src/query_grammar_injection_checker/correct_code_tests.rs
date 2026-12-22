//! What the rule text calls correct is quiet, what it leaves open is held, and unchecked user
//! input in a filter string is still a defect.

use super::*;
use crate::arch_checker::SEVERITY_MEDIUM;

fn rows(path: &str, content: &str) -> Vec<ArchViolation> {
    let files = vec![(path.to_string(), content.to_string())];
    QueryGrammarInjectionChecker.check(&RepoView {
        spec: "test/repo",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    })
}

fn assert_all(grade: Option<ViolationGrade>, samples: &[(&str, &str)]) {
    for (path, content) in samples {
        let got: Vec<_> = rows(path, content).into_iter().map(|v| v.grade).collect();
        assert_eq!(
            got,
            grade.into_iter().collect::<Vec<_>>(),
            "{path}:\n{content}"
        );
    }
}

#[test]
fn values_that_cannot_change_the_filter_are_quiet() {
    assert_all(
        None,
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
            ("a.js", "client.search(base, { filter: `(uid=${ldapEscape.filterValue(req.body.user)})` }, cb);\n"),
        ],
    );
}

#[test]
fn sql_text_belongs_to_the_sql_rule() {
    assert_all(
        None,
        &[
            (
                "a.ts",
                "await db.query(`SELECT * FROM orders WHERE id = ${orderId}`);\n",
            ),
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
        Some(ViolationGrade::Review),
        &[
            ("a.ts", "export function list(term: string) {\n  return q.or(`name.ilike.%${term}%`);\n}\n"),
            // Another function's variable of the same name is not this one.
            ("a.ts", "function a(req) {\n  const term = req.query.q;\n}\nfunction b(term) {\n  return q.or(`name.ilike.%${term}%`);\n}\n"),
            ("a.ts", "const id = req.query.id;\nif (!UUID.test(id)) return bad();\nq.or(`a.eq.${id},b.eq.${id}`);\n"),
            ("a.ts", "const { status } = Query.parse(req.query);\nq.or(`status.eq.${status},open.eq.true`);\n"),
            ("a.ts", "const status = req.query.status;\nif (!STATUSES.includes(status)) return bad();\nq.or(`status.eq.${status},open.eq.true`);\n"),
            // The filter of another library.
            ("a.ts", "$('li').filter(`.${req.query.tab}`);\n"),
        ],
    );
    let v = rows("a.ts", "q.or(`name.ilike.%${term}%`);\n");
    assert!(v[0].message.contains("does not show"), "{}", v[0].message);
}

#[test]
fn unchecked_user_input_is_a_defect() {
    assert_all(
        Some(ViolationGrade::Defect),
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
        Some(ViolationGrade::Defect),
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
        assert_eq!(rows(path, content).len(), 1, "{content}");
    }
}

#[test]
fn the_severity_follows_what_the_condition_reaches() {
    let hit = "q.or(`name.ilike.%${req.query.q}%`);\n";
    assert_eq!(rows("a.ts", hit)[0].severity, SEVERITY_MEDIUM);
    let service =
        format!("const q = createClient(URL, process.env.SUPABASE_SERVICE_ROLE_KEY);\n{hit}");
    assert_eq!(rows("a.ts", &service)[0].severity, SEVERITY_HIGH);
    let token = "q.or(`reset_token.eq.${req.query.t}`);\n";
    assert_eq!(rows("a.ts", token)[0].severity, SEVERITY_HIGH);
}
