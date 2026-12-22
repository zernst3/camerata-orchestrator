//! The local commit step: the server commits an agent's work. The agent never commits, and this
//! step never pushes.

use std::path::Path;

use camerata_checks::vcs_action::ProcessRuleConfig;

use super::trail::RunTrail;

/// How the commit is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CommitHow {
    /// Stage and commit everything the agent changed.
    Everything,
    /// Complete the merge that is under way.
    CompleteMerge,
}

/// The commit a run asks for.
pub(crate) struct LocalCommit<'a> {
    pub(crate) how: CommitHow,
    /// The project's process rules, which the message must follow.
    pub(crate) rules: &'a ProcessRuleConfig,
    /// The conventional commit type (`feat`, `fix`, `chore`).
    pub(crate) kind: &'a str,
    pub(crate) summary: String,
}

/// Why nothing was committed. Each run kind words the failure in its own sentence.
#[derive(Debug)]
pub(crate) enum CommitError {
    /// The project's process rules refuse the message the server wrote. Fail closed: that is a
    /// defect in the message, not a reason to commit past the rules.
    Rules(String),
    Git(String),
}

/// Commit in `dir` with a message written to pass the project's process rules, referring to the
/// unit. Returns what git printed.
pub(crate) async fn commit_locally(
    trail: &RunTrail,
    unit: &str,
    dir: &Path,
    commit: LocalCommit<'_>,
) -> Result<String, CommitError> {
    // A native unit's reference is `uow-<n>`, never a bare `#<n>`, which GitHub links to an
    // unrelated issue or pull request. The same rules gate the message written for it.
    let unit = trail.uow().get_or_default(unit);
    let rules = crate::vcs_choke::config_for_unit(commit.rules, &unit);
    let message = crate::vcs_choke::compliant_machine_commit_message(
        &rules,
        commit.kind,
        &commit.summary,
        &unit.commit_reference(),
    );
    crate::vcs_choke::gated_commit(&rules, &message)
        .map_err(|e| CommitError::Rules(e.to_string()))?;
    match commit.how {
        CommitHow::Everything => crate::workspace::commit_all(dir, &message).await,
        CommitHow::CompleteMerge => {
            crate::workspace::commit_merge_with_message(dir, &message).await
        }
    }
    .map_err(|e| CommitError::Git(e.to_string()))
}
