//! #1776: the agents list the calls and the addresses of their part, through the runner. Off, no
//! prompt and no result changes. On, a list that cannot be used is asked for once, and one that
//! stays unusable leaves a gap and never fails the part.

use super::super::super::brief_text::{piece_brief, PIECE_BRIEF};
use super::*;
use camerata_api_types::app_server::{Entry, RepoLists};

fn listing() -> FinderOptions {
    FinderOptions {
        app_server_lists: true,
        ..options()
    }
}

/// `src/a.rs` calls and `src/b.rs` answers.
fn files() -> Vec<(String, String)> {
    let mut a = rust_file(5);
    a.push_str("fn send() { post(\"/orders\") }\n");
    let mut b = rust_file(3);
    b.push_str("fn serve() { route(\"/orders\", post(make)) }\n");
    vec![("src/a.rs".into(), a), ("src/b.rs".into(), b)]
}

fn call(line: usize) -> Value {
    json!({
        "kind": "call", "method": "POST", "address": "/orders", "base": "same_origin",
        "path": "src/a.rs", "line": line, "end_line": line,
        "sends": {"names": [], "all": true}, "reads": {"names": [], "all": true},
    })
}

fn route() -> Value {
    json!({
        "kind": "route", "method": "POST", "address": "/orders", "on": "server",
        "path": "src/b.rs", "line": 4, "end_line": 4,
        "needs": {"names": [], "all": true}, "gives": {"names": [], "all": true},
    })
}

fn script(list: Option<Value>) -> Vec<ScriptStep> {
    let mut steps = good_script(vec![], vec![]);
    steps.extend(list.map(|l| out("app-server-1.json", &l)));
    steps
}

async fn lists_of(agent: &dyn PieceAgent, options: &FinderOptions) -> (RepoLists, usize) {
    let (_, _, _, failed, _, extras) =
        run_with(agent, &files(), &rules(), &corpus(), options).await;
    let lists = extras.app_server.expect("the lists were asked for");
    (lists, failed.len())
}

fn kinds(lists: &RepoLists) -> Vec<&str> {
    lists.entries.iter().map(Entry::kind).collect()
}

/// Keeps the brief a run was started with.
struct Listens(ScriptedAgent, std::sync::Mutex<Vec<String>>);

#[async_trait::async_trait]
impl PieceAgent for Listens {
    async fn run(
        &self,
        room: &Room,
        brief: &str,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        self.1.lock().unwrap().push(brief.to_string());
        self.0.run(room, brief, limits).await
    }

    async fn follow_up(
        &self,
        room: &Room,
        prior: &AgentRun,
        turn: &FollowUp,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        self.0.follow_up(room, prior, turn, limits).await
    }
}

#[tokio::test]
async fn off_the_brief_is_unchanged_and_a_list_nobody_asked_for_is_a_stray_file() {
    let agent = Listens(
        ScriptedAgent::new(script(Some(json!([call(6)])))),
        Default::default(),
    );
    let (_, _, _, failed, _, extras) =
        run_with(&agent, &files(), &rules(), &corpus(), &options()).await;
    assert_eq!(*agent.1.lock().unwrap(), [PIECE_BRIEF]);
    assert_eq!(agent.0.messages(), Vec::<String>::new());
    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!(extras.app_server, None);
    assert!(
        extras.notes.iter().any(|n| n.contains("app-server-1.json")),
        "{:?}",
        extras.notes
    );
}

#[tokio::test]
async fn on_the_agent_is_asked_for_the_lists_and_they_come_back() {
    let agent = Listens(
        ScriptedAgent::new(script(Some(json!([route(), call(6)])))),
        Default::default(),
    );
    let (lists, failed) = lists_of(&agent, &listing()).await;
    assert_eq!(*agent.1.lock().unwrap(), [piece_brief(true, false)]);
    assert_eq!(agent.0.messages(), Vec::<String>::new(), "nothing to mend");
    assert_eq!(kinds(&lists), ["call", "route"]);
    assert_eq!((lists.gaps, lists.thrown_out, failed), (vec![], vec![], 0));
}

#[tokio::test]
async fn an_entry_that_does_not_fit_is_asked_for_once_more_and_the_right_ones_stay() {
    // The second version holds only the mended entry: the right one of the first is kept.
    let agent = ScriptedAgent::new(script(Some(json!([route(), call(99)])))).with_follow_up(
        vec![out("app-server-1.json", &json!([call(6)]))],
        AgentStop::Finished,
    );
    let (lists, failed) = lists_of(&agent, &listing()).await;
    let sent = agent.messages();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(sent[0].contains("entry 2: its line is not in the file"));
    assert!(!sent[0].contains("Every problem needs"), "{}", sent[0]);
    assert_eq!(kinds(&lists), ["call", "route"]);
    assert_eq!((lists.gaps.len(), failed), (0, 0));
}

#[tokio::test]
async fn an_entry_that_is_dropped_instead_of_mended_leaves_a_gap() {
    let mut wrong = route();
    wrong["line"] = json!(99);
    let agent = ScriptedAgent::new(script(Some(json!([call(6), wrong])))).with_follow_up(
        vec![out("app-server-1.json", &json!([call(6)]))],
        AgentStop::Finished,
    );
    let (lists, _) = lists_of(&agent, &listing()).await;
    assert_eq!(lists.gaps.len(), 1);
    assert_eq!(
        lists.gaps[0].reason,
        "it left out entries when it was asked again"
    );
}

#[tokio::test]
async fn a_part_that_never_writes_a_usable_list_leaves_a_gap_and_does_not_fail() {
    for (list, asked_for) in [
        (None, "You wrote no list of calls and addresses"),
        (Some(json!("none")), "must hold a JSON array"),
    ] {
        let agent = ScriptedAgent::new(script(list));
        let (lists, failed) = lists_of(&agent, &listing()).await;
        assert_eq!(agent.messages().len(), 1, "asked once and not again");
        assert!(agent.messages()[0].contains(asked_for));
        assert_eq!((lists.gaps.len(), failed), (1, 0), "{:?}", lists.gaps);
        assert_eq!(lists.gaps[0].part, "part 1 of 1");
    }
}

#[tokio::test]
async fn a_part_that_did_not_finish_leaves_a_gap() {
    let agent = ScriptedAgent::new(script(Some(json!([call(6)]))))
        .with_stop(AgentStop::TurnLimit("60 turns".into()));
    let (lists, failed) = lists_of(&agent, &listing()).await;
    assert_eq!(kinds(&lists), ["call"]);
    assert_eq!(lists.gaps[0].reason, "its review did not finish");
    assert_eq!(failed, 1);
}

#[tokio::test]
async fn a_resume_reads_the_lists_of_a_finished_part_again_without_a_call() {
    let dir = tempfile::tempdir().unwrap();
    let in_run = |fut| crate::checkpoint::with_run_checkpoints(Some(dir.path().to_path_buf()), fut);
    let list = json!([call(6), route()]);
    let first = ByPiece::new(vec![("src/a.rs", ScriptedAgent::new(script(Some(list))))]);
    let second = ByPiece::new(vec![]);
    let mut seen = Vec::new();
    for agent in [&first, &second] {
        let options = listing();
        let fut: std::pin::Pin<Box<dyn std::future::Future<Output = _>>> =
            Box::pin(async move { lists_of(agent, &options).await });
        seen.push(in_run(fut).await);
    }
    assert_eq!(
        second.runs.load(Ordering::SeqCst),
        0,
        "nothing is paid twice"
    );
    assert_eq!(seen[0], seen[1]);
    assert_eq!(kinds(&seen[1].0), ["call", "route"]);
}
