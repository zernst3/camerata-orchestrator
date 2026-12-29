//! A second reader looks for a way round every answer that would take a finding off the list or
//! rate it lower.

use serde_json::{json, Value};

use super::super::record::Traced;
use super::super::second::KEY_START;
use super::readers::read_by;
use super::support::*;
use crate::ai_audit::agent_finder::{AgentStop, ScriptStep, ScriptedAgent, TurnUsage};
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

    // It can't say, or what it says is not in the code. A way that is quoted wrongly is still one.
    let way = "names a way";
    let no_proof = "could not rule it out";
    for (answer, quote, why) in [
        ("cannot_tell", LOOKS_UP, no_proof),
        ("perhaps", LOOKS_UP, no_proof),
        ("can_happen", "db.files.steal(id)", way),
        ("cannot_happen", "assertOwnPath(row.path)", no_proof),
    ] {
        let how = "the row is looked up by its id";
        let (after, asked) = read_after(second(answer, how, quote)).await;
        assert_eq!(after.findings, [open_row()], "{answer}");
        assert!(after.open().contains(why), "{answer}: {}", after.open());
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
    let agrees = says(&[second("cannot_happen", "it is looked up", LOOKS_UP)]).with_usage(usage);
    let after = in_run(read_by(agrees, run(FILES, vec![open_row()], broken))).await;
    assert_eq!(after.discarded.len(), 1, "{:?}", after.lines);
    assert!(after.failed.is_empty());
    let stored = StageCheckpoint::new(folder.path(), "finder_trace-again").absorbed();
    let mut answers = stored.iter().filter(|line| !line.key.ends_with("#failed"));
    assert!(answers.all(|line| line.key.starts_with(KEY_START)));
    // Both calls are in the figure of the run.
    assert_eq!(after.meter.snapshot().input_tokens, 200);
}

/// The second reader answers `first` and, asked once more, `again`. Its files are given as texts.
async fn read_in_turns(first: &[&str], again: &[&str]) -> After {
    let files = |texts: &[&str]| -> Vec<ScriptStep> {
        let texts = texts.iter().enumerate();
        texts
            .map(|(n, text)| ScriptStep::Write {
                path: format!("_camerata/out/answers-{}.json", n + 1),
                text: text.to_string(),
            })
            .collect()
    };
    let agent = ScriptedAgent::new(files(first)).with_again(files(again));
    let step = run(FILES, vec![open_row()], says(&[no_fault(&[safe(FINISH)])]));
    read_by(agent, step).await
}

#[tokio::test]
async fn a_contradiction_or_an_empty_agreement_leaves_the_finding() {
    let way = second(
        "can_happen",
        "a user can write any path into the row",
        LOOKS_UP,
    );
    let no = second("cannot_happen", "the path is looked up by its id", LOOKS_UP);
    let of = |all: &[&Value]| serde_json::to_string(all).unwrap();
    let changed = |mut value: Value, key: &str, to: Value| {
        value["shown_by"][0][key] = to;
        value
    };
    let unreadable = changed(way.clone(), "line", json!("2-3"));
    let wrong = changed(way.clone(), "quote", json!("db.files.steal(id)"));
    let bare = with(no.clone(), "how", json!(""));
    let reported = json!([{ "path": format!("1-shop/{JOB}"), "line": 6,
                            "quote": "await storage.remove(event.data.path)" }]);
    let reported = with(no.clone(), "shown_by", reported);
    let word = json!([{ "path": FINISH, "line": 1, "quote": "export" }]);
    let word = with(no.clone(), "shown_by", word);
    let no_number = {
        let mut way = way.clone();
        way.as_object_mut().unwrap().remove("n");
        way
    };
    let (way_, no_) = (of(&[&way]), of(&[&no]));
    let broken = way_.replace("}]", "}");
    for (what, first, again) in [
        ("both in one file", vec![of(&[&way, &no])], vec![]),
        ("in two files", vec![way_.clone(), no_.clone()], vec![]),
        (
            "an objection that can't be read",
            vec![of(&[&no, &unreadable])],
            vec![no_.clone()],
        ),
        (
            "one that comes first",
            vec![of(&[&unreadable, &no])],
            vec![no_.clone()],
        ),
        (
            "an objection in the first turn",
            vec![of(&[&wrong])],
            vec![no_.clone()],
        ),
        (
            "one without a number",
            vec![of(&[&no, &no_number])],
            vec![no_.clone()],
        ),
        ("one in a broken file", vec![broken], vec![no_.clone()]),
        ("no reason", vec![of(&[&bare])], vec![of(&[&bare])]),
        (
            "only the reported line",
            vec![of(&[&reported])],
            vec![of(&[&reported])],
        ),
        ("only a word", vec![of(&[&word])], vec![of(&[&word])]),
        (
            "a doubt before",
            vec![of(&[
                &second("cannot_tell", "who sends it is open", LOOKS_UP),
                &no,
            ])],
            vec![],
        ),
    ] {
        let first: Vec<&str> = first.iter().map(String::as_str).collect();
        let again: Vec<&str> = again.iter().map(String::as_str).collect();
        let after = read_in_turns(&first, &again).await;
        assert_eq!(after.findings, [open_row()], "{what}");
        assert!(after.discarded.is_empty(), "{what}");
    }

    // An agreement that was written wrongly and is repaired counts, and so does the reported line
    // when the reader says why it is enough.
    let mistake = changed(no.clone(), "line", json!("2-3"));
    let enough = with(
        reported,
        "only_line",
        json!("the line itself takes only names of its own"),
    );
    for (first, again) in [(of(&[&mistake]), no_), (of(&[&enough]), String::new())] {
        let again: Vec<&str> = Some(again.as_str())
            .filter(|t| !t.is_empty())
            .into_iter()
            .collect();
        let after = read_in_turns(&[first.as_str()], &again).await;
        assert_eq!(after.discarded.len(), 1, "{:?}", after.lines);
    }
}

#[tokio::test]
async fn a_lower_rating_is_asked_for_the_worst_that_can_still_happen() {
    let sheets = super::readers::sheets(super::rated::a_lower_one()).await;
    let sheet = &sheets[0];
    assert!(
        sheet.contains("What is the worst that can still happen here?"),
        "{sheet}"
    );
    // The whole finding and its rule, and nothing of the first answer.
    assert!(sheet.contains("somebody else emptied"), "{sheet}");
    assert!(
        sheet.contains("critical without a login and high otherwise"),
        "{sheet}"
    );
    for not in ["Show that", "trusts the column", "rated", "1_start.sql"] {
        assert!(!sheet.contains(not), "{not}: {sheet}");
    }

    let agent = says(&[json!({ "n": 1, "answer": "cannot_tell", "how": "who writes it is open" })]);
    let after = read_by(agent, super::rated::a_lower_one()).await;
    let row = super::rated::high_row();
    assert_eq!(after.findings, [row], "{:?}", after.lines);
    let open = after.open();
    assert!(open.contains("who writes it is open"), "{open}");
}

fn worst(severity: &str, how: &str, rule_says: &str) -> Value {
    json!({ "n": 1, "answer": "worst", "severity": severity, "how": how, "rule_says": rule_says,
            "shown_by": [{ "path": "1-shop/src/orders.ts", "line": 3,
                           "quote": "insert({ order_number: body.orderNumber })" }] })
}

#[tokio::test]
async fn a_rating_falls_only_as_far_as_the_second_reader_rates_what_is_left() {
    let high = "A path from outside is critical without a login and high otherwise.";
    let left = "A value that is taken without a look at it is medium or low.";
    let everybody = "anybody can empty the folder of any customer";
    let read =
        |all: Vec<Value>| async move { read_by(says(&all), super::rated::a_lower_one()).await };
    // Another effect of the finding is as bad: the fault is confirmed and its rating stays.
    let after = read(vec![worst("high", everybody, high)]).await;
    let row = &after.findings[0];
    assert_eq!(row.severity, "high", "{:?}", after.lines);
    assert!(
        row.detail.contains("somebody else emptied"),
        "{}",
        row.detail
    );
    let why = Traced::of(row).unwrap().keeps_rating.unwrap();
    assert!(why.contains(everybody), "{why}");

    // In between: the higher of the two, in the words of the second reader, and no text goes.
    let after = read(vec![worst(
        "medium",
        "a user can fill the store with folders",
        left,
    )])
    .await;
    let row = &after.findings[0];
    assert_eq!(row.severity, "medium", "{:?}", after.lines);
    assert!(
        row.detail.contains("somebody else emptied"),
        "{}",
        row.detail
    );
    let end = "A user can fill the store with folders.";
    assert!(row.detail.ends_with(end), "{}", row.detail);

    // Both say low.
    let after = read(vec![worst("low", "a wrong number is stored", left)]).await;
    assert_eq!(after.findings[0].severity, "low", "{:?}", after.lines);
    // The most severe of two words counts, and a rating without the rule's own sentence none.
    let both = vec![
        worst("high", everybody, high),
        worst("low", "a wrong number is stored", left),
    ];
    assert_eq!(read(both).await.findings[0].severity, "high");
    // Only the word `worst` confirms, in every turn, and a severity that can't be read lowers nothing.
    let as_said = |word: &str| {
        let mut one = worst("low", "a wrong number is stored", left);
        one["answer"] = json!(word);
        one
    };
    let low = || worst("low", "a wrong number is stored", left);
    for all in [
        vec![as_said("unsure")],
        vec![as_said("can't tell")],
        vec![as_said("")],
        vec![as_said("cannot_happen")],
        vec![as_said("unsure"), low()],
        vec![worst("high/critical", everybody, high), low()],
        vec![worst("high (without a login)", everybody, high), low()],
        vec![worst("", everybody, high), low()],
    ] {
        let said = format!("{all:?}");
        let after = read(all).await;
        assert_eq!(after.findings, [super::rated::high_row()], "{said}");
    }
    for not in [
        worst("low", "a wrong number is stored", "It is always low."),
        worst("low", "", left),
        worst("harmless", "a wrong number is stored", left),
    ] {
        let after = read(vec![not]).await;
        assert_eq!(
            after.findings,
            [super::rated::high_row()],
            "{:?}",
            after.lines
        );
    }
}

#[tokio::test]
async fn two_rows_that_say_something_else_have_a_number_each() {
    let mut other = open_row();
    other.detail =
        "The job says nothing when it fails \u{2014} Nobody sees a lost file.".to_string();
    let mut third = open_row();
    third.rule_id = "ARCH-LOG-1".to_string();
    let rows = || vec![open_row(), other.clone(), third.clone()];
    let first = || says(&[no_fault(&[safe(FINISH)])]);
    let sheets = super::readers::sheets(run(FILES, rows(), first())).await;
    assert!(sheets[0].contains("## Finding 2"), "{sheets:?}");
    assert!(!sheets[0].contains("## Finding 3"), "{sheets:?}");
    // One quote clears only its own.
    let one = second("cannot_happen", "the path is looked up by its id", LOOKS_UP);
    let after = read_by(says(&[one]), run(FILES, rows(), first())).await;
    assert_eq!(after.findings, [other.clone()], "{:?}", after.lines);
}
