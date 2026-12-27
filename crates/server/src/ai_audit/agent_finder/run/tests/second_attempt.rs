//! A part whose agent named a path outside its room, or whose output cannot be read after the
//! request to write it again, is run once more in a fresh room before the run gives up on it.

use std::collections::VecDeque;
use std::sync::Mutex;

use super::super::super::cli_agent::OUTSIDE_ROOM_PREFIX;
use super::*;
use crate::ai_audit::{FailedPass, FailureClass, UsageMeter};
use crate::operator_stop::{with_run_control, RunControl};

/// Plays one stand-in for each attempt, in order, and notes what each attempt found written in
/// its room before it began.
struct Attempts {
    waiting: Mutex<VecDeque<ScriptedAgent>>,
    now: Mutex<Option<ScriptedAgent>>,
    runs: AtomicUsize,
    written_before: Mutex<Vec<usize>>,
    /// Stopped by the operator while an attempt runs.
    stops: Option<Arc<RunControl>>,
}

impl Attempts {
    fn new(attempts: Vec<ScriptedAgent>) -> Self {
        Self {
            waiting: Mutex::new(attempts.into()),
            now: Mutex::default(),
            runs: AtomicUsize::new(0),
            written_before: Mutex::default(),
            stops: None,
        }
    }

    fn started(&self) -> usize {
        self.runs.load(Ordering::SeqCst)
    }
}

#[async_trait::async_trait]
impl PieceAgent for Attempts {
    async fn run(
        &self,
        room: &Room,
        brief: &str,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        self.runs.fetch_add(1, Ordering::SeqCst);
        self.written_before
            .lock()
            .unwrap()
            .push(room.outputs().len());
        let agent = self
            .waiting
            .lock()
            .unwrap()
            .pop_front()
            .expect("no more attempts than the test has scripts");
        *self.now.lock().unwrap() = Some(agent.clone());
        let run = agent.run(room, brief, limits).await;
        if let Some(control) = &self.stops {
            control.stop().await;
        }
        run
    }

    async fn follow_up(
        &self,
        room: &Room,
        prior: &AgentRun,
        turn: &FollowUp,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        let agent = self.now.lock().unwrap().clone().expect("a running attempt");
        agent.follow_up(room, prior, turn, limits).await
    }
}

fn outside() -> AgentStop {
    AgentStop::Failed(format!(
        "{OUTSIDE_ROOM_PREFIX}(/state/checklist.md), so the piece cannot be counted as reviewed"
    ))
}

/// An attempt that costs $1 and finds one problem at `line` of src/a.rs.
fn finds(line: usize) -> ScriptedAgent {
    let code = format!("fn item_{line}() {{ run({line}); }}");
    ScriptedAgent::new(good_script(
        vec![problem(1, "src/a.rs", line, "high", &code)],
        vec![],
    ))
    .with_usage(usage(1.0))
}

fn capped(limit: f64) -> UsageMeter {
    UsageMeter::with_controls(RunControls {
        max_cost_usd: Some(limit),
        ..RunControls::default()
    })
}

async fn go_with(
    agent: &dyn PieceAgent,
    meter: &UsageMeter,
    options: &FinderOptions,
) -> FinderResult {
    find_repo(
        agent,
        REPO,
        &repo_files(),
        &rules(),
        &corpus(),
        &RunControls::default(),
        options,
        Some(meter),
    )
    .await
    .expect("the finder returns a result")
}

fn wasted(meter: &UsageMeter) -> f64 {
    meter
        .stage_telemetry(0)
        .stages
        .iter()
        .map(|s| s.usage.wasted_cost_usd)
        .sum()
}

fn lines(rows: &[crate::onboard::Finding]) -> Vec<usize> {
    let mut lines: Vec<usize> = rows
        .iter()
        .filter(|f| f.path == "src/a.rs" && f.line > 0)
        .map(|f| f.line)
        .collect();
    lines.sort_unstable();
    lines
}

fn only(failed: &[FailedPass]) -> &FailedPass {
    assert_eq!(failed.len(), 1, "{failed:?}");
    &failed[0]
}

#[tokio::test]
async fn a_part_that_named_a_path_outside_its_room_is_run_again_and_counts() {
    let state = tempfile::tempdir().unwrap();
    let agent = Attempts::new(vec![finds(5).with_stop(outside()), finds(2)]);
    let meter = capped(50.0);
    let (rows, _, _, failed, _, extras) = crate::checkpoint::with_run_checkpoints(
        Some(state.path().to_path_buf()),
        go_with(&agent, &meter, &options()),
    )
    .await;

    assert!(failed.is_empty(), "the part was reviewed: {failed:?}");
    assert_eq!(agent.started(), 2);
    assert_eq!(
        *agent.written_before.lock().unwrap(),
        vec![0, 0],
        "the second attempt begins in a fresh room"
    );
    assert_eq!(lines(&rows), vec![2], "only the second attempt's problem");
    assert!((meter.spent_usd() - 2.0).abs() < 1e-9, "both were paid");
    assert!(
        (wasted(&meter) - 1.0).abs() < 1e-9,
        "the first bought nothing"
    );
    let says = |notes: &[String]| {
        notes
            .iter()
            .filter(|n| {
                n.contains("the first attempt at this part was discarded because")
                    && n.contains("outside the review room (/state/checklist.md)")
            })
            .count()
    };
    assert_eq!(says(&extras.notes), 1, "{:?}", extras.notes);

    // A resume replays the part, asks nobody and still says it.
    let again = Attempts::new(vec![]);
    let (rows, _, _, failed, _, extras) = crate::checkpoint::with_run_checkpoints(
        Some(state.path().to_path_buf()),
        go_with(&again, &capped(50.0), &options()),
    )
    .await;
    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!((again.started(), lines(&rows)), (0, vec![2]));
    assert_eq!(says(&extras.notes), 1, "{:?}", extras.notes);
}

#[tokio::test]
async fn a_path_outside_the_room_in_a_later_step_discards_the_whole_attempt() {
    // The first attempt leaves a rule open, and the turn that asks for it names the path.
    let open = full_script(
        &[("src/a.rs", 6), ("src/b.rs", 4)],
        vec![problem(1, "src/a.rs", 5, "high", "fn item_5() { run(5); }")],
        vec![],
        vec![answer_clean("ARCH-ONE-1", "src/a.rs", 1)],
    );
    let first = ScriptedAgent::new(open).with_follow_up(vec![], outside());
    let agent = Attempts::new(vec![first, finds(2)]);
    let (rows, _, _, failed, _, _) = go_with(&agent, &capped(50.0), &options()).await;
    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!((agent.started(), lines(&rows)), (2, vec![2]));
}

#[tokio::test]
async fn a_second_attempt_that_leaves_the_room_too_is_a_failed_part() {
    let agent = Attempts::new(vec![
        finds(5).with_stop(outside()),
        ScriptedAgent::new(vec![])
            .with_usage(usage(1.0))
            .with_stop(outside()),
        finds(2),
    ]);
    let meter = capped(50.0);
    let (rows, _, _, failed, _, _) = go_with(&agent, &meter, &options()).await;

    assert_eq!(agent.started(), 2, "never a third attempt");
    let part = only(&failed);
    assert_eq!(part.files, vec!["src/a.rs", "src/b.rs"]);
    assert_eq!(part.files_not_reviewed, 2);
    assert!(
        part.reason
            .contains("The first attempt at this part was discarded because"),
        "{}",
        part.reason
    );
    assert_eq!(part.attempts.len(), 2, "{:?}", part.attempts);
    assert!(
        part.attempts[0]
            .message
            .starts_with("this attempt was discarded: the agent used a path outside"),
        "{:?}",
        part.attempts[0]
    );
    assert!(lines(&rows).is_empty(), "nothing of the first: {rows:?}");
    assert!((meter.spent_usd() - 2.0).abs() < 1e-9);
    assert!((wasted(&meter) - 2.0).abs() < 1e-9);
}

#[tokio::test]
async fn no_second_attempt_starts_once_the_spend_limit_is_reached() {
    let agent = Attempts::new(vec![finds(5).with_stop(outside()), finds(2)]);
    let meter = capped(0.5);
    let (rows, _, _, failed, _, _) = go_with(&agent, &meter, &options()).await;

    assert_eq!(agent.started(), 1);
    let part = only(&failed);
    assert_eq!(
        part.class,
        FailureClass::SpendLimit,
        "a resume with a higher limit reviews it"
    );
    assert!(part.reason.starts_with("NOT RUN: "), "{}", part.reason);
    assert!(
        part.reason.contains("reviewed a second time")
            && part.reason.contains("outside the review room"),
        "{}",
        part.reason
    );
    assert_eq!(part.attempts.len(), 1);
    assert!(lines(&rows).is_empty(), "{rows:?}");
    assert!((meter.spent_usd() - 1.0).abs() < 1e-9, "it stays counted");
    let record = meter.cost_cap_record().expect("a limit was set");
    assert_eq!(record.not_run_passes.len(), 1, "{record:?}");
}

/// A second attempt is asked like a piece: also what the whole run would cost with it. Here the
/// limit itself has room for it, and the projection has not.
#[tokio::test]
async fn no_second_attempt_starts_once_the_projection_is_over_the_limit() {
    let agent = Attempts::new(vec![finds(5).with_stop(outside()), finds(2)]);
    let mut c = RunControls {
        max_cost_usd: Some(2.5),
        ..RunControls::default()
    };
    c.checkpoint.plan = Some(crate::cost_checkpoint::CheckpointPlan {
        per_piece_usd: 2.0,
        ..Default::default()
    });
    let meter = UsageMeter::with_controls(c.clone());
    let (_, _, _, failed, _, _) = find_repo(
        &agent,
        REPO,
        &repo_files(),
        &rules(),
        &corpus(),
        &c,
        &options(),
        Some(&meter),
    )
    .await
    .unwrap();

    assert_eq!(agent.started(), 1);
    assert!((meter.spent_usd() - 1.0).abs() < 1e-9);
    let part = only(&failed);
    assert_eq!(part.class, FailureClass::SpendLimit);
    assert!(
        part.reason
            .contains(crate::cost_checkpoint::CAUSE_PROJECTED),
        "{}",
        part.reason
    );
    assert!(meter.checkpoint_stop().is_some_and(|s| s.stopped));
}

#[tokio::test]
async fn a_stopped_run_starts_no_second_attempt() {
    let control = Arc::new(RunControl::new());
    let mut agent = Attempts::new(vec![finds(5).with_stop(outside()), finds(2)]);
    agent.stops = Some(control.clone());
    let meter = UsageMeter::default();
    let (rows, _, _, failed, _, _) =
        with_run_control(control, go_with(&agent, &meter, &options())).await;

    assert_eq!(agent.started(), 1);
    let part = only(&failed);
    assert_eq!(part.class, FailureClass::OutageStop);
    assert!(
        part.reason.contains("the operator stopped this inspection")
            && part.reason.contains("outside the review room"),
        "{}",
        part.reason
    );
    assert!(lines(&rows).is_empty(), "{rows:?}");
}

#[tokio::test]
async fn the_joints_between_the_parts_get_a_second_attempt_too() {
    let mut two = options();
    two.force_pieces = Some(2);
    two.pieces_in_flight = 1;
    let (a, b) = super::joints::parts(vec![], vec![]);
    let joints = || {
        ScriptedAgent::new(vec![
            out("problems-1.json", &json!([])),
            out("leads-answers.json", &json!([])),
        ])
    };
    let agent = Attempts::new(vec![a, b, joints().with_stop(outside()), joints()]);
    let (_, _, _, failed, _, extras) = go_with(&agent, &capped(50.0), &two).await;
    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!(agent.started(), 4);
    assert!(
        extras
            .notes
            .iter()
            .any(|n| n
                .starts_with("the joints between the parts: the first attempt at this part was")),
        "{:?}",
        extras.notes
    );

    let (a, b) = super::joints::parts(vec![], vec![]);
    let agent = Attempts::new(vec![
        a,
        b,
        joints().with_stop(outside()),
        joints().with_stop(outside()),
    ]);
    let (_, _, _, failed, _, _) = go_with(&agent, &capped(50.0), &two).await;
    assert_eq!(agent.started(), 4);
    assert_eq!(only(&failed).attempts.len(), 2);
}

#[tokio::test]
async fn a_part_that_fails_for_another_reason_is_not_run_again() {
    let agent = Attempts::new(vec![
        finds(5).with_stop(AgentStop::Failed("the program ended early".to_string())),
        finds(2),
    ]);
    let (_, _, _, failed, _, _) = go_with(&agent, &capped(50.0), &options()).await;
    assert_eq!((agent.started(), only(&failed).attempts.len()), (1, 1));
}

fn broken_file() -> ScriptStep {
    ScriptStep::Write {
        path: "_camerata/out/problems-2.json".to_string(),
        text: "{ not json".to_string(),
    }
}

/// An attempt that finds one problem at `line` of src/a.rs and writes a second problems file that
/// cannot be read, also when it is asked again. Each of its two turns costs $1.
fn unreadable(line: usize) -> ScriptedAgent {
    let code = format!("fn item_{line}() {{ run({line}); }}");
    let mut script = good_script(vec![problem(1, "src/a.rs", line, "high", &code)], vec![]);
    script.push(broken_file());
    ScriptedAgent::new(script)
        .with_usage(usage(1.0))
        .with_follow_up(vec![broken_file()], AgentStop::Finished)
}

#[tokio::test]
async fn a_part_whose_output_stays_unreadable_is_run_again_and_counts() {
    let state = tempfile::tempdir().unwrap();
    let agent = Attempts::new(vec![unreadable(5), finds(2)]);
    let meter = capped(50.0);
    let (rows, _, _, failed, _, extras) = crate::checkpoint::with_run_checkpoints(
        Some(state.path().to_path_buf()),
        go_with(&agent, &meter, &options()),
    )
    .await;

    assert!(failed.is_empty(), "the part was reviewed: {failed:?}");
    assert_eq!(agent.started(), 2);
    assert_eq!(*agent.written_before.lock().unwrap(), vec![0, 0]);
    assert_eq!(lines(&rows), vec![2], "only the second attempt's problem");
    assert!((meter.spent_usd() - 3.0).abs() < 1e-9, "both were paid");
    assert!((wasted(&meter) - 2.0).abs() < 1e-9, "{}", wasted(&meter));
    let says = |notes: &[String]| {
        notes
            .iter()
            .filter(|n| {
                n.contains("the first attempt at this part was discarded because")
                    && n.contains("problems-2.json")
            })
            .count()
    };
    assert_eq!(says(&extras.notes), 1, "{:?}", extras.notes);

    let again = Attempts::new(vec![]);
    let (rows, _, _, failed, _, extras) = crate::checkpoint::with_run_checkpoints(
        Some(state.path().to_path_buf()),
        go_with(&again, &capped(50.0), &options()),
    )
    .await;
    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!((again.started(), lines(&rows)), (0, vec![2]));
    assert_eq!(says(&extras.notes), 1, "{:?}", extras.notes);
}

#[tokio::test]
async fn output_unreadable_in_both_attempts_is_a_failed_part_that_keeps_what_could_be_read() {
    let agent = Attempts::new(vec![unreadable(5), unreadable(2), finds(2)]);
    let meter = capped(50.0);
    let (rows, _, _, failed, _, _) = go_with(&agent, &meter, &options()).await;

    assert_eq!(agent.started(), 2, "never a third attempt");
    let part = only(&failed);
    assert_eq!(part.class, FailureClass::Content);
    assert!(
        part.reason
            .contains("A second attempt from the start could not be used either"),
        "{}",
        part.reason
    );
    assert_eq!(part.attempts.len(), 2, "{:?}", part.attempts);
    assert!(part.attempts[1].second_try);
    assert_eq!(lines(&rows), vec![5], "the first attempt's: {rows:?}");
    assert!((meter.spent_usd() - 4.0).abs() < 1e-9);
    assert!((wasted(&meter) - 4.0).abs() < 1e-9, "{}", wasted(&meter));
}

#[tokio::test]
async fn a_part_gets_one_second_attempt_whatever_the_two_reasons_are() {
    // First a path outside the room, then output that cannot be read.
    let agent = Attempts::new(vec![finds(5).with_stop(outside()), unreadable(2), finds(3)]);
    let (rows, _, _, failed, _, _) = go_with(&agent, &capped(50.0), &options()).await;
    assert_eq!(agent.started(), 2);
    let part = only(&failed);
    assert!(
        part.reason.contains("problems-2.json") && part.reason.contains("outside the review room"),
        "{}",
        part.reason
    );
    assert_eq!(lines(&rows), vec![2], "nothing of the discarded: {rows:?}");

    // And the other way round.
    let agent = Attempts::new(vec![unreadable(5), finds(2).with_stop(outside()), finds(3)]);
    let (rows, _, _, failed, _, _) = go_with(&agent, &capped(50.0), &options()).await;
    assert_eq!(agent.started(), 2);
    let part = only(&failed);
    assert!(
        part.reason.contains("problems-2.json") && part.reason.contains("outside the review room"),
        "{}",
        part.reason
    );
    assert_eq!(lines(&rows), vec![5], "nothing of the discarded: {rows:?}");
}

#[tokio::test]
async fn unreadable_output_starts_no_second_attempt_past_the_limit_or_after_a_stop() {
    let agent = Attempts::new(vec![unreadable(5), finds(2)]);
    let meter = capped(0.5);
    let (rows, _, _, failed, _, _) = go_with(&agent, &meter, &options()).await;
    assert_eq!(agent.started(), 1);
    let part = only(&failed);
    assert!(
        part.reason.contains("problems-2.json")
            && part
                .reason
                .contains("No second attempt was started: the run was paused because"),
        "{}",
        part.reason
    );
    assert_eq!(lines(&rows), vec![5], "{rows:?}");
    assert!((meter.spent_usd() - 2.0).abs() < 1e-9);

    let control = Arc::new(RunControl::new());
    let mut agent = Attempts::new(vec![unreadable(5), finds(2)]);
    agent.stops = Some(control.clone());
    let meter = UsageMeter::default();
    let (_, _, _, failed, _, _) =
        with_run_control(control, go_with(&agent, &meter, &options())).await;
    assert_eq!(agent.started(), 1);
    assert!(
        only(&failed)
            .reason
            .contains("No second attempt was started: the operator stopped this inspection"),
        "{failed:?}"
    );
}

#[tokio::test]
async fn joints_whose_output_stays_unreadable_get_a_second_attempt_too() {
    let mut two = options();
    two.force_pieces = Some(2);
    two.pieces_in_flight = 1;
    let good = || {
        ScriptedAgent::new(vec![
            out("problems-1.json", &json!([])),
            out("leads-answers.json", &json!([])),
        ])
        .with_usage(usage(1.0))
    };
    let broken = |name: &str| {
        let step = ScriptStep::Write {
            path: format!("_camerata/out/{name}"),
            text: "{ not json".to_string(),
        };
        ScriptedAgent::new(vec![step.clone()])
            .with_usage(usage(1.0))
            .with_follow_up(vec![step], AgentStop::Finished)
    };
    for name in ["problems-1.json", "leads-answers.json"] {
        let (a, b) = super::joints::parts(vec![], vec![]);
        let agent = Attempts::new(vec![a, b, broken(name), good()]);
        let meter = capped(50.0);
        let (_, _, _, failed, _, extras) = go_with(&agent, &meter, &two).await;
        assert!(failed.is_empty(), "{name}: {failed:?}");
        assert_eq!(agent.started(), 4, "{name}");
        assert!((wasted(&meter) - 2.0).abs() < 1e-9, "{name}");
        assert!(
            extras.notes.iter().any(|n| n
                .starts_with("the joints between the parts: the first attempt at this part was")
                && n.contains(name)),
            "{name}: {:?}",
            extras.notes
        );

        let (a, b) = super::joints::parts(vec![], vec![]);
        let agent = Attempts::new(vec![a, b, broken(name), broken(name), good()]);
        let meter = capped(50.0);
        let (_, _, _, failed, _, _) = go_with(&agent, &meter, &two).await;
        assert_eq!(agent.started(), 4, "{name}: never a third attempt");
        let part = only(&failed);
        assert!(
            part.reason
                .contains("A second attempt from the start could not be used either"),
            "{name}: {}",
            part.reason
        );
        assert!((wasted(&meter) - 4.0).abs() < 1e-9, "{name}");
    }
}
