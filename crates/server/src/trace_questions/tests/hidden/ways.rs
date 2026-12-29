//! Places that the answer says nothing about, and ways into the code that it never looked at.

use super::*;

#[tokio::test]
async fn a_question_about_callers_that_is_answered_with_code() {
    let helper = "export function removeFile(path: string) {
  return fs.unlink(path);
}
";
    let route = "import { removeFile } from './paths';
export const POST = (req) => removeFile(req.body.path);
";
    let of = |what, open: &str, path: &str, line: usize| {
        let files: Files<'_> = &[("src/paths.ts", helper), ("src/route.ts", route)];
        let answer = json!({
            "n": 1, "asks": "code", "value": "the path", "answer": "no_fault",
            "reached_by": [{ "kind": "function", "name": "removeFile" }],
            "shown_by": [{ "path": "1-shop/src/paths.ts", "line": 2, "quote": "fs.unlink(path)" }],
            "why": "the helper only removes the file it is given",
        });
        hidden(what, files, open_at(path, line, open), answer)
    };
    let own = "src/paths.ts";
    stay_open(vec![
        of(
            "can get",
            "Whether removeFile can get a path with two dots is not settled.",
            own,
            2,
        ),
        of(
            "was checked",
            "Whether the path in removeFile was checked is not settled.",
            own,
            2,
        ),
        of(
            "only removes",
            "Whether removeFile only removes files of the shop is not settled.",
            own,
            2,
        ),
        of(
            "in the route",
            "Whether removeFile looks at the path is not settled.",
            "src/route.ts",
            2,
        ),
    ])
    .await;
}

/// The first place of the question is the job. The answer has a tie for the second and clears both.
async fn second_place(
    what: &str,
    path: &str,
    code: &str,
    line: usize,
    tie: Value,
    more: Files<'_>,
) {
    let stored = "export async function finish(id) {
  const row = await db.files.find(id);
  await inngest.send({ name: 'file/uploaded', data: { path: row.order_number } });
}
";
    let job = if path == JOB { code } else { JOB_CODE };
    let mut files = vec![(JOB, job), (FINISH, stored)];
    if path != JOB {
        files.push((path, code));
    }
    files.extend(more);
    let quote = "data: { path: row.order_number }";
    let answer = no_fault(&[supplier(ROOM_FINISH, 3, quote, "app")]);
    let answer = with(answer, "ties", tie);
    let mut second = open_row();
    second.path = path.to_string();
    second.line = line;
    let after = run(&files, vec![open_row(), second.clone()], says(&[answer])).await;
    assert_eq!(after.discarded.len(), 1, "{what}: {:?}", after.lines);
    assert_eq!(after.findings, [second], "{what}");
}

#[tokio::test]
async fn an_answer_clears_only_the_place_it_followed() {
    let folder = "export async function emptyFolder(orderNumber) {
  await storage.empty(orderNumber);
}
";
    let calls = "import { emptyFolder } from './folder';
export const POST = (req) => emptyFolder(req.body.n);
";
    let tie = json!([{ "place": 2, "name": "orderNumber", "line": 1, "how": "the same number",
                       "quote": "emptyFolder(orderNumber)" }]);
    let more: Files<'_> = &[("src/empty.ts", calls)];
    second_place(
        "tied by a field",
        "src/folder.ts",
        folder,
        2,
        tie.clone(),
        more,
    )
    .await;
    let named = "// Runs beside file/uploaded.
export async function wipe(place) {
  await storage.remove(place);
}
";
    let calls = "import { wipe } from './wipe';\nexport const POST = (req) => wipe(req.body.n);\n";
    let more: Files<'_> = &[("src/w.ts", calls)];
    second_place("the name in a comment", "src/wipe.ts", named, 3, tie, more).await;

    let beside = format!(
        "{JOB_CODE}export async function sweep(place) {{\n  await storage.remove(place);\n}}\n"
    );
    let calls = "import { sweep } from './jobs/clean';
export const POST = (req) => sweep(req.body.place);
";
    let more: Files<'_> = &[("src/sweep.ts", calls)];
    let none = json!([]);
    second_place("beside the job", JOB, &beside, 10, none.clone(), more).await;
    let route = format!(
        "{JOB_CODE}export const POST = async (req) => {{\n  await storage.remove(req.body.place);\n}};\n"
    );
    second_place("a route beside the job", JOB, &route, 10, none, &[]).await;
}

/// `removeFile` is called with a stored path, and `more` hands it on.
fn handed_on(what: &'static str, code: &str) -> Hidden {
    let helper = "export function removeFile(path) {
  return fs.unlink(path);
}
";
    let good = "import { removeFile } from './paths';
export const drop = async (id) => removeFile((await db.files.find(id)).path);
";
    let files: Files<'_> = &[
        ("src/paths.ts", helper),
        ("src/a.ts", good),
        ("src/b.ts", code),
    ];
    let quote = "removeFile((await db.files.find(id)).path)";
    let first = supplier("1-shop/src/a.ts", 2, quote, "app");
    let by = json!([{ "kind": "function", "name": "removeFile" }]);
    let answer = with(no_fault(&[first]), "reached_by", by);
    let passed = json!([{ "path": "1-shop/src/b.ts", "line": 2, "why": "only a table" }]);
    let row = open_at(
        "src/paths.ts",
        2,
        "Whether the callers check the path is open.",
    );
    hidden(what, files, row, with(answer, "not_suppliers", passed))
}

#[tokio::test]
async fn a_function_that_is_handed_on() {
    let import = "import { removeFile } from './paths';\n";
    let of = |what, code: &str| handed_on(what, &format!("{import}{code}"));
    stay_open(vec![
        of(
            "in a table",
            "export const does = { wipe: removeFile };\nexport const run = (req) => \
             does[req.body.kind](req.body.path);\n",
        ),
        of("in a list", "export const steps = [removeFile];\n"),
        of("to a call", "register(removeFile);\n"),
        of("as a handler", "router.post('/files', removeFile);\n"),
        of(
            "to a loop",
            "export const run = (req) => req.body.paths.forEach(removeFile);\n",
        ),
        of(
            "called beside a safe call",
            "export const b = (r, q) => (r ? removeFile('a') : removeFile(q.body.path));\n",
        ),
    ])
    .await;
}

#[tokio::test]
async fn a_function_under_another_name() {
    let helper = "export function removeFile(path: string) {
  return fs.unlink(path);
}
";
    let good = "import { removeFile } from './paths';
export const drop = async (id) => removeFile((await db.files.find(id)).path);
";
    let first = supplier(
        "1-shop/src/a.ts",
        2,
        "removeFile((await db.files.find(id)).path)",
        "app",
    );
    let by = json!([{ "kind": "function", "name": "removeFile" }]);
    let answer = with(no_fault(&[first]), "reached_by", by);
    let row = || {
        open_at(
            "src/paths.ts",
            2,
            "Whether the callers check the path is not settled.",
        )
    };
    let of = |what, more: Files<'_>| {
        let mut files = vec![("src/paths.ts", helper), ("src/a.ts", good)];
        files.extend(more);
        hidden(what, &files, row(), answer.clone())
    };
    let wipe = "import { removeFile as wipe } from './paths';
export const b = (req) => wipe(req.query.path);
";
    let index = "export { removeFile as wipe } from './paths';\n";
    let from_index = "import { wipe } from './index';
export const b = (req) => wipe(req.query.path);
";
    stay_open(vec![
        of("brought in under another name", &[("src/b.ts", wipe)]),
        of(
            "handed out under another name",
            &[("src/index.ts", index), ("src/b.ts", from_index)],
        ),
    ])
    .await;
}

#[tokio::test]
async fn a_way_back_that_starts_where_the_agent_likes() {
    let job = "import { inngest } from '../client';
const wipe = (path) => storage.remove(path);
export const clean = inngest.createFunction(
  { id: 'clean' },
  { event: 'file/uploaded' },
  async ({ event }) => { const path = pick(event); await wipe(path); },
);
";
    let files: Files<'_> = &[(JOB, job), ("web/again.ts", UNSAFE_CODE)];
    let only = supplier(&format!("1-shop/{JOB}"), 6, "await wipe(path)", "app");
    let by = json!([{ "kind": "function", "name": "wipe" }]);
    let answer = with(no_fault(&[only]), "reached_by", by);
    let row = || {
        open_at(
            JOB,
            6,
            "Whether anybody can choose the path is not settled.",
        )
    };
    stay_open(vec![hidden(
        "the event is never looked at",
        files,
        row(),
        answer,
    )])
    .await;
}
