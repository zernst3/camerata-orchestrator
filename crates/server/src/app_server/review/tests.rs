use camerata_api_types::app_server::What;
use serde_json::{json, Value};

use super::test_support::*;
use super::*;
use crate::ai_audit::agent_finder::{
    AgentStop, PieceAgent, PieceLimits, ScriptStep, ScriptedAgent, ToolEvent,
};
use sheet::SHEET_PATH;

/// What `steps` settle, and what the reviewer would be asked again for.
async fn look(case: &Case, steps: Vec<ScriptStep>) -> (Vec<Ended>, SecondLook, Vec<String>) {
    look_with(case, steps, |_| {}).await
}

async fn look_with(
    case: &Case,
    steps: Vec<ScriptStep>,
    change: impl Fn(&mut ToolEvent),
) -> (Vec<Ended>, SecondLook, Vec<String>) {
    let sheet = case.sheet();
    let room = case.room(&sheet);
    let limits = PieceLimits::for_piece(5, 1.0);
    let mut run = ScriptedAgent::new(steps)
        .run(&room, "", &limits)
        .await
        .unwrap();
    assert_eq!(run.stop, AgentStop::Finished);
    run.trace.iter_mut().for_each(change);
    let runs = [run];
    let asked = lacking(&sheet, &case.lists(), &room, &runs);
    let mut second = SecondLook::default();
    let ended = settle(
        &sheet,
        &case.lists(),
        &case.first,
        &room,
        &runs,
        &mut second,
    );
    let order: Vec<usize> = ended.iter().map(|(at, _)| *at).collect();
    assert_eq!(order, (0..ended.len()).collect::<Vec<_>>());
    (ended.into_iter().map(|(_, e)| e).collect(), second, asked)
}

fn open(ended: &Ended) -> &str {
    match ended {
        Ended::Open(why) => why,
        other => panic!("it is settled: {other:?}"),
    }
}

#[tokio::test]
async fn a_reviewer_that_reads_the_same_confirms_each_difference() {
    let case = Case::new("", |_, _| {});
    let kinds: Vec<What> = case.first.differences.iter().map(|d| d.what).collect();
    let all = [
        What::MissingAddress,
        What::WrongMethod,
        What::NotSent,
        What::NotGiven,
    ];
    assert_eq!(kinds, all);
    let (ended, second, asked) = look(&case, careful(&right_answers())).await;
    assert_eq!(asked, Vec::<String>::new());
    let severities: Vec<&str> = ended
        .iter()
        .zip(&case.first.differences)
        .map(|(e, d)| match e {
            Ended::Confirmed(one) => {
                assert_eq!(&one.difference, d);
                one.severity.as_str()
            }
            other => panic!("{other:?}"),
        })
        .collect();
    // Which server the setting names was worked out from the other calls.
    assert!(case.first.differences[0].worked_out_from.is_some());
    assert_eq!(severities, ["medium", "high", "high", "low"]);
    assert_eq!(second.corrected, []);
}

#[test]
fn the_questions_show_the_code_and_not_what_the_lists_say() {
    let text = Case::new("", |_, _| {}).sheet().text;
    assert!(text.contains("    4  export const remind = (id) => http.post("));
    assert!(text.contains("    5    const { total, customer } = req.body;"));
    for told in ["due_date`", "customer`", "missing", "PATCH"] {
        assert!(!text.contains(told), "{told} is told: {text}");
    }
}

#[tokio::test]
async fn an_answer_without_the_code_at_both_places_settles_nothing() {
    let case = Case::new("", |_, _| {});
    let blind = vec![
        ScriptStep::Grep("remind".to_string()),
        write(&right_answers()),
    ];
    let (ended, _, asked) = look(&case, blind).await;
    assert_eq!(asked.len(), 4);
    assert!(
        asked[0].contains("open 2-web/src/api.ts at line 4"),
        "{asked:?}"
    );
    for one in &ended {
        assert!(open(one).contains("did not read the code at both places"));
    }
    // Only the app's side.
    let half = vec![read("2-web/src/api.ts"), write(&right_answers())];
    let (_, _, asked) = look(&case, half).await;
    assert!(asked[1].contains("open 1-api/server.js"), "{asked:?}");
    // The files themselves are as good as the sheet.
    let mut whole = careful(&right_answers());
    whole[0] = read("2-web/src/api.ts");
    whole.insert(1, read("./1-api/server.js"));
    let (_, _, asked) = look(&case, whole).await;
    assert_eq!(asked, Vec::<String>::new());
}

#[tokio::test]
async fn a_missing_address_needs_a_search_of_the_whole_server() {
    let case = Case::new("", |_, _| {});
    let without = vec![read(SHEET_PATH), write(&right_answers())];
    let (ended, _, asked) = look(&case, without).await;
    assert_eq!(asked.len(), 1, "only the missing address needs one");
    assert!(
        asked[0].contains("search all files under 1-api/"),
        "{asked:?}"
    );
    assert!(asked[0].contains("`remind`"));
    assert!(open(&ended[0]).contains("did not search the server's code"));
    assert!(matches!(ended[1], Ended::Confirmed(_)));

    let limited = |to: &'static str| {
        move |event: &mut ToolEvent| {
            if let ToolEvent::Grep { within, .. } = event {
                *within = Some(to.to_string());
            }
        }
    };
    for (to, enough) in [
        ("1-api/**", true),
        ("1-api/**/*.js", true),
        ("**/*.js", true),
        ("2-web/**", false),
        ("**/*.md", false),
        ("(a limit that is not known)", false),
    ] {
        let (ended, _, _) = look_with(&case, careful(&right_answers()), limited(to)).await;
        assert_eq!(matches!(ended[0], Ended::Confirmed(_)), enough, "{to}");
    }
    let mut other_word = careful(&right_answers());
    other_word[1] = ScriptStep::Grep("invoices".to_string());
    let (ended, _, _) = look(&case, other_word).await;
    assert!(open(&ended[0]).contains("did not search"));
}

#[tokio::test]
async fn an_answer_that_does_not_say_what_was_read_settles_nothing() {
    let case = Case::new("", |_, _| {});
    let mut answers = right_answers();
    answers[0]["server"] = Value::Null;
    answers[1]["why"] = json!(" ");
    answers[2]["call"].as_object_mut().unwrap().remove("sends");
    answers[3]["server"]["path"] = json!("server.js");
    let (ended, _, asked) = look(&case, careful(&answers)).await;
    assert_eq!(asked.len(), 4, "{asked:?}");
    assert!(asked[2].contains("`sends` of the call"));
    assert!(ended.iter().all(|e| matches!(e, Ended::Open(_))));
    let (ended, _, asked) = look(&case, careful(&answers[..1])).await;
    assert!(asked[3].contains("it has no answer"), "{asked:?}");
    assert!(open(&ended[3]).contains("no answer that can be used"));
}

#[tokio::test]
async fn a_wrong_list_is_corrected_and_counted_and_makes_no_problem() {
    // The agent of the server forgot a name the server gives, and the app reads that one.
    let case = Case::new("", |web, api| {
        web[1]["reads"] = names(&["id"]);
        api[1]["gives"] = names(&["due_date"]);
    });
    let mut answers = right_answers();
    answers[3]["call"]["reads"] = names(&["id"]);
    answers[3]["answer"] = json!("agree");
    let (ended, second, _) = look(&case, careful(&answers)).await;
    assert_eq!(ended[3], Ended::Agrees("the code shows it".to_string()));
    assert_eq!(second.corrected.len(), 1);
    let wrong = &second.corrected[0];
    assert_eq!((wrong.repo.as_str(), wrong.kind.as_str()), (API, "route"));
    assert_eq!(
        (wrong.place.line, &wrong.keys[..]),
        (2, &["gives".to_string()][..])
    );

    // It reads that both agree and says that they differ.
    answers[3]["answer"] = json!("differ");
    let (ended, _, _) = look(&case, careful(&answers)).await;
    assert_eq!(open(&ended[3]), reasons::CONTRADICTS_ITSELF);
}

#[tokio::test]
async fn an_address_the_list_does_not_hold_is_no_missing_address() {
    let case = Case::new("app.post('/invoices/:id/remind', remind);\n", |_, _| {});
    let mut answers = right_answers();
    answers[0]["answer"] = json!("agree");
    answers[0]["server"] = json!({
        "path": "1-api/server.js", "line": 9, "method": "POST", "address": "/invoices/{}/remind",
    });
    let steps = |answers: &[Value]| {
        let mut steps = careful(answers);
        steps.insert(0, read("1-api/server.js"));
        steps
    };
    let (ended, second, _) = look(&case, steps(&answers)).await;
    assert!(matches!(ended[0], Ended::Agrees(_)), "{:?}", ended[0]);
    assert_eq!(second.corrected.len(), 1);
    assert_eq!(second.corrected[0].keys, Vec::<String>::new());

    // An address nobody can find on the line it names does not count.
    answers[0]["server"]["line"] = json!(1);
    let (ended, _, _) = look(&case, steps(&answers)).await;
    assert!(
        open(&ended[0]).contains("the lines it read do not show"),
        "{:?}",
        ended[0]
    );
}

#[tokio::test]
async fn a_reviewer_that_leaves_the_end_of_the_calls_address_out_settles_nothing() {
    let case = Case::new("", |_, _| {});
    let mut answers = right_answers();
    answers[0]["answer"] = json!("agree");
    answers[0]["call"] = json!({ "method": "POST", "address": "/invoices" });
    answers[0]["server"] = answers[2]["server"].clone();
    let (ended, _, _) = look(&case, careful(&answers)).await;
    assert_eq!(open(&ended[0]), reasons::OTHER_ADDRESS);
}

#[tokio::test]
async fn agreeing_without_reading_anything_else_settles_nothing() {
    let case = Case::new("", |_, _| {});
    let mut answers = right_answers();
    for answer in &mut answers {
        answer["answer"] = json!("agree");
    }
    let (ended, _, _) = look(&case, careful(&answers)).await;
    for one in &ended {
        assert_eq!(open(one), reasons::CONTRADICTS_ITSELF);
    }
}

#[tokio::test]
async fn a_name_the_reviewer_makes_up_settles_nothing() {
    let case = Case::new("", |_, _| {});
    let mut answers = right_answers();
    answers[3]["answer"] = json!("agree");
    answers[3]["server"]["gives"] = names(&["id", "due_on"]);
    let (ended, _, _) = look(&case, careful(&answers)).await;
    assert!(open(&ended[3]).contains("does not show"), "{:?}", ended[3]);
}

#[tokio::test]
async fn a_reviewer_that_cannot_tell_is_not_asked_again() {
    let case = Case::new("", |_, _| {});
    let mut answers = right_answers();
    answers[1]["answer"] = json!("cannot_tell");
    answers[1]["why"] = json!("a gateway stands in between");
    let (ended, _, asked) = look(&case, careful(&answers)).await;
    assert_eq!(asked, Vec::<String>::new());
    assert!(open(&ended[1]).ends_with("a gateway stands in between"));
}

#[tokio::test]
async fn nothing_is_lost_when_the_answers_are_put_into_the_comparison() {
    let case = Case::new("", |_, _| {});
    let first = &case.first;
    assert_eq!(
        (first.calls, first.compared, first.fields_compared),
        (7, 7, 5)
    );
    let mut answers = right_answers();
    answers[0]["answer"] = json!("cannot_tell");
    answers[3]["answer"] = json!("cannot_tell");
    let (ended, second, _) = look(&case, careful(&answers)).await;
    let mut done = first.clone();
    let confirmed = apply(&mut done, ended, second);
    let at: Vec<usize> = confirmed.iter().map(|(at, _)| *at).collect();
    assert_eq!(at, [1, 2]);
    assert_eq!(done.differences.len(), 2);
    assert_eq!((done.compared, done.not_compared.len()), (6, 1));
    assert_eq!(
        done.calls,
        done.compared + done.outside + done.not_compared.len()
    );
    assert_eq!(
        (done.fields_compared, done.fields_not_compared.len()),
        (4, 1)
    );
    let look = done.second_look.unwrap();
    assert_eq!((look.asked, look.agree.len(), look.left_open), (4, 0, 2));
}
