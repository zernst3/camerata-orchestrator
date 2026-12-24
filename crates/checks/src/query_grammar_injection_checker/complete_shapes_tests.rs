//! A value is called safe only when a check, a replacement or its origin is read whole. Every
//! other value keeps the grade of an unchecked one, whatever the names around it say.

use super::*;

fn rows(path: &str, content: &str) -> Vec<ArchViolation> {
    let files = vec![(path.to_string(), content.to_string())];
    QueryGrammarInjectionChecker.check(&RepoView {
        spec: "test/repo",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    })
}

/// `defect`, `correct` or `open`, for the only row of a file.
fn said(path: &str, content: &str) -> &'static str {
    let v = rows(path, content);
    assert_eq!(v.len(), 1, "{content}");
    assert_eq!(v[0].severity, SEVERITY_HIGH, "{content}");
    if v[0].grade == ViolationGrade::Defect {
        "defect"
    } else if v[0].message.contains("calls this correct") {
        "correct"
    } else {
        "open"
    }
}

/// All samples that are not judged as `expected`, so one run shows every one of them.
fn assert_said(expected: &str, samples: &[(&str, String)]) {
    let wrong: Vec<String> = samples
        .iter()
        .map(|(path, content)| (said(path, content), path, content))
        .filter(|(got, ..)| *got != expected)
        .map(|(got, path, content)| format!("{got}: {path}\n{content}"))
        .collect();
    assert!(wrong.is_empty(), "not {expected}:\n{}", wrong.join("\n"));
}

/// A route that filters by `q` after `lines`.
fn route(lines: &str) -> (&'static str, String) {
    let filter = "const { data } = await sb.from('t').select().or(`name.ilike.%${q}%`);\n";
    ("a/route.ts", format!("{lines}{filter}"))
}

/// The same in Python.
fn view(lines: &str) -> (&'static str, String) {
    ("a.py", format!("{lines}rows = sb.or_('name.eq.' + q)\n"))
}

const Q: &str = "const q = req.query.q;\n";

#[test]
fn a_check_that_lets_other_characters_through_is_no_check() {
    let after = |check: &str| route(&format!("{Q}{check}\n"));
    assert_said(
        "defect",
        &[
            after(r"if (!/\S/.test(q)) return [];"),
            after("if (!/[a-z]/i.test(q)) return [];"),
            after("if (!cache.has(q)) return load();"),
            after("if (!title.includes(q)) return [];"),
            after("assert(q);"),
            after("z.string().parse(q);"),
            route("const q = z.string().parse(req.query.q);\n"),
            route("const { q } = z.object({ q: z.string() }).parse(req.query);\n"),
            // Relatives: a pattern open at one end, on every line, or with a second way.
            after("if (!/^[a-z]+/.test(q)) return [];"),
            after("if (!/^[a-z]+$/m.test(q)) return [];"),
            after("if (!/^[a-z]+|.+$/.test(q)) return [];"),
            after("if (!/^[^ ]+$/.test(q)) return [];"),
            after("if (!/^[ -~]+$/.test(q)) return [];"),
            after("if (!/^[a-z,]+$/.test(q)) return [];"),
            after(r"if (!/^[\w\W]+$/.test(q)) return [];"),
            after("if (!NAME.test(q)) return [];"),
            route("const NAME = /^[a-z]+/;\nconst q = req.query.q;\nif (!NAME.test(q)) return [];\n"),
            route("const NAME = new RegExp(req.query.r);\nconst q = req.query.q;\nif (!NAME.test(q)) return [];\n"),
            after(r"if (!/^[a-z]+\.[a-z(]+$/.test(q)) return [];"),
            after("if (!/^[a-z]{,3}$/.test(q)) return [];"),
            after("if (!/^[A-z]+$/.test(q)) return [];"),
            after("try {\n  if (!/^[a-z]+$/.test(q)) throw new Error();\n} catch {}"),
            after("if (/^[a-z]+$/.test(q)) return [];"),
            after("if (!/^[a-z]+$/.test(q.trim())) return [];"),
            after("if (!/^[a-z]+$/.test(p)) return [];"),
            after("if (!isValidName(q)) return [];"),
            // The check does not stop, or not on every way.
            after("if (!/^[a-z]+$/.test(q)) log('return');"),
            after("if (!/^[a-z]+$/.test(q)) {\n  if (strict) {\n    return [];\n  }\n}"),
            after("if (!/^[a-z]+$/.test(q)) returned = true;"),
            after("if (strict) {\n  if (!/^[a-z]+$/.test(q)) return [];\n}"),
            after("if (strict) {\nif (!/^[a-z]+$/.test(q)) return [];\n}"),
            after("if (!/^[a-z]+$/.test(q) && strict) return [];"),
            // Another value than the one that was checked.
            route("let q = req.query.q;\nif (!/^[a-z]+$/.test(q)) return [];\nq = req.query.p;\n"),
            route("let q = req.query.q;\nif (!/^[a-z]+$/.test(q)) return [];\n({\n  q,\n} = req.body);\n"),
            view("q = request.args['q']\nif not re.match(r'^[a-z]+$', q):\n    abort(400)\n"),
            view("q = request.args['q']\nif not re.fullmatch(r'.+', q):\n    raise ValueError()\n"),
        ],
    );
}

#[test]
fn a_list_that_is_not_fixed_in_the_file_is_no_check() {
    let after = |lines: &str| route(&format!("{lines}\n{Q}if (!LIST.includes(q)) return [];\n"));
    assert_said(
        "defect",
        &[
            after(""),
            after("import { LIST } from './list';"),
            after("const LIST = req.body.names;"),
            after("const LIST = 'name,date';"),
            after("const LIST = ['name', req.query.other];"),
            after("const LIST = ['name', ...more];"),
            after("const LIST = ['name'];\nLIST.push(req.query.q);"),
            after("const LIST = ['name'];\nfill(LIST);"),
            after("let LIST = ['name'];\nLIST = more;"),
            view("q = request.args['q']\nif q not in KNOWN:\n    raise ValueError()\n"),
            view("KNOWN = ['a']\nKNOWN += request.args.getlist('k')\nq = request.args['q']\nif q not in KNOWN:\n    raise ValueError()\n"),
        ],
    );
}

#[test]
fn a_replacement_that_leaves_other_characters_is_no_cleaning() {
    let cleaned = |call: &str| route(&format!("const q = req.query.q{call};\n"));
    assert_said(
        "defect",
        &[
            cleaned(r".replace(/[^\x00-\x7F]/g, '')"),
            cleaned(r".replace(/\W+$/, '')"),
            // Relatives: once, with something put in, or something said after it.
            cleaned(".replace(/[^a-z]/, '')"),
            cleaned(".replace(/[^a-z]/g, ',')"),
            cleaned(".replace(/[^a-z]/g, '').concat(req.query.p)"),
            cleaned(".replace(/[^a-z,]/g, '')"),
            cleaned(".replace(/[,()]/g, '')"),
            cleaned(".replace(/^[^a-z]/g, '')"),
            view("q = re.sub(r'\\W+$', '', request.args['q'])\n"),
            view("q = re.sub(r'[^a-z]', '', request.args['q'], 1)\n"),
        ],
    );
}

#[test]
fn a_value_that_is_not_read_whole_is_no_plain_parameter() {
    let session = "const { data: { user } } = await sb.auth.getUser();\n";
    let with = |lines: &str, value: &str| {
        (
            "a/route.ts",
            format!("{lines}sb.from('t').or(`org.eq.${{{value}}}`);\n"),
        )
    };
    assert_said(
        "defect",
        &[
            route("const form = await request.formData();\nconst q = form.get('q');\n"),
            route("const { q } = getQuery(event);\n"),
            route("const { q } = await readBody(event);\n"),
            route("const q = router.query.q;\n"),
            route("const { q } = c.req.valid('query');\n"),
            route("const { query } = req;\nconst q = query.q;\n"),
            with(session, "user.user_metadata.org"),
            (
                "a/route.ts",
                "const s = async (q = location.search) => sb.from('t').select().or(`name.ilike.%${q}%`);\n".into(),
            ),
            route("const Number = (x) => x;\nconst q = Number(req.query.q);\n"),
            route("import { parseInt } from './text';\nconst q = parseInt(req.query.q);\n"),
            // Relatives: a reader nobody has listed, and a binding over several lines.
            route("const q = await readUntrusted();\n"),
            route("const {\n  q,\n} = req.query;\n"),
            route("const [q] = useQueryState('q');\n"),
            route("const { q } = props;\n"),
            route("const q = req.query.q; log(q);\n"),
            route("const q = 'a'\n  + req.query.q\n"),
            route("const q = 'a' // first\n\n  + req.query.q\n"),
            route("const q = fast\n  ? 'a'\n  : req.query.q;\n"),
            ("a.ts", "const q = req.query.q; db.or(`name.eq.${q}`);\n".to_string()),
            ("a.py", "q, page = load()\ndb.or_('name.eq.' + q)\n".to_string()),
            (
                "a.ts",
                "const q = 'a';\nfunction f(req) {\n  const {\n    q,\n  } = req.query;\n  db.or(`name.eq.${q}`);\n}\n"
                    .to_string(),
            ),
            // The user may write the metadata of the session.
            with(session, "user.user_metadata.id"),
            with(
                "const { data: { user: { user_metadata } } } = await sb.auth.getUser();\n",
                "user_metadata.id",
            ),
            with(
                "const user = (await sb.auth.getUser()).data.user.user_metadata;\n",
                "user.id",
            ),
            with(&format!("{session}Object.assign(user, req.body);\n"), "user.id"),
            // A constant that something else sets as well.
            with("let team = 'a';\nfor (team of req.body.teams) log(team);\n", "team"),
            (
                "a.ts",
                "const TEAM = 'a';\nfunction list({\n  TEAM,\n}) {\n  db.or(`team.eq.${TEAM}`);\n}\n"
                    .to_string(),
            ),
        ],
    );
}

#[test]
fn a_parameter_whose_origin_the_file_shows_is_not_open() {
    let body = "  return db.or(`name.eq.${term}`);\n}";
    assert_said(
        "defect",
        &[
            ("a.ts", format!("socket.on('search', (term) => {{\n{body});\n")),
            ("a.ts", format!("const find = debounce((term) => {{\n{body});\n")),
            ("a.ts", format!("function find(term) {{\n{body}\napp.get('/', (req) => find(req.query.q));\n")),
            ("a.ts", format!("function find(term) {{\n{body}\nsocket.on('search', find);\n")),
            ("a.ts", format!("'use server';\nexport async function find(term: string) {{\n{body}\n")),
            ("a.ts", format!("class A {{\n  @Get()\n  find(@Query('q') term: string) {{\n  {body}\n}}\n")),
            ("a.ts", format!("Meteor.methods({{\n  find(term) {{\n  {body},\n}});\n")),
            ("a.ts", format!("export default {{\n  find(term) {{\n  {body},\n}};\n")),
            ("a.ts", format!("class Api extends WorkerEntrypoint {{\n  find(term) {{\n  {body}\n}}\n")),
            ("a.py", "class Search(MethodView):\n    def get(self, term):\n        return db.or_('name.eq.' + term)\n".to_string()),
            ("a.ts", format!("function find({{ term }}) {{\n{body}\n")),
            ("a.ts", format!("function find(term) {{\n  if (fast) {{\n    term = req.query.q;\n  }}\n{body}\n")),
            ("a.py", "@app.get(\n    '/search',\n)\ndef find(term: str):\n    return db.or_('name.eq.' + term)\n".to_string()),
            ("a.py", "@app.get('/search')\ndef find(term: str):\n    return db.or_('name.eq.' + term)\n".to_string()),
        ],
    );
}

#[test]
fn a_parameter_or_an_import_that_the_file_says_nothing_about_is_open() {
    let body = "  return db.or(`name.eq.${term}`);\n}";
    assert_said(
        "open",
        &[
            ("a.ts", format!("export function find(term: string) {{\n{body}\n")),
            ("a.ts", format!("export const find = async (term?: string, limit = 5) => {{\n{body};\n")),
            ("a.ts", format!("export async function find(\n  term: string,\n) {{\n{body}\n")),
            ("a.ts", format!("export class Store {{\n  async find(term: string): Promise<Row[]> {{\n  {body}\n}}\n")),
            ("a.ts", "export function find(ids: string[]) {\n  for (const id of ids) {\n    db.or(`id.eq.${id}`);\n  }\n}\n".to_string()),
            ("a.ts", "export function find(term: string) {\n  const like = `%${term}%`;\n  return db.or(`name.ilike.${like}`);\n}\n".to_string()),
            ("a.py", "def find(term: str):\n    return db.or_('name.eq.' + term)\n".to_string()),
            ("a.js", format!("function find(term) {{\n{body}\nmodule.exports = {{ find }};\n")),
            ("a.ts", "import { OWNER } from './config';\ndb.or(`owner.eq.${OWNER}`);\n".to_string()),
        ],
    );
}

#[test]
fn a_check_or_a_replacement_that_is_read_whole_is_held_as_correct() {
    let after = |lines: &str| route(&format!("{Q}{lines}\n"));
    let uuid = "/^[0-9a-f]{8}-[0-9a-f]{4}-[1-5][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i";
    assert_said(
        "correct",
        &[
            after("if (!/^[A-Za-z0-9_-]+$/.test(q)) return [];"),
            after(r"if (!/^\w{1,40}$/.test(q)) throw new Error('no');"),
            after(&format!("if (!{uuid}.test(q)) return bad();")),
            after("if (!/^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(q)) {\n  log(q);\n  return bad();\n}"),
            route(&format!("const UUID = {uuid};\n{Q}if (!UUID.test(q)) return bad();\n")),
            route(&format!("const LIST = ['name', 'date'];\n{Q}if (!LIST.includes(q)) return bad();\n")),
            route(&format!("const LIST = new Set([\n  'name',\n  'date',\n]);\n{Q}if (!LIST.has(q)) return bad();\n")),
            route(&format!("const LIST = ['name', 'date'] as const;\ntype Name = (typeof LIST)[number];\n{Q}if (!LIST.includes(q)) return bad();\n")),
            route("const q = req.query.q.replace(/[^a-z0-9]/gi, '');\n"),
            ("a.ts", "db.or(`name.eq.${req.query.q.replace(/[^a-z0-9]/gi, '')}`);\n".to_string()),
            (
                "a.ts",
                "function a() {\n  const n = Number(x);\n  db.or(`a.eq.${n}`);\n}\nfunction b(n) {\n  log(n);\n}\n".to_string(),
            ),
            view("q = request.args['q']\nif not re.fullmatch(r'[a-z]+', q):\n    raise ValueError()\n"),
            view("KNOWN = ('a', 'b')\nq = request.args['q']\nif q not in KNOWN:\n    raise ValueError()\n"),
            view("q = re.sub(r'[^a-z]', '', request.args['q'])\n"),
            (
                "a.ts",
                "function find(id) {\n  if (!/^[0-9]+$/.test(id)) return [];\n  return db.or(`id.eq.${id}`);\n}\nfind(req.query.id);\n".to_string(),
            ),
        ],
    );
}

#[test]
fn an_escape_for_another_place_of_ldap_is_no_escape() {
    let search = |import: &str, call: &str| {
        (
            "a.js",
            format!(
                "{import}\nclient.search(b, {{ filter: `(cn=${{{call}(req.body.name)}})` }});\n"
            ),
        )
    };
    assert_said(
        "defect",
        &[
            search("import { escapeDN } from 'ldapts';", "escapeDN"),
            search("import { escapeFilter } from './ldap';", "escapeFilter"),
        ],
    );
}

/// The row says what is known: nobody showed that the value is user input.
#[test]
fn a_defect_does_not_claim_more_than_the_file_shows() {
    let (path, content) = route("const q = await load();\n");
    let message = &rows(path, &content)[0].message;
    assert!(!message.contains("User input goes into"), "{message}");
    assert!(message.contains("nothing in this file"), "{message}");
}
