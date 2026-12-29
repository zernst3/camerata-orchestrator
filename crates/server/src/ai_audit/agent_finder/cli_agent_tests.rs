//! The command line transport, against a stand-in program that replays a recorded trace. No
//! model is called: the stand-in writes canned files into the room, prints a canned stream of
//! tool-call records on stdout (the call keeps no session file) and then a canned result line.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use camerata_secrets::fixtures::planted;
use camerata_secrets::SecretShape;
use serde_json::{json, Value};

use super::super::checklist::{CheckOutcome, Checklist, ChecklistRule};
use super::super::coverage::{coverage_of, PieceCoverage};
use super::super::reply::parse_outputs;
use super::super::Piece;
use super::super::{
    send_again, AgentRun, AgentStop, PieceAgent, PieceLimits, Room, ScriptStep, ScriptedAgent,
    ToolEvent,
};
use super::{parse_session, CallDeadline, CliPieceAgent, EngagementKind};
use crate::llm::SessionSink;

const MODEL: &str = "claude-fable-5-2";

fn f(path: &str, text: &str) -> (String, String) {
    (path.to_string(), text.to_string())
}

fn numbered(n: usize, tag: &str) -> String {
    (1..=n).map(|i| format!("// {tag} line {i}\n")).collect()
}

fn repo() -> Vec<(String, String)> {
    vec![
        f("src/a.rs", &numbered(30, "a")),
        f("src/b.rs", &numbered(3, "b")),
        f("README.md", "# readme\n"),
    ]
}

fn piece(files: &[&str]) -> Piece {
    Piece {
        key: "acme/app#1:00000000".into(),
        unit: "acme/app".into(),
        files: files.iter().map(|s| (*s).to_string()).collect(),
    }
}

fn room_for(files: &[&str], repo_files: &[(String, String)]) -> Room {
    Room::build(&piece(files), repo_files, "# checklist\n").room
}

fn limits() -> PieceLimits {
    PieceLimits::for_piece(2, 1.0)
}

// ── The recorded trace, in the shape of a Claude Code session file ──────────────────────────────

fn usage() -> Value {
    json!({"input_tokens": 10, "output_tokens": 5, "cache_read_input_tokens": 100,
           "cache_creation_input_tokens": 50})
}

fn call(id: &str, name: &str, input: Value) -> String {
    json!({"type": "assistant", "request_id": format!("req_{id}"), "message": {
        "id": format!("msg_{id}"), "role": "assistant", "usage": usage(),
        "content": [{"type": "tool_use", "id": id, "name": name, "input": input}]}})
    .to_string()
}

fn answer(id: &str, content: &str, lines: Option<usize>, is_error: bool) -> String {
    let mut line = json!({"type": "user", "message": {"role": "user", "content": [
        {"type": "tool_result", "tool_use_id": id, "content": content, "is_error": is_error}]}});
    if let Some(n) = lines {
        line["toolUseResult"] = json!({"type": "text", "file": {"numLines": n}});
    }
    line.to_string()
}

/// A replay: every line, joined. `@ROOM@` stands for the room folder the stand-in is run in, and
/// `@SAVED@` for the folder Claude Code saves a large tool result of that call to. `@SID@` is the
/// call's session id and `@SCRATCH@` the scratch folder Claude Code offers that session.
fn replay(lines: &[String]) -> String {
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

fn problems_json(n: u32, path: &str) -> String {
    json!([{ "n": n, "path": path, "line": 2, "end_line": 2, "severity": "high",
        "title": "Handler skips the check", "code": "// a line 2", "what": "It skips the check.",
        "why": "Anyone can call it.", "fix": "Check the caller.", "sure": "yes", "effort": "low",
        "label": "missing check" }])
    .to_string()
}

fn checklist_json() -> String {
    json!({"citations": [{"n": 1, "rule": "R-1"}],
           "answers": [{"rule": "R-1", "answer": "problems", "problems": [1]}]})
    .to_string()
}

/// The standard recorded piece: every kind of call and a denied write.
fn full_replay() -> String {
    replay(&[
        call("t1", "Glob", json!({"pattern": "**/*.rs"})),
        answer("t1", "src/a.rs\nsrc/b.rs", None, false),
        call("t2", "Read", json!({"file_path": "@ROOM@/src/a.rs"})),
        answer("t2", "1\t// a line 1", Some(30), false),
        call(
            "t3",
            "Read",
            json!({"file_path": "@ROOM@/src/b.rs", "offset": 2, "limit": 1}),
        ),
        answer("t3", "2\t// b line 2", Some(1), false),
        call("t4", "Grep", json!({"pattern": "unsafe"})),
        answer("t4", "No matches", None, false),
        call("t5", "LS", json!({"path": "@ROOM@/src"})),
        answer("t5", "a.rs\nb.rs", None, false),
        call(
            "t6",
            "Write",
            json!({"file_path": "@ROOM@/_camerata/out/problems-1.json", "content": "x"}),
        ),
        answer("t6", "written", None, false),
        call(
            "t7",
            "Write",
            json!({"file_path": "@ROOM@/src/a.rs", "content": "x"}),
        ),
        answer("t7", "permission denied", None, true),
    ])
}

// ── The stand-in program ────────────────────────────────────────────────────────────────────────

const OK_RESULT: &str = r#"{"type":"result","subtype":"success","is_error":false,"result":"done","total_cost_usd":0.5,"usage":{"input_tokens":10,"output_tokens":5,"cache_read_input_tokens":100,"cache_creation_input_tokens":50}}"#;
const ERR_RESULT: &str = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"result":"boom","total_cost_usd":0.5,"usage":{"input_tokens":10,"output_tokens":5,"cache_read_input_tokens":100,"cache_creation_input_tokens":50}}"#;

struct Rig {
    dir: tempfile::TempDir,
}

impl Rig {
    fn new() -> Self {
        // The rig lives under the workspace's `target/`, not the OS temp folder: on Linux that is
        // `/tmp`, and the isolation test checks that the room is never placed under `/tmp`.
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-rigs");
        std::fs::create_dir_all(&base).expect("rig base folder");
        let rig = Self {
            dir: tempfile::tempdir_in(&base).expect("temp dir"),
        };
        for d in ["log", "work"] {
            std::fs::create_dir_all(rig.path().join(d)).unwrap();
        }
        rig
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    /// Call number `n` (1-based) prints `trace` (when given) on stdout, drops `outputs` into the
    /// room's out folder and then prints `result`.
    fn call(
        self,
        n: usize,
        trace: Option<String>,
        outputs: &[(&str, String)],
        result: &str,
    ) -> Self {
        if let Some(t) = trace {
            std::fs::write(self.path().join(format!("replay-{n}.jsonl")), t).unwrap();
        }
        let out = self.path().join(format!("out-{n}"));
        std::fs::create_dir_all(&out).unwrap();
        for (name, text) in outputs {
            std::fs::write(out.join(name), text).unwrap();
        }
        std::fs::write(self.path().join(format!("result-{n}.json")), result).unwrap();
        self
    }

    /// Call number `n` exits with `code` after its trace, printing no result.
    fn exit(self, n: usize, code: i32) -> Self {
        std::fs::write(self.path().join(format!("exit-{n}")), code.to_string()).unwrap();
        self
    }

    /// Call number `n` sleeps `secs` seconds after its trace, printing no result. If the sleep
    /// runs out (the call was not stopped), it leaves `log/woke-<n>` before it exits.
    fn sleep(self, n: usize, secs: u64) -> Self {
        std::fs::write(self.path().join(format!("sleep-{n}")), secs.to_string()).unwrap();
        self
    }

    /// Write the stand-in program and return it.
    fn program(&self) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let d = self.path().display();
        let script = format!(
            r#"#!/bin/sh
LOG="{d}/log"
n=$(( $(ls "$LOG" | grep -c '^args-') + 1 ))
printf '%s\n' "$@" > "$LOG/args-$n.txt"
cat > "$LOG/stdin-$n.txt"
printf '%s\n' "$CLAUDE_CODE_DISABLE_CLAUDE_MDS" > "$LOG/mds-$n.txt"
pwd -P > "$LOG/cwd-$n.txt"
find . -type f | sort > "$LOG/files-$n.txt"
sid=''
prev=''
for a in "$@"; do
  if [ "$prev" = "--session-id" ]; then sid="$a"; fi
  prev="$a"
done
printf '%s\n' "$sid" > "$LOG/sid-$n.txt"
if [ -d "{d}/out-$n" ]; then
  mkdir -p _camerata/out
  cp -R "{d}/out-$n/." _camerata/out/
fi
if [ -f "{d}/replay-$n.jsonl" ]; then
  project=$(pwd -P | sed 's/[^a-zA-Z0-9]/-/g')
  saved="${{CLAUDE_CONFIG_DIR:-$HOME/.claude}}/projects/$project/5e551011-0000/tool-results"
  temp="${{TMPDIR:-/tmp}}"
  if [ "$(uname)" = Darwin ]; then temp=/tmp; fi
  temp="${{CLAUDE_CODE_TMPDIR:-$temp}}"
  scratch="${{temp%/}}/claude-$(id -u)/$project/$sid/scratchpad"
  sed -e "s#@ROOM@#$(pwd -P)#g" -e "s#@SAVED@#$saved#g" -e "s#@SCRATCH@#$scratch#g" \
    -e "s#@SID@#$sid#g" "{d}/replay-$n.jsonl"
fi
if [ -f "{d}/sleep-$n" ]; then
  sleep "$(cat "{d}/sleep-$n")" </dev/null >/dev/null 2>&1
  : > "$LOG/woke-$n"
  exit 0
fi
if [ -f "{d}/exit-$n" ]; then exit "$(cat "{d}/exit-$n")"; fi
cat "{d}/result-$n.json"
exit 0
"#
        );
        let bin = self.path().join("claude");
        std::fs::write(&bin, script).unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        bin
    }

    fn agent(&self) -> CliPieceAgent {
        CliPieceAgent::new(MODEL, self.path().join("work"), EngagementKind::Internal)
            .with_program(self.program())
    }

    fn log(&self, name: &str) -> String {
        std::fs::read_to_string(self.path().join("log").join(name))
            .unwrap_or_else(|e| panic!("{name}: {e}"))
    }
}

fn read_tree(dir: &Path, out: &mut BTreeMap<PathBuf, String>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            read_tree(&p, out);
        } else {
            out.insert(
                p.clone(),
                String::from_utf8_lossy(&std::fs::read(&p).unwrap()).into_owned(),
            );
        }
    }
}

// ── Tests ───────────────────────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn outputs_and_trace_come_back_as_scripted() {
    let rig = Rig::new().call(
        1,
        Some(full_replay()),
        &[
            ("problems-1.json", problems_json(1, "src/a.rs")),
            ("card.md", "a card".into()),
        ],
        OK_RESULT,
    );
    let room = room_for(&["src/a.rs", "src/b.rs"], &repo());
    let run = rig
        .agent()
        .run(&room, "THE BRIEF", &limits())
        .await
        .expect("a run");
    assert_eq!(run.stop, AgentStop::Finished, "{:?}", run.stop);
    assert_eq!(
        run.trace,
        vec![
            ToolEvent::Glob {
                pattern: "**/*.rs".into()
            },
            ToolEvent::Read {
                path: "src/a.rs".into(),
                first_line: 1,
                line_count: 2000,
                lines_returned: 30
            },
            ToolEvent::Read {
                path: "src/b.rs".into(),
                first_line: 2,
                line_count: 1,
                lines_returned: 1
            },
            ToolEvent::Grep {
                pattern: "unsafe".into(),
                within: None
            },
            ToolEvent::Ls { path: "src".into() },
            ToolEvent::Write {
                path: "_camerata/out/problems-1.json".into()
            },
        ]
    );
    let keys: Vec<&String> = run.outputs.keys().collect();
    assert_eq!(
        keys,
        ["_camerata/out/card.md", "_camerata/out/problems-1.json"]
    );
    assert_eq!(run.outputs["_camerata/out/card.md"], "a card");
    assert!(run.usage.iter().map(|u| u.input_tokens).sum::<u64>() > 0);
    assert!(run.usage.iter().filter_map(|u| u.cost_usd).sum::<f64>() > 0.0);
    // The brief is what the program was asked: on its stdin, never in its argument list.
    assert!(rig.log("stdin-1.txt").lines().any(|l| l == "THE BRIEF"));
    assert!(!rig.log("args-1.txt").contains("THE BRIEF"));
}

#[tokio::test]
async fn a_read_with_offset_and_limit_is_recorded_as_a_partial_read() {
    let rig = Rig::new().call(1, Some(full_replay()), &[], OK_RESULT);
    let room = room_for(&["src/a.rs", "src/b.rs"], &repo());
    let run = rig.agent().run(&room, "b", &limits()).await.unwrap();
    let cov = coverage_of(
        "k",
        &[run],
        &room.piece_line_counts(),
        &[],
        room.context_files(),
        None,
    );
    assert_eq!(
        cov.files["src/a.rs"],
        super::super::coverage::FileState::ReadInFull
    );
    assert_eq!(
        cov.files["src/b.rs"],
        super::super::coverage::FileState::ReadInPart(vec![(2, 2)])
    );
}

#[tokio::test]
async fn a_missing_stream_fails_the_piece_and_coverage_is_never_assumed() {
    // The stand-in writes the output files and prints a good result, but no tool-call record.
    let rig = Rig::new().call(
        1,
        None,
        &[("problems-1.json", problems_json(1, "src/a.rs"))],
        OK_RESULT,
    );
    let room = room_for(&["src/a.rs"], &repo());
    let run = rig
        .agent()
        .run(&room, "b", &limits())
        .await
        .expect("a failed run, not an error");
    match &run.stop {
        AgentStop::Failed(why) => assert!(why.contains("stream"), "{why}"),
        other => panic!("expected Failed, got {other:?}"),
    }
    assert!(run.trace.is_empty());
    assert!(
        run.usage.iter().map(|u| u.input_tokens).sum::<u64>() > 0,
        "the paid call is counted"
    );
}

/// Paid turns are always counted: a call that fails after it was paid for comes back as
/// `Ok(AgentRun)` with `Failed` and the usage, never as `Err`.
#[tokio::test]
async fn a_call_that_fails_after_it_was_paid_for_still_reports_its_usage() {
    let rig = Rig::new().call(1, Some(full_replay()), &[], ERR_RESULT);
    let room = room_for(&["src/a.rs", "src/b.rs"], &repo());
    let run = rig
        .agent()
        .run(&room, "b", &limits())
        .await
        .expect("a call that was paid for is never an Err");
    match &run.stop {
        AgentStop::Failed(why) => assert!(why.contains("boom"), "{why}"),
        other => panic!("expected Failed, got {other:?}"),
    }
    assert!(
        run.usage.iter().map(|u| u.input_tokens).sum::<u64>() > 0,
        "{:?}",
        run.usage
    );
    assert!(
        !run.trace.is_empty(),
        "the work done before the failure is kept"
    );
}

#[tokio::test]
async fn a_program_that_cannot_start_is_an_error_before_anything_was_sent_or_a_failed_run_with_no_usage(
) {
    let rig = Rig::new();
    let agent = CliPieceAgent::new(MODEL, rig.path().join("work"), EngagementKind::Internal)
        .with_program(rig.path().join("no-such-program"));
    let room = room_for(&["src/a.rs"], &repo());
    match agent.run(&room, "b", &limits()).await {
        Err(_) => {}
        Ok(run) => {
            assert!(matches!(run.stop, AgentStop::Failed(_)));
            assert!(run.usage.is_empty());
        }
    }
}

#[tokio::test]
async fn the_room_folder_holds_redacted_text_only() {
    let secret = planted(SecretShape::StripeLiveSecretKey);
    let mut files = repo();
    files[0].1 = format!("const KEY = \"{}\";\n{}", secret.text, numbered(5, "a"));
    let rig = Rig::new().call(1, Some(full_replay()), &[], OK_RESULT);
    let room = room_for(&["src/a.rs"], &files);
    rig.agent().run(&room, "b", &limits()).await.unwrap();
    let mut tree = BTreeMap::new();
    read_tree(&rig.path().join("work"), &mut tree);
    assert!(
        tree.keys().any(|p| p.ends_with("src/a.rs")),
        "the piece file is in the folder"
    );
    for (path, text) in &tree {
        assert!(!text.contains(&secret.text), "{path:?} holds the secret");
    }
}

#[tokio::test]
async fn the_names_of_the_files_not_shown_are_on_disk_beside_the_tree() {
    let rig = Rig::new().call(1, Some(full_replay()), &[], OK_RESULT);
    let all = [f("src/a.rs", ""), f("web/package-lock.json", "")];
    let names =
        crate::onboard::left_out_names::LeftOutNames::default().and_unchanged(&all, &all[..1]);
    let room = room_for(&["src/a.rs"], &repo()).with_left_out(&names);
    rig.agent().run(&room, "b", &limits()).await.unwrap();
    let mut tree = BTreeMap::new();
    read_tree(&rig.path().join("work"), &mut tree);
    let text = tree
        .iter()
        .find(|(p, _)| p.ends_with("_camerata/context/not-shown.txt"))
        .map(|(_, text)| text)
        .expect("the names are in the folder");
    assert!(text.contains("Never report one of them as missing"));
    assert!(text.contains("  web/package-lock.json\n"), "{text}");
}

#[tokio::test]
async fn the_clean_room_holds_only_the_piece_its_context_and_the_rooms_own_files() {
    let rig = Rig::new().call(1, Some(full_replay()), &[], OK_RESULT);
    let room = room_for(&["src/a.rs"], &repo());
    rig.agent().run(&room, "b", &limits()).await.unwrap();
    let listed: Vec<String> = rig
        .log("files-1.txt")
        .lines()
        .map(|l| l.trim_start_matches("./").to_string())
        .collect();
    let mut allowed: Vec<String> = room.paths().iter().map(|p| Room::disk_path(p)).collect();
    allowed.sort();
    assert_eq!(listed, allowed, "nothing but the room's own files");
    // The repository's files sit under `code/`, the room's own beside it.
    assert!(listed.iter().any(|p| p == "code/src/a.rs"), "{listed:?}");
    assert!(
        listed.iter().any(|p| p == "_camerata/checklist.md"),
        "{listed:?}"
    );
    assert!(
        !listed
            .iter()
            .any(|p| p == "code/src/b.rs" || p == "code/README.md"),
        "{listed:?}"
    );
}

#[tokio::test]
async fn the_session_runs_in_isolation_with_the_room_as_its_folder() {
    let rig = Rig::new().call(1, Some(full_replay()), &[], OK_RESULT);
    let room = room_for(&["src/a.rs"], &repo());
    let run = rig.agent().run(&room, "b", &limits()).await.unwrap();
    let args = rig.log("args-1.txt");
    assert_eq!(
        args_after(&args, "--setting-sources").as_deref(),
        Some("project")
    );
    for flag in [
        "--strict-mcp-config",
        "--disable-slash-commands",
        "--setting-sources",
        "--disallowedTools",
        "stream-json",
    ] {
        assert!(
            args.lines().any(|l| l == flag),
            "{flag} missing from {args}"
        );
    }
    for tool in ["Bash", "WebFetch", "WebSearch", "Task", "Agent"] {
        assert!(args.lines().any(|l| l == tool), "{tool} is not denied");
    }
    assert!(
        args.lines()
            .any(|l| l.starts_with("Edit(//") && l.ends_with("/_camerata/out/**)")),
        "{args}"
    );
    assert_eq!(
        rig.log("mds-1.txt").trim(),
        "1",
        "no instruction file is read"
    );
    let cwd = PathBuf::from(rig.log("cwd-1.txt").trim());
    let work = std::fs::canonicalize(rig.path().join("work")).unwrap();
    assert!(cwd.starts_with(&work), "{cwd:?} is not under {work:?}");
    assert!(
        !cwd.starts_with("/tmp") && !cwd.starts_with("/private/tmp"),
        "{cwd:?}"
    );
    // The handle is the session id: small.
    assert_eq!(run.conversation.as_str().len(), 36);
    assert_eq!(run.conversation.as_str(), rig.log("sid-1.txt").trim());
}

#[tokio::test]
async fn send_again_is_a_second_call_on_a_room_holding_only_the_unread_files() {
    let rig = Rig::new()
        .call(
            1,
            Some(full_replay()),
            &[("problems-1.json", problems_json(1, "src/a.rs"))],
            OK_RESULT,
        )
        .call(
            2,
            Some(replay(&[
                call("u1", "Read", json!({"file_path": "@ROOM@/src/b.rs"})),
                answer("u1", "1\t// b line 1", Some(3), false),
            ])),
            &[("problems-2.json", problems_json(2, "src/b.rs"))],
            OK_RESULT,
        );
    let room = room_for(&["src/a.rs", "src/b.rs"], &repo());
    let agent = rig.agent();
    let first = agent.run(&room, "b", &limits()).await.unwrap();
    let again = send_again(&agent, &room, &first, &["src/b.rs".to_string()], &limits())
        .await
        .unwrap();
    assert_eq!(again.stop, AgentStop::Finished);
    let listed = rig.log("files-2.txt");
    assert!(listed.contains("./code/src/b.rs"), "{listed}");
    assert!(!listed.contains("./code/src/a.rs"), "{listed}");
    assert!(listed.contains("_camerata/checklist.md"), "{listed}");
    // Only this step's work comes back.
    let keys: Vec<&String> = again.outputs.keys().collect();
    assert_eq!(keys, ["_camerata/out/problems-2.json"]);
    assert_eq!(
        again.trace,
        vec![ToolEvent::Read {
            path: "src/b.rs".into(),
            first_line: 1,
            line_count: 2000,
            lines_returned: 3
        }]
    );
    // The file went to the model in full, in the message.
    assert_eq!(again.shown_in_full, vec!["src/b.rs".to_string()]);
    assert!(rig.log("stdin-2.txt").contains("// b line 3"));
    assert_ne!(first.conversation, again.conversation);
}

#[tokio::test]
async fn a_failed_send_again_shows_nothing_in_full() {
    let rig = Rig::new()
        .call(1, Some(full_replay()), &[], OK_RESULT)
        .call(2, Some(replay(&[])), &[], ERR_RESULT);
    let room = room_for(&["src/a.rs", "src/b.rs"], &repo());
    let agent = rig.agent();
    let first = agent.run(&room, "b", &limits()).await.unwrap();
    let again = send_again(&agent, &room, &first, &["src/b.rs".to_string()], &limits())
        .await
        .unwrap();
    assert!(matches!(again.stop, AgentStop::Failed(_)));
    assert!(again.shown_in_full.is_empty());
}

#[test]
fn a_client_engagement_still_refuses_the_cli_backend_for_the_finder() {
    let why = crate::client_lock::refusal(
        true,
        crate::llm::ProjectBackend::Cli,
        &[(
            "the finder".to_string(),
            super::super::DEFAULT_FINDER_MODEL.to_string(),
        )],
    )
    .expect("refused");
    assert!(why.contains("`cli` backend"), "{why}");
}

/// A client folder named `_Camerata` (any case) collides with the room's own folder on a case
/// insensitive disk. It is refused the same way as `_camerata`: not served, owed, reported.
#[test]
fn a_client_folder_named_like_the_rooms_folder_in_any_case_is_not_served() {
    for dir in ["_camerata", "_Camerata", "_CAMERATA", "_cAmErAtA"] {
        let path = format!("{dir}/notes.rs");
        let mut files = repo();
        files.push(f(&path, "pub fn x() {}\n"));
        let built = Room::build(&piece(&["src/a.rs", &path]), &files, "# checklist\n");
        assert!(
            built.not_served.iter().any(|n| n.path == path),
            "{dir}: {:?}",
            built.not_served
        );
        assert!(!built.room.paths().iter().any(|p| p == &path), "{dir}");
        assert!(
            !built.room.piece_files().iter().any(|p| p == &path),
            "{dir}"
        );
        let tmp = tempfile::tempdir().unwrap();
        built.room.materialize(tmp.path()).unwrap();
        let mut tree = BTreeMap::new();
        read_tree(tmp.path(), &mut tree);
        assert!(
            !tree.values().any(|t| t.contains("pub fn x()")),
            "{dir}: the client's file reached the folder"
        );
    }
}

// ── Parity: one scripted piece through the stand-in and through `ScriptedAgent` ─────────────────

/// What the parity test compares: the parsed problems, the checklist result and the coverage.
#[derive(Debug, PartialEq)]
pub(crate) struct ParitySummary {
    pub problems: Vec<(u32, String, usize, String, String)>,
    pub checklist: CheckOutcome,
    pub coverage: PieceCoverage,
}

/// The summary of one run, through build 1's own `reply`, `checklist` and `coverage`. Public to
/// the crate so the API transport's test can compare itself with the same helper.
pub(crate) fn parity_summary(room: &Room, checklist: &Checklist, run: &AgentRun) -> ParitySummary {
    let parsed = parse_outputs(&run.outputs, room.piece_files());
    let file = parsed
        .checklist
        .as_ref()
        .expect("the run wrote checklist.json");
    let counts = room.piece_line_counts();
    ParitySummary {
        problems: parsed
            .problems
            .iter()
            .map(|p| {
                (
                    p.n,
                    p.path.clone(),
                    p.line,
                    p.severity.clone(),
                    p.title.clone(),
                )
            })
            .collect(),
        checklist: checklist.check(file, &parsed.problems, &run.trace, &counts),
        coverage: coverage_of(
            "k",
            std::slice::from_ref(run),
            &counts,
            &[],
            room.context_files(),
            parsed.unread.as_deref(),
        ),
    }
}

pub(crate) fn parity_checklist() -> Checklist {
    Checklist {
        rules: vec![ChecklistRule {
            id: "R-1".into(),
            title: "No unchecked handlers".into(),
            directive: "Check the caller.".into(),
            min_severity: None,
            max_severity: None,
            policy: false,
            note_only: false,
            options: Vec::new(),
            applies_when: None,
            stacks: Vec::new(),
        }],
        rule_index: false,
        place_texts: false,
    }
}

/// The one scripted piece: the steps a `ScriptedAgent` plays.
pub(crate) fn parity_script() -> Vec<ScriptStep> {
    vec![
        ScriptStep::Glob("**/*.rs".into()),
        ScriptStep::Read {
            path: "src/a.rs".into(),
            first_line: 1,
            count: 2000,
        },
        ScriptStep::Read {
            path: "src/b.rs".into(),
            first_line: 1,
            count: 2,
        },
        ScriptStep::Write {
            path: "_camerata/out/problems-1.json".into(),
            text: problems_json(1, "src/a.rs"),
        },
        ScriptStep::Write {
            path: "_camerata/out/checklist.json".into(),
            text: checklist_json(),
        },
    ]
}

/// The same piece as a recording for the stand-in program.
fn parity_replay() -> String {
    replay(&[
        call("p1", "Glob", json!({"pattern": "**/*.rs"})),
        answer("p1", "src/a.rs\nsrc/b.rs", None, false),
        call("p2", "Read", json!({"file_path": "@ROOM@/src/a.rs"})),
        answer("p2", "1\t// a line 1", Some(30), false),
        call(
            "p3",
            "Read",
            json!({"file_path": "@ROOM@/src/b.rs", "limit": 2}),
        ),
        answer("p3", "1\t// b line 1", Some(2), false),
        call(
            "p4",
            "Write",
            json!({"file_path": "@ROOM@/_camerata/out/problems-1.json", "content": "x"}),
        ),
        answer("p4", "ok", None, false),
        call(
            "p5",
            "Write",
            json!({"file_path": "@ROOM@/_camerata/out/checklist.json", "content": "x"}),
        ),
        answer("p5", "ok", None, false),
    ])
}

#[tokio::test]
async fn the_command_line_transport_and_the_scripted_agent_give_the_same_parsed_result() {
    let rig = Rig::new().call(
        1,
        Some(parity_replay()),
        &[
            ("problems-1.json", problems_json(1, "src/a.rs")),
            ("checklist.json", checklist_json()),
        ],
        OK_RESULT,
    );
    let scripted_room = room_for(&["src/a.rs", "src/b.rs"], &repo());
    let scripted = ScriptedAgent::new(parity_script())
        .run(&scripted_room, "b", &limits())
        .await
        .unwrap();
    let cli_room = room_for(&["src/a.rs", "src/b.rs"], &repo());
    let cli = rig.agent().run(&cli_room, "b", &limits()).await.unwrap();
    let want = parity_summary(&scripted_room, &parity_checklist(), &scripted);
    let got = parity_summary(&cli_room, &parity_checklist(), &cli);
    assert_eq!(want.problems.len(), 1);
    assert_eq!(got, want);
}

// ── Parity with the rule index on (#787 round 2, must-fix 2) ───────────────────────────────────

/// The rule file of [`parity_checklist`]'s one rule, and how many lines it has.
const PARITY_RULE_FILE: &str = "_camerata/rules/R-1.md";

/// The parity piece's room with the rule index on: the index as `checklist.md` and the rule's
/// file beside it, as the runner builds it.
fn index_room() -> Room {
    let list = parity_checklist().with_rule_index(true);
    Room::build(&piece(&["src/a.rs", "src/b.rs"]), &repo(), &list.render())
        .room
        .with_rule_files(&list.rule_files())
        .expect("the room takes the rule file")
}

fn parity_rule_file_lines() -> usize {
    let list = parity_checklist().with_rule_index(true);
    let files = list.rule_files();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].0, PARITY_RULE_FILE);
    files[0].1.lines().count()
}

/// How the agent treats the rule's file in one variant of the parity piece.
#[derive(Clone, Copy, Debug)]
enum RuleRead {
    /// Read whole, by its absolute path on disk (the command line) or its room name.
    Whole,
    /// Only its first line (the heading), not the directive.
    FirstLine,
    /// Not read at all.
    Not,
}

fn parity_script_with(read: RuleRead) -> Vec<ScriptStep> {
    let mut steps = parity_script();
    let count = match read {
        RuleRead::Whole => Some(2000),
        RuleRead::FirstLine => Some(1),
        RuleRead::Not => None,
    };
    if let Some(count) = count {
        steps.insert(
            1,
            ScriptStep::Read {
                path: PARITY_RULE_FILE.into(),
                first_line: 1,
                count,
            },
        );
    }
    steps
}

fn parity_replay_with(read: RuleRead) -> String {
    let lines = parity_rule_file_lines();
    let mut records = vec![
        call("p1", "Glob", json!({"pattern": "**/*.rs"})),
        answer("p1", "src/a.rs\nsrc/b.rs", None, false),
    ];
    match read {
        RuleRead::Whole => {
            records.push(call(
                "r1",
                "Read",
                json!({"file_path": format!("@ROOM@/{PARITY_RULE_FILE}")}),
            ));
            records.push(answer(
                "r1",
                "1\t## R-1: No unchecked handlers",
                Some(lines),
                false,
            ));
        }
        RuleRead::FirstLine => {
            records.push(call(
                "r1",
                "Read",
                json!({"file_path": format!("@ROOM@/{PARITY_RULE_FILE}"), "limit": 1}),
            ));
            records.push(answer(
                "r1",
                "1\t## R-1: No unchecked handlers",
                Some(1),
                false,
            ));
        }
        RuleRead::Not => {}
    }
    records.extend([
        call("p2", "Read", json!({"file_path": "@ROOM@/src/a.rs"})),
        answer("p2", "1\t// a line 1", Some(30), false),
        call(
            "p3",
            "Read",
            json!({"file_path": "@ROOM@/src/b.rs", "limit": 2}),
        ),
        answer("p3", "1\t// b line 1", Some(2), false),
        call(
            "p4",
            "Write",
            json!({"file_path": "@ROOM@/_camerata/out/problems-1.json", "content": "x"}),
        ),
        answer("p4", "ok", None, false),
        call(
            "p5",
            "Write",
            json!({"file_path": "@ROOM@/_camerata/out/checklist.json", "content": "x"}),
        ),
        answer("p5", "ok", None, false),
    ]);
    replay(&records)
}

/// With the rule index on, the command line transport (an absolute path on disk, `numLines` from
/// the tool result) and the room's own reads (the API transport's path, played by
/// `ScriptedAgent`) give the same checklist result: a whole read of the rule's file lets the
/// `problems` answer stand, and a read of only its heading or no read leaves the rule not
/// completed on both, named in `unread_rule_files`.
#[tokio::test]
async fn with_the_rule_index_on_both_transports_agree_on_which_rule_files_were_read() {
    for (read, unread) in [
        (RuleRead::Whole, Vec::<String>::new()),
        (RuleRead::FirstLine, vec!["R-1".to_string()]),
        (RuleRead::Not, vec!["R-1".to_string()]),
    ] {
        let rig = Rig::new().call(
            1,
            Some(parity_replay_with(read)),
            &[
                ("problems-1.json", problems_json(1, "src/a.rs")),
                ("checklist.json", checklist_json()),
            ],
            OK_RESULT,
        );
        let list = parity_checklist().with_rule_index(true);
        let scripted_room = index_room();
        let scripted = ScriptedAgent::new(parity_script_with(read))
            .run(&scripted_room, "b", &limits())
            .await
            .unwrap();
        let cli_room = index_room();
        let cli = rig.agent().run(&cli_room, "b", &limits()).await.unwrap();
        let want = parity_summary(&scripted_room, &list, &scripted);
        let got = parity_summary(&cli_room, &list, &cli);
        assert_eq!(got, want, "{read:?}");
        assert_eq!(want.checklist.unread_rule_files, unread, "{read:?}");
        assert_eq!(
            want.checklist.not_completed.is_empty(),
            unread.is_empty(),
            "{read:?}: {:?}",
            want.checklist
        );
    }
}

/// The command line parser maps an absolute Read of a rule file on disk to the room's name for
/// it, with the lines the tool result says it returned.
#[test]
fn an_absolute_read_of_a_rule_file_is_traced_under_its_room_name() {
    let stream = replay(&[
        call(
            "r1",
            "Read",
            json!({"file_path": format!("/room/{PARITY_RULE_FILE}")}),
        ),
        answer("r1", "1\t## R-1: No unchecked handlers", Some(2), false),
    ]);
    let parsed = parse_session(&stream, &[PathBuf::from("/room")], &BTreeMap::new());
    assert!(
        matches!(
            parsed.trace.as_slice(),
            [ToolEvent::Read { path, first_line: 1, lines_returned: 2, .. }]
                if path == PARITY_RULE_FILE
        ),
        "{:?}",
        parsed.trace
    );
}

// ── Round 1 fixes ───────────────────────────────────────────────────────────────────────────────

fn args_after(args: &str, flag: &str) -> Option<String> {
    let lines: Vec<&str> = args.lines().collect();
    let at = lines.iter().position(|l| *l == flag)?;
    lines.get(at + 1).map(|l| (*l).to_string())
}

/// A one-call replay, answered, for the outside-the-room cases.
fn one_call(name: &str, input: Value) -> String {
    replay(&[call("o1", name, input), answer("o1", "denied", None, true)])
}

#[tokio::test]
async fn the_session_loads_project_settings_only_and_a_pieces_own_claude_files_are_just_files() {
    let mut files = repo();
    files.push(f(".claude/settings.json", "{\"hooks\": {}}\n"));
    files.push(f(".mcp.json", "{\"mcpServers\": {}}\n"));
    let rig = Rig::new().call(1, Some(full_replay()), &[], OK_RESULT);
    let room = room_for(&["src/a.rs", ".claude/settings.json", ".mcp.json"], &files);
    assert!(room
        .piece_files()
        .iter()
        .any(|p| p == ".claude/settings.json"));
    assert!(room.piece_files().iter().any(|p| p == ".mcp.json"));
    assert!(room.contains(".claude/settings.json") && room.contains(".mcp.json"));
    rig.agent().run(&room, "b", &limits()).await.unwrap();
    let args = rig.log("args-1.txt");
    assert_eq!(
        args_after(&args, "--setting-sources").as_deref(),
        Some("project"),
        "{args}"
    );
    assert!(!args.lines().any(|l| l == "user"), "{args}");
    assert!(args.lines().any(|l| l == "--strict-mcp-config"), "{args}");
    assert!(
        args.lines().any(|l| l == "--disable-slash-commands"),
        "{args}"
    );
    // The client's files are under `code/`; nothing of them is at the working directory.
    let listed = rig.log("files-1.txt");
    assert!(listed.contains("./code/.claude/settings.json"), "{listed}");
    assert!(listed.contains("./code/.mcp.json"), "{listed}");
    assert!(!listed.lines().any(|l| l == "./.mcp.json"), "{listed}");
    assert!(
        !listed.lines().any(|l| l.starts_with("./.claude/")),
        "{listed}"
    );
    // The working directory is the room's root, the folder that holds `code/`.
    let cwd = PathBuf::from(rig.log("cwd-1.txt").trim());
    assert!(cwd.join("code").is_dir() && cwd.join("_camerata").is_dir());
}

#[tokio::test]
async fn the_agent_is_told_where_the_files_are() {
    let rig = Rig::new().call(1, Some(full_replay()), &[], OK_RESULT);
    let room = room_for(&["src/a.rs"], &repo());
    rig.agent()
        .run(&room, "THE BRIEF", &limits())
        .await
        .unwrap();
    let prompt = rig.log("stdin-1.txt");
    assert!(prompt.contains("THE BRIEF"), "{prompt}");
    assert!(prompt.contains("`code/`"), "{prompt}");
    let args = rig.log("args-1.txt");
    assert!(
        !args.contains("THE BRIEF"),
        "the brief is not in argv: {args}"
    );
}

#[tokio::test]
async fn a_read_outside_the_room_fails_the_piece() {
    for (name, input) in [
        ("Read", json!({"file_path": "/Users/auditor/other/x"})),
        (
            "Grep",
            json!({"pattern": "k", "path": "/Users/auditor/other"}),
        ),
        (
            "Glob",
            json!({"pattern": "*.rs", "path": "/Users/auditor/other"}),
        ),
        ("LS", json!({"path": "/Users/auditor/other"})),
        ("Read", json!({"file_path": "@ROOM@/../outside.txt"})),
        ("Read", json!({"file_path": "../outside.txt"})),
        ("Read", json!({"file_path": "~/other/x"})),
        ("Read", json!({"file_path": "$HOME/other/x"})),
        ("Grep", json!({"pattern": "k", "path": "~/other"})),
        ("Glob", json!({"pattern": "../../**/*KEY*"})),
        ("Glob", json!({"pattern": "~/other/*.md"})),
        ("Glob", json!({"pattern": "src/../../x/*"})),
        ("Glob", json!({"pattern": "{../..,x}/*"})),
        ("Glob", json!({"pattern": "$HOME/x"})),
        ("Glob", json!({"pattern": "~/x"})),
        (
            "Glob",
            json!({"pattern": "{/Users/auditor/other,code}/**/*"}),
        ),
        ("Glob", json!({"pattern": "x/{a,../../b}/*"})),
        ("Glob", json!({"pattern": "**/../../*KEY*"})),
        ("Glob", json!({"pattern": "*.rs", "path": "{x,$HOME}/y"})),
        ("Grep", json!({"pattern": "k", "glob": "../**"})),
        (
            "Write",
            json!({"file_path": "/Users/auditor/x", "content": "x"}),
        ),
    ] {
        let rig = Rig::new().call(1, Some(one_call(name, input.clone())), &[], OK_RESULT);
        let room = room_for(&["src/a.rs"], &repo());
        let run = rig.agent().run(&room, "b", &limits()).await.unwrap();
        match &run.stop {
            AgentStop::Failed(why) => assert!(why.contains("outside"), "{name} {input}: {why}"),
            other => panic!("{name} {input}: expected Failed, got {other:?}"),
        }
        assert!(
            !run.trace
                .iter()
                .any(|e| matches!(e, ToolEvent::Read { path, .. } if path.contains("auditor"))),
            "{name}: an outside path is not kept as written"
        );
    }
}

/// Found in two of our own inspections: the agent searched "<state folder>/checklist.md" in place of
/// the file in its room, the call was refused, and the whole part was lost with it.
#[tokio::test]
async fn a_mistyped_path_costs_one_attempt_and_not_the_part() {
    let rig = Rig::new()
        .call(
            1,
            Some(one_call(
                "Grep",
                json!({"pattern": "ARCH", "path": "/Users/auditor/state/checklist.md"}),
            )),
            &[("problems-1.json", problems_json(1, "src/a.rs"))],
            OK_RESULT,
        )
        .call(
            2,
            Some(full_replay()),
            &[
                ("problems-1.json", "[]".to_string()),
                ("unread.json", "[]".to_string()),
            ],
            OK_RESULT,
        );
    let files = vec![f("src/a.rs", &numbered(3, "a"))];
    let meter = crate::ai_audit::UsageMeter::default();
    let (rows, _, _, failed, _, extras) = super::super::run::find_repo(
        &rig.agent(),
        "acme/app",
        &files,
        &[],
        &camerata_rules::RuleSet::default(),
        &crate::cost_cap::RunControls::default(),
        &super::super::run::FinderOptions::new(MODEL),
        Some(&meter),
    )
    .await
    .unwrap();
    assert!(failed.is_empty(), "{failed:?}");
    assert!(rows.is_empty(), "nothing of the first attempt: {rows:?}");
    assert_ne!(
        rig.log("cwd-1.txt"),
        rig.log("cwd-2.txt"),
        "each attempt has its own folder"
    );
    assert!(
        !rig.log("files-2.txt").contains("problems-1.json"),
        "nothing of the first attempt is in it"
    );
    assert_eq!(meter.snapshot().calls, 2, "both are counted");
    assert!(
        meter.spent_usd() > 0.0,
        "{} {:?}",
        meter.spent_usd(),
        meter.snapshot()
    );
    assert!(
        extras
            .notes
            .iter()
            .any(|n| n.contains("was discarded because the agent used a path outside")),
        "{:?}",
        extras.notes
    );
}

/// The whole way of a part whose agent kept its notes in the scratch folder of its own session: the
/// part counts, and it needs no second attempt.
#[tokio::test]
async fn notes_in_the_scratch_folder_of_the_call_do_not_cost_the_part() {
    let note = || json!({"file_path": "@SCRATCH@/notes.md", "content": "x"});
    let made = answer("s1", "File created successfully", None, false);
    let mut made: Value = serde_json::from_str(&made).unwrap();
    made["tool_use_result"] = json!({"type": "create"});
    let made = made.to_string();
    let init = json!({"type": "system", "subtype": "init", "session_id": "@SID@"}).to_string();
    for (lines, counts) in [
        (vec![init, call("s1", "Write", note()), made.clone()], true),
        // Claude Code refused it (the deny rule for that folder).
        (
            vec![
                call("s1", "Write", note()),
                answer("s1", "File is in a directory that is denied", None, true),
            ],
            true,
        ),
        // Without the session id nothing shows whose folder it is.
        (vec![call("s1", "Write", note()), made], false),
    ] {
        let rig = Rig::new().call(1, Some(replay(&lines)), &[], OK_RESULT);
        let room = room_for(&["src/a.rs"], &repo());
        let run = rig.agent().run(&room, "b", &limits()).await.unwrap();
        assert_eq!(run.stop.is_finished(), counts, "{:?}", run.stop);
        assert!(run.trace.is_empty(), "{:?}", run.trace);
    }
}

/// The agent is told, with full paths, where the checklist is and where its own notes go.
#[tokio::test]
async fn the_agent_is_told_its_folder_its_checklist_and_its_place_for_notes() {
    let rig = Rig::new().call(1, Some(full_replay()), &[], OK_RESULT);
    let room = room_for(&["src/a.rs"], &repo());
    rig.agent()
        .run(&room, "THE BRIEF", &limits())
        .await
        .unwrap();
    let (asked, dir) = (rig.log("stdin-1.txt"), rig.log("cwd-1.txt"));
    let dir = dir.trim();
    for part in [
        format!("Your folder is `{dir}`."),
        format!("The checklist is `{dir}/_camerata/checklist.md`."),
        format!("the only place for it is `{dir}/_camerata/out/notes.md`."),
        "makes this whole part worthless".to_string(),
        "that advice does not hold for this task".to_string(),
    ] {
        let at = asked
            .find(&part)
            .unwrap_or_else(|| panic!("{part} is not in {asked}"));
        assert!(at < asked.find("THE BRIEF").unwrap(), "{part} comes first");
    }
    assert!(asked.contains("Notes of your own go to `_camerata/out/notes.md` and nowhere else."));
}

#[tokio::test]
async fn paths_inside_the_room_are_not_outside() {
    let rig = Rig::new().call(
        1,
        Some(replay(&[
            call("i1", "Read", json!({"file_path": "@ROOM@/code/src/a.rs"})),
            answer("i1", "1\tx", Some(30), false),
            call("i2", "Grep", json!({"pattern": "k", "path": "@ROOM@/code"})),
            answer("i2", "none", None, false),
            call(
                "i3",
                "Read",
                json!({"file_path": "@ROOM@/_camerata/checklist.md"}),
            ),
            answer("i3", "1\tx", Some(1), false),
            call(
                "i4",
                "Read",
                json!({"file_path": "@ROOM@/code/../_camerata/checklist.md"}),
            ),
            answer("i4", "1\tx", Some(1), false),
        ])),
        &[],
        OK_RESULT,
    );
    let room = room_for(&["src/a.rs"], &repo());
    let run = rig.agent().run(&room, "b", &limits()).await.unwrap();
    assert_eq!(run.stop, AgentStop::Finished, "{:?}", run.stop);
    let reads: Vec<&str> = run
        .trace
        .iter()
        .filter_map(|e| match e {
            ToolEvent::Read { path, .. } => Some(path.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        reads,
        [
            "src/a.rs",
            "_camerata/checklist.md",
            "_camerata/checklist.md"
        ]
    );
}

#[tokio::test]
async fn a_client_engagement_is_refused_before_a_room_is_written_or_the_program_started() {
    let rig = Rig::new().call(1, Some(full_replay()), &[], OK_RESULT);
    let agent = CliPieceAgent::new(MODEL, rig.path().join("work"), EngagementKind::Client)
        .with_program(rig.program());
    let room = room_for(&["src/a.rs"], &repo());
    let err = agent.run(&room, "b", &limits()).await.expect_err("refused");
    assert!(err.to_string().contains("internal"), "{err}");
    let prior = AgentRun::empty(AgentStop::Finished);
    let err = agent
        .follow_up(
            &room,
            &prior,
            &super::super::FollowUp::text("again"),
            &limits(),
        )
        .await
        .expect_err("refused");
    assert!(err.to_string().contains("internal"), "{err}");
    let work = rig.path().join("work");
    assert_eq!(
        std::fs::read_dir(&work).unwrap().count(),
        0,
        "no room folder was created"
    );
    assert_eq!(
        std::fs::read_dir(rig.path().join("log")).unwrap().count(),
        0,
        "the program was never started"
    );
}

#[tokio::test]
async fn the_call_is_bounded_in_turns_and_keeps_no_session_file() {
    let rig = Rig::new().call(1, Some(full_replay()), &[], OK_RESULT);
    let room = room_for(&["src/a.rs"], &repo());
    let lim = limits();
    rig.agent().run(&room, "b", &lim).await.unwrap();
    let args = rig.log("args-1.txt");
    assert_eq!(
        args_after(&args, "--max-turns"),
        Some(lim.max_turns.to_string()),
        "{args}"
    );
    assert!(
        args.lines().any(|l| l == "--no-session-persistence"),
        "{args}"
    );
}

#[tokio::test]
async fn the_transport_works_with_no_session_file_anywhere() {
    // The stand-in writes no session file; the trace comes from stdout alone.
    let rig = Rig::new().call(1, Some(full_replay()), &[], OK_RESULT);
    let room = room_for(&["src/a.rs", "src/b.rs"], &repo());
    let run = rig.agent().run(&room, "b", &limits()).await.unwrap();
    assert_eq!(run.stop, AgentStop::Finished, "{:?}", run.stop);
    assert!(!run.trace.is_empty());
}

/// A deadline that passes once the call has read `records` stream records, and never before.
/// The bound passing is then ordered after the stand-in printed its trace and after the engine
/// read it, whatever the load: a slow start of the stand-in or a slow reader only delays it
/// (#704: a real two second timer raced the stand-in's start and won on a busy machine, so the
/// trace was empty). The poll interval is only how often it looks, never a bound.
fn after_the_records(records: usize) -> CallDeadline {
    CallDeadline(std::sync::Arc::new(move |_bound, sink: SessionSink| {
        Box::pin(async move {
            loop {
                let kept: usize = sink
                    .snapshot()
                    .iter()
                    .filter_map(|s| sink.stream_lines(&s.session_id))
                    .map(|lines| lines.len())
                    .sum();
                if kept >= records {
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
    }))
}

/// A call still running when its bound passes is stopped there, fails with the bound named, and
/// keeps the work it did (the trace, and the usage read from it). The stand-in prints its trace
/// and then sleeps 30 seconds; the bound passes once the engine has read the whole trace.
#[tokio::test]
async fn a_call_that_passes_the_wall_clock_bound_fails_inside_it_with_the_trace_usage() {
    let replay = full_replay();
    let rig = Rig::new()
        .call(1, Some(replay.clone()), &[], OK_RESULT)
        .sleep(1, 30);
    let room = room_for(&["src/a.rs"], &repo());
    let run = rig
        .agent()
        .with_wall_clock(std::time::Duration::from_secs(2))
        .with_deadline(after_the_records(replay.lines().count()))
        .run(&room, "b", &limits())
        .await
        .expect("a failed run, not an error");
    // Stopped inside its sleep, not waited out: had the run waited for the stand-in, the
    // stand-in would have left its mark before its output closed and the run returned.
    assert!(
        !rig.path().join("log/woke-1").exists(),
        "the call was waited out, not stopped at its bound"
    );
    match &run.stop {
        AgentStop::Failed(why) => assert!(why.contains("wall-clock bound of 2 seconds"), "{why}"),
        other => panic!("expected Failed, got {other:?}"),
    }
    assert!(!run.trace.is_empty(), "the work done is kept");
    assert!(
        run.usage.iter().map(|u| u.input_tokens).sum::<u64>() > 0,
        "usage comes from the trace: {:?}",
        run.usage
    );
}

/// The production bound is the timer: with no test deadline, a call that never answers is
/// stopped when its bound passes on the clock. The clock is paused, so the bound passes in
/// virtual time as soon as the runtime has nothing else to do (no real wait, no race with load);
/// the stand-in sleeps 30 seconds of real time, so only the timer can end the call here.
#[tokio::test(start_paused = true)]
async fn with_no_test_deadline_the_timer_of_the_bound_stops_the_call() {
    let rig = Rig::new()
        .call(1, Some(full_replay()), &[], OK_RESULT)
        .sleep(1, 30);
    let room = room_for(&["src/a.rs"], &repo());
    let started = tokio::time::Instant::now();
    let run = rig
        .agent()
        .with_wall_clock(std::time::Duration::from_secs(7))
        .run(&room, "b", &limits())
        .await
        .expect("a failed run, not an error");
    match &run.stop {
        AgentStop::Failed(why) => assert!(why.contains("wall-clock bound of 7 seconds"), "{why}"),
        other => panic!("expected Failed, got {other:?}"),
    }
    assert!(!rig.path().join("log/woke-1").exists());
    // The timer, not some other limit, ended it: exactly the bound passed on the paused clock.
    assert_eq!(started.elapsed(), std::time::Duration::from_secs(7));
}

#[test]
fn the_wall_clock_bound_follows_the_turn_limit_within_fixed_bounds() {
    use std::time::Duration;
    assert_eq!(
        PieceLimits::for_piece(2, 1.0).wall_clock(),
        Duration::from_secs(3600)
    );
    assert_eq!(
        PieceLimits::for_piece(1000, 1.0).wall_clock(),
        Duration::from_secs(4 * 3600)
    );
    let mut small = PieceLimits::for_piece(2, 1.0);
    small.max_turns = 3;
    assert_eq!(small.wall_clock(), Duration::from_secs(900));
}

/// Coverage (a): when the reply is good, only the last attempt's reads count. The first attempt
/// read src/a.rs and then failed; the retry that answered read src/b.rs only.
#[tokio::test]
async fn a_failed_attempts_reads_never_count_toward_the_retrys_reply() {
    let first = replay(&[
        call("a1", "Read", json!({"file_path": "@ROOM@/code/src/a.rs"})),
        answer("a1", "1\tx", Some(30), false),
    ]);
    let second = replay(&[
        call("b1", "Read", json!({"file_path": "@ROOM@/code/src/b.rs"})),
        answer("b1", "1\tx", Some(3), false),
    ]);
    let rig = Rig::new()
        .call(1, Some(first), &[], OK_RESULT)
        .exit(1, 1)
        .call(2, Some(second), &[], OK_RESULT);
    let room = room_for(&["src/a.rs", "src/b.rs"], &repo());
    let run = rig.agent().run(&room, "b", &limits()).await.unwrap();
    assert_eq!(run.stop, AgentStop::Finished, "{:?}", run.stop);
    let cov = coverage_of(
        "k",
        &[run],
        &room.piece_line_counts(),
        &[],
        room.context_files(),
        None,
    );
    assert_eq!(
        cov.files["src/b.rs"],
        super::super::coverage::FileState::ReadInFull
    );
    assert_eq!(
        cov.files["src/a.rs"],
        super::super::coverage::FileState::NotReviewed,
        "the failed attempt's read does not count"
    );
}

/// Coverage (b): a read before a context compaction is gone from the agent's context.
#[tokio::test]
async fn reads_before_a_context_compaction_do_not_count() {
    let rig = Rig::new().call(
        1,
        Some(replay(&[
            call("c1", "Read", json!({"file_path": "@ROOM@/code/src/a.rs"})),
            answer("c1", "1\tx", Some(30), false),
            json!({"type": "system", "subtype": "compact_boundary"}).to_string(),
            call("c2", "Read", json!({"file_path": "@ROOM@/code/src/b.rs"})),
            answer("c2", "1\tx", Some(3), false),
        ])),
        &[],
        OK_RESULT,
    );
    let room = room_for(&["src/a.rs", "src/b.rs"], &repo());
    let run = rig.agent().run(&room, "b", &limits()).await.unwrap();
    assert_eq!(
        run.trace,
        vec![ToolEvent::Read {
            path: "src/b.rs".into(),
            first_line: 1,
            line_count: 2000,
            lines_returned: 3
        }]
    );
}

/// Coverage (c): Claude Code cuts a line over 2,000 characters, so a read that returned such a
/// line did not show it whole.
#[tokio::test]
async fn a_file_with_a_line_over_two_thousand_characters_is_never_read_in_full_by_trace() {
    let mut text = numbered(10, "w");
    text = text.replacen("// w line 5\n", &format!("// {}\n", "x".repeat(2_500)), 1);
    let files = vec![f("src/w.rs", &text)];
    let rig = Rig::new().call(
        1,
        Some(replay(&[
            call("w1", "Read", json!({"file_path": "@ROOM@/code/src/w.rs"})),
            answer("w1", "1\tx", Some(10), false),
        ])),
        &[],
        OK_RESULT,
    );
    let room = room_for(&["src/w.rs"], &files);
    let run = rig.agent().run(&room, "b", &limits()).await.unwrap();
    let cov = coverage_of(
        "k",
        &[run],
        &room.piece_line_counts(),
        &[],
        room.context_files(),
        None,
    );
    assert_eq!(
        cov.files["src/w.rs"],
        super::super::coverage::FileState::ReadInPart(vec![(1, 4), (6, 10)])
    );
    assert_eq!(cov.still_unread, vec!["src/w.rs".to_string()]);
}

/// A refusal is detected from the result record's stop reason, never from the words of the error.
#[tokio::test]
async fn a_refusal_comes_from_the_structured_stop_reason_not_from_a_word() {
    let refusal = r#"{"type":"result","subtype":"success","is_error":false,"stop_reason":"refusal","result":"no","total_cost_usd":0.5,"usage":{"input_tokens":10,"output_tokens":5}}"#;
    let rig = Rig::new().call(1, Some(full_replay()), &[], refusal);
    let room = room_for(&["src/a.rs"], &repo());
    let run = rig.agent().run(&room, "b", &limits()).await.unwrap();
    assert!(matches!(run.stop, AgentStop::Refused(_)), "{:?}", run.stop);

    // The word alone, in an ordinary failure, is a failure.
    let wordy = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"result":"the refusal handler crashed","total_cost_usd":0.5,"usage":{"input_tokens":10,"output_tokens":5}}"#;
    let rig = Rig::new().call(1, Some(full_replay()), &[], wordy);
    let run = rig.agent().run(&room, "b", &limits()).await.unwrap();
    assert!(matches!(run.stop, AgentStop::Failed(_)), "{:?}", run.stop);
}

#[tokio::test]
async fn running_out_of_turns_is_a_turn_limit_stop() {
    let max_turns = r#"{"type":"result","subtype":"error_max_turns","is_error":true,"result":"partial","total_cost_usd":0.5,"usage":{"input_tokens":10,"output_tokens":5}}"#;
    let rig = Rig::new().call(1, Some(full_replay()), &[], max_turns);
    let room = room_for(&["src/a.rs"], &repo());
    let run = rig.agent().run(&room, "b", &limits()).await.unwrap();
    assert!(
        matches!(run.stop, AgentStop::TurnLimit(_)),
        "{:?}",
        run.stop
    );
}

/// A failed call's tokens come from the result record on stdout when it printed one.
#[tokio::test]
async fn a_failed_calls_usage_comes_from_its_result_record() {
    let rig = Rig::new().call(1, Some(full_replay()), &[], ERR_RESULT);
    let room = room_for(&["src/a.rs"], &repo());
    let run = rig.agent().run(&room, "b", &limits()).await.unwrap();
    assert_eq!(run.usage.len(), 1, "{:?}", run.usage);
    let u = &run.usage[0];
    assert_eq!(u.output_tokens, 5);
    assert_eq!(u.cache_read_input_tokens, 100);
    assert_eq!(u.cache_creation_input_tokens, 50);
    assert_eq!(u.input_tokens, 10 + 100 + 50);
    assert_eq!(u.cost_usd, Some(0.5));
}

/// The session file spells the request id `requestId`: two records of one request are one turn.
#[test]
fn a_session_file_request_id_is_read_in_its_own_spelling() {
    let rec = |out: u64| {
        json!({"type": "assistant", "requestId": "req_1", "message": {"role": "assistant",
            "usage": {"input_tokens": 1, "output_tokens": out}, "content": []}})
        .to_string()
    };
    let parsed = parse_session(
        &format!("{}\n{}\n", rec(3), rec(9)),
        &[PathBuf::from("/room")],
        &BTreeMap::new(),
    );
    assert_eq!(parsed.usage.len(), 1, "{:?}", parsed.usage);
    assert_eq!(parsed.usage[0].output_tokens, 9);
}

/// A turn read from the session file holds its input with the cache read and written folded in,
/// like the turn read from the result record, so the stage row counts the cache once.
#[test]
fn a_session_file_turn_counts_its_input_with_the_cache_folded_in() {
    let rec = json!({"type": "assistant", "requestId": "req_1", "message": {"role": "assistant",
        "usage": {"input_tokens": 100, "output_tokens": 7, "cache_read_input_tokens": 800,
                  "cache_creation_input_tokens": 100}, "content": []}})
    .to_string();
    let parsed = parse_session(&rec, &[PathBuf::from("/room")], &BTreeMap::new());
    assert_eq!(parsed.usage.len(), 1, "{:?}", parsed.usage);
    assert_eq!(parsed.usage[0].input_tokens, 1_000);
    assert_eq!(parsed.usage[0].cache_read_input_tokens, 800);
    assert_eq!(parsed.usage[0].cache_creation_input_tokens, 100);
}

#[tokio::test]
async fn a_successful_call_to_a_tool_outside_the_set_fails_the_piece() {
    for name in ["Bash", "WebFetch", "Task", "SomeFutureTool", "NotebookEdit"] {
        let rig = Rig::new().call(
            1,
            Some(replay(&[
                call("u1", name, json!({"command": "ls ~"})),
                answer("u1", "ok", None, false),
            ])),
            &[],
            OK_RESULT,
        );
        let room = room_for(&["src/a.rs"], &repo());
        let run = rig.agent().run(&room, "b", &limits()).await.unwrap();
        match &run.stop {
            AgentStop::Failed(why) => assert!(why.contains("outside"), "{name}: {why}"),
            other => panic!("{name}: expected Failed, got {other:?}"),
        }
    }
}

#[tokio::test]
async fn a_refused_call_to_a_tool_outside_the_set_and_the_todo_tool_are_fine() {
    let rig = Rig::new().call(
        1,
        Some(replay(&[
            call("u1", "Bash", json!({"command": "ls"})),
            answer("u1", "denied", None, true),
            call("u2", "TodoWrite", json!({"todos": []})),
            answer("u2", "ok", None, false),
        ])),
        &[],
        OK_RESULT,
    );
    let room = room_for(&["src/a.rs"], &repo());
    let run = rig.agent().run(&room, "b", &limits()).await.unwrap();
    assert!(!matches!(run.stop, AgentStop::Failed(_)), "{:?}", run.stop);
}

#[tokio::test]
async fn a_denied_search_inside_the_room_records_nothing_and_one_outside_still_fails() {
    let rig = Rig::new().call(
        1,
        Some(replay(&[
            call("s1", "Grep", json!({"pattern": "k", "path": "@ROOM@/code"})),
            answer("s1", "denied", None, true),
            call("s2", "Glob", json!({"pattern": "src/*.rs"})),
            answer("s2", "denied", None, true),
        ])),
        &[],
        OK_RESULT,
    );
    let room = room_for(&["src/a.rs"], &repo());
    let run = rig.agent().run(&room, "b", &limits()).await.unwrap();
    assert!(
        !run.trace
            .iter()
            .any(|e| matches!(e, ToolEvent::Grep { .. } | ToolEvent::Glob { .. })),
        "{:?}",
        run.trace
    );
    // The same denied calls aimed outside the room fail the piece.
    let rig = Rig::new().call(
        1,
        Some(replay(&[
            call("s1", "Grep", json!({"pattern": "k", "path": "~/other"})),
            answer("s1", "denied", None, true),
        ])),
        &[],
        OK_RESULT,
    );
    let run = rig.agent().run(&room, "b", &limits()).await.unwrap();
    assert!(matches!(run.stop, AgentStop::Failed(_)), "{:?}", run.stop);
}

#[tokio::test]
async fn real_folder_names_with_a_dollar_or_tilde_inside_a_path_are_fine() {
    for (name, input) in [
        ("Glob", json!({"pattern": "routes/$id.tsx"})),
        ("Grep", json!({"pattern": "k", "path": "app/~shared"})),
        ("Glob", json!({"pattern": "{src,routes}/$id.tsx"})),
    ] {
        let rig = Rig::new().call(1, Some(one_call(name, input.clone())), &[], OK_RESULT);
        let room = room_for(&["src/a.rs"], &repo());
        let run = rig.agent().run(&room, "b", &limits()).await.unwrap();
        assert!(
            !matches!(run.stop, AgentStop::Failed(_)),
            "{name} {input}: {:?}",
            run.stop
        );
    }
}

#[tokio::test]
async fn a_write_that_went_through_outside_the_out_folder_fails_the_piece() {
    for (name, input) in [
        (
            "Write",
            json!({"file_path": "@ROOM@/code/src/a.rs", "content": "x"}),
        ),
        ("Write", json!({"file_path": "src/a.rs", "content": "x"})),
        (
            "Edit",
            json!({"file_path": "@ROOM@/_camerata/checklist.md", "old_string": "a", "new_string": "b"}),
        ),
        (
            "MultiEdit",
            json!({"file_path": "@ROOM@/code/src/a.rs", "edits": []}),
        ),
        (
            "NotebookEdit",
            json!({"notebook_path": "@ROOM@/code/n.ipynb", "new_source": "x"}),
        ),
    ] {
        let rig = Rig::new().call(
            1,
            Some(replay(&[
                call("w1", name, input.clone()),
                answer("w1", "ok", None, false),
            ])),
            &[],
            OK_RESULT,
        );
        let room = room_for(&["src/a.rs"], &repo());
        let run = rig.agent().run(&room, "b", &limits()).await.unwrap();
        assert!(
            matches!(run.stop, AgentStop::Failed(_)),
            "{name} {input}: {:?}",
            run.stop
        );
    }
}

#[tokio::test]
async fn writes_into_the_out_folder_and_refused_writes_are_fine() {
    for (name, input, refused) in [
        (
            "Write",
            json!({"file_path": "@ROOM@/_camerata/out/problems-1.json", "content": "x"}),
            false,
        ),
        (
            "Write",
            json!({"file_path": "_camerata/out/x.json", "content": "x"}),
            false,
        ),
        (
            "Edit",
            json!({"file_path": "@ROOM@/code/../_camerata/out/y", "old_string": "a", "new_string": "b"}),
            false,
        ),
        (
            "Write",
            json!({"file_path": "@ROOM@/code/src/a.rs", "content": "x"}),
            true,
        ),
        (
            "Edit",
            json!({"file_path": "@ROOM@/_camerata/checklist.md", "old_string": "a", "new_string": "b"}),
            true,
        ),
    ] {
        let rig = Rig::new().call(
            1,
            Some(replay(&[
                call("w1", name, input.clone()),
                answer("w1", "x", None, refused),
            ])),
            &[],
            OK_RESULT,
        );
        let room = room_for(&["src/a.rs"], &repo());
        let run = rig.agent().run(&room, "b", &limits()).await.unwrap();
        assert!(
            !matches!(run.stop, AgentStop::Failed(_)),
            "{name} {input}: {:?}",
            run.stop
        );
    }
}

#[test]
fn the_cli_agent_does_not_meter_its_own_turns_so_the_runner_records_them() {
    let agent = CliPieceAgent::new(MODEL, PathBuf::from("/run/rooms"), EngagementKind::Internal);
    assert!(!agent.meters_its_own_turns());
}

#[tokio::test]
async fn each_call_leaves_its_stream_records_outside_the_room() {
    let rig = Rig::new()
        .call(1, Some(full_replay()), &[], OK_RESULT)
        .call(2, Some(full_replay()), &[], OK_RESULT);
    let traces = rig.path().join("finder-traces");
    let agent = rig.agent().with_trace_dir(traces.clone());
    let room = room_for(&["src/a.rs"], &repo());
    let first = agent.run(&room, "b", &limits()).await.unwrap();
    agent
        .follow_up(
            &room,
            &first,
            &super::super::FollowUp::text("again".to_string()),
            &limits(),
        )
        .await
        .unwrap();
    let mut files: Vec<PathBuf> = std::fs::read_dir(&traces)
        .expect("the trace folder exists")
        .flatten()
        .map(|e| e.path())
        .collect();
    files.sort();
    assert_eq!(files.len(), 2, "one trace file per call: {files:?}");
    for f in &files {
        assert_eq!(f.extension().and_then(|e| e.to_str()), Some("jsonl"));
        let text = std::fs::read_to_string(f).unwrap();
        let records: Vec<Value> = text
            .lines()
            .map(|l| serde_json::from_str(l).expect("each line is one JSON record"))
            .collect();
        assert!(records.iter().any(|r| r["type"] == "assistant"), "{text}");
        assert!(records.iter().any(|r| r["type"] == "result"), "{text}");
    }
    let mut room_tree = BTreeMap::new();
    read_tree(&rig.path().join("work"), &mut room_tree);
    assert!(
        room_tree
            .keys()
            .all(|p| !p.to_string_lossy().contains("finder-traces")
                && p.extension().and_then(|e| e.to_str()) != Some("jsonl")),
        "nothing of the trace is under the room: {:?}",
        room_tree.keys()
    );
    assert!(agent
        .trace_note()
        .is_some_and(|n| n.contains("finder-traces")));
}

// ── Claude Code's own saved tool result ─────────────────────────────────────────────────────────

const SAVED_ROOM: &str = "/Users/auditor/work/state/camerata/runs/r1/finder-rooms/room-3d4f-ab_c";
const SAVED_PROJECT: &str =
    "-Users-auditor-work-state-camerata-runs-r1-finder-rooms-room-3d4f-ab-c";

/// The id of the call whose result was saved: Claude Code names the saved file by it.
const SAVED_CALL: &str = "toolu_011jz";

fn saved_path(project: &str, session: &str, sub: &str) -> String {
    format!("/Users/auditor/.claude/projects/{project}/{session}/{sub}/{SAVED_CALL}.txt")
}

/// What Claude Code answers when a result was too large and it saved it to `saved`.
fn saved_note(saved: &str) -> String {
    format!(
        "<persisted-output>\nOutput too large (25.2KB). Full output saved to: {saved}\n\nPreview (first 2KB):\n1:a\n</persisted-output>"
    )
}

/// A stream where a Grep result was too large and Claude Code saved it to `saved`, then the model
/// ran `tool` with `input` on `named`.
fn saved_result_stream(saved: &str, tool: &str, input: Value) -> String {
    [
        tool_use(SAVED_CALL, "Grep", json!({"pattern": "x"})),
        user_result(SAVED_CALL, &saved_note(saved), None),
        tool_use("r1", tool, input),
        user_result("r1", "15\tline", None),
    ]
    .join("\n")
}

fn parse_saved(stream: &str) -> super::ParsedSession {
    parse_saved_in(stream, Path::new("/Users/auditor/.claude"))
}

fn parse_saved_in(stream: &str, claude_dir: &Path) -> super::ParsedSession {
    let folders = super::ClaudeFolders {
        roots: vec![PathBuf::from(SAVED_ROOM)],
        state: claude_dir.to_path_buf(),
        temp: Vec::new(),
    };
    super::parse_session_in(stream, &BTreeMap::new(), &folders)
}

/// The two ways to read a saved result: a Read of it and a search in it.
fn reads_of(path: &str) -> [(&'static str, Value); 2] {
    [
        ("Read", json!({"file_path": path})),
        ("Grep", json!({"pattern": "x", "path": path})),
    ]
}

fn user_result(id: &str, content: &str, num_lines: Option<u64>) -> String {
    let mut r = json!({"type": "user", "message": {"content": [
        {"type": "tool_result", "tool_use_id": id, "content": content}]}});
    if let Some(n) = num_lines {
        r["toolUseResult"] = json!({"type": "text", "file": {"numLines": n}});
    }
    r.to_string()
}

fn tool_use(id: &str, name: &str, input: Value) -> String {
    json!({"type": "assistant", "message": {"content": [
        {"type": "tool_use", "id": id, "name": name, "input": input}]}})
    .to_string()
}

/// Hardening: only Claude Code's own `<persisted-output>` framing announces a saved file. A room
/// file whose text says "Full output saved to:" does not.
#[test]
fn a_file_that_says_it_was_saved_elsewhere_announces_nothing() {
    let saved = saved_path(SAVED_PROJECT, "df722648-ec6a", "tool-results");
    let stream = [
        tool_use("r0", "Read", json!({"file_path": "src/a.rs"})),
        user_result(
            "r0",
            &format!("1\t// Full output saved to: {saved}\n"),
            None,
        ),
        tool_use("r1", "Read", json!({"file_path": saved})),
        user_result("r1", "1\tx", None),
    ]
    .join("\n");
    let parsed = parse_saved(&stream);
    assert_eq!(parsed.outside, vec![saved]);
}

/// Hardening: the part before `.claude` must be Claude Code's own state folder.
#[test]
fn a_saved_path_under_another_dot_claude_folder_stays_outside() {
    let saved = format!(
        "/Users/auditor/other/.claude/projects/{SAVED_PROJECT}/df722648-ec6a/tool-results/toolu_011jz.txt"
    );
    let parsed = parse_saved(&saved_result_stream(
        &saved,
        "Read",
        json!({"file_path": saved}),
    ));
    assert_eq!(parsed.outside, vec![saved]);
}

/// Hardening: a Read result in the persisted-output framing showed only a preview, so it covers
/// nothing even when the tool reports many lines.
#[test]
fn a_read_that_came_back_as_a_saved_preview_covers_no_lines() {
    let saved = saved_path(SAVED_PROJECT, "df722648-ec6a", "tool-results");
    let framed = format!(
        "<persisted-output>\nOutput too large (90KB). Full output saved to: {saved}\n\nPreview (first 2KB):\n1\ta\n</persisted-output>"
    );
    let stream = [
        tool_use("r0", "Read", json!({"file_path": "src/a.rs"})),
        user_result("r0", &framed, Some(500)),
    ]
    .join("\n");
    let parsed = parse_saved(&stream);
    let covered: usize = parsed
        .trace
        .iter()
        .map(|e| match e {
            ToolEvent::Read { lines_returned, .. } => *lines_returned,
            _ => 0,
        })
        .sum();
    assert_eq!(covered, 0, "{:?}", parsed.trace);
}

/// The saved file of the agent's own earlier call is not outside the room and covers nothing.
#[test]
fn a_read_of_the_saved_result_of_its_own_call_is_not_outside() {
    let saved = saved_path(SAVED_PROJECT, "df722648-ec6a", "tool-results");
    let parsed = parse_saved(&saved_result_stream(
        &saved,
        "Read",
        json!({"file_path": saved, "offset": 15}),
    ));
    assert!(parsed.outside.is_empty(), "{:?}", parsed.outside);
    assert!(
        !parsed
            .trace
            .iter()
            .any(|e| matches!(e, ToolEvent::Read { .. })),
        "{:?}",
        parsed.trace
    );
}

#[test]
fn a_saved_result_path_that_is_not_the_one_announced_stays_outside() {
    let saved = saved_path(SAVED_PROJECT, "df722648-ec6a", "tool-results");
    let cases = [
        saved_path(SAVED_PROJECT, "other-session", "tool-results"),
        saved_path(SAVED_PROJECT, "df722648-ec6a", "memory"),
        saved_path(
            "-Users-auditor-work-state-camerata-runs-r1-finder-rooms-room-OTHER",
            "df722648-ec6a",
            "tool-results",
        ),
        format!("/Users/auditor/.claude/projects/{SAVED_PROJECT}/df722648-ec6a/tool-results/../../x.txt"),
    ];
    for path in cases {
        for (tool, input) in reads_of(&path) {
            let parsed = parse_saved(&saved_result_stream(&saved, tool, input));
            assert_eq!(parsed.outside, vec![path.clone()], "{tool} {path}");
        }
    }
}

/// Only a Read of the saved file and a search in it get the exception, and only when the
/// announced path is in this room's project folder (a result saved elsewhere is not trusted just
/// because a result said so).
#[test]
fn only_a_read_of_the_saved_result_or_a_search_in_it_is_exempt() {
    let saved = saved_path(SAVED_PROJECT, "df722648-ec6a", "tool-results");
    let folder = saved.rsplit_once('/').unwrap().0.to_string();
    for (tool, input) in [
        ("Glob", json!({"pattern": saved})),
        ("Glob", json!({"pattern": "*", "path": folder})),
        ("LS", json!({"path": folder})),
        ("LS", json!({"path": saved})),
        ("Grep", json!({"pattern": "x", "path": folder})),
        (
            "Grep",
            json!({"pattern": "x", "path": saved, "glob": "../**"}),
        ),
        ("Write", json!({"file_path": saved, "content": "x"})),
        (
            "Edit",
            json!({"file_path": saved, "old_string": "a", "new_string": "b"}),
        ),
    ] {
        let parsed = parse_saved(&saved_result_stream(&saved, tool, input.clone()));
        assert!(!parsed.outside.is_empty(), "{tool} {input}");
    }
    let foreign = saved_path("-Users-auditor-elsewhere", "df722648-ec6a", "tool-results");
    for (tool, input) in reads_of(&foreign) {
        let parsed = parse_saved(&saved_result_stream(&foreign, tool, input));
        assert_eq!(parsed.outside, vec![foreign.clone()], "{tool}");
    }
}

/// Claude Code names a saved file by the id of the call it answers. A search of one file without
/// line numbers returns its lines bare, so a file could hold the framing: the name it gives can't
/// be the id of the very call that found it.
#[test]
fn a_saved_file_that_is_not_named_by_its_own_call_stays_outside() {
    let folder =
        format!("/Users/auditor/.claude/projects/{SAVED_PROJECT}/df722648-ec6a/tool-results");
    for name in [
        "toolu_other.txt",
        "toolu_011jz",
        "toolu_011jz.json",
        "toolu_011jz.txt.txt",
        "sub/toolu_011jz.txt",
    ] {
        let path = format!("{folder}/{name}");
        for (tool, input) in reads_of(&path) {
            let parsed = parse_saved(&saved_result_stream(&path, tool, input));
            assert_eq!(parsed.outside, vec![path.clone()], "{tool} {name}");
        }
    }
}

/// A symbolic link at the saved file, or at a folder of this call above it, can lead anywhere.
#[cfg(unix)]
#[test]
fn a_saved_result_behind_a_symbolic_link_stays_outside() {
    let parts = [
        SAVED_PROJECT,
        "df722648-ec6a",
        "tool-results",
        "toolu_011jz.txt",
    ];
    for linked in [None, Some(0), Some(1), Some(2), Some(3)] {
        let dir = tempfile::tempdir().unwrap();
        let claude = dir.path().join("claude");
        let elsewhere = dir.path().join("elsewhere");
        std::fs::create_dir_all(claude.join("projects")).unwrap();
        std::fs::create_dir_all(&elsewhere).unwrap();
        let mut at = claude.join("projects");
        for (n, part) in parts.iter().enumerate() {
            let (made, shown) = (elsewhere.join(n.to_string()), at.join(part));
            let real = if linked == Some(n) { &made } else { &shown };
            if n == 3 {
                std::fs::write(real, "1:a\n").unwrap();
            } else {
                std::fs::create_dir(real).unwrap();
            }
            if linked == Some(n) {
                std::os::unix::fs::symlink(&made, &shown).unwrap();
            }
            at = shown;
        }
        let saved = at.to_string_lossy().into_owned();
        assert!(std::fs::read(&saved).is_ok(), "the file is there");
        for (tool, input) in reads_of(&saved) {
            let parsed = parse_saved_in(&saved_result_stream(&saved, tool, input), &claude);
            let want = linked.map(|_| saved.clone());
            assert_eq!(parsed.outside, Vec::from_iter(want), "{tool} {linked:?}");
        }
    }
}

/// The calls of a real run: a search of the checklist was too large, Claude Code saved the answer
/// in its own session folder, and the agent read that file and then searched in it. (The search
/// failed the whole piece.)
fn saved_search_replay() -> Vec<String> {
    vec![
        call("i1", "Read", json!({"file_path": "@ROOM@/code/src/a.rs"})),
        answer("i1", "1\tx", Some(30), false),
        call(
            "toolu_01A",
            "Grep",
            json!({"pattern": "line", "path": "@ROOM@/code/src", "output_mode": "content", "head_limit": 0}),
        ),
        answer(
            "toolu_01A",
            &saved_note("@SAVED@/toolu_01A.txt"),
            None,
            false,
        ),
        call(
            "i2",
            "Read",
            json!({"file_path": "@SAVED@/toolu_01A.txt", "offset": 1, "limit": 200}),
        ),
        answer("i2", "1\tsrc/b.rs:1:// b line 1", Some(3), false),
        call(
            "i3",
            "Grep",
            json!({"pattern": "b line", "path": "@SAVED@/toolu_01A.txt", "glob": "*.txt",
                   "type": "txt", "output_mode": "content", "head_limit": 0}),
        ),
        answer("i3", "1:src/b.rs:1:// b line 1", None, false),
    ]
}

/// The piece finishes. The trace holds the read and the search of the room and nothing for the
/// saved copy: `src/b.rs` was only found by a search, so it is not read.
#[tokio::test]
async fn a_search_in_the_saved_result_of_its_own_call_does_not_fail_the_piece() {
    let rig = Rig::new().call(1, Some(replay(&saved_search_replay())), &[], OK_RESULT);
    let room = room_for(&["src/a.rs", "src/b.rs"], &repo());
    let run = rig.agent().run(&room, "b", &limits()).await.unwrap();
    assert_eq!(run.stop, AgentStop::Finished, "{:?}", run.stop);
    assert_eq!(
        run.trace,
        vec![
            ToolEvent::Read {
                path: "src/a.rs".into(),
                first_line: 1,
                line_count: 2000,
                lines_returned: 30
            },
            ToolEvent::Grep {
                pattern: "line".into(),
                within: Some("src/**".into())
            },
        ]
    );
    let cov = coverage_of(
        "k",
        &[run],
        &room.piece_line_counts(),
        &[],
        room.context_files(),
        None,
    );
    use super::super::coverage::FileState;
    assert_eq!(cov.files["src/a.rs"], FileState::ReadInFull);
    assert_eq!(cov.files["src/b.rs"], FileState::NotReviewed);
}

/// A second attempt is another session: the file the first one was given is not its own.
#[tokio::test]
async fn a_saved_result_of_an_earlier_attempt_fails_the_piece() {
    let second = replay(&saved_search_replay()[6..]);
    let rig = Rig::new()
        .call(1, Some(replay(&saved_search_replay())), &[], OK_RESULT)
        .exit(1, 1)
        .call(2, Some(second), &[], OK_RESULT);
    let room = room_for(&["src/a.rs", "src/b.rs"], &repo());
    let run = rig.agent().run(&room, "b", &limits()).await.unwrap();
    match &run.stop {
        AgentStop::Failed(why) => assert!(why.contains("toolu_01A.txt"), "{why}"),
        other => panic!("expected Failed, got {other:?}"),
    }
}

#[test]
fn a_search_is_recorded_with_the_files_it_was_limited_to() {
    let within = |folder, glob, kind, most| super::searched_files(folder, glob, kind, most);
    let is = |pattern: &str| Some(pattern.to_string());
    assert_eq!(within(None, "", "", 0), None, "the whole room");
    assert_eq!(within(Some("."), "", "", 250), None);
    assert_eq!(within(Some("1-api"), "", "", 0), is("1-api/**"));
    assert_eq!(within(Some("1-api"), "*.js", "", 0), is("1-api/**/*.js"));
    assert_eq!(
        within(Some("1-api"), "src/*.js", "", 0),
        is("1-api/src/*.js")
    );
    assert_eq!(within(Some("app/[id]"), "", "", 0), is("app/[[]id[]]/**"));
    assert_eq!(within(None, "**/*.js", "", 0), is("**/*.js"));
    assert_eq!(within(None, "code/1-api/**", "", 0), is("1-api/**"));
    // What the trace cannot say names no file, so the search proves nothing.
    for unknown in [
        within(None, "1-api/**", "", 0),
        within(None, "", "js", 0),
        within(None, "", "", 1),
    ] {
        assert_eq!(unknown, is(super::LIMIT_NOT_KNOWN));
    }
}
