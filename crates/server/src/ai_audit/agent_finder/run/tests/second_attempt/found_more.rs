//! Which of two attempts is in the report when neither is a reviewed part: the one of which more
//! problems can be read. The part stays a failed part, whichever it is.

use super::*;

fn problems_at(lines: &[usize]) -> Vec<Value> {
    lines
        .iter()
        .zip(1u32..)
        .map(|(line, n)| {
            let code = format!("fn item_{line}() {{ run({line}); }}");
            problem(n, "src/a.rs", *line, "critical", &code)
        })
        .collect()
}

/// A look at both files that names a problem at each of `lines` and gives `answers`. Its first
/// turn costs $1.
fn names(lines: &[usize], answers: Vec<Value>) -> ScriptedAgent {
    ScriptedAgent::new(full_script(
        &[("src/a.rs", 6), ("src/b.rs", 4)],
        problems_at(lines),
        vec![],
        answers,
    ))
    .with_usage(usage(1.0))
}

fn one_rule_open(lines: &[usize]) -> ScriptedAgent {
    names(lines, vec![answer_clean("ARCH-ONE-1", "src/a.rs", 1)])
}

fn clean_without_a_place(lines: &[usize]) -> ScriptedAgent {
    let answers = vec![
        answer_clean("ARCH-ONE-1", "src/a.rs", 1),
        json!({"rule": "SEC-TWO-1", "answer": "clean"}),
    ];
    names(lines, answers)
}

fn turn_limit() -> AgentStop {
    AgentStop::TurnLimit("40 turns were used".to_string())
}

fn at_its_turn_limit(lines: &[usize]) -> ScriptedAgent {
    names(lines, vec![]).with_stop(turn_limit())
}

/// The one list of problems cannot be read, also when it is asked for again.
fn no_problem_readable() -> ScriptedAgent {
    let step = ScriptStep::Write {
        path: "_camerata/out/problems-1.json".to_string(),
        text: "{ not json".to_string(),
    };
    ScriptedAgent::new(vec![step.clone()])
        .with_usage(usage(1.0))
        .with_follow_up(vec![step], AgentStop::Finished)
}

#[tokio::test]
async fn the_problems_of_a_second_attempt_that_found_more_are_in_the_report() {
    for (second, why) in [
        (
            one_rule_open(&[1, 2, 3]),
            "no answer was given for SEC-TWO-1",
        ),
        (
            clean_without_a_place(&[1, 2, 3]),
            "for SEC-TWO-1 could not be accepted",
        ),
        (at_its_turn_limit(&[1, 2, 3]), "stopped at its turn limit"),
    ] {
        for (first, had) in [
            (no_problem_readable(), None),
            (
                unreadable(5),
                Some("It had named 1 problem that could be read"),
            ),
        ] {
            let agent = Attempts::new(vec![first, second.clone(), finds(2)]);
            let meter = capped(50.0);
            let (rows, _, _, failed, _, extras) = go_with(&agent, &meter, &options()).await;

            assert_eq!(agent.started(), 2, "{why}: never a third attempt");
            assert_eq!(lines(&rows), vec![1, 2, 3], "{why}: {rows:?}");
            // It is still no reviewed part, so the run is not complete.
            let reason = &only(&failed).reason;
            assert!(
                reason.contains(why)
                    && reason.contains("The first attempt at this part was discarded because"),
                "{reason}"
            );
            assert!(
                (wasted(&meter) - meter.spent_usd()).abs() < 1e-9,
                "{why}: each turn is counted once, as wasted: {} of {}",
                wasted(&meter),
                meter.spent_usd()
            );
            let said: Vec<&String> = extras
                .notes
                .iter()
                .filter(|n| n.contains("the first attempt at this part was discarded"))
                .collect();
            assert_eq!(said.len(), 1, "{:?}", extras.notes);
            assert_eq!(
                had.map(|had| said[0].contains(had)),
                had.map(|_| true),
                "{said:?}"
            );
        }
    }
}

/// A part that ended at its turn limit would end there again, so a resume cuts it in two, as it
/// does when the first attempt ended there.
#[tokio::test]
async fn a_part_whose_second_attempt_met_its_turn_limit_is_cut_in_two_on_a_resume() {
    let state = tempfile::tempdir().unwrap();
    let run = |attempts: Vec<ScriptedAgent>| {
        let folder = state.path().to_path_buf();
        async move {
            let agent = Attempts::new(attempts);
            let mut one_at_a_time = options();
            one_at_a_time.pieces_in_flight = 1;
            let result = crate::checkpoint::with_run_checkpoints(
                Some(folder),
                go_with(&agent, &capped(50.0), &one_at_a_time),
            )
            .await;
            (agent.started(), result)
        }
    };
    let (started, _) = run(vec![no_problem_readable(), at_its_turn_limit(&[1, 2])]).await;
    assert_eq!(started, 2);
    let (a, b) = super::super::joints::parts(problems_at(&[1, 2]), vec![]);
    let (started, (rows, _, _, failed, _, _)) = run(vec![a, b, joints_with(3, "[]")]).await;
    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!((started, lines(&rows)), (3, vec![1, 2]));
}

/// Nothing of an attempt that left its room is used, however many problems it named.
#[tokio::test]
async fn a_second_attempt_that_left_its_room_never_replaces_the_first() {
    for (first, kept) in [(no_problem_readable(), vec![]), (unreadable(5), vec![5])] {
        let second = one_rule_open(&[1, 2, 3]).with_stop(outside());
        let agent = Attempts::new(vec![first, second]);
        let (rows, _, _, failed, _, _) = go_with(&agent, &capped(50.0), &options()).await;
        assert_eq!((agent.started(), lines(&rows)), (2, kept));
        let reason = &failed[0].reason;
        assert!(
            reason.contains("outside the review room") && !reason.contains("It had named"),
            "{reason}"
        );
    }
}

#[tokio::test]
async fn a_first_attempt_that_stands_says_how_many_problems_the_second_had_named() {
    let first = || {
        let mut script = good_script(problems_at(&[4, 5]), vec![]);
        script.push(broken_file());
        ScriptedAgent::new(script).with_follow_up(vec![broken_file()], AgentStop::Finished)
    };
    for (second, told) in [
        (one_rule_open(&[]), None),
        (
            one_rule_open(&[1]),
            Some("It had named 1 problem that could be read, which counts only if the first attempt found it too."),
        ),
        (
            at_its_turn_limit(&[1, 2]),
            Some("It had named 2 problems that could be read, which count only if the first attempt found them too."),
        ),
    ] {
        let agent = Attempts::new(vec![first(), second]);
        let (rows, _, _, failed, _, _) = go_with(&agent, &capped(50.0), &options()).await;
        assert_eq!((agent.started(), lines(&rows)), (2, vec![4, 5]));
        let reason = &only(&failed).reason;
        assert!(reason.contains("could not be used either: "), "{reason}");
        match told {
            Some(told) => assert!(reason.ends_with(told), "{reason}"),
            None => assert!(!reason.contains("It had named"), "{reason}"),
        }
    }
}

#[tokio::test]
async fn the_joints_keep_the_attempt_that_found_more() {
    let at_the_limit = || joints_with(3, "[]").with_stop(turn_limit());
    for (second, why) in [
        (joints_with(3, "{ not json"), "leads-answers.json"),
        (at_the_limit(), "stopped at its turn limit"),
    ] {
        let attempts = vec![no_problem_readable(), second];
        let meter = capped(50.0);
        let (agent, (rows, _, _, failed, _, _)) = joints_after(attempts, &meter).await;
        assert_eq!((agent.started(), lines_in_b(&rows)), (4, vec![3]), "{why}");
        let reason = &only(&failed).reason;
        assert!(
            reason.contains(why)
                && reason.contains("The first attempt at this part was discarded because"),
            "{reason}"
        );
        assert!(
            (wasted(&meter) - meter.spent_usd()).abs() < 1e-9,
            "{why}: {} of {}",
            wasted(&meter),
            meter.spent_usd()
        );
    }

    // As many as the first: the first stands and says what the second had named.
    for second in [joints_with(3, "{ not json"), at_the_limit()] {
        let attempts = vec![joints_with(2, "{ not json"), second];
        let (_, (rows, _, _, failed, _, _)) = joints_after(attempts, &capped(50.0)).await;
        assert_eq!(lines_in_b(&rows), vec![2]);
        let reason = &only(&failed).reason;
        assert!(
            reason.ends_with(
                "It had named 1 problem that could be read, which counts only if the first \
                 attempt found it too."
            ),
            "{reason}"
        );
    }

    // Nothing of a look that left its room is used.
    let attempts = vec![
        no_problem_readable(),
        joints_with(3, "[]").with_stop(outside()),
    ];
    let (_, (rows, _, _, failed, _, _)) = joints_after(attempts, &capped(50.0)).await;
    assert!(lines_in_b(&rows).is_empty(), "{rows:?}");
    only(&failed);
}
