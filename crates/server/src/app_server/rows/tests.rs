mod covered;
mod held_rows;
mod one_cause;
mod recorded;
mod texts;

use std::sync::Arc;

use camerata_api_types::app_server::{AppServer, Saved};
use serde_json::{json, Value};

use super::super::in_scan::compare;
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
use crate::onboard::Finding;
use crate::review_tree::{SubgroupAllocator, TreeNode};
use crate::scan_ledger::{RuleTier, ScanLedger};
use crate::two_ends::in_scan::{InScan, Inspected};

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
        crate::two_ends::in_scan::test_support::spend(&meter, spent);
    }
    let llm = crate::llm::Llm::for_backend(crate::llm::Backend::Api, None);
    let (mut failed, mut nodes) = (Vec::new(), Vec::new());
    let mut groups = SubgroupAllocator::new();
    let mut scan = InScan {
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
    with_agent_override(agent, compare(&mut lists, repos, &mut scan)).await;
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
            (5, "medium", 3),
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
    // How the server was found is for the operator, who has it in the saved comparison.
    for text in &text {
        assert!(!text.contains("worked out"), "{text}");
    }
    let mut differences = after.done().differences.iter();
    assert!(differences.all(|d| d.worked_out_from.is_some()));
    assert!(
        text[1].contains("answers only `GET`, `PATCH`"),
        "{}",
        text[1]
    );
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
    let look = done.second_look.as_ref().unwrap();
    assert_eq!((look.left_open, look.not_confirmed.len()), (4, 4));
    let mut open = look.not_confirmed.iter();
    assert!(open.all(|n| n.why == "the check of this difference failed"));
    assert_eq!(done.not_compared, []);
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

/// An agent whose calls the transport gave up on, after two attempts.
struct GivenUp;

#[async_trait::async_trait]
impl PieceAgent for GivenUp {
    async fn run(&self, _: &Room, _: &str, _: &PieceLimits) -> anyhow::Result<AgentRun> {
        use camerata_llm::failure::{AttemptRecord, FailureClass, LlmCallFailure};
        let attempts = ["first", "second"].map(|n| {
            let mut one = AttemptRecord::new("api", "a-model");
            one.message = format!("the {n} attempt was cut off");
            one
        });
        Err(LlmCallFailure {
            class: FailureClass::Transport,
            message: "the provider could not be reached".to_string(),
            attempts: attempts.to_vec(),
            retryable: true,
            http: None,
            elapsed_ms: None,
        }
        .into())
    }

    async fn follow_up(
        &self,
        _: &Room,
        _: &AgentRun,
        _: &FollowUp,
        _: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        unreachable!("the first call failed")
    }
}

/// Like any other part: every attempt is on its record, its class says that a resume helps, and the
/// resume asks again and reports what it finds.
#[tokio::test]
async fn a_call_the_transport_gave_up_on_is_a_failed_part_that_a_resume_asks_again() {
    let dir = tempfile::tempdir().unwrap();
    let at = |agent: Arc<dyn PieceAgent>| {
        let whole = crate::cost_cap::RunControls::default();
        let one = run_over(
            code(""),
            agent,
            Vec::new(),
            |_, _| {},
            &[WEB, API],
            whole,
            0.0,
        );
        crate::checkpoint::with_run_checkpoints(Some(dir.path().to_path_buf()), one)
    };
    let first = at(Arc::new(GivenUp)).await;
    assert!(first.findings.is_empty());
    let [failed] = &first.failed[..] else {
        panic!("{:?}", first.failed);
    };
    assert_eq!(failed.class, crate::ai_audit::FailureClass::Transport);
    let attempts: Vec<&str> = failed.attempts.iter().map(|a| a.message.as_str()).collect();
    assert_eq!(
        attempts,
        [
            "the first attempt was cut off",
            "the second attempt was cut off"
        ]
    );
    let again = at(Arc::new(reviewer(&right_answers()))).await;
    assert!(again.failed.is_empty(), "{:?}", again.failed);
    assert_eq!(again.findings.len(), 4);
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

/// The report after the reviewer said this of `row` in its answer number `n`.
async fn said_of(n: usize, said: Value, row: Finding) -> After {
    let mut answers = right_answers();
    answers[n - 1]["covered_by"] = said;
    run(reviewer(&answers), vec![row], |_, _| {}).await
}

#[tokio::test]
async fn a_difference_of_spelling_alone_is_held_for_a_person_with_the_check_that_settles_it() {
    let mut code = code("");
    let http = "import humps from 'humps';\nexport const http = client(process.env.API_URL);\n";
    more_files(&mut code, &[("src/http.ts", http)], &[]);
    let spelled = |web: &mut Vec<Value>, api: &mut Vec<Value>| {
        web[1]["reads"] = names(&["id", "due_on"]);
        api[1]["gives"] = names(&["id", "dueOn"]);
    };
    for files in code.iter_mut().filter(|(repo, _)| repo == API) {
        for (_, text) in &mut files.1 {
            *text = text.replace("due_date", "dueOn");
        }
    }
    let mut answers = right_answers();
    answers[3]["server"]["gives"] = names(&["id", "dueOn"]);
    answers[3]["severity"] = json!("critical");
    let agent = Arc::new(reviewer(&answers));
    let controls = crate::cost_cap::RunControls::default();
    let after = run_over(code, agent, vec![], spelled, &[WEB, API], controls, 0.0).await;
    assert_eq!(after.findings.len(), 4);
    let held: Vec<bool> = after.findings.iter().map(|f| f.needs_review).collect();
    assert_eq!(held, [false, false, false, true]);
    let row = &after.findings[3];
    assert_eq!(row.severity, "medium");
    for words in [
        "The server writes it `dueOn`.",
        "The call and the address of the server were read.",
        "These could change it and were not read: `src/http.ts` line 1 in acme/web.",
        "Look at one real answer of `GET /invoices/{}` in the browser's network view",
    ] {
        assert!(row.detail.contains(words), "{words}: {}", row.detail);
    }
    let fix = row.fix_specific.as_deref().unwrap();
    assert!(fix.starts_with("When the check shows"), "{fix}");
}

#[tokio::test]
async fn an_address_behind_a_gateway_that_the_reviewer_calls_missing_keeps_its_doubt() {
    let mut answers = right_answers();
    answers[0]["severity"] = json!("critical");
    answers[0]["why"] = json!("a gateway stands in front and no server here has the address");
    let after = run(reviewer(&answers), Vec::new(), |_, _| {}).await;
    let row = &after.findings[0];
    assert_eq!(row.severity, "medium", "{}", row.detail);
    assert_eq!(after.done().differences[0].worked_out_from, Some(4));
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
    let open = &done.second_look.as_ref().unwrap().not_confirmed;
    assert_eq!(open.len(), 4);
    assert!(
        open.iter()
            .all(|n| n.why.contains("gave no answer that can be used")),
        "{open:?}"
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
    let left = &look.not_confirmed[0].why;
    assert!(left.contains("did not search the server's code"), "{left}");
    assert_eq!(after.failed.len(), 1, "a resume asks again");
    assert!(after.failed[0].reason.contains("cut off"));
}

/// A step that breaks makes the inspection incomplete once, so a resume asks again. When it breaks
/// there too, no resume helps: the differences stay not confirmed and nothing holds the export.
#[tokio::test]
async fn a_step_that_breaks_again_on_a_resume_is_given_up_without_a_failed_part() {
    let refused = AgentStop::Refused("no".to_string());
    let broken = AgentStop::Failed("cut off".to_string());
    for (stop, why) in [
        (refused, crate::two_ends::reasons::REFUSED_AGAIN),
        (broken, crate::two_ends::reasons::FAILED_AGAIN),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let at = |agent| {
            let dir = Some(dir.path().to_path_buf());
            crate::checkpoint::with_run_checkpoints(dir, run(agent, Vec::new(), |_, _| {}))
        };
        let breaks = || ScriptedAgent::new(Vec::new()).with_stop(stop.clone());
        assert_eq!(
            at(breaks()).await.failed.len(),
            1,
            "a resume may still help"
        );
        let again = at(breaks()).await;
        assert!(again.failed.is_empty(), "{:?}", again.failed);
        assert!(again.findings.is_empty());
        let look = again.done().second_look.as_ref().unwrap();
        assert_eq!((look.left_open, look.not_confirmed.len()), (4, 4));
        assert!(look.not_confirmed.iter().all(|n| n.why == why), "{look:?}");
        // A later attempt that works is still taken.
        assert_eq!(at(reviewer(&right_answers())).await.findings.len(), 4);
    }
}

/// An outage is no answer: however often it happens, the next resume may finish the step.
#[tokio::test]
async fn an_outage_is_never_given_up() {
    let dir = tempfile::tempdir().unwrap();
    for _ in 0..3 {
        let whole = crate::cost_cap::RunControls::default();
        let one = run_over(
            code(""),
            Arc::new(GivenUp),
            Vec::new(),
            |_, _| {},
            &[WEB, API],
            whole,
            0.0,
        );
        let after =
            crate::checkpoint::with_run_checkpoints(Some(dir.path().to_path_buf()), one).await;
        assert_eq!(after.failed.len(), 1);
    }
}

/// The lists hold no address of a server and its code is there: the calls stay open.
#[tokio::test]
async fn an_empty_list_beside_the_code_of_a_server_leaves_its_calls_open() {
    let no_routes = |_: &mut Vec<Value>, api: &mut Vec<Value>| api.clear();
    let after = run(reviewer(&right_answers()), Vec::new(), no_routes).await;
    let left = &after.done().not_compared;
    assert!(!left.is_empty());
    for one in left {
        assert_ne!(
            one.reason,
            super::super::pair::reasons::NO_SERVER,
            "{one:?}"
        );
    }
}
