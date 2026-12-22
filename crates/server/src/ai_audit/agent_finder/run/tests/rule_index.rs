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
    // Round 2, question 6: the rate the index is judged on, counted for the repository.
    let answers = extras.rule_index_answers.expect("the index was on");
    assert_eq!(answers.not_applicable_from_index, 2, "{answers:?}");
    assert_eq!(answers.not_applicable, 2, "{answers:?}");
    assert!(answers.rules_asked >= 2, "{answers:?}");
    // #1126: no rule file was read, so every rule asked was given without its text.
    assert_eq!(
        answers.rules_text_not_given, answers.rules_asked,
        "{answers:?}"
    );
    // #885: the ledger keeps it in a field of its own beside the finder's coverage, never in the
    // runner notes (a section for spend the ledger cannot count).
    let mut ledger = crate::scan_ledger::ScanLedger::new();
    extras.note_after_rules(&mut ledger, "acme/app");
    let saved = serde_json::to_value(&ledger).unwrap();
    assert_eq!(
        saved["finder_rule_index"],
        json!([{
            "repo": "acme/app",
            "rules_asked": answers.rules_asked,
            "not_applicable": 2,
            "not_applicable_from_index": 2,
            "rules_text_not_given": answers.rules_asked,
        }]),
        "{saved:#}"
    );
    assert!(saved["finder_coverage"].is_array(), "beside the coverage");
    assert!(
        ledger.runner_notes().is_empty(),
        "{:?}",
        ledger.runner_notes()
    );
}

/// With the index off nothing is counted and the ledger gets no rule index line.
#[tokio::test]
async fn with_the_index_off_no_rule_index_figures_are_recorded() {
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
    let (_, _, _, _, _, extras) =
        run_with(&agent, &repo_files(), &rules(), &corpus(), &options()).await;
    assert_eq!(extras.rule_index_answers, None);
    let mut ledger = crate::scan_ledger::ScanLedger::new();
    extras.note_after_rules(&mut ledger, "acme/app");
    assert!(
        !ledger
            .runner_notes()
            .iter()
            .any(|n| n.contains("rule index")),
        "{:?}",
        ledger.runner_notes()
    );
    let saved = serde_json::to_value(&ledger).unwrap();
    assert!(
        saved.get("finder_rule_index").is_none(),
        "no rule index field with the index off: {saved:#}"
    );
}

/// Records what the room held when the run started, then plays the script.
struct RoomSpy {
    inner: ScriptedAgent,
    seen: std::sync::Mutex<Vec<(Vec<String>, String)>>,
    /// The room's lines over the read limit, for each run (see [`Room::long_lines`]).
    long_lines: std::sync::Mutex<Vec<std::collections::BTreeMap<String, Vec<usize>>>>,
}

impl RoomSpy {
    fn new(inner: ScriptedAgent) -> Self {
        Self {
            inner,
            seen: std::sync::Mutex::new(Vec::new()),
            long_lines: std::sync::Mutex::new(Vec::new()),
        }
    }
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
        self.long_lines.lock().unwrap().push(room.long_lines());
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
        let spy = RoomSpy::new(ScriptedAgent::new(good_script(vec![], vec![])));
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

/// #787 round 2, question 2, cockpit: a client engagement on the agent finder with the rule
/// index on is refused by the client lock on the app's scan job (its only audit route since #829),
/// before any repository is read. The same project with the index off passes the lock.
#[tokio::test]
async fn a_client_engagement_refuses_the_rule_index_on_the_audit_job() {
    use crate::AuditJobOptions;
    use crate::AuditReq;
    let req = || AuditReq {
        repos: vec!["acme/never-read".to_string()],
        ..serde_json::from_value(serde_json::json!({ "repos": [] })).unwrap()
    };
    let state = crate::AppState::new(std::sync::Arc::new(crate::InMemoryStoryStore::new()));
    let p = state
        .projects
        .create("Client agent", vec!["acme/never-read".to_string()])
        .unwrap();
    assert!(p.client_engagement, "a new project is a client engagement");
    assert_eq!(
        p.review.finder,
        camerata_api_types::project::ProjectFinder::Agent
    );
    state
        .projects
        .set_backend(&p.id, crate::project::ProjectBackend::Api)
        .unwrap();
    // Set as a project saved by an earlier build, or before it became a client engagement.
    state
        .projects
        .set_review_settings(
            &p.id,
            camerata_api_types::project::ReviewSettings {
                finder_rule_index: true,
                ..p.review.clone()
            },
        )
        .unwrap()
        .unwrap();
    let project = state.projects.get(&p.id).unwrap();
    let controls = req().run_controls_for_project(Some(&project));
    assert_eq!(
        crate::client_lock_refusal_for_scan(
            Some(&project),
            Some("claude-sonnet-5"),
            Some("claude-sonnet-5"),
            false,
            &controls,
        )
        .as_deref(),
        Some(crate::client_lock::RULE_INDEX_REFUSAL)
    );
    let job_id = crate::start_audit_job(&state, req(), AuditJobOptions::default()).await;
    let job = state.jobs.get(&job_id).expect("the job exists");
    assert_eq!(job.status, "failed", "{:?}", job.message);
    assert_eq!(
        job.message.as_deref(),
        Some(crate::client_lock::RULE_INDEX_REFUSAL)
    );
    assert!(job.report.is_none(), "nothing was scanned");
    // With the index off the lock lets the same project through.
    state
        .projects
        .set_review_settings(
            &p.id,
            camerata_api_types::project::ReviewSettings {
                finder_rule_index: false,
                ..project.review.clone()
            },
        )
        .unwrap()
        .unwrap();
    let project = state.projects.get(&p.id).unwrap();
    let controls = req().run_controls_for_project(Some(&project));
    assert_eq!(
        crate::client_lock_refusal_for_scan(
            Some(&project),
            Some("claude-sonnet-5"),
            Some("claude-sonnet-5"),
            false,
            &controls,
        ),
        None
    );
}

/// The brief's two fail-closed rules (#787) through the runner. The agent asks for the text of a
/// rule that is not in the inspection's rules (`OTHER-9`, a file the room does not hold): the
/// piece's notes name the part and the file, so it is reported, never passed over. And the
/// problem the agent then labels and cites with that rule is kept, but no finding cites it: a
/// finding only ever names a rule of the run's own rules.
#[tokio::test]
async fn a_rule_file_the_agent_asks_for_and_cannot_get_is_reported_and_no_finding_cites_it() {
    let mut steps = vec![
        read_all("_camerata/checklist.md", 400),
        read_all("_camerata/rules/OTHER-9.md", 50),
        read_all("_camerata/rules/ARCH-ONE-1.md", 50),
        read_all("_camerata/rules/SEC-TWO-1.md", 50),
    ];
    let mut labelled = problem(1, "src/a.rs", 2, "high", "fn item_2() { run(2); }");
    labelled["label"] = json!("OTHER-9");
    steps.extend(good_script(
        vec![labelled],
        vec![json!({"n": 1, "rule": "OTHER-9"})],
    ));
    let agent = ScriptedAgent::new(steps);
    let (findings, _, _, failed, _, extras) =
        run_with(&agent, &repo_files(), &rules(), &corpus(), &indexed()).await;
    assert!(failed.is_empty(), "{failed:?}");
    let reported: Vec<&String> = extras
        .notes
        .iter()
        .filter(|n| n.contains("_camerata/rules/OTHER-9.md"))
        .collect();
    assert_eq!(reported.len(), 1, "{:?}", extras.notes);
    assert!(
        reported[0].starts_with(REPO),
        "names the part: {}",
        reported[0]
    );
    assert!(
        !reported[0].contains("ARCH-ONE-1") && !reported[0].contains("SEC-TWO-1"),
        "the files it did get are not named: {}",
        reported[0]
    );
    assert!(!findings.is_empty(), "the problem is kept");
    let snapshot = ["ARCH-ONE-1", "SEC-TWO-1"];
    for f in &findings {
        assert!(
            !f.rule_id.eq_ignore_ascii_case("OTHER-9"),
            "a finding cites a rule outside the run's rules: {f:?}"
        );
        assert!(
            snapshot.contains(&f.rule_id.as_str()) || f.rule_id.starts_with("AI-"),
            "{}",
            f.rule_id
        );
        assert!(
            !f.also_matches
                .iter()
                .any(|r| r.eq_ignore_ascii_case("OTHER-9")),
            "{f:?}"
        );
    }
}

/// With every rule file read there is nothing to report: no note names a rule file.
#[tokio::test]
async fn with_every_rule_file_read_no_rule_file_is_reported() {
    let mut steps = vec![
        read_all("_camerata/checklist.md", 400),
        read_all("_camerata/rules/ARCH-ONE-1.md", 50),
        read_all("_camerata/rules/SEC-TWO-1.md", 50),
    ];
    steps.extend(good_script(vec![], vec![]));
    let agent = ScriptedAgent::new(steps);
    let (_, _, _, failed, _, extras) =
        run_with(&agent, &repo_files(), &rules(), &corpus(), &indexed()).await;
    assert!(failed.is_empty(), "{failed:?}");
    assert!(
        !extras.notes.iter().any(|n| n.contains("_camerata/rules/")),
        "{:?}",
        extras.notes
    );
}

/// Round 2, must-fix 2: a rule whose directive is one line longer than the command line Read
/// shows whole (a project's own rule can be). The directive is wrapped onto lines one read shows
/// whole, so the room holds no line of its own files that a read would cut, the rule index stays
/// on and the agent, reading the way the command line transport does, reads every rule file
/// whole: its answers stand on text it saw. No answer is ever accepted against a cut line.
#[tokio::test]
async fn a_directive_longer_than_one_read_line_is_wrapped_and_read_whole_with_the_index_on() {
    let long = format!("Check the caller. {}", "Then check it again. ".repeat(120));
    assert!(long.len() > super::super::super::room::MAX_READ_LINE_CHARS);
    let rules = vec![
        AuditRule::new("ARCH-ONE-1", "Keep one thing in one place."),
        AuditRule::new("SEC-TWO-1", long.clone()),
    ];
    let mut steps = vec![
        read_all("_camerata/checklist.md", 400),
        read_all("_camerata/rules/ARCH-ONE-1.md", 50),
        read_all("_camerata/rules/SEC-TWO-1.md", 50),
    ];
    steps.extend(good_script(vec![], vec![]));
    let spy = RoomSpy::new(ScriptedAgent::new(steps).cutting_long_lines());
    let meter = crate::ai_audit::UsageMeter::with_controls(RunControls::default());
    let (_, _, _, failed, _, extras) = find_repo(
        &spy,
        REPO,
        &repo_files(),
        &rules,
        &corpus(),
        &RunControls::default(),
        &indexed(),
        Some(&meter),
    )
    .await
    .expect("the finder returns a result");
    let long_lines = spy.long_lines.lock().unwrap().clone();
    assert_eq!(long_lines.len(), 1, "one piece");
    assert!(
        !long_lines[0].keys().any(|p| p.starts_with("_camerata/")),
        "a room file holds a line one read would cut: {:?}",
        long_lines[0]
    );
    let seen = spy.seen.lock().unwrap().clone();
    let (rule_files, _) = &seen[0];
    assert!(
        rule_files.contains(&"_camerata/rules/SEC-TWO-1.md".to_string()),
        "the rule index stays on: {rule_files:?}"
    );
    assert!(failed.is_empty(), "{failed:?}");
    assert!(
        extras.partial_rules.is_empty(),
        "every answer stands on a rule file read whole: {:?}",
        extras.partial_rules
    );
    assert!(
        spy.inner.messages().is_empty(),
        "no rule is asked for again"
    );
    let notes = meter.notes();
    assert!(
        !notes.iter().any(|n| n.contains("whole checklist")),
        "{notes:?}"
    );
}
