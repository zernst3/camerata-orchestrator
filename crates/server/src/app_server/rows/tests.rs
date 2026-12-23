use std::sync::Arc;

use camerata_api_types::app_server::{AppServer, Saved};
use serde_json::{json, Value};

use super::super::in_scan::{compare, InScan, Inspected};
use super::super::review::test_support::*;
use super::super::review::RepoCode;
use super::*;
use crate::ai_audit::agent_finder::run::compare::OfRun;
use crate::ai_audit::agent_finder::run::with_agent_override;
use crate::ai_audit::agent_finder::{AgentStop, ScriptedAgent};
use crate::ai_audit::{FailedPass, UsageMeter};
use crate::review_tree::{SubgroupAllocator, TreeNode};
use crate::scan_ledger::{RuleTier, ScanLedger};

/// What the step leaves behind.
struct After {
    lists: AppServer,
    findings: Vec<Finding>,
    failed: Vec<FailedPass>,
    ledger: ScanLedger,
    nodes: Vec<TreeNode>,
}

impl After {
    fn done(&self) -> &camerata_api_types::app_server::Comparison {
        self.lists.comparison.as_ref().unwrap().read().unwrap()
    }
}

async fn run(
    agent: ScriptedAgent,
    findings: Vec<Finding>,
    change: impl Fn(&mut Vec<Value>, &mut Vec<Value>),
) -> After {
    run_in(agent, findings, "", change, &[WEB, API]).await
}

async fn run_in(
    agent: ScriptedAgent,
    mut findings: Vec<Finding>,
    extra: &str,
    change: impl Fn(&mut Vec<Value>, &mut Vec<Value>),
    with_rule: &[&str],
) -> After {
    let code = code(extra);
    let mut lists = AppServer {
        repos: lists(&RepoCode::of_run(code.clone()), change),
        comparison: None,
    };
    let mut ledger = ScanLedger::new();
    for repo in with_rule {
        ledger.record_rule(repo, RULE, RuleTier::Semantic, true, None, 1, 0);
    }
    let repos = code
        .into_iter()
        .map(|(repo, files)| Inspected {
            repo,
            files,
            root: std::path::PathBuf::from("/nowhere"),
        })
        .collect();
    let controls = crate::cost_cap::RunControls::default();
    let meter = Arc::new(UsageMeter::with_controls(controls.clone()));
    let llm = crate::llm::Llm::for_backend(crate::llm::Backend::Api, None);
    let (mut failed, mut nodes) = (Vec::new(), Vec::new());
    let mut groups = SubgroupAllocator::new();
    let scan = InScan {
        run: OfRun {
            llm: &llm,
            controls: &controls,
            backend: &crate::llm::BackendResolution::Api,
            meter: &meter,
        },
        corpus: None,
        findings: &mut findings,
        ledger: &mut ledger,
        failed: &mut failed,
        nodes: &mut nodes,
        groups: &mut groups,
    };
    with_agent_override(Arc::new(agent), compare(&mut lists, repos, scan)).await;
    After {
        lists,
        findings,
        failed,
        ledger,
        nodes,
    }
}

fn reviewer(answers: &[Value]) -> ScriptedAgent {
    ScriptedAgent::new(careful(answers))
}

#[tokio::test]
async fn a_confirmed_difference_is_a_row_that_names_both_places() {
    let after = run(reviewer(&right_answers()), Vec::new(), |_, _| {}).await;
    assert!(after.failed.is_empty(), "{:?}", after.failed);
    let rows: Vec<(usize, &str, usize)> = after
        .findings
        .iter()
        .map(|f| {
            assert_eq!((f.repo.as_str(), f.path.as_str()), (WEB, "src/api.ts"));
            assert_eq!(f.rule_id, RULE);
            let to = f.compared_with.as_ref().unwrap();
            assert_eq!((to.repo.as_str(), to.path.as_str()), (API, "server.js"));
            assert!(
                f.snippet.contains("http."),
                "the line of the call: {}",
                f.snippet
            );
            let fix = f.fix_specific.as_deref().unwrap();
            assert!(
                fix.contains("src/api.ts") && fix.contains("server.js"),
                "{fix}"
            );
            assert!(fix.contains("either"), "it takes no side: {fix}");
            assert!(!f.needs_review);
            (f.line, f.severity.as_str(), to.line)
        })
        .collect();
    assert_eq!(
        rows,
        [
            (4, "medium", 2),
            (5, "high", 2),
            (6, "high", 4),
            (3, "low", 2)
        ]
    );
    let text: Vec<&str> = after.findings.iter().map(|f| f.detail.as_str()).collect();
    assert!(
        text[0].contains("calls `POST /invoices/{}/remind`"),
        "{}",
        text[0]
    );
    assert!(text[0].contains("worked out from the calls of the app"));
    assert!(text[1].contains("answers only `PATCH`") || text[1].contains("`GET`, `PATCH`"));
    assert!(text[2].contains("without `customer`"), "{}", text[2]);
    assert!(
        text[3].contains("reads `due_on` from the answer"),
        "{}",
        text[3]
    );
    let entry = after.ledger.rule_in_repo(RULE, WEB).unwrap();
    assert_eq!(entry.findings_emitted, 4);
    assert_eq!(after.done().second_look.as_ref().unwrap().asked, 4);
    let stage = after.ledger.stages().last().unwrap();
    assert_eq!((stage.rows_in, stage.rows_out), (0, 4));
}

#[tokio::test]
async fn one_missing_address_called_from_two_places_is_one_problem() {
    let two = |web: &mut Vec<Value>, _: &mut Vec<Value>| {
        let mut again = web[2].clone();
        again["line"] = json!(3);
        again["end_line"] = json!(4);
        web.push(again);
    };
    let mut answers = right_answers();
    let second = answers[0].clone();
    answers.insert(1, second);
    for (n, answer) in (1u32..).zip(&mut answers) {
        answer["n"] = json!(n);
    }
    answers[1]["severity"] = json!("low");
    let after = run(reviewer(&answers), Vec::new(), two).await;
    let there: Vec<&Finding> = after
        .findings
        .iter()
        .filter(|f| f.detail.contains("remind"))
        .collect();
    assert_eq!(there.len(), 2, "{:?}", after.findings);
    assert_eq!(there[0].fix_specific, there[1].fix_specific);
    assert_eq!(there[0].severity, there[1].severity);
    assert_eq!(there[1].compared_with, there[0].compared_with);
    assert_eq!(after.nodes.len(), 1, "they share a sub-group, so one fix");
}

#[tokio::test]
async fn a_row_that_already_reports_it_gets_the_other_place_and_no_second_row() {
    let row = |detail: &str| Finding {
        repo: API.to_string(),
        path: "server.js".to_string(),
        line: 5,
        rule_id: RULE.to_string(),
        severity: "high".to_string(),
        detail: detail.to_string(),
        ..Finding::default()
    };
    let mut answers = right_answers();
    answers[2]["covered_by"] = json!(1);
    let known = row("The server asks for `customer` and the app never sends it.");
    let after = run(reviewer(&answers), vec![known], |_, _| {}).await;
    assert_eq!(after.findings.len(), 4);
    let to = after.findings[0].compared_with.as_ref().unwrap();
    assert_eq!((to.repo.as_str(), to.line), (WEB, 6));
    assert!(!after.findings[1..].iter().any(|f| f.line == 6));

    // A problem about something else takes nothing away, whatever the reviewer says.
    let other = row("The server does not check who is asking.");
    let after = run(reviewer(&answers), vec![other], |_, _| {}).await;
    assert_eq!(after.findings.len(), 5);
    assert_eq!(after.findings[0].compared_with, None);
    // Nor does a number it was not offered.
    answers[2].as_object_mut().unwrap().remove("covered_by");
    answers[0]["covered_by"] = json!(1);
    let known = row("The server cannot remind a customer.");
    let after = run(reviewer(&answers), vec![known], |_, _| {}).await;
    assert_eq!(after.findings.len(), 5);
    assert_eq!(after.findings[0].compared_with, None);
}

#[tokio::test]
async fn a_name_read_in_another_file_is_shown_there_and_never_where_it_does_not_stand() {
    for (path, line, at) in [
        ("2-web/src/view.ts", 2, ("src/view.ts", 2)),
        ("2-web/src/view.ts", 1, ("src/api.ts", 3)),
        ("2-web/src/nowhere.ts", 2, ("src/api.ts", 3)),
        ("1-api/server.js", 2, ("src/api.ts", 3)),
    ] {
        let mut answers = right_answers();
        answers[3]["call"]["read_at"] = json!({ "path": path, "line": line });
        let after = run(reviewer(&answers), Vec::new(), |_, _| {}).await;
        let row = &after.findings[3];
        assert_eq!((row.path.as_str(), row.line), at, "{path}:{line}");
        let fix = row.fix_specific.as_deref().unwrap();
        assert!(fix.contains(&format!("`{}`, line {}", at.0, at.1)), "{fix}");
        let called = row.detail.contains("The call is in `src/api.ts`, line 3.");
        assert_eq!(called, at.0 == "src/view.ts", "{}", row.detail);
    }
}

#[tokio::test]
async fn a_row_at_the_line_that_reads_the_name_is_offered_too() {
    let known = Finding {
        repo: WEB.to_string(),
        path: "src/view.ts".to_string(),
        line: 2,
        rule_id: RULE.to_string(),
        severity: "low".to_string(),
        detail: "The page reads `due_on`, and the server sends another name.".to_string(),
        ..Finding::default()
    };
    let mut answers = right_answers();
    answers[3]["covered_by"] = json!(1);
    let after = run(reviewer(&answers), vec![known], |_, _| {}).await;
    assert_eq!(after.findings.len(), 4, "it is not reported twice");
    let to = after.findings[0].compared_with.as_ref().unwrap();
    assert_eq!((to.repo.as_str(), to.path.as_str()), (API, "server.js"));
}

#[tokio::test]
async fn a_reviewer_that_fails_leaves_the_inspection_incomplete_and_every_difference_open() {
    let agent = reviewer(&right_answers()).with_stop(AgentStop::Failed("cut off".to_string()));
    let after = run(agent, Vec::new(), |_, _| {}).await;
    assert!(after.findings.is_empty());
    assert_eq!(after.failed.len(), 1);
    assert!(after.failed[0]
        .pass
        .contains("the app compared with its server"));
    let done = after.done();
    assert!(done.differences.is_empty());
    assert_eq!(done.second_look.as_ref().unwrap().left_open, 4);
    assert_eq!(
        done.calls,
        done.compared + done.outside + done.not_compared.len()
    );
}

#[tokio::test]
async fn a_reviewer_is_asked_once_more_for_what_its_answers_lack() {
    let mut blind = careful(&right_answers());
    blind.remove(1);
    let agent = ScriptedAgent::new(blind).with_again(careful(&right_answers()));
    let told = agent.clone();
    let after = run(agent, Vec::new(), |_, _| {}).await;
    assert_eq!(after.findings.len(), 4);
    let told = told.messages();
    assert_eq!(told.len(), 1);
    assert!(
        told[0].contains("Question 1: search all files under 1-api/"),
        "{told:?}"
    );
}

#[tokio::test]
async fn without_the_rule_nothing_is_asked_and_nothing_is_reported() {
    let agent = reviewer(&right_answers()).with_stop(AgentStop::Failed("asked".to_string()));
    let after = run_in(agent, Vec::new(), "", |_, _| {}, &[API]).await;
    assert!(after.failed.is_empty() && after.findings.is_empty());
    assert_eq!(after.done().second_look.as_ref().unwrap().left_open, 4);
}

#[tokio::test]
async fn a_resume_reads_the_stored_answer_and_pays_for_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let at = |agent| {
        let dir = Some(dir.path().to_path_buf());
        crate::checkpoint::with_run_checkpoints(dir, run(agent, Vec::new(), |_, _| {}))
    };
    let first = at(reviewer(&right_answers())).await;
    let agent = ScriptedAgent::new(Vec::new()).with_stop(AgentStop::Failed("asked".to_string()));
    let again = at(agent).await;
    assert!(again.failed.is_empty(), "{:?}", again.failed);
    assert_eq!(again.findings, first.findings);
    assert_eq!(again.lists.comparison, first.lists.comparison);
    assert!(matches!(again.lists.comparison, Some(Saved::Read(_))));
}
