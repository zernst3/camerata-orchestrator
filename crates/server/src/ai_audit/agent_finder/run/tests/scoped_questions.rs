//! #422 and #406: the questions of a run, whether an earlier problem is still in the code.

use super::super::scoped::*;
use super::scoped::{Ask, Project, Reviewer};
use super::*;

const FILE: &str = "src/part1/f10.rs";
const LINE_3: &str = "fn item_3() { run(3); }";

pub(super) fn question(id: &str, path: &str, line: usize) -> Question {
    Question {
        id: QuestionId(id.to_string()),
        rule_id: "SEC-TWO-1".to_string(),
        problem: "The caller is not checked.".to_string(),
        path: path.to_string(),
        line,
        code: LINE_3.to_string(),
    }
}

fn says(n: u32, answer: &str, line: usize, code: &str) -> Value {
    json!({"n": n, "answer": answer, "path": FILE, "line": line, "code": code, "why": "It is read there."})
}

/// A run that owes no file and asks `questions`.
fn ask(project: &Project, questions: Vec<Question>) -> Ask {
    let mut ask = Ask::over(project, &[]);
    ask.questions = questions;
    ask
}

fn answering(answers: Vec<Value>) -> Reviewer {
    Reviewer {
        answers,
        ..Reviewer::default()
    }
}

fn answered(result: &ScopedResult) -> Vec<&Answered> {
    result.answers.iter().map(|a| &a.answered).collect()
}

#[tokio::test]
async fn each_question_gets_its_answer_and_none_makes_a_row() {
    let project = Project::of_forty();
    let ask = ask(
        &project,
        vec![
            question("p-1", FILE, 3),
            question("p-2", FILE, 4),
            question("p-3", FILE, 1),
        ],
    );
    let reviewer = Arc::new(answering(vec![
        says(1, "still_present", 3, LINE_3),
        says(2, "no_longer_present", 4, "fn item_4() { run(4); }"),
        json!({"n": 3, "answer": "cannot_tell", "why": "The check is in another service."}),
    ]));
    let result = ask.run(&reviewer).await.unwrap();
    let ids: Vec<_> = result
        .answers
        .iter()
        .map(|a| a.question.0.as_str())
        .collect();
    assert_eq!(ids, ["p-1", "p-2", "p-3"]);
    let answers = answered(&result);
    assert!(
        matches!(answers[0], Answered::StillPresent { line: 3, .. }),
        "{answers:?}"
    );
    assert!(
        matches!(answers[1], Answered::NoLongerPresent { line: 4, .. }),
        "{answers:?}"
    );
    let why = "The check is in another service.".to_string();
    assert_eq!(answers[2], &Answered::CannotTell { why });
    assert!(result.rows.is_empty() && result.files.is_empty());
    assert!(result.is_complete(), "{:?}", result.failed);
    let calls = reviewer.calls();
    assert_eq!(calls.len(), 1, "no part is planned when no file is owed");
    assert!(calls[0].brief.starts_with(QUESTIONS_BRIEF.text()));
}

#[tokio::test]
async fn questions_and_chosen_files_go_in_one_run() {
    let project = Project::of_forty();
    let mut ask = ask(&project, vec![question("p-1", FILE, 3)]);
    ask.chosen = super::scoped::chosen(&["src/part2/f20.rs"]);
    let reviewer = Arc::new(Reviewer {
        problems: vec![("src/part2/f20.rs".to_string(), 1)],
        ..answering(vec![says(1, "still_present", 3, LINE_3)])
    });
    let result = ask.run(&reviewer).await.unwrap();
    assert_eq!(result.rows.len(), 1);
    assert_eq!(result.answers.len(), 1);
    assert_eq!(result.files.len(), 1, "the file of a question is not owed");
    assert!(result.is_complete(), "{:?}", result.failed);
}

#[tokio::test]
async fn a_question_nobody_answers_stays_open_and_is_never_no_longer_present() {
    let project = Project::of_forty();
    let questions = vec![question("p-1", FILE, 3), question("p-2", FILE, 4)];
    let first = says(1, "still_present", 3, LINE_3);

    let silent = Arc::new(answering(vec![first.clone()]));
    let result = ask(&project, questions.clone()).run(&silent).await.unwrap();
    let answers = answered(&result);
    assert!(matches!(answers[0], Answered::StillPresent { .. }));
    assert!(matches!(answers[1], Answered::Open { .. }), "{answers:?}");
    assert!(!result.is_complete());
    assert_eq!(result.failed.len(), 1, "{:?}", result.failed);

    let asked_again = Arc::new(Reviewer {
        answers_again: vec![says(2, "still_present", 4, "fn item_4() { run(4); }")],
        ..answering(vec![first])
    });
    let result = ask(&project, questions).run(&asked_again).await.unwrap();
    assert!(matches!(
        answered(&result)[1],
        Answered::StillPresent { line: 4, .. }
    ));
    assert!(result.is_complete(), "{:?}", result.failed);
}

#[tokio::test]
async fn an_answer_that_does_not_rest_on_the_code_settles_nothing() {
    let project = Project::of_forty();
    let one = || vec![question("p-1", FILE, 3)];
    let made_up = says(1, "no_longer_present", 3, "check(caller);");
    let reviewer = Arc::new(Reviewer {
        answers_again: vec![made_up.clone()],
        ..answering(vec![made_up])
    });
    let result = ask(&project, one()).run(&reviewer).await.unwrap();
    assert!(
        matches!(answered(&result)[0], Answered::CannotTell { .. }),
        "{:?}",
        result.answers
    );

    // The right line, but the reviewer never opened the file.
    let unread = says(1, "no_longer_present", 3, LINE_3);
    let reviewer = Arc::new(Reviewer {
        skips: vec![FILE.to_string()],
        answers_again: vec![unread.clone()],
        ..answering(vec![unread])
    });
    let result = ask(&project, one()).run(&reviewer).await.unwrap();
    assert!(
        matches!(answered(&result)[0], Answered::CannotTell { .. }),
        "{:?}",
        result.answers
    );
}

/// Every file of the project has the same five lines, so a quote from any of them is right.
#[tokio::test]
async fn the_quoted_code_and_the_old_place_both_have_to_be_opened() {
    const OTHER: &str = "src/part1/f11.rs";
    let project = Project::of_forty();
    let elsewhere = |answer: &str| json!({"n": 1, "answer": answer, "path": OTHER, "line": 3, "code": LINE_3, "why": "It is read there."});
    let why = |reviewer: Reviewer| async {
        let one = vec![question("p-1", FILE, 3)];
        let result = ask(&project, one).run(&Arc::new(reviewer)).await.unwrap();
        match answered(&result)[0] {
            Answered::CannotTell { why } => why.clone(),
            other => panic!("{other:?}"),
        }
    };

    // The place of the problem was opened, the file of the quote was not.
    let quote = elsewhere("still_present");
    let not_opened = why(Reviewer {
        answers_again: vec![quote.clone()],
        ..answering(vec![quote])
    });
    assert_eq!(
        not_opened.await,
        "The reviewer did not open the code it quoted."
    );

    // The file of the quote was opened, the place of the problem was not.
    let quote = elsewhere("no_longer_present");
    let not_looked = why(Reviewer {
        skips: vec![FILE.to_string()],
        opens: vec![OTHER.to_string()],
        answers_again: vec![quote.clone()],
        ..answering(vec![quote])
    });
    assert_eq!(
        not_looked.await,
        "The reviewer did not open the place of the problem."
    );
}

/// Asks the questions, answers "no longer present" to each, and gives the marks.
async fn marks(
    project: &Project,
    questions: Vec<Question>,
    line: usize,
    code: &str,
) -> Vec<Option<bool>> {
    let n = u32::try_from(questions.len()).unwrap();
    let gone = (1..=n)
        .map(|n| says(n, "no_longer_present", line, code))
        .collect();
    let result = ask(project, questions)
        .run(&Arc::new(answering(gone)))
        .await
        .unwrap();
    let mark = |a: &Answered| match a {
        Answered::NoLongerPresent {
            old_code_unchanged, ..
        } => *old_code_unchanged,
        other => panic!("{other:?}"),
    };
    answered(&result).into_iter().map(mark).collect()
}

#[tokio::test]
async fn no_longer_present_is_marked_when_the_old_code_still_stands_there() {
    let mut replaced = question("p-2", FILE, 3);
    replaced.code = "fn item_3() { run_unchecked(3); }".to_string();
    let mut no_quote = question("p-3", FILE, 3);
    no_quote.code = " \n".to_string();
    let no_line = question("p-4", FILE, 0);
    let past_the_end = question("p-5", FILE, 400);
    let all = vec![
        question("p-1", FILE, 3),
        replaced,
        no_quote,
        no_line,
        past_the_end,
    ];
    assert_eq!(
        marks(&Project::of_forty(), all, 3, LINE_3).await,
        [Some(true), Some(false), None, None, None],
        "nothing is said where it can't be known"
    );
}

/// The reviewer's files hold no secrets, and neither does a quote that is compared with them.
#[tokio::test]
async fn an_old_quote_with_a_secret_is_found_again() {
    let secret = "let key = \"sk_live_4eC39HqLyjWDarjtT1zdp7dcAbCdEfGhIjKl\";";
    let text = format!("fn one() {{}}\n{secret}\nfn three() {{}}\n");
    let project = Project::with(&[(FILE.to_string(), text)]);
    let mut held = question("p-1", FILE, 2);
    held.code = secret.to_string();
    assert_eq!(
        marks(&project, vec![held], 1, "fn one() {}").await,
        [Some(true)]
    );
}

#[tokio::test]
async fn a_file_opened_for_a_question_is_named() {
    let project = Project::of_forty();
    let reviewer = Arc::new(Reviewer {
        opens: vec!["src/part3/f33.rs".to_string()],
        ..answering(vec![says(1, "still_present", 3, LINE_3)])
    });
    let one = vec![question("p-1", FILE, 3)];
    let result = ask(&project, one).run(&reviewer).await.unwrap();
    assert_eq!(result.context_read, [FILE, "src/part3/f33.rs"]);
}

#[tokio::test]
async fn a_question_about_a_file_that_is_gone_is_not_asked() {
    let project = Project::of_forty();
    let reviewer = Arc::new(Reviewer::default());
    let gone = vec![question("p-1", "src/gone.rs", 3)];
    let result = ask(&project, gone).run(&reviewer).await.unwrap();
    assert!(matches!(answered(&result)[0], Answered::CannotTell { .. }));
    assert!(reviewer.calls().is_empty());
}

#[tokio::test]
async fn a_resume_reads_answers_that_were_paid_for() {
    let project = Project::of_forty();
    let dir = tempfile::tempdir().unwrap();
    let mut ask = ask(
        &project,
        (1..=12)
            .map(|n| question(&format!("p-{n}"), FILE, 3))
            .collect(),
    );
    ask.checkpoints = Some(dir.path().to_path_buf());
    // Twelve questions are two sheets; numbers past the second sheet's end are ignored.
    let all: Vec<Value> = (1..=10)
        .map(|n| says(n, "still_present", 3, LINE_3))
        .collect();
    let stopped = Arc::new(Reviewer {
        questions_stop: Some(AgentStop::TurnLimit("60 turns".to_string())),
        ..answering(all.clone())
    });
    let result = ask.run(&stopped).await.unwrap();
    assert!(answered(&result)
        .iter()
        .all(|a| matches!(a, Answered::Open { .. })));
    assert!(!result.is_complete());

    let first = Arc::new(answering(all.clone()));
    let paid = ask.run(&first).await.unwrap();
    assert_eq!(first.calls().len(), 2, "a stopped sheet is asked again");
    assert!(paid.is_complete(), "{:?}", paid.failed);

    let second = Arc::new(answering(all));
    let resumed = ask.run(&second).await.unwrap();
    assert!(second.calls().is_empty());
    assert_eq!(resumed.answers, paid.answers);
    assert!(resumed.parts.iter().all(|p| p.resumed));
}

#[tokio::test]
async fn a_limit_reached_before_the_questions_leaves_them_open() {
    let project = Project::of_forty();
    let mut ask = ask(&project, vec![question("p-1", FILE, 3)]);
    ask.chosen = super::scoped::chosen(&["src/part2/f20.rs"]);
    ask.controls.max_cost_usd = Some(1.0);
    let reviewer = Arc::new(Reviewer {
        cost: 1.0,
        ..answering(vec![says(1, "still_present", 3, LINE_3)])
    });
    let result = ask.run(&reviewer).await.unwrap();
    let answers = answered(&result);
    let Answered::Open { why } = answers[0] else {
        panic!("{answers:?}")
    };
    assert!(why.starts_with("NOT RUN: "), "{why}");
    assert!(!result.is_complete());
}
