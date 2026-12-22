//! UNFINISHED DRAFT (#658), not compiled: no module declares this file yet.
//! The items it uses from `dev_implement_run.rs` still have to be moved in above this code.


/// What reviews a pass once its checks are clean.
pub(crate) struct Reviews {
    /// The reviewer (layer 3), when the project has it on.
    pub(crate) l3: Option<L3ReviewBundle>,
    /// The check that several repositories still agree with each other, when the unit needs it.
    pub(crate) integration: Option<IntegrationGateBundle>,
    /// Every repository of a unit that spans several. Empty for a unit with one repository.
    pub(crate) repo_worktrees: Vec<RepoWorktree>,
}

/// The review step: the reviewer, then the integration gate. `failed` passes were sent back
/// before this one, whatever for: the two share the run's passes, and only the reviewer may add
/// its fix rounds on top of them.
pub(crate) async fn review_pass(
    ctx: &RunContext,
    trail: &RunTrail,
    reviews: &Reviews,
    place: &RepoWorktree,
    failed: usize,
) -> PassVerdict {
    let passes = ctx.budget.passes;
    let now_failed = failed + 1;
    let next_seq = || trail.next_seq();
    match run_l3_if_enabled(
        trail.runs(),
        trail.uow(),
        &ctx.unit,
        &ctx.run_id,
        &next_seq,
        &reviews.l3,
        &place.dir,
        &place.base_commit,
        failed,
    )
    .await
    {
        Some(L3Outcome::ReviewerRequiredButUnavailable(message)) => {
            return PassVerdict::Failed(message)
        }
        Some(L3Outcome::Bounce(reasons)) => {
            let fix_rounds = reviews.l3.as_ref().map_or(0, |b| b.fix_rounds);
            match l3_bounce_next(now_failed, passes, fix_rounds) {
                L3BounceNext::Fail => {
                    return PassVerdict::Failed(format!(
                        "layer-3 reviewer still failing after {now_failed} pass(es): {}",
                        reasons.join("; ")
                    ))
                }
                L3BounceNext::Retry { fix_round: Some(k) } => trail.event(
                    "info",
                    format!("Fix round {k} of {fix_rounds} after a Layer-3 bounce."),
                ),
                L3BounceNext::Retry { fix_round: None } => {}
            }
            return PassVerdict::Revise(format!(
                "Layer-3 code review bounced. Reviewer findings:\n{}",
                reasons.join("\n")
            ));
        }
        Some(L3Outcome::Pass) | None => {}
    }

    // A unit with one repository is a list of one, so both cases take the same path.
    let repositories = if reviews.repo_worktrees.is_empty() {
        std::slice::from_ref(place)
    } else {
        &reviews.repo_worktrees
    };
    match run_multi_repo_integration_gate(
        trail.runs(),
        &ctx.run_id,
        &next_seq,
        &reviews.integration,
        repositories,
        failed,
    )
    .await
    {
        Some(Err(reason)) if now_failed >= passes => PassVerdict::Failed(format!(
            "integration gate still failing after {now_failed} pass(es): {reason}"
        )),
        Some(Err(reason)) => PassVerdict::Revise(format!(
            "Integration gate (R3.e) bounced — contract mismatch:\n{reason}"
        )),
        Some(Ok(())) | None => PassVerdict::Accepted,
    }
}
