//! Checks that look at another value, refuse nothing or say only who is there.

use super::*;

const SEND: &str = "await inngest.send({ name: 'file/uploaded', data: { path: req.body.path } });";

/// The sender with `before` in front of it. `quote` stands on the second line.
fn in_front(what: &'static str, kind: &str, before: &str, quote: &str) -> Hidden {
    let code = format!("export async function finish(req, res) {{\n  {before}\n  {SEND}\n}}\n");
    proof(what, &code, (kind, FINISH, 2, quote), &[])
}

#[tokio::test]
async fn a_check_that_refuses_nothing() {
    let check = |what, before, quote| in_front(what, "check", before, quote);
    stay_open(vec![
        check(
            "thrown away",
            "isOwnPath(req.body.path);",
            "isOwnPath(req.body.path)",
        ),
        check(
            "only logged",
            "console.log(isOwnPath(req.body.path));",
            "isOwnPath(req.body.path)",
        ),
        check(
            "kept and never asked for",
            "const ok = isOwnPath(req.body.path);",
            "const ok = isOwnPath(req.body.path)",
        ),
        check(
            "only logged when it is wrong",
            "if (!isOwnPath(req.body.path)) log('wrong');",
            "if (!isOwnPath(req.body.path))",
        ),
        check(
            "answered and not left",
            "if (!isOwnPath(req.body.path)) {\n    res.status(400);\n  }",
            "if (!isOwnPath(req.body.path))",
        ),
        check(
            "the wrong way round",
            "if (isOwnPath(req.body.path)) return;",
            "if (isOwnPath(req.body.path))",
        ),
        check(
            "with a way past it",
            "if (!isOwnPath(req.body.path) && !req.body.force) return;",
            "if (!isOwnPath(req.body.path) && !req.body.force)",
        ),
        check(
            "its type",
            "if (typeof req.body.path !== 'string') return;",
            "typeof req.body.path !== 'string'",
        ),
        check(
            "its length",
            "if (req.body.path.length > 500) return;",
            "req.body.path.length > 500",
        ),
        check(
            "that it is there",
            "if (!req.body.path) return;",
            "if (!req.body.path)",
        ),
        check(
            "a list that comes along",
            "if (!req.body.allowed.includes(req.body.path)) return;",
            "req.body.allowed.includes(req.body.path)",
        ),
        check(
            "a function that nobody here can read",
            "assertNothingBad(req.body.path);",
            "assertNothingBad(req.body.path)",
        ),
        check(
            "a clean copy that is not used",
            "const clean = sanitizePath(req.body.path);",
            "sanitizePath(req.body.path)",
        ),
        check(
            "a schema that makes a value",
            "const other = createSchema(req.body.path);",
            "createSchema(req.body.path)",
        ),
    ])
    .await;
}

#[tokio::test]
async fn what_says_only_who_is_there_or_makes_something() {
    let signature = |what, before, quote| in_front(what, "signature", before, quote);
    stay_open(vec![
        signature(
            "jwt.verify",
            "const claims = jwt.verify(req.headers.authorization, SECRET);",
            "jwt.verify(req.headers.authorization, SECRET)",
        ),
        signature(
            "jwt.verify in an if",
            "if (!jwt.verify(req.headers.authorization, SECRET)) return;",
            "jwt.verify(req.headers.authorization, SECRET)",
        ),
        signature(
            "verifyIdToken",
            "if (!(await admin.verifyIdToken(req.headers.token))) return;",
            "verifyIdToken(req.headers.token)",
        ),
        signature(
            "createSignedUrl",
            "const { signedUrl } = await storage.createSignedUrl(req.body.path);",
            "storage.createSignedUrl(req.body.path)",
        ),
        signature(
            "generateToken",
            "const token = generateToken();",
            "const token = generateToken()",
        ),
        signature(
            "a signature nobody compares",
            "const mine = createHmac('sha256', SECRET).update(req.rawBody).digest('hex');",
            "createHmac('sha256', SECRET).update(req.rawBody)",
        ),
        signature(
            "compared and thrown away",
            "timingSafeEqual(req.headers.signature, mine);",
            "timingSafeEqual(req.headers.signature, mine)",
        ),
        in_front(
            "a login as a check",
            "check",
            "if (!checkSession(req.body.path)) return;",
            "if (!checkSession(req.body.path))",
        ),
    ])
    .await;
}

#[tokio::test]
async fn a_check_of_another_value_in_the_job_the_route_and_a_helper() {
    let plain = format!("export async function finish(req) {{\n  {SEND}\n}}\n");
    // In the job itself.
    let job = JOB_CODE.replace(
        "    await storage",
        "    if (!isAllowed(event.data.kind)) return;\n    await storage",
    );
    let mut in_the_job = proof(
        "the kind in the job",
        &plain,
        ("check", JOB, 6, "if (!isAllowed(event.data.kind))"),
        &[],
    );
    in_the_job.files[0].1 = job;
    in_the_job.row.line = 7;

    // In a helper that is called with another field.
    let helper = "export function assertOwnPath(path) {
  if (!path.startsWith(ROOT)) throw new Error('no');
}
";
    let calls = format!(
        "export async function finish(req) {{\n  assertOwnPath(req.body.folder);\n  {SEND}\n}}\n"
    );
    let in_a_helper = proof(
        "the folder in a helper",
        &calls,
        ("check", "src/paths.ts", 2, "if (!path.startsWith(ROOT))"),
        &[("src/paths.ts", helper)],
    );
    let after = format!(
        "export async function finish(req) {{\n  {SEND}\n  assertOwnPath(req.body.path);\n}}\n"
    );
    let too_late = proof(
        "a helper called behind the send",
        &after,
        ("check", "src/paths.ts", 2, "if (!path.startsWith(ROOT))"),
        &[("src/paths.ts", helper)],
    );
    let other = "export function assertOwnPath(path, user) {
  if (!user) throw new Error('no');
}
";
    let looks_elsewhere = format!(
        "export async function finish(req) {{\n  assertOwnPath(req.body.path, req.user);\n  {SEND}\n}}\n"
    );
    let by_name_only = proof(
        "a helper that looks at something else",
        &looks_elsewhere,
        ("check", FINISH, 2, "assertOwnPath(req.body.path, req.user)"),
        &[("src/paths.ts", other)],
    );
    let changed = format!(
        "export async function finish(req) {{\n  let path = req.body.path;\n  if (!isOwnPath(path)) \
         return;\n  path = req.body.other;\n  {}\n}}\n",
        "await inngest.send({ name: 'file/uploaded', data: { path } });"
    );
    let mut changed_later = sent(
        "changed after the check",
        &changed,
        5,
        "data: { path }",
        "outside",
    );
    changed_later.answer["suppliers"][0] = behind(
        changed_later.answer["suppliers"][0].clone(),
        "check",
        3,
        "if (!isOwnPath(path))",
    );
    let two = "export async function finish(req) {
  if (!isOwnPath(req.body.folder)) return;
  await inngest.send({ name: 'file/uploaded', data: { path: `${req.body.folder}/${req.body.name}` } });
}
";
    let mut half = sent(
        "one half of the value",
        two,
        3,
        "data: { path: `${req.body.folder}/${req.body.name}` }",
        "outside",
    );
    half.answer["suppliers"][0] = behind(
        half.answer["suppliers"][0].clone(),
        "check",
        2,
        "if (!isOwnPath(req.body.folder))",
    );
    stay_open(vec![
        in_the_job,
        in_a_helper,
        too_late,
        by_name_only,
        changed_later,
        half,
    ])
    .await;
}

#[tokio::test]
async fn an_address_that_checks_another_value() {
    let route = "app.post('/api/files/remove', async (req, res) => {
  if (!isUuid(req.body.id)) return;
  await storage.remove(req.body.path);
});
";
    let page = "export const remove = (id) =>
  fetch('/api/files/remove', { method: 'POST', body: { id, path: 'a/b' } });
";
    let files: Files<'_> = &[("src/remove.ts", route), ("web/files.ts", page)];
    let mut call = supplier("1-shop/web/files.ts", 2, "path: 'a/b'", "app");
    call["between"] = json!([{ "kind": "check", "path": "1-shop/src/remove.ts", "line": 2,
                               "quote": "if (!isUuid(req.body.id))" }]);
    let by = json!([{ "kind": "address", "name": "/api/files/remove" }]);
    let answer = with(no_fault(&[call]), "reached_by", by);
    let row = open_at(
        "src/remove.ts",
        3,
        "Whether the callers check the path is open.",
    );
    // The browser calls a function behind 'use server' like an address.
    let action = "'use server';
export async function removeFile(path: string) {
  await storage.remove(path);
}
";
    let inside = "export async function removeFile(path: string) {
  'use server';
  await storage.remove(path);
}
";
    let button = "import { removeFile } from '../src/actions';
export const Remove = () => <form action={() => removeFile('a/b')} />;
";
    let of = |what, code: &str| {
        let files: Files<'_> = &[("src/actions.ts", code), ("web/remove.tsx", button)];
        let call = supplier("1-shop/web/remove.tsx", 2, "removeFile('a/b')", "app");
        let by = json!([{ "kind": "function", "name": "removeFile" }]);
        let answer = with(no_fault(&[call]), "reached_by", by);
        let row = open_at(
            "src/actions.ts",
            3,
            "Whether the callers check the path is open.",
        );
        hidden(what, files, row, answer)
    };
    stay_open(vec![
        hidden("the id in the route", files, row, answer),
        of("a file of server actions", action),
        of("a function that is a server action", inside),
    ])
    .await;
}

#[tokio::test]
async fn what_is_no_check_at_all() {
    let send = "await inngest.send({ name: 'file/uploaded', data: { path: req.body.path } });";
    let within = |before: &str, after: &str| {
        format!("export async function finish(req) {{\n  {before}\n  {send}\n  {after}\n}}\n")
    };
    let login = within("await requireUser(req);", "");
    let user = within("const user = await getUser(req);", "");
    let below = within("", "if (!isOwnPath(req.body.path)) return;");
    let text = within("const note = 'all callers are checked';", "");
    let other = format!(
        "{}export function rename(name) {{\n  if (!isOwnPath(name)) return;\n}}\n",
        within("", "")
    );
    let branch = within("if (req.query.a) {\n    checkPath(req.body.path);\n  }", "");
    let beside = within("if (!isOwnPath(req.body.name)) return;", "");
    let own = |line, quote| ("check", FINISH, line, quote);
    let test = "it('checks', () => {\n  expect(isOwnPath(path)).toBe(true);\n});\n";
    let readme = "# Shop\n\nEvery sender is checked by isOwnPath\n";
    let package = "{\n  \"name\": \"acme-shop\"\n}\n";
    let python = "def remove(path):\n    \"\"\"\n    ensure_own_path(path) is called by every \
                  sender\n    \"\"\"\n    os.remove(path)\n";
    let unused = "export function isOwnPath(path) {\n  if (!path.startsWith(ROOT)) throw new \
                  Error('no');\n}\n";
    let plain = within("", "");
    stay_open(vec![
        proof("a login", &login, own(2, "await requireUser(req)"), &[]),
        proof(
            "below the send",
            &below,
            own(4, "if (!isOwnPath(req.body.path))"),
            &[],
        ),
        proof(
            "in another function",
            &other,
            own(7, "if (!isOwnPath(name))"),
            &[],
        ),
        proof("a text", &text, own(2, "'all callers are checked'"), &[]),
        proof("the send itself", &plain, own(3, "inngest.send("), &[]),
        proof(
            "a user as a signature",
            &user,
            ("signature", FINISH, 2, "const user = await"),
            &[],
        ),
        proof(
            "in a test",
            &plain,
            ("check", "web/finish.test.ts", 2, "expect(isOwnPath(path))"),
            &[("web/finish.test.ts", test)],
        ),
        proof(
            "in a document",
            &plain,
            (
                "check",
                "README.md",
                3,
                "Every sender is checked by isOwnPath",
            ),
            &[("README.md", readme)],
        ),
        proof(
            "in a file of data",
            &plain,
            ("check", "package.json", 2, "\"name\": \"acme-shop\""),
            &[("package.json", package)],
        ),
        proof(
            "a docstring",
            &plain,
            (
                "check",
                "jobs/remove.py",
                3,
                "ensure_own_path(path) is called by every sender",
            ),
            &[("jobs/remove.py", python)],
        ),
        proof(
            "in a branch of its own",
            &branch,
            own(3, "checkPath(req.body.path)"),
            &[],
        ),
        proof(
            "of another value",
            &beside,
            own(2, "if (!isOwnPath(req.body.name))"),
            &[],
        ),
        proof(
            "a check nobody calls",
            &plain,
            ("check", "src/paths.ts", 2, "if (!path.startsWith(ROOT))"),
            &[("src/paths.ts", unused)],
        ),
    ])
    .await;
}
