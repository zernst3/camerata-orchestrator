//! What the reviewer of an app and its server is sent and what the step saves, as it was before the
//! step was shared with other comparisons: `recorded.txt` was written by that code. A change of one
//! byte is a change of what an inspection asks and of the answers a resume can use.

use std::sync::Mutex;

use super::*;

/// An agent that writes down what it is sent.
struct Recorder {
    agent: ScriptedAgent,
    sent: Mutex<String>,
}

impl Recorder {
    fn note(&self, title: &str, text: &str) {
        let mut sent = self.sent.lock().unwrap();
        sent.push_str(&format!("=== {title}\n{text}\n"));
    }
}

#[async_trait::async_trait]
impl PieceAgent for Recorder {
    async fn run(
        &self,
        room: &Room,
        brief: &str,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        self.note("brief", brief);
        self.note("limits", &format!("{limits:?}"));
        self.note("files of the room", &room.glob("**").join("\n"));
        let sheet = room.read(crate::app_server::review::sheet::SHEET_PATH, 1, 5000);
        self.note("sheet", &sheet?.text);
        self.agent.run(room, brief, limits).await
    }

    async fn follow_up(
        &self,
        room: &Room,
        prior: &AgentRun,
        turn: &FollowUp,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        let run = self.agent.follow_up(room, prior, turn, limits).await;
        self.note("follow-up", &self.agent.messages().join("\n"));
        run
    }

    fn release(&self, _: &ConversationHandle) {}
}

#[tokio::test]
async fn what_is_sent_and_saved_for_an_app_and_its_server_stays_the_same() {
    let known: Vec<Finding> = [("src/api.ts", 5), ("server.js", 4)]
        .map(|(path, line)| {
            let repo = if path == "server.js" { API } else { WEB };
            serde_json::from_value(json!({
                "repo": repo, "path": path, "line": line, "rule_id": RULE, "severity": "high",
                "title": "A call that fails", "detail": "The app sends what the server refuses.",
                "snippet": "x", "source": "ai", "status": "new",
            }))
            .unwrap()
        })
        .into();
    let mut blind = careful(&right_answers());
    blind.remove(1);
    let agent = ScriptedAgent::new(blind).with_again(careful(&right_answers()));
    let stop = AgentStop::Failed("cut off".to_string());
    let failing = ScriptedAgent::new(careful(&[])).with_stop(stop);

    let mut all = String::new();
    for agent in [agent, failing] {
        let folder = tempfile::tempdir().unwrap();
        let recorder = Arc::new(Recorder {
            agent,
            sent: Mutex::default(),
        });
        let controls = crate::cost_cap::RunControls::default();
        let step = run_over(
            code(""),
            recorder.clone(),
            known.clone(),
            |_, _| {},
            &[WEB, API],
            controls,
            0.0,
        );
        let after =
            crate::checkpoint::with_run_checkpoints(Some(folder.path().to_path_buf()), step).await;
        let mut files = Vec::new();
        let mut folders = vec![folder.path().to_path_buf()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap().flatten() {
                let path = entry.path();
                match path.is_dir() {
                    true => folders.push(path),
                    false => files.push(path),
                }
            }
        }
        files.sort();
        for file in files {
            let name = file.strip_prefix(folder.path()).unwrap().display();
            let lines = std::fs::read_to_string(&file).unwrap();
            let keys = lines.lines().filter_map(|line| {
                let line: Value = serde_json::from_str(line).ok()?;
                Some(line["key"].to_string())
            });
            let keys = keys.collect::<Vec<_>>().join("\n");
            recorder.note(&format!("checkpoint {name}"), &keys);
        }
        let shown = |value: Value| serde_json::to_string_pretty(&value).unwrap();
        let saved = serde_json::to_value(after.done()).unwrap();
        recorder.note("saved block", &shown(saved));
        let mut failed = serde_json::to_value(&after.failed).unwrap();
        for attempt in failed.as_array_mut().unwrap() {
            for one in attempt["attempts"].as_array_mut().unwrap() {
                one["at"] = json!("a time");
            }
        }
        recorder.note("failed parts", &shown(failed));
        recorder.note(
            "rows",
            &shown(serde_json::to_value(&after.findings).unwrap()),
        );
        let stages = serde_json::to_value(after.ledger.stages()).unwrap();
        recorder.note("stages of the ledger", &shown(stages));
        all.push_str(&recorder.sent.lock().unwrap());
    }
    let before = include_str!("recorded.txt");
    if all != before {
        let now = std::env::temp_dir().join("app-server-recorded.txt");
        std::fs::write(&now, &all).unwrap();
        panic!("not the same as recorded.txt; now: {}", now.display());
    }
}
