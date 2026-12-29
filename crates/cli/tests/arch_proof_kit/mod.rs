//! The kit of the proof apps' tests (#1663): the saved finder answers and the playback of a
//! whole inspection over them, with no model and no network.
//!
//! The saved answers (`answers/<app>.json`) are what a finder would write for the app: one
//! problem per entry, in the finder's own words, at the line whose text it quotes. The playback
//! builds the apps into git repositories, runs the whole inspection with the real finder
//! transport over a scripted wire that writes those answers, and hands back the client package.
//! Every request the run sends is kept, so a test can prove that no text of a key reached it.
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use camerata::inspect_cmd::finder::FinderArgs;
use camerata::inspect_cmd::{run_inspect_pipeline_with, InspectArgs, InspectOutcome, Seams};
use camerata_server::ai_audit::agent_finder::api_agent::scripted::{ScriptedFailure, ScriptedWire};
use camerata_server::ai_audit::agent_finder::api_agent::ApiPieceAgent;
use camerata_server::ai_audit::agent_finder::brief_text::{
    COMPARE_BRIEF, DATABASE_BRIEF, JOINTS_BRIEF, SECOND_READER_BRIEF, TRACE_BRIEF,
};
use camerata_server::ai_audit::agent_finder::run::{
    with_agent_factory_override, AgentFactoryOverride,
};
use camerata_server::ai_audit::agent_finder::{
    AgentRun, ConversationHandle, FinderChoice, FollowUp, PieceAgent, PieceLimits, Room,
    DEFAULT_FINDER_MODEL,
};
use camerata_server::ai_audit::{BatchSeam, UsageMeter};
use camerata_server::llm::{LlmResponse, ProjectBackend};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::rehearsal::{self, Batches, Scale, Spend};

/// Words that would tell a reader where a case is, as whole words in any letter case.
const GIVEAWAYS: [&str; 26] = [
    "todo",
    "fixme",
    "hack",
    "xxx",
    "bug",
    "buggy",
    "race",
    "racy",
    "unbounded",
    "atomic",
    "non-atomic",
    "planted",
    "trap",
    "twin",
    "unsafe",
    "vulnerable",
    "insecure",
    "leak",
    "leaks",
    "fault",
    "faulty",
    "waterfall",
    "naive",
    "oops",
    "deliberately",
    "intentionally",
];

/// Ordinary calls that hold such a word: Django's database transaction and JavaScript's own way to
/// take the first of several promises.
const NO_GIVEAWAYS: [&str; 2] = ["transaction.atomic", "Promise.race"];

/// Where `text` holds such a word, as `line: word`.
pub fn giveaways_in(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let comment = ["#", "//", "--", "*"]
            .iter()
            .any(|opener| line.trim_start().starts_with(opener));
        let line = NO_GIVEAWAYS
            .iter()
            .filter(|_| !comment)
            .fold(line.to_string(), |line, call| line.replace(call, ""));
        let words: Vec<String> = line
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
            .map(str::to_ascii_lowercase)
            .collect();
        for word in GIVEAWAYS {
            if words.iter().any(|w| w == word) {
                found.push(format!("{}: {word}", n + 1));
            }
        }
    }
    found
}

/// One saved answer: a problem the finder writes, at the one line of `path` whose text is
/// `code`, in the app named `app`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    pub app: String,
    pub path: String,
    pub code: String,
    /// What the finder quotes, when that is not `code` itself: it names the line `code` is on.
    #[serde(default)]
    pub quote: Option<String>,
    pub label: String,
    pub severity: String,
    pub title: String,
    pub what: String,
    pub why: String,
    pub business: String,
    pub fix: String,
    /// The ways of doing it that the finder counts in the app, for a rule that offers several:
    /// the option that three other places use, then the option that this place uses.
    #[serde(default)]
    pub ways: Option<[String; 2]>,
    /// Why the finder is not sure. Without it, it is.
    #[serde(default)]
    pub unsure_why: Option<String>,
}

/// The saved answers of every app under `answers`.
pub fn load_answers(answers: &Path) -> Vec<Answer> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(answers)
        .unwrap_or_else(|e| panic!("{}: {e}", answers.display()))
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    paths.sort();
    let mut out = Vec::new();
    for path in paths {
        let text = std::fs::read_to_string(&path).unwrap();
        let list: Vec<Answer> =
            serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        out.extend(list);
    }
    out
}

/// The line numbers of `file` (1-based) whose text, trimmed, is `code` trimmed.
pub fn lines_quoting(file: &str, code: &str) -> Vec<usize> {
    file.lines()
        .enumerate()
        .filter(|(_, l)| l.trim() == code.trim())
        .map(|(i, _)| i + 1)
        .collect()
}

/// A size with no fault played: no 429 burst, no slow batch, no hiccup.
pub const CALM: Scale = Scale {
    name: "arch-proof",
    divisor: 1,
    file_lines: 0,
    force_pieces: None,
    slow_polls: 0,
    burst: 0,
    finder_hiccups: 0,
    core_min_pieces: 1,
};

/// What every scripted wire of the playback shares.
pub struct Seen {
    /// Every request body the finder sent, as text.
    pub bodies: Mutex<Vec<String>>,
    /// The answers the script wrote, by (app, path, line).
    pub written: Mutex<BTreeSet<(String, String, usize)>>,
    pub spend: Arc<Spend>,
    pub turns: AtomicUsize,
    pub other: AtomicBool,
}

struct Wire {
    turns: Vec<Vec<Value>>,
    seen: Arc<Seen>,
}

#[async_trait]
impl ScriptedWire for Wire {
    async fn send(&self, body: &Value, _use_caching: bool) -> Result<LlmResponse, ScriptedFailure> {
        self.seen.bodies.lock().unwrap().push(body.to_string());
        self.seen.turns.fetch_add(1, Ordering::SeqCst);
        let assistant_turns = body["messages"]
            .as_array()
            .map_or(0, |m| m.iter().filter(|x| x["role"] == "assistant").count());
        let micro = self.seen.spend.charge(rehearsal::FINDER_TURN_MICRO);
        Ok(match self.turns.get(assistant_turns) {
            Some(calls) => {
                let blocks: Vec<Value> = calls
                    .iter()
                    .enumerate()
                    .map(|(k, c)| {
                        let mut call = c.clone();
                        call["id"] = json!(format!("toolu_{assistant_turns}_{k}"));
                        call
                    })
                    .collect();
                rehearsal::message_reply(blocks, "tool_use", 20_000, 800, micro)
            }
            None => rehearsal::message_reply(
                vec![json!({"type": "text", "text": "Done."})],
                "end_turn",
                20_000,
                200,
                micro,
            ),
        })
    }
}

/// Every file of every app under `apps`, relative to its app, by app.
pub fn app_files(apps: &Path) -> BTreeMap<String, BTreeSet<String>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeSet<String>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let rel = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(rel);
            }
        }
    }
    let mut out = BTreeMap::new();
    for entry in std::fs::read_dir(apps).unwrap().flatten() {
        if entry.path().is_dir() {
            let mut files = BTreeSet::new();
            walk(&entry.path(), &entry.path(), &mut files);
            out.insert(entry.file_name().to_string_lossy().into_owned(), files);
        }
    }
    out
}

/// The text of a room file with the Read numbering (`<n>\t`) taken off each line.
fn plain(text: &str) -> String {
    text.lines()
        .map(|l| l.split_once('\t').map_or(l, |(_, rest)| rest))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The file paths of a `tree.txt`: after a line of help, a folder's whole path ending in `/`
/// (the root is `./`), then its files, one a line, two spaces in (`group_tree` in the room).
fn tree_paths(tree: &str) -> BTreeSet<String> {
    let mut folder = String::new();
    let mut paths = BTreeSet::new();
    for line in tree.lines().skip(1) {
        if let Some(path) = line.strip_suffix('/') {
            folder = if path == "." {
                String::new()
            } else {
                format!("{path}/")
            };
        } else if let Some(name) = line.strip_prefix("  ") {
            paths.insert(format!("{folder}{name}"));
        }
    }
    paths
}

/// How many lines of the room's files read the same in `app`, a folder of `root`. Lines and not
/// whole files, because the room blanks what looks like a secret in a file.
fn same_lines(room: &Room, root: &Path, app: &str) -> usize {
    let root = root.join(app);
    room.piece_files()
        .iter()
        .map(|path| {
            let on_disk = std::fs::read_to_string(root.join(path)).unwrap_or_default();
            let held = room.piece_file_text(path).unwrap_or_default();
            plain(&held)
                .lines()
                .zip(on_disk.lines())
                .filter(|(held, on_disk)| held.trim_end() == on_disk.trim_end())
                .count()
        })
        .sum()
}

/// The app a room was built from. A room does not name its repository, and an app and its twin
/// share most paths, so it is told by the files: the repository's whole file list when the room
/// has one (`_camerata/context/tree.txt`, in a piece of a split repository), else its own files.
/// The app whose files match the most of them and miss the fewest; between two with the same
/// files, the one that holds more of the room's lines.
fn room_app(room: &Room, root: &Path, apps: &BTreeMap<String, BTreeSet<String>>) -> Option<String> {
    let listed: BTreeSet<String> = match room.read("_camerata/context/tree.txt", 1, 100_000) {
        Ok(page) if page.lines_returned > 0 => tree_paths(&plain(&page.text)),
        _ => room.piece_files().iter().cloned().collect(),
    };
    apps.iter()
        .map(|(app, files)| {
            let hit = listed.intersection(files).count() as i64;
            let miss = listed.difference(files).count() as i64;
            (hit - 2 * miss, app)
        })
        .filter(|(score, _)| *score > 0)
        .map(|(score, app)| (score, same_lines(room, root, app), app))
        .max()
        .map(|(_, _, app)| app.clone())
}

/// The saved answers this room holds: those of its app whose file is in the room, at the one
/// line whose text the answer quotes.
fn answers_in_room<'a>(
    room: &Room,
    answers: &'a [Answer],
    root: &Path,
    apps: &BTreeMap<String, BTreeSet<String>>,
) -> Vec<(&'a Answer, usize)> {
    let Some(app) = room_app(room, root, apps) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for answer in answers.iter().filter(|a| a.app == app) {
        let Some(text) = room.piece_file_text(&answer.path) else {
            continue;
        };
        if let [line] = lines_quoting(&plain(&text), &answer.code).as_slice() {
            out.push((answer, *line));
        }
    }
    out
}

/// What the comparison of an app with its server or its database is played with (#1776): the lists
/// each app's agents write, and what the reviewer of the differences answers.
#[derive(Debug, Clone, Default)]
pub struct Compared {
    pub lists: BTreeMap<String, Vec<Value>>,
    pub second_look: Vec<Value>,
    /// The answers about the database, and the names the reviewer searches the schema files for.
    pub database: Vec<Value>,
    pub database_names: Vec<String>,
    /// What the agent that traces open questions answers.
    pub traced: Vec<Value>,
}

/// The agent that traces open questions: it reads its questions and every place it names, and
/// answers.
pub fn trace(room: &Room, answers: &[Value]) -> Vec<Vec<Value>> {
    let read = |path: &str| {
        assert!(room.contains(path), "{path} is in the agent's room");
        rehearsal::tool("Read", json!({"file_path": path}))
    };
    let suppliers = answers.iter().filter_map(|a| a["suppliers"].as_array());
    let files: BTreeSet<&str> = suppliers
        .flatten()
        .filter_map(|s| s["path"].as_str())
        .collect();
    vec![
        vec![read("_camerata/trace/questions.md")],
        files.into_iter().map(read).collect(),
        vec![rehearsal::tool(
            "Write",
            json!({
                "file_path": "_camerata/out/answers-1.json",
                "content": json!(answers).to_string(),
            }),
        )],
    ]
}

/// The second reader of what was traced: it finds no way round and quotes the line of each finding.
fn find_no_way(room: &Room) -> Vec<Vec<Value>> {
    const SHEET: &str = "_camerata/trace/challenge.md";
    let sheet = room.read(SHEET, 1, 100_000).unwrap().text;
    let mut answers: Vec<Value> = Vec::new();
    for line in sheet.lines().filter_map(|l| l.split_once('\t')) {
        if let Some(n) = line.1.strip_prefix("## Finding ") {
            let n: u32 = n.parse().unwrap();
            answers.push(json!({
                "n": n, "answer": "cannot_happen", "how": "every way to it is closed",
                "only_line": "the reported line closes them", "shown_by": [],
            }));
        }
        let place = line
            .1
            .strip_prefix("Place: ")
            .and_then(|p| p.rsplit_once(" line "));
        if let (Some((path, n)), Some(answer)) = (place, answers.last_mut()) {
            let n: usize = n.parse().unwrap();
            let text = room.piece_file_text(path).unwrap();
            let quote = text.lines().nth(n - 1).unwrap().split_once('\t').unwrap().1;
            answer["shown_by"] = json!([{"path": path, "line": n, "quote": quote.trim()}]);
        }
    }
    let write = json!({
        "file_path": "_camerata/out/answers-1.json",
        "content": json!(answers).to_string(),
    });
    vec![
        vec![rehearsal::tool("Read", json!({"file_path": SHEET}))],
        vec![rehearsal::tool("Write", write)],
    ]
}

/// The reviewer of the differences: it reads its questions and every file it answers from, where
/// the `other` side stands, searches for `words`, and answers.
fn second_look(room: &Room, answers: &[Value], other: &str, words: &[String]) -> Vec<Vec<Value>> {
    let read = |path: &str| {
        assert!(room.contains(path), "{path} is in the reviewer's room");
        rehearsal::tool("Read", json!({"file_path": path}))
    };
    let files: BTreeSet<&str> = answers
        .iter()
        .filter_map(|a| a[other]["path"].as_str())
        .collect();
    let grep = |word: &String| rehearsal::tool("Grep", json!({ "pattern": word }));
    vec![
        vec![read("_camerata/compare/questions.md")],
        files.into_iter().map(read).collect(),
        words.iter().map(grep).collect(),
        vec![rehearsal::tool(
            "Write",
            json!({
                "file_path": "_camerata/out/answers-1.json",
                "content": json!(answers).to_string(),
            }),
        )],
    ]
}

/// The script of one piece: read every file in full, write the saved answers this room holds,
/// read the checklist and answer each rule (with its problems where there are some), then the
/// card and the list of files not read.
fn script_for(
    room: &Room,
    joints: bool,
    answers: &[Answer],
    root: &Path,
    apps: &BTreeMap<String, BTreeSet<String>>,
    seen: &Seen,
    lists: Option<&Compared>,
) -> Vec<Vec<Value>> {
    let write = |file: &str, text: String| {
        rehearsal::tool(
            "Write",
            json!({"file_path": format!("_camerata/out/{file}"), "content": text}),
        )
    };
    if joints {
        return vec![vec![
            write("problems-1.json", "[]".to_string()),
            write("leads-answers.json", json!({"answers": []}).to_string()),
        ]];
    }
    let counts = room.piece_line_counts();
    let mut reads: Vec<Value> = Vec::new();
    for (path, lines) in &counts {
        let mut first = 1usize;
        while first <= *lines {
            let out = room.read(path, first, 2_000).unwrap();
            if out.lines_returned == 0 {
                break;
            }
            reads.push(rehearsal::tool(
                "Read",
                json!({"file_path": path, "offset": first, "limit": 2_000}),
            ));
            first += out.lines_returned;
        }
    }
    let mut turns: Vec<Vec<Value>> = reads.chunks(8).map(<[Value]>::to_vec).collect();

    let here = answers_in_room(room, answers, root, apps);
    let mut by_rule: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    let mut ways: BTreeMap<String, Value> = BTreeMap::new();
    let mut problems = Vec::new();
    for (n, (answer, line)) in here.iter().enumerate() {
        let n = n + 1;
        by_rule
            .entry(answer.label.to_ascii_uppercase())
            .or_default()
            .push(n as u32);
        if let Some([usual, here]) = &answer.ways {
            let text = plain(&room.piece_file_text(&answer.path).unwrap());
            let others: Vec<String> = text
                .lines()
                .enumerate()
                .filter(|(i, l)| i + 1 != *line && !l.trim().is_empty())
                .map(|(i, _)| format!("{}:{}", answer.path, i + 1))
                .take(3)
                .collect();
            ways.insert(
                answer.label.to_ascii_uppercase(),
                json!([
                    {"id": usual, "count": others.len(), "places": others},
                    {"id": here, "count": 1, "places": [format!("{}:{line}", answer.path)]},
                ]),
            );
        }
        seen.written
            .lock()
            .unwrap()
            .insert((answer.app.clone(), answer.path.clone(), *line));
        let mut problem = json!({
            "n": n, "path": answer.path, "line": line, "end_line": line,
            "severity": answer.severity, "title": answer.title,
            "code": answer.quote.as_deref().unwrap_or(&answer.code).trim(),
            "what": answer.what, "why": answer.why, "business": answer.business,
            "fix": answer.fix, "sure": "yes", "effort": "medium", "label": answer.label,
        });
        if let Some(why) = &answer.unsure_why {
            problem["sure"] = json!("unsure");
            problem["unsure_why"] = json!(why);
        }
        problems.push(problem);
    }
    turns.push(vec![write(
        "problems-1.json",
        Value::Array(problems).to_string(),
    )]);

    if let Some(lists) = lists {
        let app = room_app(room, root, apps).expect("the room is one of an app");
        let mut entries = lists.lists[&app].clone();
        entries.retain(|e| room.piece_file_text(e["path"].as_str().unwrap()).is_some());
        turns.push(vec![write(
            "app-server-1.json",
            Value::Array(entries).to_string(),
        )]);
    }

    let mut checklist = String::new();
    let mut checklist_reads: Vec<Value> = Vec::new();
    let mut page_first = 1usize;
    loop {
        let page = room
            .read_plain("_camerata/checklist.md", page_first, 2_000)
            .unwrap();
        if page.lines_returned == 0 {
            break;
        }
        checklist.push_str(&page.text);
        checklist_reads.push(rehearsal::tool(
            "Read",
            json!({"file_path": "_camerata/checklist.md", "offset": page_first, "limit": 2_000}),
        ));
        page_first += page.lines_returned;
        if page_first > page.total_lines {
            break;
        }
    }
    // The place a clean rule names must be a line that exists, so not one of an empty file.
    let first = counts
        .iter()
        .find(|(_, lines)| *lines > 0)
        .map(|(p, _)| p.clone())
        .unwrap_or_default();
    let mut citations = Vec::new();
    let answers_json: Vec<Value> = checklist
        .lines()
        .filter_map(|l| l.strip_prefix("## "))
        .filter_map(|l| l.split_once(": ").map(|(id, _)| id.to_string()))
        .map(|id| match by_rule.get(&id.to_ascii_uppercase()) {
            Some(ns) => {
                for n in ns {
                    citations.push(json!({"n": n, "rule": id}));
                }
                let ways = ways.get(&id.to_ascii_uppercase());
                json!({"rule": id, "answer": "problems", "problems": ns, "options": ways})
            }
            None => json!({"rule": id, "answer": "clean", "places": [{"path": first, "line": 1}]}),
        })
        .collect();
    turns.extend(checklist_reads.chunks(8).map(<[Value]>::to_vec));
    turns.push(vec![
        write(
            "checklist.json",
            json!({"citations": citations, "answers": answers_json}).to_string(),
        ),
        write("card.md", "A small web shop.".to_string()),
        write("unread.json", "[]".to_string()),
    ]);
    turns
}

/// The finder of the playback: the real API transport over a scripted wire, one per call.
pub struct Playback {
    pub meter: Arc<UsageMeter>,
    pub seen: Arc<Seen>,
    pub answers: Arc<Vec<Answer>>,
    /// The folder that holds the folders `apps` names.
    pub root: PathBuf,
    pub apps: Arc<BTreeMap<String, BTreeSet<String>>>,
    pub compared: Arc<Compared>,
    pub kept: Mutex<HashMap<String, Arc<ApiPieceAgent>>>,
}

impl Playback {
    fn agent_over(&self, turns: Vec<Vec<Value>>) -> Arc<ApiPieceAgent> {
        let wire = Arc::new(Wire {
            turns,
            seen: self.seen.clone(),
        });
        let pause: rehearsal::PauseFn = Arc::new(|_| Box::pin(async {}));
        Arc::new(
            ApiPieceAgent::new(DEFAULT_FINDER_MODEL, "sk-ant-playback-not-a-real-key")
                .with_meter(self.meter.clone())
                .with_scripted_wire(wire)
                .with_pause(pause),
        )
    }
}

#[async_trait]
impl PieceAgent for Playback {
    async fn run(
        &self,
        room: &Room,
        brief: &str,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        let joints = brief.starts_with(JOINTS_BRIEF);
        let lists = brief
            .contains("app-server-1.json")
            .then_some(&*self.compared);
        let script = if brief.starts_with(COMPARE_BRIEF) {
            let words = ["/close", "dashboard"].map(str::to_string);
            second_look(room, &self.compared.second_look, "server", &words)
        } else if brief.starts_with(DATABASE_BRIEF) {
            let (answers, words) = (&self.compared.database, &self.compared.database_names);
            second_look(room, answers, "schema", words)
        } else if brief.starts_with(TRACE_BRIEF) {
            trace(room, &self.compared.traced)
        } else if brief.starts_with(SECOND_READER_BRIEF) {
            find_no_way(room)
        } else {
            script_for(
                room,
                joints,
                &self.answers,
                &self.root,
                &self.apps,
                &self.seen,
                lists,
            )
        };
        let agent = self.agent_over(script);
        let run = agent.run(room, brief, limits).await?;
        self.kept
            .lock()
            .unwrap()
            .insert(run.conversation.as_str().to_string(), agent);
        Ok(run)
    }

    async fn follow_up(
        &self,
        room: &Room,
        prior: &AgentRun,
        turn: &FollowUp,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        let agent = self
            .kept
            .lock()
            .unwrap()
            .get(prior.conversation.as_str())
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("no conversation kept for this handle"))?;
        let run = agent.follow_up(room, prior, turn, limits).await?;
        self.kept
            .lock()
            .unwrap()
            .insert(run.conversation.as_str().to_string(), agent);
        Ok(run)
    }

    fn release(&self, conversation: &ConversationHandle) {
        if let Some(agent) = self.kept.lock().unwrap().remove(conversation.as_str()) {
            agent.release(conversation);
        }
    }

    fn meters_its_own_turns(&self) -> bool {
        true
    }
}

/// What a playback leaves.
pub struct Played {
    /// Whether typst is installed. Without it a run has its saved report and no package.
    pub pdf: bool,
    /// The run's outcome, when the release gate let the package out.
    pub outcome: Option<InspectOutcome>,
    /// The client package, when it was written.
    pub export: Option<PathBuf>,
    /// The saved run's folder (its `report.json`): what a run held for reviewer decisions leaves.
    pub run: PathBuf,
    /// The release gate's refusal, when it held the run: it must be for missing reviewer
    /// decisions only (a high finding has none on the command line), so every other check of the
    /// client package passed.
    pub held: Option<String>,
    pub seen: Arc<Seen>,
    /// Every prompt the batch stages were sent (calibration, fixes, the group review).
    pub batch_prompts: Vec<String>,
    _built: tempfile::TempDir,
    _out: tempfile::TempDir,
}

fn saved_run() -> PathBuf {
    let runs = camerata_server::run_store::runs_dir();
    let mut stack = vec![runs.clone()];
    let mut found = Vec::new();
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path
                .file_name()
                .is_some_and(|n| n == camerata_server::run_store::REPORT_FILE)
            {
                found.push(dir.clone());
            }
        }
    }
    assert_eq!(
        found.len(),
        1,
        "one saved run under {}: {found:?}",
        runs.display()
    );
    found.remove(0)
}

/// Build `apps` into git repositories and inspect `app` and `twin` as one project, the finder
/// answering from `answers`. Run it under [`rehearsal::zero_token_env`].
pub async fn play(apps: &Path, app: &str, twin: &str, answers: Vec<Answer>) -> Played {
    play_project(apps, &[app, twin], answers).await
}

/// Play one client inspection of `repos` as one project (the first is the main repository). A
/// room is matched to an app among these repositories only: an app and its twin can have the
/// same file list, and only one of them is in a project of an app and its server.
pub async fn play_project(apps: &Path, repos: &[&str], answers: Vec<Answer>) -> Played {
    play_compared(apps, repos, answers, Compared::default()).await
}

/// The same with the lists and the second looks that the comparison of an app with its server or its
/// database asks for. They are only used with its flag on. The recorded answers of a project without
/// lists come from before the app was compared with its server, so that comparison is off for it.
pub async fn play_compared(
    apps: &Path,
    repos: &[&str],
    answers: Vec<Answer>,
    compared: Compared,
) -> Played {
    let _off = compared.lists.is_empty().then(|| {
        camerata_test_env::EnvGuard::set("CAMERATA_FEATURE_COMPARE_APP_AND_SERVER", "false")
    });
    let (app, others) = repos.split_first().expect("a project has a repository");
    let built = tempfile::tempdir().unwrap();
    camerata::arch_proof::build::build_apps(apps, built.path())
        .await
        .expect("the apps build");
    let out = tempfile::tempdir().unwrap();
    let export = out.path().join("inspection.zip");
    let spend = Arc::new(Spend::default());
    let seen = Arc::new(Seen {
        bodies: Mutex::new(Vec::new()),
        written: Mutex::new(BTreeSet::new()),
        spend: spend.clone(),
        turns: AtomicUsize::new(0),
        other: AtomicBool::new(false),
    });
    let fake = Arc::new(Batches::new(spend, &CALM));
    let seam = BatchSeam::new(fake.clone());
    let answers = Arc::new(answers);
    let compared = Arc::new(compared);
    let files = Arc::new(
        app_files(apps)
            .into_iter()
            .filter(|(name, _)| repos.contains(&name.as_str()))
            .collect::<BTreeMap<_, _>>(),
    );
    let factory: AgentFactoryOverride = {
        let seen = seen.clone();
        let root = apps.to_path_buf();
        Arc::new(move |meter| {
            Arc::new(Playback {
                meter,
                seen: seen.clone(),
                answers: answers.clone(),
                root: root.clone(),
                apps: files.clone(),
                compared: compared.clone(),
                kept: Mutex::new(HashMap::new()),
            }) as Arc<dyn PieceAgent>
        })
    };
    let tools = camerata_server::pinned_tools::fixtures::FakeTools::new();
    let _dead_api = camerata_server::api_base::DeadApiGuard::set();
    let args = InspectArgs {
        repo: built.path().join(app),
        also_repos: others.iter().map(|r| built.path().join(r)).collect(),
        repo_names: repos
            .iter()
            .map(|r| format!("{}/{r}", camerata::arch_proof::cli::OWNER))
            .collect(),
        export: export.clone(),
        backend: ProjectBackend::Api,
        batch: true,
        realtime: false,
        model: None,
        calibration_model: None,
        fix_model: None,
        clone_judge_model: None,
        group_review_model: None,
        dup_check_model: None,
        rule_fit_model: None,
        escalation_rate: None,
        escalation_floor: None,
        full: true,
        verbose: false,
        max_cost_usd: None,
        efficiency: Vec::new(),
        client: "Acme Proof".to_string(),
        client_engagement: true,
        run_client_tooling: false,
        consensus: false,
        finder: FinderArgs {
            finder: FinderChoice::Agent,
            ..FinderArgs::default()
        },
        exclude: Vec::new(),
    };
    let seams = Seams {
        resume: None,
        llm: Some(&seam),
        preflight_sink: &|_| {},
        tools: Some(&tools.env),
    };
    let result = Box::pin(with_agent_factory_override(
        factory,
        run_inspect_pipeline_with(args, true, &rehearsal::store(), seams),
    ))
    .await;
    // The inspection saves its report before it writes the PDF, so without typst everything but
    // the package can still be judged (`saved_run` below fails when no report was saved). Under
    // CI a missing typst fails the test right here.
    let pdf = rehearsal::typst_available(app);
    let (outcome, held) = match result {
        Ok(outcome) => (Some(outcome), None),
        Err(camerata::inspect_cmd::InspectError::Failed(why)) if !pdf && why.contains("typst") => {
            eprintln!("LEFT OUT, because typst is not installed: the client package of {app}");
            (None, None)
        }
        Err(camerata::inspect_cmd::InspectError::ReleaseBlocked(failure))
            if failure.report.only_missing_decisions() =>
        {
            (None, Some(failure.to_string()))
        }
        Err(err) => {
            panic!("the playback ended with an error other than a hold for decisions: {err}")
        }
    };
    let run = saved_run();
    let batch_prompts = fake
        .items
        .lock()
        .unwrap()
        .values()
        .flatten()
        .map(|item| {
            let req = rehearsal::request_of(item);
            format!("{}\n{}", req.system.unwrap_or_default(), req.prompt)
        })
        .collect();
    Played {
        outcome,
        pdf,
        export: export.exists().then_some(export),
        run,
        held,
        seen,
        batch_prompts,
        _built: built,
        _out: out,
    }
}
