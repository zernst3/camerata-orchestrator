//! A comparison whose reviewer named a path outside its room is asked once more.

use std::sync::Mutex;

use super::*;
use crate::ai_audit::agent_finder::{AgentRun, FollowUp, PieceAgent, PieceLimits, Room};

/// Answers each call with the next stand-in.
struct InOrder(Mutex<Vec<ScriptedAgent>>);

#[async_trait::async_trait]
impl PieceAgent for InOrder {
    async fn run(
        &self,
        room: &Room,
        brief: &str,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        let agent = self.0.lock().unwrap().remove(0);
        agent.run(room, brief, limits).await
    }

    async fn follow_up(
        &self,
        _: &Room,
        _: &AgentRun,
        _: &FollowUp,
        _: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        anyhow::bail!("nothing is asked again here")
    }
}

#[tokio::test]
async fn a_comparison_that_left_its_room_is_asked_once_more() {
    let good = reviewer(&files(), |_| {}).await;
    let outside = || {
        good.clone().with_stop(AgentStop::Failed(
            "the agent used a path outside the review room (/state/x), so the piece cannot be \
             counted as reviewed"
                .to_string(),
        ))
    };
    let agent = InOrder(Mutex::new(vec![outside(), good.clone()]));
    let after = run(files(), agent, Vec::new()).await;
    assert!(after.failed.is_empty(), "{:?}", after.failed);
    assert_eq!(after.findings.len(), 7);

    let agent = InOrder(Mutex::new(vec![outside(), outside()]));
    let after = run(files(), agent, Vec::new()).await;
    assert!(after.findings.is_empty());
    assert_eq!(after.failed.len(), 1);
    assert_eq!(after.failed[0].attempts.len(), 2, "{:?}", after.failed[0]);
}
