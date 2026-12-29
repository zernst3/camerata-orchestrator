//! A whole inspection in which a repository can't be read: nobody may say who sends what then.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::json;

use super::support::*;
use crate::ai_audit::agent_finder::room::Room;
use crate::ai_audit::agent_finder::run::with_agent_override;
use crate::ai_audit::agent_finder::{
    AgentRun, FinderChoice, FollowUp, PieceAgent, PieceLimits, ScriptStep, ScriptedAgent,
};
use crate::cost_cap::RunControls;
use crate::llm::{LlmPort, LlmRequest, LlmResponse};
use crate::onboard::SelectedRule;

const RULE: &str = "ARCH-BOUNDARY-VALIDATION-1";

/// Reads its part and leaves open who sends the event.
struct Unsure;

fn script(room: &Room) -> Vec<ScriptStep> {
    let out = |file: &str, text: String| ScriptStep::Write {
        path: format!("_camerata/out/{file}"),
        text,
    };
    let counts = room.piece_line_counts().into_iter();
    let mut steps: Vec<ScriptStep> = counts
        .map(|(path, count)| ScriptStep::Read {
            path,
            first_line: 1,
            count,
        })
        .collect();
    let problem = json!([{
        "n": 1, "path": JOB, "line": 6, "end_line": 6, "severity": "medium",
        "title": "The job deletes any path it is handed",
        "code": "await storage.remove(event.data.path);",
        "what": "The path goes on unchecked.", "why": "A file of somebody else could be deleted.",
        "fix": "Check the path.", "effort": "low", "label": "path", "sure": "unsure",
        "unsure_why": "The senders of this event are outside this part, so it is not settled.",
    }]);
    let checklist = json!({
        "citations": [{ "n": 1, "rule": RULE }],
        "answers": [{ "rule": RULE, "answer": "problems", "problems": [1] }],
    });
    steps.push(out("problems-1.json", problem.to_string()));
    steps.push(out("checklist.json", checklist.to_string()));
    steps.push(out("card.md", "A job that trusts its event.".to_string()));
    steps.push(out("unread.json", "[]".to_string()));
    steps
}

#[async_trait::async_trait]
impl PieceAgent for Unsure {
    async fn run(&self, room: &Room, brief: &str, l: &PieceLimits) -> anyhow::Result<AgentRun> {
        ScriptedAgent::new(script(room)).run(room, brief, l).await
    }

    async fn follow_up(
        &self,
        _: &Room,
        _: &AgentRun,
        turn: &FollowUp,
        _: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        anyhow::bail!("nothing is missing, and still: {}", turn.message)
    }
}

struct NoModel;

#[async_trait::async_trait]
impl LlmPort for NoModel {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        crate::rule_fit::judge::stand_in_response(&req)
            .ok_or_else(|| anyhow::anyhow!("no model in this test"))
    }
    async fn complete_streaming(
        &self,
        req: LlmRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        let reply = self.complete(req).await?;
        on_delta(&reply.text);
        Ok(reply)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// The lines for the operator after an inspection of the shop and of a folder that is gone.
async fn lines(trace_open_questions: bool) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    let job = dir.path().join(JOB);
    std::fs::create_dir_all(job.parent().unwrap()).unwrap();
    std::fs::write(job, JOB_CODE).unwrap();
    let controls = RunControls {
        finder: FinderChoice::Agent,
        trace_open_questions,
        ..RunControls::default()
    };
    let lines = controls.operator_lines.clone();
    let folders = [
        (SHOP.to_string(), dir.path().to_path_buf()),
        ("acme/web".to_string(), PathBuf::from("/nowhere/acme-web")),
    ];
    let rules = [SelectedRule {
        id: RULE.to_string(),
        directive: "Check what comes from outside before it is used.".to_string(),
        repos: folders.iter().map(|(repo, _)| repo.clone()).collect(),
    }];
    let options = HashMap::new();
    let step = crate::onboard::audit_repos_with_llm_controlled(
        &NoModel,
        &folders,
        &rules,
        Vec::new(),
        None,
        None,
        crate::ai_audit::ScanMode::Parallel,
        false,
        None,
        None,
        None,
        false,
        false,
        true,
        true,
        crate::llm::BackendResolution::Api,
        None,
        &options,
        controls,
    );
    let (report, _) = Box::pin(with_agent_override(Arc::new(Unsure), step)).await;
    let mut rows = report.findings.iter();
    assert!(rows.any(|f| f.path == JOB), "{:?}", report.failed_passes);
    lines.take()
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_step_that_did_not_run_says_so_and_why() {
    let _no_download = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let on = lines(true).await;
    let line = on.iter().find(|l| l.starts_with("Traced open questions: "));
    let line = line.unwrap_or_else(|| panic!("no line: {on:?}"));
    let says = "not run, so 1 finding stays open as before: ";
    assert!(line.contains(says) && line.contains("acme/web"), "{line}");
    let off = lines(false).await;
    assert!(!off.iter().any(|l| l.contains("open questions")), "{off:?}");
}
