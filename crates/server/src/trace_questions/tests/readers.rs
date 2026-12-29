//! The second reader, in front of any agent that answers the questions. Unless a test scripts it, it
//! agrees with whatever it is asked and quotes the line of the finding.

use std::cell::RefCell;

use serde_json::{json, Value};

use super::super::second::SHEET_PATH;
use crate::ai_audit::agent_finder::room::Room;
use crate::ai_audit::agent_finder::{
    AgentRun, FollowUp, PieceAgent, PieceLimits, ScriptStep, ScriptedAgent,
};

tokio::task_local! {
    static SECOND: ScriptedAgent;
    static SEEN: RefCell<Vec<String>>;
}

/// What the second reader is given in each of its calls during `step`.
pub async fn sheets<T>(step: impl std::future::Future<Output = T>) -> Vec<String> {
    let step = async {
        step.await;
        SEEN.with(RefCell::take)
    };
    SEEN.scope(RefCell::default(), step).await
}

/// Run `step` with a second reader that answers from a script.
pub async fn read_by<T>(second: ScriptedAgent, step: impl std::future::Future<Output = T>) -> T {
    SECOND.scope(second, step).await
}

fn sheet_of(room: &Room) -> Option<String> {
    room.read(SHEET_PATH, 1, 100_000).ok().map(|read| read.text)
}

/// "I found no way", "the worst is low" and "the same problem", for every finding on the sheet.
fn agrees(room: &Room, sheet: &str) -> Vec<Value> {
    let mut answers: Vec<Value> = Vec::new();
    for line in sheet.lines() {
        let line = line.split_once('\t').map_or(line, |(_, own)| own);
        if let Some(n) = line.strip_prefix("## Finding ") {
            let n: u32 = n.trim().parse().unwrap();
            answers.push(json!({
                "n": n, "answer": "cannot_happen", "how": "every way to it is closed",
                "only_line": "the reported line closes them", "shown_by": [],
            }));
        }
        if let Some(answer) = answers.last_mut() {
            if line.starts_with("What is the worst") {
                answer["answer"] = json!("worst");
                answer["severity"] = json!("low");
            } else if line.starts_with("Is this the same problem") {
                answer["answer"] = json!("same_problem");
            }
            // The sentence of the rule that rates something as low.
            let says = line.strip_prefix("- ").filter(|says| says.contains("low"));
            if let Some(says) = says.filter(|_| answer["rule_says"].is_null()) {
                answer["rule_says"] = json!(says);
            }
        }
        let place = line
            .strip_prefix("Place: ")
            .and_then(|p| p.rsplit_once(" line "));
        if let (Some((path, n)), Some(answer)) = (place, answers.last_mut()) {
            let n: usize = n.trim().parse().unwrap();
            let text = room.piece_file_text(path).unwrap();
            let quote = text.lines().nth(n - 1).unwrap().split_once('\t').unwrap().1;
            answer["shown_by"] = json!([{ "path": path, "line": n, "quote": quote.trim() }]);
        }
    }
    answers
}

pub struct WithSecond<A>(pub A);

#[async_trait::async_trait]
impl<A: PieceAgent> PieceAgent for WithSecond<A> {
    async fn run(
        &self,
        room: &Room,
        brief: &str,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        let Some(sheet) = sheet_of(room) else {
            return self.0.run(room, brief, limits).await;
        };
        // Only some tests look.
        let _ = SEEN.try_with(|seen| seen.borrow_mut().push(sheet.clone()));
        let scripted = SECOND.try_with(Clone::clone);
        let agent = scripted.unwrap_or_else(|_| {
            let text = serde_json::to_string(&agrees(room, &sheet)).unwrap();
            let path = "_camerata/out/answers-1.json".to_string();
            ScriptedAgent::new(vec![ScriptStep::Write { path, text }])
        });
        agent.run(room, brief, limits).await
    }

    async fn follow_up(
        &self,
        room: &Room,
        prior: &AgentRun,
        turn: &FollowUp,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        if sheet_of(room).is_none() {
            return self.0.follow_up(room, prior, turn, limits).await;
        }
        let again = SECOND.try_with(Clone::clone);
        let again = again.expect("the second reader is asked once more without a script");
        again.follow_up(room, prior, turn, limits).await
    }
}
