//! The estimate of an inspection of changed code.

use camerata_api_types::limits::Limits;

use super::estimate::estimate;
use super::tests::{code, Repo};
use super::{choose, Purpose};
use crate::ai_audit::agent_finder::run::scoped::{Question, QuestionId};

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[tokio::test]
async fn the_chosen_files_are_priced_beside_the_full_inspection() {
    let (app, web) = (Repo::new("acme/app"), Repo::new("acme/web"));
    app.put("src/a.rs", &code("other", 12));
    app.commit();
    let repos = [app.compared.clone(), web.compared.clone()];
    let chosen = choose(&repos, &Purpose::ChangedCode, &Limits::defaults())
        .await
        .unwrap();
    let none = estimate(&[(&chosen[0], &[]), (&chosen[1], &[])], None, None);
    let lines = |e: &camerata_ui_core::scan::AgentFinderEstimate| {
        e.rows.iter().map(|r| r.lines).sum::<usize>()
    };
    assert_eq!((none.chosen.pieces, lines(&none.chosen)), (1, 12));
    assert_eq!((none.full.pieces, lines(&none.full)), (2, 102));
    assert!(none.expected_usd() < none.full.expected_usd);
    assert!(close(none.expected_usd(), none.chosen.expected_usd));

    let question = |n: usize, path: &str| Question {
        id: QuestionId(format!("p-{n}")),
        rule_id: "SEC-TWO-1".to_string(),
        problem: "The caller is not checked.".to_string(),
        path: path.to_string(),
        line: 1,
        code: String::new(),
    };
    let mut questions: Vec<Question> = (0..11).map(|n| question(n, "src/b.rs")).collect();
    questions.push(question(11, "src/gone.rs"));
    let asked = estimate(&[(&chosen[0], &questions), (&chosen[1], &[])], None, None);
    assert_eq!((asked.questions.questions, asked.questions.calls), (12, 2));
    assert!(asked.expected_usd() > none.expected_usd());
    assert_eq!(asked.full, none.full, "a full inspection asks no questions");
}

/// With every file chosen the estimate is the one of a full inspection.
#[tokio::test]
async fn every_file_chosen_costs_what_a_full_inspection_costs() {
    let repo = Repo::new("acme/app");
    for file in ["a", "b", "c", "d", "e"] {
        repo.put(&format!("src/{file}.rs"), &code(&format!("{file}_new"), 11));
    }
    repo.commit();
    let chosen = choose(
        &[repo.compared.clone()],
        &Purpose::ChangedCode,
        &Limits::defaults(),
    )
    .await
    .unwrap();
    let both = estimate(&[(&chosen[0], &[])], Some(2), None);
    assert_eq!(both.chosen, both.full);
    assert_eq!(both.full.joints_calls, 1);
}
