//! The day the inspection started: every brief names it once, it is no part of what a stored piece
//! is found by, and a resumed run names the day of its first start. Fixed days only.

use std::sync::Mutex;

use super::*;
use crate::ai_audit::agent_finder::brief_text::{JOINTS_BRIEF, PIECE_BRIEF};

const DAY: &str = "2026-03-04";

fn day(text: &str) -> Option<chrono::NaiveDate> {
    Some(text.parse().unwrap())
}

fn two_pieces(on: Option<chrono::NaiveDate>) -> FinderOptions {
    let mut o = options();
    o.force_pieces = Some(2);
    o.start_day = on;
    o
}

fn part(path: &str, lines: usize) -> ScriptedAgent {
    ScriptedAgent::new(full_script(
        &[(path, lines)],
        vec![problem(1, path, 2, "medium", "fn item_2() { run(2); }")],
        vec![],
        vec![
            answer_clean("ARCH-ONE-1", path, 1),
            answer_clean("SEC-TWO-1", path, 2),
        ],
    ))
}

/// A part that stops before it is done, so nothing of it is stored whole.
fn stopped() -> ScriptedAgent {
    ScriptedAgent::new(vec![]).with_stop(AgentStop::Failed("the connection was cut".into()))
}

/// Plays the scripts and keeps every brief it was given.
struct Hears(ByPiece, Mutex<Vec<String>>);

impl Hears {
    fn new(second: ScriptedAgent) -> Self {
        let joints = ScriptedAgent::new(vec![
            out("problems-1.json", &json!([])),
            out("leads-answers.json", &json!([])),
        ]);
        let scripts = vec![
            ("src/a.rs", part("src/a.rs", 6)),
            ("src/b.rs", second),
            ("joints", joints),
        ];
        Self(ByPiece::new(scripts), Mutex::default())
    }

    fn briefs(&self) -> Vec<String> {
        self.1.lock().unwrap().clone()
    }
}

#[async_trait::async_trait]
impl PieceAgent for Hears {
    async fn run(
        &self,
        room: &Room,
        brief: &str,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        self.1.lock().unwrap().push(brief.to_string());
        self.0.run(room, brief, limits).await
    }

    async fn follow_up(
        &self,
        room: &Room,
        prior: &AgentRun,
        turn: &FollowUp,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        self.0.follow_up(room, prior, turn, limits).await
    }
}

async fn go(agent: &Hears, dir: &std::path::Path, options: &FinderOptions) -> FinderResult {
    let (files, rules, corpus) = (repo_files(), rules(), corpus());
    let run = run_with(agent, &files, &rules, &corpus, options);
    crate::checkpoint::with_run_checkpoints(Some(dir.to_path_buf()), run).await
}

#[tokio::test]
async fn every_brief_names_the_day_once_and_nothing_else_of_it_changes() {
    let dir = tempfile::tempdir().unwrap();
    let agent = Hears::new(part("src/b.rs", 4));
    go(&agent, dir.path(), &two_pieces(day(DAY))).await;
    let briefs = agent.briefs();
    assert_eq!(briefs.len(), 3, "two pieces and the joints");
    for brief in &briefs {
        assert_eq!(brief.matches(DAY).count(), 1, "{brief}");
        assert!(brief.starts_with(PIECE_BRIEF) || brief.starts_with(JOINTS_BRIEF));
    }
    // Without a day the piece brief is the constant.
    let dir = tempfile::tempdir().unwrap();
    let agent = Hears::new(part("src/b.rs", 4));
    go(&agent, dir.path(), &two_pieces(None)).await;
    assert_eq!(agent.briefs()[0], PIECE_BRIEF);
}

/// The stored replies stay valid whatever the day is: a piece is found by its files.
#[tokio::test]
async fn a_stored_piece_is_replayed_and_only_the_missing_one_hears_the_day() {
    let dir = tempfile::tempdir().unwrap();
    let first = Hears::new(stopped());
    go(&first, dir.path(), &two_pieces(day(DAY))).await;

    let resumed = Hears::new(part("src/b.rs", 4));
    let r = go(&resumed, dir.path(), &two_pieces(day(DAY))).await;
    assert!(r.3.is_empty(), "{:?}", r.3);
    let asked = resumed.0.seen.lock().unwrap().clone();
    assert_eq!(asked, ["src/b.rs", "joints"], "src/a.rs is stored");
    assert_eq!(resumed.briefs()[0], first.briefs()[0], "the same question");

    // A run stored before the briefs named a day is replayed whole.
    let dir = tempfile::tempdir().unwrap();
    let before = go(
        &Hears::new(part("src/b.rs", 4)),
        dir.path(),
        &two_pieces(None),
    )
    .await;
    let later = Hears::new(part("src/b.rs", 4));
    let after = go(&later, dir.path(), &two_pieces(day(DAY))).await;
    assert_eq!(later.briefs(), Vec::<String>::new());
    assert_eq!(
        serde_json::to_value(&before.0).unwrap(),
        serde_json::to_value(&after.0).unwrap()
    );
}

/// A scan that saves no run takes the day of the run clock, and the run's options carry it.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_options_of_a_run_carry_its_day() {
    let clock = crate::run_clock::TEST_CLOCK_ENV;
    let _clock = camerata_test_env::EnvGuard::set(clock, "2026-03-04T23:59:30Z");
    let made = super::super::options_for(
        &RunControls::default(),
        &HashMap::new(),
        crate::llm::Backend::Api,
    );
    assert_eq!(made.start_day, day(DAY));
}
