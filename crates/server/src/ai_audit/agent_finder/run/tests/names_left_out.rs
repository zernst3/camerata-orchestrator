//! The files no room shows are named in the room of every part and of the joints call, and each
//! brief says so. With none, no room and no brief changes.

use super::super::super::brief_text::{piece_brief, NOT_SHOWN, PIECE_BRIEF};
use super::super::super::room::NOT_SHOWN_PATH;
use super::joints::parts;
use super::*;
use crate::onboard::left_out_names::LeftOutNames;

/// The room's first file, whether it is the joints room, the names it shows and the brief.
type Seen = (bool, Option<String>, String);

/// Keeps what each call was given.
struct Spy(ByPiece, std::sync::Mutex<Vec<Seen>>);

#[async_trait::async_trait]
impl PieceAgent for Spy {
    async fn run(
        &self,
        room: &Room,
        brief: &str,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        self.1.lock().unwrap().push((
            !room.extra_files().is_empty(),
            room.read(NOT_SHOWN_PATH, 1, 1_000).ok().map(|p| p.text),
            brief.to_string(),
        ));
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

/// Both parts and the joints call of the example repository.
async fn calls(left_out: LeftOutNames) -> Vec<Seen> {
    let (a, b) = parts(vec![], vec![]);
    let joints = ScriptedAgent::new(vec![out("problems-1.json", &json!([]))]);
    let spy = Spy(
        ByPiece::new(vec![("src/a.rs", a), ("src/b.rs", b), ("joints", joints)]),
        Default::default(),
    );
    let options = FinderOptions {
        force_pieces: Some(2),
        left_out,
        ..options()
    };
    let (_, _, _, failed, _, _) =
        run_with(&spy, &repo_files(), &rules(), &corpus(), &options).await;
    assert!(failed.is_empty(), "{failed:?}");
    let seen = spy.1.into_inner().unwrap();
    assert_eq!(
        seen.iter().map(|s| s.0).collect::<Vec<_>>(),
        [false, false, true]
    );
    seen
}

#[tokio::test]
async fn every_part_and_the_joints_call_get_the_names_and_are_told_where_they_are() {
    let lock = ("web/yarn.lock".to_string(), String::new());
    let names = LeftOutNames::default().and_unchanged(&[lock], &[]);
    let seen = calls(names).await;
    for (joints, shown, brief) in &seen {
        let shown = shown.as_deref().expect("the names are in the room");
        assert!(shown.contains("web/yarn.lock"), "{shown}");
        assert!(brief.contains(NOT_SHOWN), "{brief}");
        assert!(*joints || *brief == piece_brief(false, true));
    }
}

#[tokio::test]
async fn with_nothing_left_out_no_room_and_no_brief_changes() {
    for (joints, shown, brief) in calls(LeftOutNames::default()).await {
        assert_eq!(shown, None);
        assert!(!brief.contains("not-shown.txt"), "{brief}");
        assert!(joints || brief == PIECE_BRIEF);
    }
}
