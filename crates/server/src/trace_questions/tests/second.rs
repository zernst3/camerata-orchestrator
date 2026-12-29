//! A second reader looks for a way round every answer that would take a finding off the list or
//! rate it lower.

use serde_json::{json, Value};

use super::super::record::Traced;
use super::super::second::KEY_START;
use super::readers::read_by;
use super::support::*;
use crate::ai_audit::agent_finder::{AgentStop, ScriptedAgent, TurnUsage};
use crate::checkpoint::{with_run_checkpoints, StageCheckpoint};

const FINISH: &str = "1-shop/web/finish.ts";
const FILES: Files<'_> = &[(JOB, JOB_CODE), ("web/finish.ts", SAFE_CODE)];

fn second(answer: &str, how: &str, quote: &str) -> Value {
    json!({ "n": 1, "answer": answer, "how": how,
            "shown_by": [{ "path": FINISH, "line": 2, "quote": quote }] })
}

const LOOKS_UP: &str = "const row = await db.files.find(id)";

async fn read_after(second: Value) -> (After, ScriptedAgent) {
    let agent = says(&[second]);
    let asked = agent.clone();
    let step = run(FILES, vec![open_row()], says(&[no_fault(&[safe(FINISH)])]));
    (read_by(agent, step).await, asked)
}

#[tokio::test]
async fn no_fault_counts_only_when_a_second_reader_finds_no_way_either() {
    let (after, _) = read_after(second("cannot_happen", "it is looked up", LOOKS_UP)).await;
    assert_eq!(after.discarded.len(), 1, "{:?}", after.lines);
    let ruled_out = &Traced::of(&after.discarded[0]).unwrap().ruled_out[0];
    assert_eq!(
        (ruled_out.path.as_str(), ruled_out.line),
        ("web/finish.ts", 2)
    );

    let how = "a user can write any path into the row";
    let (after, _) = read_after(second("can_happen", how, LOOKS_UP)).await;
    assert_eq!(after.findings, [open_row()]);
    assert!(after.discarded.is_empty());
    assert!(after.open().contains(how), "{}", after.open());

    // It can't say, or what it says is not in the code.
    for (answer, quote) in [
        ("cannot_tell", LOOKS_UP),
        ("perhaps", LOOKS_UP),
        ("can_happen", "db.files.steal(id)"),
        ("cannot_happen", "assertOwnPath(row.path)"),
    ] {
        let (after, asked) = read_after(second(answer, "", quote)).await;
        assert_eq!(after.findings, [open_row()], "{answer}");
        assert!(after.open().contains("could not rule it out"), "{answer}");
        let again = asked.messages().join("");
        assert_eq!(
            again.contains("does not stand there"),
            quote != LOOKS_UP,
            "{again}"
        );
    }
}

#[tokio::test]
async fn the_second_reader_sees_the_finding_and_not_the_first_answer() {
    let first = says(&[no_fault(&[safe(FINISH)])]);
    let sheets = super::readers::sheets(run(FILES, vec![open_row()], first)).await;
    let [sheet] = &sheets[..] else {
        panic!("one call: {sheets:?}");
    };
    assert!(
        sheet.contains("The job deletes any path it is handed"),
        "{sheet}"
    );
    assert!(
        sheet.contains(&format!("Place: 1-shop/{JOB} line 6")),
        "{sheet}"
    );
    for not in [
        "no_fault",
        "every sender takes the path",
        "web/finish.ts",
        "settled by",
    ] {
        assert!(!sheet.contains(not), "{not}: {sheet}");
    }
}

#[tokio::test]
async fn a_fault_that_keeps_its_rating_and_a_check_for_a_person_need_no_second_reader() {
    let files: Files<'_> = &[(JOB, JOB_CODE), ("web/again.ts", UNSAFE_CODE)];
    let answer = fault(&[unsafe_one("1-shop/web/again.ts")], "high");
    let step = run(files, vec![open_row()], says(&[answer]));
    assert!(super::readers::sheets(step).await.is_empty());
    let step = run(
        &[(JOB, JOB_CODE)],
        vec![open_row()],
        says(&[cannot_tell(&[], "high")]),
    );
    assert!(super::readers::sheets(step).await.is_empty());
}

#[tokio::test]
async fn a_second_reading_that_fails_leaves_the_finding_and_a_resume_makes_only_that_call() {
    let folder = tempfile::tempdir().unwrap();
    let usage = TurnUsage {
        input_tokens: 100,
        ..Default::default()
    };
    let first = || says(&[no_fault(&[safe(FINISH)])]).with_usage(usage.clone());
    let broken = ScriptedAgent::new(Vec::new()).with_stop(AgentStop::TurnLimit("9".to_string()));
    let in_run = |step| with_run_checkpoints(Some(folder.path().to_path_buf()), step);
    let step = read_by(broken.clone(), run(FILES, vec![open_row()], first()));
    let after = in_run(step).await;
    assert_eq!(after.findings, [open_row()], "{:?}", after.lines);
    assert_eq!(after.failed.len(), 1);
    let pass = &after.failed[0].pass;
    assert!(pass.contains("read a second time"), "{pass}");

    // The answers of the first agent are stored, so a broken one is not even asked.
    let agrees = says(&[second("cannot_happen", "", LOOKS_UP)]).with_usage(usage);
    let after = in_run(read_by(agrees, run(FILES, vec![open_row()], broken))).await;
    assert_eq!(after.discarded.len(), 1, "{:?}", after.lines);
    assert!(after.failed.is_empty());
    let stored = StageCheckpoint::new(folder.path(), "finder_trace-again").absorbed();
    let mut answers = stored.iter().filter(|line| !line.key.ends_with("#failed"));
    assert!(answers.all(|line| line.key.starts_with(KEY_START)));
    // Both calls are in the figure of the run.
    assert_eq!(after.meter.snapshot().input_tokens, 200);
}

#[tokio::test]
async fn a_lower_rating_is_read_again_too() {
    let sheets = super::readers::sheets(super::rated::a_lower_one()).await;
    let effect = "Show that this can happen: a user can have the folder of somebody else emptied";
    assert!(sheets[0].contains(effect), "{sheets:?}");
    let agent = says(&[json!({ "n": 1, "answer": "cannot_tell", "how": "who writes it is open" })]);
    let after = read_by(agent, super::rated::a_lower_one()).await;
    assert_eq!(
        after.findings,
        [super::rated::high_row()],
        "{:?}",
        after.lines
    );
    assert!(
        after.open().contains("who writes it is open"),
        "{}",
        after.open()
    );
}
