//! #264: a full inspection is the scoped run's planner with every file chosen. What the reviewer
//! is given (the prompt and every file of each room), the parts, their keys and the rows of a
//! full inspection stay what they were before a run could be scoped.

use std::sync::Mutex;

use super::*;
use crate::checkpoint::{stage_checkpoint, with_run_checkpoints};
use crate::onboard::left_out_names::LeftOutNames;

/// Everything one call was given, as text.
#[derive(Default)]
pub(super) struct Given(pub Mutex<Vec<String>>);

/// Plays the scripts of `by` and keeps what each call was given.
pub(super) struct Recorder {
    pub by: ByPiece,
    pub given: Given,
}

impl Recorder {
    pub fn new(by: ByPiece) -> Self {
        Self {
            by,
            given: Given::default(),
        }
    }

    /// What the calls were given, in an order that doesn't depend on which one ran first.
    pub fn sorted(&self) -> Vec<String> {
        let mut all = self.given.0.lock().unwrap().clone();
        all.sort();
        all
    }
}

#[async_trait::async_trait]
impl PieceAgent for Recorder {
    async fn run(&self, room: &Room, brief: &str, l: &PieceLimits) -> anyhow::Result<AgentRun> {
        let text = format!(
            "{brief}\n{l:?}\nowed {:?}\ncontext {:?}\n{:#?}",
            room.piece_files(),
            room.context_files(),
            room.file_pairs()
        );
        self.given.0.lock().unwrap().push(text);
        self.by.run(room, brief, l).await
    }

    async fn follow_up(
        &self,
        room: &Room,
        prior: &AgentRun,
        turn: &FollowUp,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        self.by.follow_up(room, prior, turn, limits).await
    }
}

/// Four files in two folders; the first imports one of the other folder.
pub(super) fn linked_files() -> Files {
    let mut a = String::from("use crate::pay::rate;\n");
    a.push_str(&rust_file(9));
    vec![
        (
            "src/lib.rs".to_string(),
            "mod shop;\nmod pay;\n".to_string(),
        ),
        ("src/pay/mod.rs".to_string(), "pub mod rate;\n".to_string()),
        ("src/pay/rate.rs".to_string(), rust_file(3)),
        ("src/shop.rs".to_string(), a),
    ]
}

/// The script of a part that reads its files, reports one problem and answers both rules.
fn part(files: &[(&str, usize)]) -> ScriptedAgent {
    let (path, _) = files[0];
    let code = linked_files()
        .iter()
        .find(|(p, _)| p == path)
        .map(|(_, t)| t.lines().next().unwrap_or_default().to_string())
        .unwrap_or_default();
    ScriptedAgent::new(full_script(
        files,
        vec![problem(1, path, 1, "high", &code)],
        vec![json!({"n": 1, "rule": "SEC-TWO-1"})],
        vec![
            answer_clean("ARCH-ONE-1", path, 1),
            json!({"rule": "SEC-TWO-1", "answer": "problems", "problems": [1]}),
        ],
    ))
}

pub(super) fn linked_agent() -> Recorder {
    Recorder::new(ByPiece::new(vec![
        (
            "src/lib.rs",
            part(&[
                ("src/lib.rs", 2),
                ("src/pay/mod.rs", 1),
                ("src/pay/rate.rs", 3),
            ]),
        ),
        ("src/shop.rs", part(&[("src/shop.rs", 10)])),
        (
            "joints",
            ScriptedAgent::new(vec![
                out("problems-1.json", &json!([])),
                out("leads-answers.json", &json!([])),
            ]),
        ),
    ]))
}

pub(super) fn two_parts() -> FinderOptions {
    let mut o = options();
    o.force_pieces = Some(2);
    o
}

/// The keys a run stored under its checkpoint folder.
pub(super) fn stored_keys() -> Vec<String> {
    let lines = stage_checkpoint(&format!("finder_{REPO}")).map(|cp| cp.absorbed());
    let mut keys: Vec<String> = lines.into_iter().flatten().map(|l| l.key).collect();
    keys.sort();
    keys
}

/// A run over [`linked_files`]: what the reviewer was given, the stored keys and the result.
async fn recorded(
    options: &FinderOptions,
    scope: Option<&super::super::scope::Scope>,
) -> (Vec<String>, Vec<String>, FinderResult) {
    let agent = linked_agent();
    let dir = tempfile::tempdir().unwrap();
    let (result, keys) = with_run_checkpoints(Some(dir.path().to_path_buf()), async {
        let result = super::super::find_repo_in(
            &agent,
            REPO,
            &linked_files(),
            &rules(),
            &corpus(),
            &RunControls::default(),
            options,
            None,
            scope,
        )
        .await
        .unwrap();
        (result, stored_keys())
    })
    .await;
    assert!(result.3.is_empty(), "{:?}", result.3);
    (agent.sorted(), keys, result)
}

/// The keys these parts had before a run could be scoped. A part an inspection stored then is
/// still found by its resume.
const KEYS: [&str; 3] = [
    "acme/app#1:1ad341d6",
    "acme/app#2:a06e0f69",
    "joints:d16f08303eee",
];

/// The brief and the limits of the first part. Both runs below go through the same code, so a
/// change there shows only against a fixed text. When a brief or a limit is changed on purpose,
/// this changes with it.
const FIRST_BRIEF: (usize, &str) = (4104, "358baa058b795b76");
const FIRST_LIMITS: &str =
    "PieceLimits { max_turns: 60, max_turn_tokens: 32000, ceiling_usd: 13.3569695904 }";

/// Everything the three calls are given, without and with the names of files no room shows. The
/// values were taken on the state this work was joined with (1b01cc3aa), which has no run over
/// chosen files. Since then one thing changed on purpose: the checklist says what to do with a
/// place under an option that is always wrong. Without that passage the values are the old ones,
/// 74acd40642810310 and 4f8465895edeeff4.
const GIVEN: [&str; 2] = ["07f2a0f9bfee520b", "0d1e3b40f6517c40"];

fn digest(text: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(text);
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn pinned(given: &str) -> (usize, String, String) {
    let (before, _) = given.split_once("\nowed ").unwrap();
    let (brief, limits) = before.rsplit_once('\n').unwrap();
    (brief.len(), digest(brief), limits.to_string())
}

fn with_names() -> FinderOptions {
    let lock = ("web/yarn.lock".to_string(), String::new());
    FinderOptions {
        left_out: LeftOutNames::default().and_unchanged(&[lock], &[]),
        ..two_parts()
    }
}

#[tokio::test]
async fn a_full_inspection_is_given_what_it_was_given_before() {
    for (options, before) in [two_parts(), with_names()].iter().zip(GIVEN) {
        let (given, keys, _) = recorded(options, None).await;
        assert_eq!(given.len(), 3);
        assert_eq!(keys, KEYS);
        assert_eq!(digest(&given.join("\n")), before);
    }
}

#[tokio::test]
async fn a_full_inspection_is_the_planner_with_every_file_chosen() {
    use super::super::scope::Scope;
    let files = linked_files();
    let every = files.iter().map(|(path, _)| path.clone()).collect();
    let scope = Scope::new(every, &files, "mark".to_string(), Default::default());
    let options = two_parts();
    let (full, full_keys, full_result) = recorded(&options, None).await;
    let (chosen, chosen_keys, chosen_result) = recorded(&options, Some(&scope)).await;

    assert_eq!(full, chosen, "the same prompts, limits and rooms");
    let part = full.iter().find(|g| g.contains("owed [\"src/lib.rs\""));
    let (length, digest, limits) = pinned(part.unwrap());
    assert_eq!(limits, FIRST_LIMITS);
    assert_eq!((length, digest.as_str()), FIRST_BRIEF);
    // A row names its part by the key.
    let rows = |r: &FinderResult| {
        let text = serde_json::to_string(&r.0).unwrap();
        text.replace("mark|", "")
    };
    assert_eq!(rows(&full_result), rows(&chosen_result));
    assert_eq!(full_result.0.len(), 2);
    assert_eq!(full_keys, KEYS);
    assert_eq!(
        chosen_keys,
        [
            "joints:mark|d16f08303eee",
            "mark|acme/app#1:1ad341d6",
            "mark|acme/app#2:a06e0f69",
        ],
        "the parts are the same; only the mark keeps the two runs apart"
    );
    assert!(
        full_result.5.parts.is_empty(),
        "nothing new is kept for a full inspection"
    );
    assert_eq!(chosen_result.5.parts.len(), 3);

    let named = with_names();
    let (full, _, _) = recorded(&named, None).await;
    let (chosen, _, _) = recorded(&named, Some(&scope)).await;
    assert_eq!(full, chosen, "also when files are named that no room shows");
}
