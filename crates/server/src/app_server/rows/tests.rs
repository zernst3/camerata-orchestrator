use std::sync::Arc;

use camerata_api_types::app_server::{AppServer, Saved};
use serde_json::{json, Value};

use super::super::in_scan::{compare, InScan, Inspected};
use super::super::review::test_support::*;
use super::super::review::RepoCode;
use super::*;
use crate::ai_audit::agent_finder::room::Room;
use crate::ai_audit::agent_finder::run::compare::OfRun;
use crate::ai_audit::agent_finder::run::with_agent_override;
use crate::ai_audit::agent_finder::{
    AgentRun, AgentStop, ConversationHandle, FollowUp, PieceAgent, PieceLimits, ScriptedAgent,
};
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
    findings: Vec<Finding>,
    extra: &str,
    change: impl Fn(&mut Vec<Value>, &mut Vec<Value>),
    with_rule: &[&str],
) -> After {
    let controls = crate::cost_cap::RunControls::default();
    run_over(
        code(extra),
        Arc::new(agent),
        findings,
        change,
        with_rule,
        controls,
        0.0,
    )
    .await
}

/// The step over `code`, in a run that has spent `spent` US dollars before it.
async fn run_over(
    code: Vec<(String, Vec<(String, String)>)>,
    agent: Arc<dyn PieceAgent>,
    mut findings: Vec<Finding>,
    change: impl Fn(&mut Vec<Value>, &mut Vec<Value>),
    with_rule: &[&str],
    controls: crate::cost_cap::RunControls,
    spent: f64,
) -> After {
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
    let meter = Arc::new(UsageMeter::with_controls(controls.clone()));
    if spent > 0.0 {
        let before = crate::llm::LlmResponse {
            model: "claude-opus-5-5".to_string(),
            backend: "api".to_string(),
            cost_usd: Some(spent),
            input_tokens: Some(1),
            output_tokens: Some(1),
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            text: String::new(),
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: 0,
            or_cache_discount: None,
            truncated: false,
        };
        meter.record_stage(crate::stage_telemetry::Stage::Finder, &before);
    }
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
    with_agent_override(agent, compare(&mut lists, repos, scan)).await;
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
            (5, "medium", 2),
            (6, "medium", 4),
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
        detail: "The page reads `due_on` of GET /invoices/{id}, and the server sends another name."
            .to_string(),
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

/// A row of the review at a line of the app or the server.
fn known(repo: &str, path: &str, line: usize, severity: &str, detail: &str) -> Finding {
    Finding {
        repo: repo.to_string(),
        path: path.to_string(),
        line,
        rule_id: RULE.to_string(),
        severity: severity.to_string(),
        detail: detail.to_string(),
        ..Finding::default()
    }
}

/// The differences the saved comparison says another row took, as `(what, path, line)` of the row.
fn absorbed(after: &After) -> Vec<(String, String, u64)> {
    let look = serde_json::to_value(after.done().second_look.as_ref().unwrap()).unwrap();
    let all = look["already_reported"].as_array().cloned();
    all.unwrap_or_default()
        .iter()
        .map(|a| {
            (
                a["difference"]["what"].as_str().unwrap().to_string(),
                a["row"]["path"].as_str().unwrap().to_string(),
                a["row"]["line"].as_u64().unwrap(),
            )
        })
        .collect()
}

/// The report after the reviewer said that `row` covers its answer number `n`.
async fn covered(n: usize, row: Finding) -> After {
    let mut answers = right_answers();
    answers[n - 1]["covered_by"] = json!(1);
    run(reviewer(&answers), vec![row], |_, _| {}).await
}

#[tokio::test]
async fn a_row_about_something_else_never_takes_a_difference() {
    // The number is the question: 1 a missing address, 2 a wrong method, 3 and 4 names.
    for (n, row) in [
        // The same name at another address.
        (
            4,
            known(
                API,
                "customers.js",
                2,
                "high",
                "GET /customers/{id} does not send `due_on`.",
            ),
        ),
        // Written at the place of the difference, about another address.
        (
            4,
            known(
                API,
                "server.js",
                2,
                "high",
                "GET /customers/{id} does not send `due_on`.",
            ),
        ),
        // The same address and name with another method.
        (
            3,
            known(
                API,
                "server.js",
                1,
                "high",
                "GET /invoices needs `customer`.",
            ),
        ),
        // Names at the address whose method is wrong.
        (
            2,
            known(
                WEB,
                "src/api.ts",
                5,
                "high",
                "The call to /invoices/{id} leaves out `customer`.",
            ),
        ),
        (
            2,
            known(
                WEB,
                "src/api.ts",
                5,
                "high",
                "The app calls PUT /invoices/{id} without `customer`.",
            ),
        ),
        // An address that only ends like the missing one.
        (
            1,
            known(
                WEB,
                "src/api.ts",
                4,
                "high",
                "POST /customers/{id}/remind is not there.",
            ),
        ),
        // The right address and names, and another fault.
        (
            1,
            known(
                WEB,
                "src/api.ts",
                4,
                "high",
                "The page says nothing when POST /invoices/{id}/remind fails.",
            ),
        ),
        (
            1,
            known(
                WEB,
                "src/api.ts",
                4,
                "high",
                "POST /invoices/{id}/remind is called twice on a double click.",
            ),
        ),
        (
            1,
            known(
                WEB,
                "src/api.ts",
                4,
                "high",
                "The app reads `sent_at` from the answer of POST /invoices/{id}/remind.",
            ),
        ),
        (
            2,
            known(
                WEB,
                "src/api.ts",
                5,
                "high",
                "PUT and PATCH /invoices/{id} may be called by anybody.",
            ),
        ),
        (
            3,
            known(
                API,
                "server.js",
                5,
                "high",
                "`customer` is not checked for its length.",
            ),
        ),
        (
            3,
            known(
                API,
                "server.js",
                5,
                "high",
                "POST /invoices needs a check that `customer` belongs to the caller.",
            ),
        ),
        (
            4,
            known(
                WEB,
                "src/view.ts",
                2,
                "high",
                "The page shows `due_on` of GET /invoices/{id} in the wrong time zone.",
            ),
        ),
    ] {
        let said = row.detail.clone();
        let after = covered(n, row).await;
        assert_eq!(after.findings.len(), 5, "{said}");
        assert_eq!(after.findings[0].compared_with, None, "{said}");
        assert_eq!(absorbed(&after), [], "{said}");
    }
}

#[tokio::test]
async fn a_row_about_the_same_difference_takes_it_and_the_comparison_says_so() {
    for (n, what, row) in [
        (
            1,
            "missing_address",
            known(
                WEB,
                "src/api.ts",
                4,
                "low",
                "The app calls POST /invoices/:id/remind and the server has no such address.",
            ),
        ),
        (
            2,
            "wrong_method",
            known(
                WEB,
                "src/api.ts",
                5,
                "low",
                "The app sends PUT and the server answers only GET and PATCH there.",
            ),
        ),
        (
            3,
            "not_sent",
            known(
                API,
                "server.js",
                5,
                "low",
                "The server asks for `customer` and the app never sends it.",
            ),
        ),
        (
            4,
            "not_given",
            known(
                WEB,
                "src/view.ts",
                2,
                "critical",
                "The page reads `due_on` of GET /api/invoices/${id}, and the server sends another \
                 name.",
            ),
        ),
    ] {
        let place = (row.path.clone(), row.line as u64);
        let before = row.severity.clone();
        let after = covered(n, row).await;
        assert_eq!(after.findings.len(), 4, "{what}: it is not reported twice");
        assert!(after.findings[0].compared_with.is_some(), "{what}");
        // The more serious of the two counts.
        let severity = if before == "low" {
            "medium"
        } else {
            "critical"
        };
        assert_eq!(after.findings[0].severity, severity, "{what}");
        assert_eq!(
            absorbed(&after),
            [(what.to_string(), place.0, place.1)],
            "the operator can see where it went"
        );
        // Confirmed is what has a row of its own and what another row reports.
        let done = after.done();
        let of_their_own = after.findings.len() - 1;
        assert_eq!(
            done.differences.len(),
            of_their_own + absorbed(&after).len()
        );
    }
}

#[tokio::test]
async fn one_row_takes_one_difference() {
    // A second call of the same address that leaves the same name out, on a line of its own.
    let two = |web: &mut Vec<Value>, _: &mut Vec<Value>| {
        let mut again = web[4].clone();
        again["path"] = json!("src/again.ts");
        again["line"] = json!(1);
        again["end_line"] = json!(1);
        web.push(again);
    };
    let mut code = code("");
    more_files(
        &mut code,
        &[(
            "src/again.ts",
            "export const again = (total) => http.post('/invoices', { total });\n",
        )],
        &[],
    );
    let mut answers = right_answers();
    answers[2]["covered_by"] = json!(1);
    answers.insert(3, answers[2].clone());
    for (n, answer) in (1u32..).zip(&mut answers) {
        answer["n"] = json!(n);
    }
    let row = known(
        API,
        "server.js",
        5,
        "medium",
        "The server asks for `customer` and the app never sends it.",
    );
    let agent = Arc::new(reviewer(&answers));
    let controls = crate::cost_cap::RunControls::default();
    let after = run_over(code, agent, vec![row], two, &[WEB, API], controls, 0.0).await;
    let there: Vec<(&str, usize)> = after
        .findings
        .iter()
        .filter(|f| f.detail.contains("customer"))
        .map(|f| (f.path.as_str(), f.line))
        .collect();
    assert_eq!(there.len(), 2, "each call has a row: {there:?}");
    assert_eq!(absorbed(&after).len(), 1);
}

#[tokio::test]
async fn an_address_behind_a_gateway_that_the_reviewer_calls_missing_keeps_its_doubt() {
    let mut answers = right_answers();
    answers[0]["severity"] = json!("critical");
    answers[0]["why"] = json!("a gateway stands in front and no server here has the address");
    let after = run(reviewer(&answers), Vec::new(), |_, _| {}).await;
    let row = &after.findings[0];
    assert_eq!(row.severity, "medium", "{}", row.detail);
    assert!(
        row.detail
            .contains("The code does not show which server answers"),
        "{}",
        row.detail
    );
    assert!(row.detail.contains("worked out from the calls of the app"));
}

/// An agent that plays the script of the sheet it is given.
struct BySheet {
    /// Words only one sheet holds, and the agent for it.
    agents: Vec<(&'static str, ScriptedAgent)>,
}

impl BySheet {
    fn of(&self, room: &Room) -> &ScriptedAgent {
        let sheet = room.read(crate::app_server::review::sheet::SHEET_PATH, 1, 5000);
        let sheet = sheet.unwrap().text;
        let mut agents = self.agents.iter();
        let (_, agent) = agents.find(|(words, _)| sheet.contains(words)).unwrap();
        agent
    }
}

#[async_trait::async_trait]
impl PieceAgent for BySheet {
    async fn run(
        &self,
        room: &Room,
        brief: &str,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        self.of(room).run(room, brief, limits).await
    }

    async fn follow_up(
        &self,
        room: &Room,
        prior: &AgentRun,
        turn: &FollowUp,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        self.of(room).follow_up(room, prior, turn, limits).await
    }

    fn release(&self, _: &ConversationHandle) {}
}

#[tokio::test]
async fn more_differences_than_one_sheet_holds_are_all_settled() {
    const MORE: usize = 22;
    let text: String = (0..MORE)
        .map(|n| format!("export const save{n} = (id) => http.put(`/invoices/${{id}}`, {{}});\n"))
        .collect();
    let mut code = code("");
    more_files(&mut code, &[("src/many.ts", &text)], &[]);
    let many = |web: &mut Vec<Value>, _: &mut Vec<Value>| {
        let put = web[3].clone();
        web.extend((1..=MORE).map(|line| {
            let mut put = put.clone();
            put["path"] = json!("src/many.ts");
            put["line"] = json!(line);
            put["end_line"] = json!(line);
            put["sends"] = names(&[]);
            put
        }));
    };
    // In their order: the missing address, 1 + 22 wrong methods, and the two about names.
    let right = right_answers();
    let numbered = |answers: Vec<&Value>| -> Vec<Value> {
        (1u32..)
            .zip(answers)
            .map(|(n, a)| {
                let mut a = a.clone();
                a["n"] = json!(n);
                a
            })
            .collect()
    };
    let first = numbered(
        std::iter::once(&right[0])
            .chain(std::iter::repeat_n(&right[1], 19))
            .collect(),
    );
    let second = numbered(
        std::iter::repeat_n(&right[1], 4)
            .chain([&right[2], &right[3]])
            .collect(),
    );
    let agent = BySheet {
        agents: vec![
            ("## Question 20", reviewer(&first)),
            ("## Question 6", reviewer(&second)),
        ],
    };
    let after = run_over(
        code,
        Arc::new(agent),
        Vec::new(),
        many,
        &[WEB, API],
        crate::cost_cap::RunControls::default(),
        0.0,
    )
    .await;
    assert!(after.failed.is_empty(), "{:?}", after.failed);
    let look = after.done().second_look.as_ref().unwrap();
    assert_eq!((look.asked, look.left_open), (4 + MORE, 0));
    assert_eq!(after.done().differences.len(), 4 + MORE);
    assert_eq!(after.findings.len(), 4 + MORE, "each place has its row");
}

#[tokio::test]
async fn an_answers_file_that_is_no_json_is_asked_for_again_and_settles_nothing() {
    use crate::ai_audit::agent_finder::ScriptStep;
    let broken = || {
        let mut steps = careful(&right_answers());
        let Some(ScriptStep::Write { text, .. }) = steps.last_mut() else {
            panic!("the last step writes the answers");
        };
        text.truncate(40);
        steps
    };
    let agent = ScriptedAgent::new(broken()).with_again(broken());
    let told = agent.clone();
    let after = run(agent, Vec::new(), |_, _| {}).await;
    let told = told.messages();
    assert!(
        told[0].contains("answers-1.json is not valid JSON"),
        "{told:?}"
    );
    assert!(after.findings.is_empty());
    let done = after.done();
    assert_eq!(done.second_look.as_ref().unwrap().left_open, 4);
    assert!(
        done.not_compared
            .iter()
            .any(|n| n.reason.contains("gave no answer that can be used")),
        "{:?}",
        done.not_compared
    );
    // Written right the second time, it counts.
    let agent = ScriptedAgent::new(broken()).with_again(careful(&right_answers()));
    let after = run(agent, Vec::new(), |_, _| {}).await;
    assert_eq!(after.findings.len(), 4);
}

#[tokio::test]
async fn a_spending_stop_before_the_second_look_leaves_every_difference_open() {
    let controls = crate::cost_cap::RunControls {
        max_cost_usd: Some(1.0),
        ..crate::cost_cap::RunControls::default()
    };
    let agent = Arc::new(reviewer(&right_answers()));
    let nothing = |_: &mut Vec<Value>, _: &mut Vec<Value>| {};
    let after = run_over(
        code(""),
        agent,
        Vec::new(),
        nothing,
        &[WEB, API],
        controls,
        2.0,
    )
    .await;
    assert!(after.findings.is_empty());
    assert_eq!(after.failed.len(), 1);
    assert_eq!(
        after.failed[0].class,
        crate::ai_audit::FailureClass::SpendLimit
    );
    assert!(
        after.failed[0].reason.starts_with("NOT RUN:"),
        "{}",
        after.failed[0].reason
    );
    let done = after.done();
    assert!(done.differences.is_empty());
    assert_eq!(done.second_look.as_ref().unwrap().left_open, 4);
}

#[tokio::test]
async fn a_repair_turn_that_fails_takes_no_settled_answer_away() {
    // Everything but the search for the missing address.
    let mut blind = careful(&right_answers());
    blind.remove(1);
    let agent = ScriptedAgent::new(blind)
        .with_again(careful(&right_answers()))
        .with_again_stop(AgentStop::Failed("cut off".to_string()));
    let after = run(agent, Vec::new(), |_, _| {}).await;
    let lines: Vec<usize> = after.findings.iter().map(|f| f.line).collect();
    assert_eq!(lines, [5, 6, 3], "the first turn settled these");
    let look = after.done().second_look.as_ref().unwrap();
    assert_eq!((look.asked, look.left_open), (4, 1));
    let left = &after.done().not_compared[0].reason;
    assert!(left.contains("did not search the server's code"), "{left}");
    assert_eq!(after.failed.len(), 1, "a resume asks again");
    assert!(after.failed[0].reason.contains("cut off"));
}
