//! #787: the rule index through the runner. With the setting on, the room holds the index and one
//! file per routed rule; an answer for a rule whose file was never read is refused and the
//! missing-rules turn asks for it, naming the file to open.

use super::*;

fn indexed() -> FinderOptions {
    FinderOptions {
        rule_index: true,
        ..options()
    }
}

/// Both rules answered clean, with only ARCH-ONE-1's rule file read.
fn first_script() -> Vec<ScriptStep> {
    let mut steps = vec![
        read_all("_camerata/checklist.md", 400),
        read_all("_camerata/rules/ARCH-ONE-1.md", 50),
    ];
    steps.extend(good_script(vec![], vec![]));
    steps
}

#[tokio::test]
async fn an_answer_for_a_rule_whose_file_was_never_read_is_refused_and_asked_for_again() {
    let agent = ScriptedAgent::new(first_script()).with_follow_up(
        vec![
            read_all("_camerata/rules/SEC-TWO-1.md", 50),
            out(
                "checklist.json",
                &json!({"answers": [answer_clean("SEC-TWO-1", "src/b.rs", 2)]}),
            ),
        ],
        AgentStop::Finished,
    );
    let (_, _, _, failed, _, extras) =
        run_with(&agent, &repo_files(), &rules(), &corpus(), &indexed()).await;
    let sent = agent.messages();
    assert_eq!(sent.len(), 1, "one follow-up: {sent:?}");
    assert!(
        sent[0].contains("_camerata/rules/SEC-TWO-1.md"),
        "the follow-up names the file to open: {}",
        sent[0]
    );
    assert!(
        !sent[0].contains("ARCH-ONE-1"),
        "the rule whose file was read is not asked again: {}",
        sent[0]
    );
    assert!(failed.is_empty(), "{failed:?}");
    assert!(
        extras.partial_rules.is_empty(),
        "{:?}",
        extras.partial_rules
    );
}

#[tokio::test]
async fn a_rule_still_unread_after_the_follow_up_stays_not_completed() {
    // The follow-up answers again without opening the rule's file.
    let agent = ScriptedAgent::new(first_script()).with_follow_up(
        vec![out(
            "checklist.json",
            &json!({"answers": [answer_clean("SEC-TWO-1", "src/b.rs", 2)]}),
        )],
        AgentStop::Finished,
    );
    let (_, _, _, failed, _, extras) =
        run_with(&agent, &repo_files(), &rules(), &corpus(), &indexed()).await;
    assert_eq!(agent.messages().len(), 1, "asked once, not again");
    assert_eq!(failed.len(), 1, "{failed:?}");
    assert!(
        failed[0].reason.contains("SEC-TWO-1"),
        "{}",
        failed[0].reason
    );
    assert!(extras
        .partial_rules
        .iter()
        .any(|p| p.rule_id == "SEC-TWO-1" && p.unit == REPO));
    assert!(!extras
        .partial_rules
        .iter()
        .any(|p| p.rule_id == "ARCH-ONE-1"));
}

#[tokio::test]
async fn a_not_applicable_answer_from_the_index_alone_needs_no_follow_up() {
    let mut steps = vec![read_all("_camerata/checklist.md", 400)];
    steps.extend(full_script(
        &[("src/a.rs", 6), ("src/b.rs", 4)],
        vec![],
        vec![],
        vec![
            json!({"rule": "ARCH-ONE-1", "answer": "not_applicable",
                   "reason": "This part has no data access."}),
            json!({"rule": "SEC-TWO-1", "answer": "not_applicable",
                   "reason": "This part has no entry point."}),
        ],
    ));
    let agent = ScriptedAgent::new(steps);
    let (_, _, _, failed, _, extras) =
        run_with(&agent, &repo_files(), &rules(), &corpus(), &indexed()).await;
    assert!(agent.messages().is_empty(), "{:?}", agent.messages());
    assert!(failed.is_empty(), "{failed:?}");
    assert!(extras.partial_rules.is_empty());
    assert!(extras
        .not_applicable_rules
        .contains(&"SEC-TWO-1".to_string()));
}

/// Records what the room held when the run started, then plays the script.
struct RoomSpy {
    inner: ScriptedAgent,
    seen: std::sync::Mutex<Vec<(Vec<String>, String)>>,
}

#[async_trait::async_trait]
impl PieceAgent for RoomSpy {
    async fn run(
        &self,
        room: &Room,
        brief: &str,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        let checklist = room
            .read_plain("_camerata/checklist.md", 1, usize::MAX)
            .map(|r| r.text)
            .unwrap_or_default();
        self.seen
            .lock()
            .unwrap()
            .push((room.rule_files().to_vec(), checklist));
        self.inner.run(room, brief, limits).await
    }

    async fn follow_up(
        &self,
        room: &Room,
        prior: &AgentRun,
        turn: &FollowUp,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        self.inner.follow_up(room, prior, turn, limits).await
    }

    fn release(&self, handle: &super::super::super::ConversationHandle) {
        self.inner.release(handle);
    }
}

#[tokio::test]
async fn the_room_holds_the_index_and_one_file_per_rule_only_with_the_setting_on() {
    for on in [false, true] {
        let spy = RoomSpy {
            inner: ScriptedAgent::new(good_script(vec![], vec![])),
            seen: std::sync::Mutex::new(Vec::new()),
        };
        let opts = FinderOptions {
            rule_index: on,
            ..options()
        };
        run_with(&spy, &repo_files(), &rules(), &corpus(), &opts).await;
        let seen = spy.seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 1, "one piece");
        let (rule_files, checklist) = &seen[0];
        if on {
            assert_eq!(
                rule_files,
                &[
                    "_camerata/rules/ARCH-ONE-1.md".to_string(),
                    "_camerata/rules/SEC-TWO-1.md".to_string()
                ]
            );
            assert!(
                checklist.contains("_camerata/rules/SEC-TWO-1.md"),
                "{checklist}"
            );
            assert!(
                !checklist.contains("Check the caller."),
                "the directive is in the rule's file, not the index: {checklist}"
            );
        } else {
            assert!(rule_files.is_empty(), "{rule_files:?}");
            assert!(
                checklist.contains("Directive: Check the caller."),
                "{checklist}"
            );
            assert!(!checklist.contains("_camerata/rules/"), "{checklist}");
        }
    }
}
