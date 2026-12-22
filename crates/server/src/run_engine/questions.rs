//! UNFINISHED DRAFT (#658), not compiled: no module declares this file yet.
//! The items it uses from `dev_implement_run.rs` still have to be moved in above this code.


/// Where a run's questions for a human go, and what it needs to ask them.
pub(crate) struct Desk {
    /// Every selected rule whose selected option asks for an escalation. The agent names a rule;
    /// how it is handled comes from here, so an agent cannot downgrade a hard pause.
    pub(crate) in_scope: Vec<EscalationInScope>,
    /// The active escalation of the rule against edited tests, or `None` when the project's
    /// selected option allows them.
    pub(crate) test_tamper: Option<camerata_rules::EscalationSpec>,
    pub(crate) escalations: crate::escalation::EscalationStore,
    pub(crate) checkpoints: crate::checkpoint::CheckpointStore,
    pub(crate) projects: crate::project::ProjectStore,
    pub(crate) project_id: Option<String>,
    /// The readable audit trail. `None` in tests or when it could not be opened.
    pub(crate) governance_log: Option<Arc<camerata_persistence::GovernanceLog>>,
}

/// Whether the run goes on after a question was looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Raised {
    GoOn,
    /// The run is parked on a review question, with a checkpoint to resume from.
    Parked,
}

/// Add what the agent proposed with `propose_memory` to the project as PROPOSED entries for a
/// human to curate (#112), and clear the file so the next pass does not read it again.
pub(crate) fn save_memory_proposals(ctx: &RunContext, desk: &Desk, session_dir: &Path) {
    let Some(project_id) = &desk.project_id else {
        return;
    };
    let proposals = read_memory_proposals(session_dir);
    if proposals.is_empty() {
        return;
    }
    let _ = std::fs::remove_file(session_dir.join("memory-proposals.jsonl"));
    let _ = desk.projects.update(project_id, |p| {
        for proposal in proposals.iter().filter(|pr| !pr.text.trim().is_empty()) {
            let id = p.next_memory_id();
            p.memory.push(crate::project::MemoryEntry {
                id,
                kind: memory_kind_from_str(&proposal.kind),
                text: proposal.text.trim().to_string(),
                source: format!("agent:{}", ctx.unit),
                status: crate::project::MemoryStatus::Proposed,
                created: chrono::Utc::now().to_rfc3339(),
            });
        }
    });
}

/// A question that parks a run.
struct Question {
    ask: crate::escalation::RaiseEscalationReq,
    raised_by: &'static str,
    /// The checkpoint's reason, which a resume tells the agent.
    pause_reason: String,
    rule: String,
    layer: &'static str,
}

/// Park the run on `question`: raise it for the unit, save where the run stopped and link the
/// two. The worktree stays as it is; answering the question resumes the run from there. A run
/// that meets a question still open reuses it and its checkpoint.
fn park(
    ctx: &RunContext,
    trail: &RunTrail,
    desk: &Desk,
    place: &RepoWorktree,
    failed: usize,
    question: Question,
    say: impl FnOnce(&str) -> String,
) -> Raised {
    let esc = desk
        .escalations
        .raise_deduped(question.ask, question.raised_by);
    if esc.checkpoint_id.is_none() {
        let checkpoint = desk.checkpoints.create(crate::checkpoint::NewCheckpoint {
            story_id: ctx.unit.clone(),
            run_id: ctx.run_id.clone(),
            escalation_id: esc.id.clone(),
            pause_reason: question.pause_reason,
            repo: place.repo.clone(),
            branch: place.branch.clone(),
            worktree_dir: place.dir.to_string_lossy().to_string(),
            base_commit: place.base_commit.clone(),
            iteration: failed,
            max_iterations: ctx.budget.passes,
            model: ctx.model.clone(),
            project_id: None,
        });
        desk.escalations.set_checkpoint(&esc.id, &checkpoint.id);
    }
    let detail = say(&esc.id);
    trail.push(
        question.layer,
        "paused",
        Some(&question.rule),
        detail.clone(),
    );
    trail.history(&detail);
    trail.park_for_review();
    Raised::Parked
}

/// Act on what the agent raised with `raise_escalation` in its last pass. A soft flag is logged
/// and the run goes on; a hard pause parks it. A rule that is not in scope is a hard pause.
pub(crate) async fn take_raised_escalation(
    ctx: &RunContext,
    trail: &RunTrail,
    tools: &LoopTools<'_>,
    failed: usize,
) -> Raised {
    let desk = tools.desk;
    let Some(req) = read_first_escalation_request(tools.session_dir) else {
        return Raised::GoOn;
    };
    let severity = desk
        .in_scope
        .iter()
        .find(|e| e.rule_id == req.rule_id)
        .map_or(EscalationSeverity::HardPause, |e| e.severity);
    let label = match severity {
        EscalationSeverity::SoftFlag => "soft-flag",
        EscalationSeverity::HardPause => "hard-pause",
    };
    let (rule, what) = (&req.rule_id, &req.condition_met);
    if severity == EscalationSeverity::SoftFlag {
        let flag = format!(
            "SOFT-FLAG {rule}: {what}. {} Logged; the run continues.",
            req.justification
        );
        trail.push("escalation", "soft-flag", Some(rule), flag.clone());
        trail.history(&flag);
    }
    // Phase H2: the agent's own reasoning is the durable value of this record, whatever the
    // human later decides.
    record_escalation_raised(&desk.governance_log, &ctx.run_id, &ctx.unit, &req, label).await;
    if severity == EscalationSeverity::SoftFlag {
        // Cleared, so the next pass does not raise the same flag again.
        let _ = std::fs::remove_file(tools.session_dir.join("escalation-requests.jsonl"));
        return Raised::GoOn;
    }

    let (unit, branch) = (&ctx.unit, &tools.place.branch);
    let just = if req.justification.trim().is_empty() {
        "(none given)"
    } else {
        req.justification.as_str()
    };
    let ask = crate::escalation::RaiseEscalationReq {
        subject_kind: crate::escalation::SubjectKind::Uow,
        checkpoint_id: None,
        routine_id: unit.clone(),
        reason: format!("{rule}: {what}"),
        stopped_for: format!(
            "The implementer raised an escalation for rule `{rule}` on story \
             `{unit}` (branch `{branch}`). What met the condition: \
             {what}. The agent's justification: {just}. Approve to resume from \
             here, Amend to redirect, or Reject to revert and stop."
        ),
        suggestions: vec![
            "Approve to authorize and resume the run from where it stopped.".to_string(),
            "Amend to give a corrected directive, then resume.".to_string(),
            "Reject to revert the agent's work and stop.".to_string(),
        ],
        raw_context: format!("rule={rule}; story_id={unit}; branch={branch}"),
    };
    park(
        ctx,
        trail,
        desk,
        tools.place,
        failed,
        Question {
            ask,
            raised_by: "dev-implement raise_escalation",
            pause_reason: format!("rule-escalation:{rule}"),
            rule: rule.clone(),
            layer: "escalation",
        },
        |question| {
            format!(
                "PAUSED for human review: the implementer raised `{rule}` — {what}. Not \
                 committed; the worktree is intact and review escalation ({question}) is \
                 open. Resolve it to resume."
            )
        },
    )
}

/// The rule against edited tests.
const TEST_TAMPER_RULE: &str = "AGENTIC-NO-TEST-TAMPER-1";

/// Look for existing tests the run changed or deleted, before the commit. An agent must not
/// rewrite the test that caught its broken code; adding tests is always allowed. This is the
/// mechanical check behind [`TEST_TAMPER_RULE`]: it runs only when the project's selected option
/// for that rule asks for an escalation, which also says whether a finding parks the run or is
/// only logged.
pub(crate) async fn guard_existing_tests(
    ctx: &RunContext,
    trail: &RunTrail,
    desk: &Desk,
    place: &RepoWorktree,
    failed: usize,
) -> Raised {
    const GUARD: &str = "test-tamper-guard";
    let Some(spec) = &desk.test_tamper else {
        return Raised::GoOn;
    };
    let diff = worktree_diff_from_base(&place.dir, &place.base_commit).await;
    let findings = crate::test_tamper::detect_test_tampering(&diff);
    if findings.is_empty() {
        // Logged too, so a clean run shows that the guard looked.
        trail.push(
            GUARD,
            "pass",
            Some(TEST_TAMPER_RULE),
            format!("{TEST_TAMPER_RULE}: no existing tests modified or deleted."),
        );
        return Raised::GoOn;
    }
    // For example "tests/a.rs (modified)".
    let listed = findings
        .iter()
        .map(|f| {
            let kind = match f.kind {
                crate::test_tamper::TamperKind::Modified => "modified",
                crate::test_tamper::TamperKind::Deleted => "deleted",
            };
            format!("{} ({kind})", f.file)
        })
        .collect::<Vec<_>>()
        .join(", ");
    let condition = &spec.condition;
    trail.push(
        GUARD,
        "fail",
        Some(TEST_TAMPER_RULE),
        format!("{TEST_TAMPER_RULE}: {condition} — {listed}"),
    );
    if spec.severity == EscalationSeverity::SoftFlag {
        let flag = format!(
            "SOFT-FLAG {TEST_TAMPER_RULE}: {condition} — {listed}. Logged for review; the \
             run continues (the selected option is advisory, not a hard pause)."
        );
        trail.push(GUARD, "soft-flag", Some(TEST_TAMPER_RULE), flag.clone());
        trail.history(&flag);
        return Raised::GoOn;
    }

    let (unit, branch) = (&ctx.unit, &place.branch);
    let ask = crate::escalation::RaiseEscalationReq {
        subject_kind: crate::escalation::SubjectKind::Uow,
        checkpoint_id: None,
        routine_id: unit.clone(),
        reason: format!("{TEST_TAMPER_RULE} — {condition}"),
        stopped_for: format!(
            "An agent must not modify or delete existing tests without human \
             review (the cheapest way to make a failing suite go green is to edit \
             the test that caught the broken code). The implementation for story \
             `{unit}` on `{branch}` changed these existing test(s): \
             {listed}. Confirm the test edits are legitimate (a real refactor, not \
             masking broken code) before this proceeds. Adding new tests is always \
             allowed — only edits/deletions of existing tests are blocked."
        ),
        suggestions: vec![
            "Review the test diff: is each change a legitimate refactor, or does \
             it weaken the assertion that was catching a real failure?"
                .to_string(),
            "If legitimate, Approve to resume the run from where it stopped.".to_string(),
            "If the agent edited a test to mask broken code, Reject to revert and \
             stop."
                .to_string(),
        ],
        raw_context: format!("story_id={unit}; branch={branch}; tampered={listed}"),
    };
    park(
        ctx,
        trail,
        desk,
        place,
        failed,
        Question {
            ask,
            raised_by: "dev-implement test-tamper guard",
            pause_reason: "test-tamper".to_string(),
            rule: TEST_TAMPER_RULE.to_string(),
            layer: "dev-implement",
        },
        |question| {
            format!(
                "PAUSED for human review by {TEST_TAMPER_RULE}: existing test(s) \
                 modified/deleted — {listed}. Not committed; the worktree is left intact \
                 and a review escalation ({question}) is open. Resolve it to resume from \
                 where the run stopped."
            )
        },
    )
}
