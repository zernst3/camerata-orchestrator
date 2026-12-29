//! A part whose agent named a path outside its room, or whose output cannot be read after the
//! request to write it again, is run once more in a fresh room before the run gives up on it.

use std::collections::VecDeque;
use std::sync::Mutex;

use super::super::super::cli_agent::OUTSIDE_ROOM_PREFIX;
use super::*;
use crate::ai_audit::{FailedPass, FailureClass, UsageMeter};
use crate::operator_stop::{with_run_control, RunControl};

mod found_more;

/// Plays one stand-in for each attempt, in order, and notes what each attempt found written in
/// its room before it began.
struct Attempts {
    waiting: Mutex<VecDeque<ScriptedAgent>>,
    now: Mutex<Option<ScriptedAgent>>,
    runs: AtomicUsize,
    written_before: Mutex<Vec<usize>>,
    /// The brief of each attempt.
    briefs: Mutex<Vec<String>>,
    /// Stopped by the operator while an attempt runs.
    stops: Option<Arc<RunControl>>,
    /// The attempt, counted from 1, that cannot even start.
    does_not_start: Option<usize>,
}

impl Attempts {
    fn new(attempts: Vec<ScriptedAgent>) -> Self {
        Self {
            waiting: Mutex::new(attempts.into()),
            now: Mutex::default(),
            runs: AtomicUsize::new(0),
            written_before: Mutex::default(),
            briefs: Mutex::default(),
            stops: None,
            does_not_start: None,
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
        let attempt = self.runs.fetch_add(1, Ordering::SeqCst) + 1;
        if self.does_not_start == Some(attempt) {
            anyhow::bail!("the agent could\nnot be started");
        }
        self.written_before
            .lock()
            .unwrap()
            .push(room.outputs().len());
        self.briefs.lock().unwrap().push(brief.to_string());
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

pub(super) fn outside() -> AgentStop {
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
    let (files, rules, corpus, controls) =
        (repo_files(), rules(), corpus(), RunControls::default());
    let run = find_repo(
        agent,
        REPO,
        &files,
        &rules,
        &corpus,
        &controls,
        options,
        Some(meter),
    );
    // A second attempt that waits for the place the first one still holds waits for ever.
    tokio::time::timeout(std::time::Duration::from_secs(60), run)
        .await
        .expect("the run ends")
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
    assert!(
        extras
            .notes
            .iter()
            .any(|n| n.contains("It had named 1 problem that could be read, which counts only if")),
        "{:?}",
        extras.notes
    );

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

/// A second attempt that found no more replaces the first only as a reviewed part. One whose files
/// can be read and that answers no rule is none, and the problem of the first attempt must not go with it.
#[tokio::test]
async fn a_second_attempt_that_is_no_reviewed_part_does_not_replace_the_first() {
    let only_the_checklist = || {
        let step = ScriptStep::Write {
            path: "_camerata/out/checklist.json".to_string(),
            text: "{ not json".to_string(),
        };
        let mut script = good_script(
            vec![problem(1, "src/a.rs", 5, "high", "fn item_5() { run(5); }")],
            vec![],
        );
        script.push(step.clone());
        ScriptedAgent::new(script)
            .with_usage(usage(1.0))
            .with_follow_up(vec![step], AgentStop::Finished)
    };
    let answers_nothing = || {
        ScriptedAgent::new(full_script(
            &[("src/a.rs", 6), ("src/b.rs", 4)],
            vec![],
            vec![],
            vec![],
        ))
        .with_usage(usage(1.0))
    };
    let reads_nothing = || {
        ScriptedAgent::new(vec![
            out("problems-1.json", &json!([])),
            out("checklist.json", &json!({"citations": [], "answers": []})),
        ])
        .with_usage(usage(1.0))
    };
    for (first, second) in [
        (unreadable(5), answers_nothing()),
        (only_the_checklist(), answers_nothing()),
        (unreadable(5), reads_nothing()),
    ] {
        let agent = Attempts::new(vec![first, second, finds(2)]);
        let (rows, _, _, failed, _, _) = go_with(&agent, &capped(50.0), &options()).await;
        assert_eq!(agent.started(), 2);
        assert_eq!(lines(&rows), vec![5], "{rows:?}");
        let told: Vec<&FailedPass> = failed
            .iter()
            .filter(|f| {
                f.reason
                    .contains("from the start could not be used either: ")
                    && f.reason.contains("no answer was given for ARCH-ONE-1")
            })
            .collect();
        assert_eq!(told.len(), 1, "why is told once: {failed:?}");
        assert!(failed.iter().all(|f| f
            .reason
            .contains("A second attempt from the start could not be used either")));
    }
}

#[tokio::test]
async fn a_second_attempt_that_cannot_start_does_not_replace_the_first() {
    let mut agent = Attempts::new(vec![unreadable(5)]);
    agent.does_not_start = Some(2);
    let (rows, _, _, failed, _, _) = go_with(&agent, &capped(50.0), &options()).await;
    assert_eq!(agent.started(), 2);
    assert_eq!(lines(&rows), vec![5], "{rows:?}");
    let reason = &only(&failed).reason;
    assert!(
        reason.contains("problems-2.json")
            && reason.ends_with("could not be used either: the agent could not be started"),
        "on one line: {reason}"
    );
}

/// A file its room cannot serve is a failure of every attempt at a part, so it keeps no second
/// attempt from counting.
#[tokio::test]
async fn a_file_the_room_cannot_serve_does_not_stop_the_second_attempt_from_counting() {
    let mut files = repo_files();
    files.push(("_camerata/notes.rs".to_string(), rust_file(2)));
    let agent = Attempts::new(vec![unreadable(5), finds(2)]);
    let (rows, _, _, failed, _, _) =
        run_with(&agent, &files, &rules(), &corpus(), &options()).await;
    assert_eq!((agent.started(), lines(&rows)), (2, vec![2]));
    assert!(
        only(&failed).reason.contains("could not serve"),
        "{failed:?}"
    );
}

fn two_part_options() -> FinderOptions {
    let mut two = options();
    two.force_pieces = Some(2);
    two.pieces_in_flight = 1;
    two
}

/// A look at the joints that finds a problem at `line` of src/b.rs and writes `answers`, also when
/// it is asked again. Its first turn costs $1.
fn joints_with(line: usize, answers: &str) -> ScriptedAgent {
    let code = format!("fn item_{line}() {{ run({line}); }}");
    let answers = ScriptStep::Write {
        path: "_camerata/out/leads-answers.json".to_string(),
        text: answers.to_string(),
    };
    let found = problem(1, "src/b.rs", line, "high", &code);
    ScriptedAgent::new(vec![
        out("problems-1.json", &json!([found])),
        answers.clone(),
    ])
    .with_usage(usage(1.0))
    .with_follow_up(vec![answers], AgentStop::Finished)
}

fn lines_in_b(rows: &[crate::onboard::Finding]) -> Vec<usize> {
    rows.iter()
        .filter(|f| f.path == "src/b.rs" && f.line > 0)
        .map(|f| f.line)
        .collect()
}

async fn joints_after(
    attempts: Vec<ScriptedAgent>,
    meter: &UsageMeter,
) -> (Attempts, FinderResult) {
    let (a, b) = super::joints::parts(vec![], vec![]);
    let agent = Attempts::new([vec![a, b], attempts].concat());
    let result = go_with(&agent, meter, &two_part_options()).await;
    (agent, result)
}

/// No list of problems is no answer, whatever else the call wrote: the run is not complete, and the
/// problem of the first attempt stays.
#[tokio::test]
async fn joints_without_a_list_of_problems_are_no_answer() {
    let only_answers = ScriptedAgent::new(vec![out("leads-answers.json", &json!([]))]);
    for silent in [ScriptedAgent::new(vec![]), only_answers] {
        let good = || joints_with(2, "[]");
        let attempts = vec![joints_with(2, "{ not json"), silent.clone(), good()];
        let (agent, (rows, _, _, failed, _, _)) = joints_after(attempts, &capped(50.0)).await;
        assert_eq!(agent.started(), 4);
        assert_eq!(lines_in_b(&rows), vec![2], "{rows:?}");
        let reason = &only(&failed).reason;
        assert!(
            reason.contains("leads-answers.json") && reason.contains("wrote no problems file"),
            "{reason}"
        );

        // The first attempt is asked for the list once and then gets its second attempt.
        let attempts = vec![silent.clone(), good()];
        let (agent, (rows, _, _, failed, _, extras)) = joints_after(attempts, &capped(50.0)).await;
        assert!(failed.is_empty(), "{failed:?}");
        assert_eq!((agent.started(), lines_in_b(&rows)), (4, vec![2]));
        let asked = silent.messages();
        assert_eq!(asked.len(), 2, "one repair turn in each: {asked:?}");
        assert!(
            asked[0].contains("problems-1.json was not written"),
            "{asked:?}"
        );
        assert!(
            extras
                .notes
                .iter()
                .any(|n| n.contains("wrote no problems file")),
            "{:?}",
            extras.notes
        );
    }
}

/// For a part any `problems*.json` is a list of problems; so it is for the joints.
#[tokio::test]
async fn a_joints_file_with_a_stray_name_that_cannot_be_read_is_no_mere_note() {
    let with = |name: &str| {
        let step = ScriptStep::Write {
            path: format!("_camerata/out/{name}"),
            text: "{ not json".to_string(),
        };
        ScriptedAgent::new(vec![out("problems-1.json", &json!([])), step.clone()])
            .with_follow_up(vec![step], AgentStop::Finished)
    };
    for name in ["problems.json", "problems_2.json"] {
        let (_, (_, _, _, failed, _, _)) =
            joints_after(vec![with(name), with(name)], &capped(50.0)).await;
        assert!(only(&failed).reason.contains(name), "{failed:?}");
    }
}

#[tokio::test]
async fn joints_unreadable_in_both_attempts_keep_the_problems_of_the_first() {
    let attempts = vec![joints_with(2, "{ not json"), joints_with(3, "{ not json")];
    let (agent, (rows, _, _, failed, _, _)) = joints_after(attempts, &capped(50.0)).await;
    assert_eq!((agent.started(), lines_in_b(&rows)), (4, vec![2]));
    only(&failed);
}

#[tokio::test]
async fn joints_say_that_the_limit_allowed_no_second_attempt() {
    let attempts = vec![joints_with(2, "{ not json"), joints_with(3, "[]")];
    let (agent, (rows, _, _, failed, _, _)) = joints_after(attempts, &capped(0.5)).await;
    assert_eq!((agent.started(), lines_in_b(&rows)), (3, vec![2]));
    assert!(
        only(&failed)
            .reason
            .contains("No second attempt was started: the spend limit"),
        "{failed:?}"
    );
}

#[tokio::test]
async fn a_resume_says_that_the_first_look_at_the_joints_was_discarded() {
    let state = tempfile::tempdir().unwrap();
    let says = |notes: &[String]| {
        notes
            .iter()
            .filter(|n| n.starts_with("the joints between the parts: the first attempt"))
            .count()
    };
    let folder = state.path();
    let resumed = |agent: Attempts| async move {
        let (rows, _, _, failed, _, extras) = crate::checkpoint::with_run_checkpoints(
            Some(folder.to_path_buf()),
            go_with(&agent, &capped(50.0), &two_part_options()),
        )
        .await;
        assert!(failed.is_empty(), "{failed:?}");
        assert_eq!(lines_in_b(&rows), vec![3]);
        (agent.started(), says(&extras.notes))
    };
    let (a, b) = super::joints::parts(vec![], vec![]);
    let first = vec![a, b, joints_with(2, "{ not json"), joints_with(3, "[]")];
    assert_eq!(resumed(Attempts::new(first)).await, (4, 1));
    assert_eq!(resumed(Attempts::new(vec![])).await, (0, 1));

    // A call that wrote no list was stored as complete once. It is asked again, not replayed for
    // ever as a failed part.
    let mut changed = 0;
    let mut folders = vec![folder.to_path_buf()];
    let mut files = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                files.push(path);
            }
        }
    }
    for file in files {
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        let lines: Vec<String> = text
            .lines()
            .map(|line| {
                if !line.contains("\"joints:") {
                    return line.to_string();
                }
                changed += 1;
                line.replace("problems-1.json", "more.txt")
            })
            .collect();
        std::fs::write(&file, lines.join("\n") + "\n").unwrap();
    }
    assert!(changed > 0, "the call was stored");
    assert_eq!(
        resumed(Attempts::new(vec![joints_with(3, "[]")])).await,
        (1, 0)
    );
}

// ── What the finder keeps about a problem comes from the attempt that counts ──────────────────

/// A review of src/a.rs: `problems` cited to a rule with two accepted ways that names faults
/// itself, `ways` as the places it counted, and notes of its own.
fn part_a(problems: Vec<Value>, ways: Value) -> ScriptedAgent {
    use super::named_faults::RULE;
    let cited: Vec<Value> = problems.iter().map(|p| p["n"].clone()).collect();
    let mut script = full_script(
        &[("src/a.rs", 6)],
        problems,
        vec![],
        vec![
            json!({"rule": RULE, "answer": "problems", "problems": cited, "options": ways}),
            answer_clean("SEC-TWO-1", "src/a.rs", 1),
        ],
    );
    script.push(ScriptStep::Write {
        path: "_camerata/out/notes.md".to_string(),
        text: "Line 6 leaks the card number.".to_string(),
    });
    ScriptedAgent::new(script).with_usage(usage(1.0))
}

/// A problem under the rule's own label.
fn fault(n: u32, line: usize, severity: &str, title: &str) -> Value {
    let code = format!("fn item_{line}() {{ run({line}); }}");
    let mut p = problem(n, "src/a.rs", line, severity, &code);
    p["label"] = json!(super::named_faults::RULE);
    p["title"] = json!(title);
    p
}

/// Two parts and the pass over their joints. `discarded` puts an attempt that leaves its room in
/// front of the first part and of the joints. The answer is the result and the briefs.
async fn two_parts(discarded: bool, state: &std::path::Path) -> (FinderResult, Vec<String>) {
    use super::named_faults::{corpus_of, NAMES_A_FAULT, RULE};
    use super::named_faults_and_other_rows::{a_mix, mostly_the_default};
    let elsewhere = problem(3, "src/b.rs", 3, "high", "fn item_3() { run(3); }");
    let mut first = part_a(
        vec![
            fault(1, 2, "critical", "The component repeats the request"),
            fault(2, 5, "critical", "The request returns every order"),
            elsewhere,
        ],
        mostly_the_default(),
    );
    // A second file of problems, which the attempt that counts does not write over.
    let more = [fault(4, 6, "critical", "The key is in the address")];
    first.first.push(out("problems-2.json", &json!(more)));
    let counts = part_a(
        vec![fault(1, 5, "high", "The component asks twice")],
        a_mix(),
    );
    let b = ScriptedAgent::new(full_script(
        &[("src/b.rs", 4)],
        vec![],
        vec![],
        vec![
            json!({"rule": RULE, "answer": "clean", "options": [],
                   "places": [{"path": "src/b.rs", "line": 1}]}),
            answer_clean("SEC-TWO-1", "src/b.rs", 1),
        ],
    ));
    let joints = |problems: Vec<Value>| {
        ScriptedAgent::new(vec![
            out("problems-1.json", &json!(problems)),
            out("leads-answers.json", &json!([])),
        ])
    };
    let of_the_joints = joints(vec![fault(1, 4, "critical", "Both sides trust each other")]);
    let mut attempts = vec![counts, b, joints(vec![])];
    if discarded {
        attempts.insert(0, first.with_stop(outside()));
        attempts.insert(3, of_the_joints.with_stop(outside()));
    }
    let expected = attempts.len();
    let agent = Attempts::new(attempts);
    let mut opts = options();
    opts.force_pieces = Some(2);
    opts.pieces_in_flight = 1;
    opts.start_day = chrono::NaiveDate::from_ymd_opt(2026, 11, 2);
    let rules = [
        AuditRule::new(RULE, "Requests stand in services."),
        AuditRule::new("SEC-TWO-1", "Check the caller."),
    ];
    let corpus = corpus_of(NAMES_A_FAULT, None);
    let files = repo_files();
    let run = run_with(&agent, &files, &rules, &corpus, &opts);
    let result = crate::checkpoint::with_run_checkpoints(Some(state.to_path_buf()), run).await;
    assert_eq!(agent.started(), expected);
    let briefs = agent.briefs.lock().unwrap().clone();
    (result, briefs)
}

/// The rows, the ways of the rule, the notes and the failures are the ones of a run in which nobody
/// left a room, but for the two lines that say what was discarded: no problem, no way, no place seen
/// from another part, no note and no number of the first attempt is in them. The second attempt is
/// told the day of the inspection as the first one was.
#[tokio::test]
async fn a_second_attempt_leaves_no_trace_of_the_first_in_what_is_kept_about_a_problem() {
    use crate::ai_audit::agent_finder::reply::{
        FINDER_NAMED_FAULT_CAPTURE, FINDER_PROBLEM_CAPTURE,
    };
    let (state, plain_state) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (result, briefs) = two_parts(true, state.path()).await;
    let (plain, _) = two_parts(false, plain_state.path()).await;

    assert!(result.3.is_empty(), "{:?}", result.3);
    assert_eq!(result.0, plain.0);
    assert_eq!(result.5.conventions, plain.5.conventions);
    let (said, other): (Vec<String>, Vec<String>) = result
        .5
        .notes
        .into_iter()
        .partition(|n| n.contains("the first attempt at this part was discarded because"));
    assert_eq!((said.len(), other), (2, plain.5.notes));

    // The one problem is the first of the attempt that counts, a fault that its rule names.
    let told: Vec<&crate::onboard::Finding> = result
        .0
        .iter()
        .filter(|f| f.captures.contains_key(FINDER_PROBLEM_CAPTURE))
        .collect();
    let [row] = told[..] else { panic!("{told:#?}") };
    assert_eq!((row.line, row.severity.as_str()), (5, "high"));
    assert_eq!(row.captures[FINDER_PROBLEM_CAPTURE], "1");
    assert_eq!(
        row.captures[FINDER_NAMED_FAULT_CAPTURE],
        super::named_faults::RULE
    );

    assert_eq!(briefs.len(), 5);
    assert_eq!((&briefs[0], &briefs[3]), (&briefs[1], &briefs[4]));
    assert!(briefs.iter().all(|b| b.matches("2026-11-02").count() == 1));
}
