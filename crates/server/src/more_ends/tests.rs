//! Each switch gives its own lines and nothing else, and nothing here reaches the report.
#![allow(clippy::unwrap_used)]

use std::collections::HashMap;
use std::path::Path;

use async_trait::async_trait;

use super::*;
use crate::cost_cap::RunControls;
use crate::llm::{BackendResolution, LlmPort, LlmRequest, LlmResponse};
use crate::onboard::files::read_local_repo_files;
use crate::onboard::ScanReport;

const ALL: MoreEnds = MoreEnds {
    messages: true,
    settings: true,
    schedules: true,
    ai_tools: true,
    stored_data: true,
};

/// A made-up shop with one fault for each comparison: `send-receipt` is received under a name with
/// a mistake in it, the example file writes a setting with another name, the schedule calls a route
/// that takes only POST, the model is told `orderId` and the code reads `id`, and the basket is
/// written and the cart is read.
const SHOP: &[(&str, &str)] = &[
    ("package.json", "{\"dependencies\":{\"next\":\"16\",\"bullmq\":\"5\"}}\n"),
    (
        "vercel.json",
        "{\n  \"crons\": [\n    { \"path\": \"/api/cron/carts\", \"schedule\": \"0 3 * * *\" }\n  ]\n}\n",
    ),
    (".env.example", "SHOP_URL=\nMAIL_API_KEY=\n"),
    (
        "app/api/cron/carts/route.ts",
        "export async function POST() { return Response.json({}); }\n",
    ),
    (
        "src/mail.ts",
        "go(process.env.SHOP_URL!);\nmail(process.env.MAIL_KEY!);\n",
    ),
    (
        "src/send.ts",
        "import { Queue } from \"bullmq\";\nconst mail = new Queue(\"mail\");\nexport const go = () => mail.add(\"send-receipt\", {});\n",
    ),
    (
        "src/work.ts",
        "import { Worker } from \"bullmq\";\nnew Worker(\"mail\", async (job) => {\n  if (job.name === \"send-reciept\") await receipt(job.data);\n});\n",
    ),
    (
        "src/chat.ts",
        "import OpenAI from \"openai\";\nconst client = new OpenAI();\nconst tools = [{ type: \"function\", function: { name: \"get_order\", parameters: { type: \"object\", properties: { orderId: { type: \"string\" } }, required: [\"orderId\"] } } }];\nconst handlers = { get_order: ({ id }) => load(id) };\nexport async function answer(messages) {\n  const res = await client.chat.completions.create({ model: \"m\", messages, tools });\n  for (const call of res.choices[0].message.tool_calls ?? []) await handlers[call.function.name](JSON.parse(call.function.arguments));\n}\n",
    ),
    (
        "src/basket.ts",
        "localStorage.setItem(\"basket\", \"1\");\nexport const cart = localStorage.getItem(\"cart\");\n",
    ),
];

fn folder(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (path, text) in files {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, text).unwrap();
    }
    dir
}

/// A model that must not be asked.
struct Nobody;

#[async_trait]
impl LlmPort for Nobody {
    async fn complete(&self, _: LlmRequest) -> anyhow::Result<LlmResponse> {
        panic!("no comparison asks a model")
    }
    async fn complete_streaming(
        &self,
        req: LlmRequest,
        _: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        self.complete(req).await
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// A whole inspection of `folders`, without the AI review: its report and the operator's lines.
async fn inspected(on: MoreEnds, folders: &[(&str, &Path)]) -> (ScanReport, Vec<String>) {
    let controls = RunControls {
        more_ends: on,
        ..RunControls::default()
    };
    let lines = controls.operator_lines.clone();
    let sources: Vec<_> = folders
        .iter()
        .map(|(spec, dir)| ((*spec).to_string(), dir.to_path_buf()))
        .collect();
    let (report, _) = Box::pin(crate::onboard::audit_repos_with_llm_controlled(
        &Nobody,
        &sources,
        &[],
        Vec::new(),
        None,
        None,
        crate::ai_audit::ScanMode::Sequential,
        false,
        None,
        None,
        None,
        false,
        false,
        false,
        true,
        BackendResolution::Api,
        None,
        &HashMap::new(),
        controls,
    ))
    .await;
    (report, lines.take())
}

fn is_the_same(on: &str, off: &str) {
    let differs = on.lines().zip(off.lines()).find(|(on, off)| on != off);
    assert!(on == off, "the report changes: {differs:#?}");
}

/// The report without its times and the random key its secret values are known by.
fn without_times(report: &ScanReport) -> String {
    let mut report = serde_json::to_value(report).unwrap();
    fn clear(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(all) => {
                all.retain(|key, _| !key.ends_with("_ms") && !key.ends_with("_at"));
                if let Some(key) = all
                    .get_mut("key_values")
                    .and_then(|v| v.pointer_mut("/set/key"))
                {
                    *key = serde_json::Value::Null;
                }
                all.values_mut().for_each(clear);
            }
            serde_json::Value::Array(all) => all.iter_mut().for_each(clear),
            _ => {}
        }
    }
    clear(&mut report);
    serde_json::to_string_pretty(&report).unwrap()
}

#[tokio::test]
async fn each_switch_gives_its_own_lines_and_the_report_stays_the_same() {
    let dir = folder(SHOP);
    let shop = [("acme/shop", dir.path())];
    let (off, silent) = inspected(MoreEnds::default(), &shop).await;
    assert!(silent.is_empty(), "{silent:?}");
    let off = without_times(&off);
    let one = |set: fn(&mut MoreEnds)| {
        let mut on = MoreEnds::default();
        set(&mut on);
        on
    };
    let mut together = Vec::new();
    for (on, of, says) in [
        (
            one(|on| on.settings = true),
            "Compared settings in acme/shop: ",
            &["`MAIL_KEY` in src/mail.ts:2, and `MAIL_API_KEY` stands in .env.example:2"][..],
        ),
        (
            one(|on| on.schedules = true),
            "Compared schedules in acme/shop: ",
            &["`GET /api/cron/carts` in vercel.json:3: the route doesn't take the method"],
        ),
        (
            one(|on| on.ai_tools = true),
            "Compared AI tools in acme/shop: ",
            &["`get_order`", "`orderId`", "`id`"],
        ),
        (
            one(|on| on.stored_data = true),
            "Counted stored data in acme/shop: ",
            &["`basket` is written", "`cart` is read"],
        ),
        (
            one(|on| on.messages = true),
            "Compared messages: ",
            &["`send-reciept` on `mail` (BullMQ jobs) is received in acme/shop src/work.ts:3"],
        ),
    ] {
        let (report, lines) = inspected(on, &shop).await;
        assert!(!lines.is_empty() && lines.iter().all(|l| l.starts_with(of)));
        for words in says {
            assert!(
                lines.iter().any(|l| l.contains(words)),
                "{words}: {lines:#?}"
            );
        }
        is_the_same(&without_times(&report), &off);
        together.extend(lines);
    }
    let (report, lines) = inspected(ALL, &shop).await;
    assert_eq!(lines, together);
    is_the_same(&without_times(&report), &off);
}

/// A sender may have its receiver in another repository.
#[tokio::test]
async fn messages_are_compared_across_repositories_once_all_are_read() {
    let sends = folder(&[SHOP[0], SHOP[5]]);
    let receiver = SHOP[6].1.replace("reciept", "receipt");
    let receives = folder(&[SHOP[0], ("src/work.ts", &receiver)]);
    let on = MoreEnds {
        messages: true,
        ..MoreEnds::default()
    };
    let both = [
        ("acme/shop", sends.path()),
        ("acme/worker", receives.path()),
    ];
    let (_, lines) = inspected(on, &both).await;
    assert_eq!(
        lines,
        ["Compared messages: Sent in 1, received in 1, to look at: 0."]
    );
    let gone = sends.path().join("gone");
    let (_, lines) = inspected(on, &[both[0], ("acme/worker", &gone)]).await;
    assert_eq!(
        lines,
        ["Compared messages: not compared, because a repository was not read."]
    );
}

/// An end may stand in what was not read, so nothing is said to be missing. `get_order` was read at
/// both ends, so what it says there stays a difference.
#[tokio::test]
async fn a_file_that_was_not_read_keeps_a_missing_end_open() {
    let mut files = SHOP.to_vec();
    let long = format!("export const big = \"{}\";\n", "a".repeat(MAX_FILE_BYTES));
    files.push(("src/big.ts", &long));
    let dir = folder(&files);
    let (_, lines) = inspected(ALL, &[("acme/shop", dir.path())]).await;
    let about = |of: &str| -> String {
        let of = lines.iter().filter(|l| l.starts_with(of));
        of.cloned().collect::<Vec<_>>().join("\n")
    };
    assert!(
        about("Compared messages").contains("to look at: 0."),
        "{lines:#?}"
    );
    assert!(about("Compared messages").contains("too large to read"));
    assert!(
        about("Compared schedules").contains("nobody can tell: 1."),
        "{lines:#?}"
    );
    assert!(
        about("Compared settings").contains("another spelling: 0,"),
        "{lines:#?}"
    );
    let tools = about("Compared AI tools");
    assert!(tools.contains("needs `id`"), "{lines:#?}");
    assert!(tools.contains("Not read: it is too large to read, in src/big.ts:1."));
    assert!(about("Counted stored data").contains("Not counted: it is too large to read"));
}

#[test]
fn the_left_out_files_are_read_or_named() {
    let dir = folder(&[
        ("src/a.ts", "export const a = 1;\n"),
        ("Makefile", "run:\n\tSHOP_URL=x node a.js\n"),
        ("src/made.ts", "// @generated\nexport const b = 2;\n"),
        ("src/agreed.ts", "export const c = 3;\n"),
        ("blob.bin", "a\0b"),
        ("logo.png", "png"),
        ("art/logo.odd", "\0\u{1}\0\0picture\0\0"),
    ]);
    let outside = folder(&[("b.ts", "export const b = 1;\n")]);
    for (target, link) in [
        // To a file, to a folder and to one that is named itself: nothing is hidden there.
        ("a.ts", "src/link.ts"),
        ("src", "lib"),
        ("agreed.ts", "src/also_agreed.ts"),
        ("nothing.ts", "src/dangling.ts"),
        ("../blob.bin", "src/blob"),
        (outside.path().join("b.ts").to_str().unwrap(), "src/out.ts"),
        ("../..", "src/above.ts"),
    ] {
        std::os::unix::fs::symlink(target, dir.path().join(link)).unwrap();
    }
    let mut found = read_local_repo_files(dir.path(), &Default::default()).unwrap();
    // As the walk leaves a file of the project's exclusion list.
    found.files.retain(|(path, _)| path != "src/agreed.ts");
    found.excluded_by_agreement = vec!["src/agreed.ts".to_string()];
    let repo = Repo::read(dir.path(), &found);
    let mut read: Vec<&str> = repo.files.iter().map(|(path, _)| path.as_str()).collect();
    read.sort_unstable();
    assert_eq!(read, ["Makefile", "src/a.ts", "src/made.ts"]);
    let mut missing: Vec<(&str, &str)> = repo
        .missing
        .iter()
        .map(|(path, why)| (path.as_str(), why.as_str()))
        .collect();
    missing.sort_unstable();
    assert_eq!(
        missing,
        [
            ("src/above.ts", "links are not followed"),
            ("src/agreed.ts", "excluded by agreement"),
            ("src/dangling.ts", "links are not followed"),
            ("src/out.ts", "links are not followed"),
        ]
    );
}

/// A link to a file of the repository, and a file without code that is no text, hide no fault.
#[tokio::test]
async fn a_link_inside_the_repository_and_an_example_of_settings_hide_nothing() {
    let dir = folder(SHOP);
    let on = MoreEnds {
        messages: true,
        schedules: true,
        ai_tools: true,
        stored_data: true,
        ..MoreEnds::default()
    };
    let (_, before) = inspected(on, &[("acme/shop", dir.path())]).await;
    assert!(before.iter().any(|l| l.contains("`send-reciept`")));
    std::os::unix::fs::symlink("package.json", dir.path().join(".cursorrules")).unwrap();
    std::fs::write(dir.path().join(".env.sample"), b"SHOP_NAME=Caf\xe9\n").unwrap();
    let (_, after) = inspected(on, &[("acme/shop", dir.path())]).await;
    assert_eq!(after, before);
}

/// The first never ends, so the clock of the machine decides nothing.
#[tokio::test]
async fn a_comparison_that_takes_too_long_says_so_and_holds_nothing_up() {
    let (_open, never) = std::sync::mpsc::channel::<()>();
    let stuck = move || {
        let _ = never.recv();
        Vec::new()
    };
    let found = within(Duration::from_millis(1), stuck).await;
    assert_eq!(found, ["took too long, not compared."]);
    let lines = || vec!["a line".to_string()];
    assert_eq!(within(MAX_TIME, lines).await, ["a line"]);
    let found = within(MAX_TIME, || panic!("a piece of {}", "client code")).await;
    assert!(found[0].starts_with("not compared, because it failed: it crashed"));
    assert!(!found[0].contains("client code"));
}

/// Each comparison over and over, so that it is at work whenever the time is up. The thread holds
/// `_alive`: once it has ended, nobody can send any more.
#[tokio::test]
async fn nothing_works_on_after_the_time_is_up_or_the_run_has_ended() {
    use std::sync::mpsc::{channel, RecvTimeoutError};
    let messages: Compare = |view, _| {
        let source = message_ends::Source {
            spec: view.spec,
            files: view.files,
            not_given: &[],
        };
        let lists = message_ends::read(&[source]);
        message_ends::compare(&lists).lines(&lists)
    };
    let each: [(&str, Compare); 5] = [
        ("settings", settings),
        ("schedules", schedules),
        ("AI tools", ai_tools),
        ("stored data", stored_data),
        ("messages", messages),
    ];
    let has_ended = |told: std::sync::mpsc::Receiver<()>, name: &str| {
        let ended = told.recv_timeout(Duration::from_secs(100));
        assert_eq!(ended, Err(RecvTimeoutError::Disconnected), "{name} goes on");
    };
    let limit = Duration::from_millis(20);
    for (name, compare) in each {
        let endless = |alive: std::sync::mpsc::Sender<()>| {
            let files: Vec<(String, String)> = SHOP
                .iter()
                .map(|(path, text)| (path.to_string(), text.to_string()))
                .collect();
            let repo = Repo {
                files,
                ..Repo::default()
            };
            move || -> Vec<String> {
                let _alive = alive;
                loop {
                    let view = RepoView {
                        spec: "acme/shop",
                        files: &repo.files,
                        highlight_budget: HighlightBudget::unhurried(),
                    };
                    compare(&view, &repo);
                }
            }
        };
        let (alive, told) = channel();
        let found = within(limit, endless(alive)).await;
        assert_eq!(found, ["took too long, not compared."]);
        has_ended(told, name);
        // The run is ended: whoever waited for the comparison is gone long before its limit.
        let (alive, told) = channel();
        let run = tokio::time::timeout(limit, within(MAX_TIME, endless(alive)));
        assert!(run.await.is_err());
        has_ended(told, name);
    }
}

#[test]
fn a_line_is_one_line_without_a_secret_and_a_long_list_is_cut() {
    let lines = OperatorLines::default();
    let key = format!("sk-ant-{}", "a1B2c3D4".repeat(12));
    lines.add("Compared messages", vec![format!("a\nb\u{1b}[31m {key}")]);
    lines.add(
        "Compared messages",
        (0..70).map(|n| n.to_string()).collect(),
    );
    let all = lines.clone().take();
    assert!(all[0].starts_with("Compared messages: a b [31m ") && !all[0].contains(&key));
    assert_eq!(all.len(), 1 + 60 + 1);
    assert_eq!(all[61], "Compared messages: 10 more lines are not shown.");
    assert!(lines.take().is_empty());
}

/// Each has a variable of its own, with the exact word.
#[test]
#[serial_test::serial(process_env)]
fn each_comparison_has_its_own_switch() {
    use camerata_test_env::EnvGuard;
    let names = [
        "CAMERATA_FEATURE_COMPARE_MESSAGES",
        "CAMERATA_FEATURE_COMPARE_SETTINGS",
        "CAMERATA_FEATURE_COMPARE_SCHEDULES",
        "CAMERATA_FEATURE_COMPARE_AI_TOOLS",
        "CAMERATA_FEATURE_COUNT_STORED_DATA",
    ];
    let _clear = names.map(EnvGuard::remove);
    assert!(RunControls::from_env().more_ends.is_off());
    assert!(RunControls::default().more_ends.is_off());
    for (at, name) in names.into_iter().enumerate() {
        let _on = EnvGuard::set(name, "true");
        let on = RunControls::from_env().more_ends;
        let expected: Vec<bool> = (0..names.len()).map(|n| n == at).collect();
        assert_eq!(on.each().map(|(_, on)| on).to_vec(), expected, "{name}");
        let _wrong = EnvGuard::set(name, "yes");
        assert!(RunControls::from_env().more_ends.is_off(), "{name}");
    }
}

#[test]
fn a_file_of_code_with_an_empty_byte_is_named_and_a_large_store_is_not() {
    let store = format!("\0\u{1}index{}", "\u{2}\0x".repeat(MAX_FILE_BYTES));
    let text = "a,b\n".repeat(MAX_FILE_BYTES);
    let dir = folder(&[
        ("src/a.ts", "export const a = 1;\n"),
        (
            "src/keys.js",
            "const sep = '\0', a = process.env.SHOP_URL;\n",
        ),
        ("lib/router.ex", "sep = \"\0\"\n"),
        ("data/words.store", &store),
        ("data/words.list", &text),
    ]);
    let found = read_local_repo_files(dir.path(), &Default::default()).unwrap();
    let repo = Repo::read(dir.path(), &found);
    let mut missing: Vec<&str> = repo.missing.iter().map(|(path, _)| path.as_str()).collect();
    missing.sort_unstable();
    assert_eq!(missing, ["data/words.list", "lib/router.ex"]);
    // The walk takes this one for a text.
    assert!(repo.files.iter().any(|(path, _)| path == "src/keys.js"));
}
