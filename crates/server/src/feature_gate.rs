//! Switching a part off on the server: one table and one layer.
//!
//! [`ROUTE_TABLE`] gives every address of the router either to version 1 or to exactly one
//! [`Feature`]. [`gate`] is layered over the whole router: an address of a switched-off part
//! answers `403` with [`SWITCHED_OFF_SENTENCE`] before any other handler code runs, whatever the
//! method. An address that is not in the table is refused too, so a new route must be decided on
//! (a test compares the table with the router).

use axum::extract::{MatchedPath, Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

pub use camerata_api_types::features::{
    is_proposed_integration_contract, Feature, SWITCHED_OFF_SENTENCE,
};

use crate::feature_flags::FeatureFlags;

/// The status of every refusal.
pub const SWITCHED_OFF_STATUS: StatusCode = StatusCode::FORBIDDEN;

/// The `refused` value in the refusal body.
pub const REFUSED: &str = "feature_off";

/// Which part an address belongs to. An address shared between version 1 and a part that is off
/// is version 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// Always on.
    V1,
    /// On only when the feature is switched on.
    Off(Feature),
}

/// The refusal body and status.
pub fn refusal() -> Response {
    (
        SWITCHED_OFF_STATUS,
        axum::Json(serde_json::json!({
            "ok": false,
            "refused": REFUSED,
            "message": SWITCHED_OFF_SENTENCE,
            "error": SWITCHED_OFF_SENTENCE,
        })),
    )
        .into_response()
}

/// The part `path` (a route pattern) belongs to, or `None` when nobody decided.
pub fn part_of(path: &str) -> Option<Part> {
    ROUTE_TABLE
        .iter()
        .find(|(route, _)| *route == path)
        .map(|(_, part)| *part)
}

/// What the chat assistant is told about the parts that are off, or `None` when all are on. The
/// comparisons of two ends of an app (#1776, #1808) are steps of an inspection and
/// nothing a user opens, and nothing opens the inspection of changed code (#264) or the one after
/// the fixes (#394) yet, so the assistant is told nothing about them and its text stays as it was.
pub fn assistant_note(flags: &FeatureFlags) -> Option<String> {
    let off: Vec<String> = Feature::ALL
        .into_iter()
        // Not parts of the app. The languages have a sentence of their own, below.
        .filter(|f| !f.is_step_of_an_inspection())
        .filter(|f| !flags.is_on(*f))
        .map(|f| f.name().replace('_', " "))
        .collect();
    let parts = (!off.is_empty()).then(|| {
        format!(
            "These parts of Camerata are switched off in this version: {}. Do not offer them, \
             and do not tell the user to open or use them.",
            off.join(", ")
        )
    });
    let parking = flags.language_parking();
    let names: Vec<&str> = parking.languages().iter().map(|l| l.name).collect();
    let languages = (!names.is_empty()).then(|| {
        format!(
            "In this version an inspection does not apply the rules written for these languages: \
             {}. Code in them is still read under the general and the security rules. Do not \
             suggest adding a rule written for one of them.",
            names.join(", ")
        )
    });
    let note: Vec<String> = parts.into_iter().chain(languages).collect();
    (!note.is_empty()).then(|| note.join(" "))
}

/// Take the proposed cross-repository integration contract off `report`, a copy that is about to
/// be answered, while governed development, whose gate it feeds, is off.
pub(crate) fn withhold_integration_contract(
    flags: &FeatureFlags,
    report: &mut crate::onboard::ScanReport,
) {
    if !flags.is_on(Feature::GovernedDevelopment) {
        report
            .proposed_rules
            .retain(|r| !is_proposed_integration_contract(&r.id, &r.scope));
    }
}

/// The layer. A request that matched no route passes on to the router's own `404`.
pub(crate) async fn gate(
    State(flags): State<FeatureFlags>,
    matched: Option<MatchedPath>,
    request: Request,
    next: Next,
) -> Response {
    let open = match matched.as_ref().map(|m| part_of(m.as_str())) {
        None | Some(Some(Part::V1)) => true,
        Some(Some(Part::Off(feature))) => flags.is_on(feature),
        Some(None) => false,
    };
    if open {
        next.run(request).await
    } else {
        refusal()
    }
}

/// Every address of the router. The counts per part are printed by the completeness test.
pub const ROUTE_TABLE: &[(&str, Part)] = &[
    ("/api/health", Part::V1),
    ("/api/rules", Part::V1),
    ("/api/corpus-rules", Part::V1),
    ("/api/projects", Part::V1),
    ("/api/projects/import", Part::V1),
    ("/api/projects/active", Part::V1),
    // How far each project's inspections have come, for the Projects home.
    ("/api/projects/inspections", Part::V1),
    ("/api/projects/:id/export", Part::V1),
    ("/api/projects/:id", Part::V1),
    ("/api/projects/:id/ruleset", Part::V1),
    ("/api/projects/:id/reconcile", Part::V1),
    ("/api/projects/:id/custom", Part::V1),
    ("/api/projects/:id/custom/delete", Part::V1),
    ("/api/projects/:id/tier-map", Part::V1),
    ("/api/projects/:id/product-brief", Part::V1),
    ("/api/projects/:id/client-name", Part::V1),
    ("/api/projects/:id/operating-principles", Part::V1),
    ("/api/projects/:id/memory", Part::V1),
    ("/api/projects/:id/memory/:eid", Part::V1),
    ("/api/projects/:id/step-models", Part::V1),
    ("/api/projects/:id/backend", Part::V1),
    ("/api/projects/:id/client-engagement", Part::V1),
    ("/api/projects/:id/scan-exclusions", Part::V1),
    ("/api/projects/:id/scan-exclusions/add", Part::V1),
    ("/api/projects/:id/scan-exclusions/remove", Part::V1),
    ("/api/projects/:id/limits", Part::V1),
    ("/api/projects/:id/rescan-alternatives", Part::V1),
    ("/api/projects/:id/accept-alternatives", Part::V1),
    ("/api/projects/:id/model-profile/preview", Part::V1),
    ("/api/projects/:id/model-profile", Part::V1),
    ("/api/provider", Part::V1),
    ("/api/connections", Part::V1),
    ("/api/notifications", Part::V1),
    ("/api/onboard/scan", Part::V1),
    ("/api/onboard/audit/start", Part::V1),
    ("/api/onboard/preflight", Part::V1),
    ("/api/onboard/plan", Part::V1),
    ("/api/onboard/audit/job/:id", Part::V1),
    ("/api/onboard/audit/job/:id/cancel", Part::V1),
    ("/api/inspections", Part::V1),
    ("/api/projects/:id/decisions", Part::V1),
    ("/api/projects/:id/decisions/:decision_id/revoke", Part::V1),
    (
        "/api/projects/:id/decisions/:decision_id/apply-to-kept",
        Part::V1,
    ),
    ("/api/projects/:id/standards", Part::V1),
    ("/api/projects/:id/standards/:ruling_id/revoke", Part::V1),
    (
        "/api/projects/:id/decisions/:decision_id/needed-me",
        Part::V1,
    ),
    (
        "/api/projects/:id/decisions/:decision_id/client-ack",
        Part::V1,
    ),
    ("/api/projects/:id/edits", Part::V1),
    ("/api/projects/:id/client-texts", Part::V1),
    ("/api/projects/:id/edits/split", Part::V1),
    ("/api/projects/:id/edits/group-severity", Part::V1),
    ("/api/projects/:id/edits/groups/:group_id/discard", Part::V1),
    ("/api/projects/:id/edits/:edit_id/reapply", Part::V1),
    ("/api/projects/:id/edits/:edit_id/discard", Part::V1),
    ("/api/projects/:id/checks", Part::V1),
    ("/api/projects/:id/checks/answer", Part::V1),
    ("/api/projects/:id/checks/undo", Part::V1),
    ("/api/projects/:id/checks/finish", Part::V1),
    ("/api/projects/:id/checks/use-again", Part::V1),
    ("/api/projects/:id/added-findings", Part::V1),
    ("/api/projects/:id/merge", Part::V1),
    ("/api/projects/:id/reviewed-report", Part::V1),
    ("/api/inspections/:id/delete-source", Part::V1),
    ("/api/inspections/outside", Part::V1),
    // Every inspection of the project, the earlier ones included.
    ("/api/projects/:id/inspection-history", Part::V1),
    ("/api/inspections/:id/import", Part::V1),
    ("/api/inspections/:id/figures", Part::V1),
    (
        "/api/projects/:id/inspections/:inspection/after-fixes",
        Part::Off(Feature::InspectionAfterFixes),
    ),
    (
        "/api/projects/:id/inspections/:inspection/after-fixes/review",
        Part::Off(Feature::InspectionAfterFixes),
    ),
    (
        "/api/projects/:id/inspections/:inspection/after-fixes/report",
        Part::Off(Feature::InspectionAfterFixes),
    ),
    ("/api/inspections/:id/plan", Part::V1),
    ("/api/inspections/:id/resume", Part::V1),
    ("/api/inspections/:id/restart", Part::V1),
    ("/api/runs/:id/plan", Part::V1),
    ("/api/runs/:id/resume", Part::V1),
    ("/api/runs/:id/agents", Part::V1),
    ("/api/onboard/finding-context", Part::V1),
    ("/api/onboard/finding-context/batch", Part::V1),
    ("/api/onboard/source-file", Part::V1),
    ("/api/onboard/symbol-refs", Part::V1),
    ("/api/onboard/finding-fix", Part::V1),
    ("/api/git/detect-repo", Part::V1),
    // Adding a repository by its GitHub address: it clones, it writes nothing to GitHub.
    ("/api/git/clone", Part::V1),
    ("/api/git/clone/:id", Part::V1),
    ("/api/onboard/draft", Part::V1),
    ("/api/onboard/draft/clear", Part::V1),
    ("/api/projects/:id/repo-health", Part::V1),
    ("/api/repo-path", Part::V1),
    ("/api/onboard/complete", Part::V1),
    ("/api/projects/:id/suppressions", Part::V1),
    ("/api/chat", Part::V1),
    ("/api/usage", Part::V1),
    ("/api/models", Part::V1),
    ("/api/models/registry", Part::V1),
    ("/api/models/registry/refresh", Part::V1),
    ("/api/models/registry/refresh/anthropic", Part::V1),
    ("/api/models/providers", Part::V1),
    ("/api/settings", Part::V1),
    ("/api/settings/workspace", Part::V1),
    ("/api/settings/chat-model", Part::V1),
    ("/api/settings/chat-backend", Part::V1),
    ("/api/settings/chat-input-cap", Part::V1),
    ("/api/settings/chat-context-budget", Part::V1),
    ("/api/settings/chat-router-model", Part::V1),
    ("/api/settings/provider-policy", Part::V1),
    ("/api/projects/:id/checkout", Part::V1),
    ("/api/projects/:id/readiness", Part::V1),
    ("/api/projects/:id/source", Part::V1),
    ("/api/projects/:id/source/records", Part::V1),
    ("/api/projects/:id/source/records/:record_id/text", Part::V1),
    ("/api/projects/:id/repos/:repo/source/remote", Part::V1),
    ("/api/projects/:id/repos/:repo/source/refetch", Part::V1),
    ("/api/projects/:id/repos/:repo/rescan-changes", Part::V1),
    (
        "/api/projects/:id/repos/:repo/source/delete-preview",
        Part::V1,
    ),
    ("/api/projects/:id/repos/:repo/source/delete", Part::V1),
    ("/api/projects/:id/delete-all-preview", Part::V1),
    ("/api/projects/:id/delete-all", Part::V1),
    ("/api/projects/:id/repos/:repo/link", Part::V1),
    ("/api/projects/:id/reset-onboarding", Part::V1),
    ("/api/projects/:id/git/branches", Part::V1),
    // Choosing the branch to inspect. Creating one is refused in the handler while
    // `repo_git_writes` is off.
    ("/api/projects/:id/git/checkout", Part::V1),
    ("/api/projects/:id/git/log", Part::V1),
    ("/api/projects/:id/git/status", Part::V1),
    ("/api/projects/:id/git/pull", Part::V1),
    ("/api/projects/:id/git/fetch", Part::V1),
    ("/api/terminal/ws", Part::V1),
    ("/api/projects/active/context", Part::V1),
    ("/api/projects/:id/chat/finding", Part::V1),
    ("/api/projects/:id/chat/look-up", Part::V1),
    ("/api/projects/:id/chats", Part::V1),
    ("/api/projects/:id/chats/open", Part::V1),
    ("/api/projects/:id/chats/ask", Part::V1),
    ("/api/projects/:id/chats/:chat_id/answer", Part::V1),
    ("/api/projects/:id/chats/:chat_id/delete", Part::V1),
    ("/api/feature-flags", Part::V1),
    ("/api/development/context", Part::V1),
    ("/api/updates/check", Part::V1),
    ("/api/projects/:id/rules/:rule_id", Part::V1),
    ("/api/projects/:id/repos/:repo/rules/:rule_id", Part::V1),
    ("/api/projects/:id/key-value-check", Part::V1),
    ("/api/projects/:id/audit-report", Part::V1),
    ("/api/projects/:id/product-export", Part::V1),
    ("/api/projects/:id/product-export/progress", Part::V1),
    ("/api/credentials", Part::V1),
    ("/api/credentials/:name", Part::V1),
    ("/api/projects/:id/review", Part::V1),
    ("/api/projects/:id/review/tree", Part::V1),
    ("/api/projects/:id/review/sites", Part::V1),
    ("/api/projects/:id/review/queue", Part::V1),
    ("/api/projects/:id/review/engine-check", Part::V1),
    ("/api/projects/:id/review/engine-check/:key", Part::V1),
    ("/api/projects/:id/review/export-gate", Part::V1),
    ("/api/projects/:id/review/framework-references", Part::V1),
    ("/api/projects/:id/review/settings", Part::V1),
    ("/api/projects/:id/escalation-budget/preview", Part::V1),
    ("/api/projects/:id/escalation-budget", Part::V1),
    ("/api/projects/:id/sample-size", Part::V1),
    ("/api/projects/:id/rewrite-advisory", Part::V1),
    ("/api/inspections/:id/diagnostic-bundle", Part::V1),
    ("/api/runs/:id/diagnostic-bundle", Part::V1),
    ("/api/tools/:tool/reinstall", Part::V1),
    (
        concat!(
            "/api/projects/:id/",
            camerata_api_types::pkg_triage_log_file!()
        ),
        Part::V1,
    ),
    ("/api/stories", Part::Off(Feature::GovernedDevelopment)),
    (
        "/api/stories/:id/run",
        Part::Off(Feature::GovernedDevelopment),
    ),
    ("/api/runs/:id", Part::Off(Feature::GovernedDevelopment)),
    (
        "/api/runs/:id/cancel",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/runs/:id/provenance",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/runs/:id/sign-off",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/runs/:id/events",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/governance/events",
        Part::Off(Feature::GovernedDevelopment),
    ),
    ("/api/feedback", Part::Off(Feature::GovernedDevelopment)),
    (
        "/api/projects/:id/feedback",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/feedback/recent",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/feedback/:id/status",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/stories/:id/clarifications",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/clarifications/:cid/answer",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/clarifications",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/stories/adopt",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/github/issues",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/stories/adopt-issue",
        Part::Off(Feature::GovernedDevelopment),
    ),
    ("/api/gate-probe", Part::Off(Feature::GovernedDevelopment)),
    (
        "/api/onboard/ticket",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/stories/:id/clarify/suggest",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/stories/:id/decompose",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/stories/:id/decompose/commit",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/stories/:id/children",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/projects/:id/l3-review",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/projects/:id/stall-thresholds",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/orchestrator/message",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/workitems/pull",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/workitems/refresh",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/workitems/comment",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/workitems/comments",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/workitems/assignees",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/workitems/assign",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/workitems/updated-check",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/workitems/set-parent",
        Part::Off(Feature::GovernedDevelopment),
    ),
    ("/api/me", Part::Off(Feature::GovernedDevelopment)),
    ("/api/uows", Part::Off(Feature::GovernedDevelopment)),
    (
        "/api/uow/from-workitem",
        Part::Off(Feature::GovernedDevelopment),
    ),
    ("/api/uow/blank", Part::Off(Feature::GovernedDevelopment)),
    ("/api/uow/native", Part::Off(Feature::GovernedDevelopment)),
    (
        "/api/uow/:story_id/author",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/uow/:story_id/attachments",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/uow/:story_id/attachments/:name",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/uow/:story_id/diagram",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/uow/:story_id/set-draft-parent",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/uow/:story_id/publish",
        Part::Off(Feature::GovernedDevelopment),
    ),
    ("/api/uow", Part::Off(Feature::GovernedDevelopment)),
    (
        "/api/uow/:story_id",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/uow/:story_id/status",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/uow/:story_id/branch",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/uow/:story_id/history",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/uow/:story_id/intake/context",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/uow/:story_id/intake/repos",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/uow/:story_id/intake/ship",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/uow/:story_id/investigation/chat",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/uow/:story_id/contract",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/uow/:story_id/development/chat",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/uow/:story_id/meta",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/uow/:story_id/decisions",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/uow/:story_id/review-findings/:index/accept",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/uow/:story_id/investigation",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/uow/:story_id/investigation/review",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/uow/:story_id/branches",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/uow/:story_id/update-branch",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/uow/:story_id/pr/open",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/uow/:story_id/pr",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/uow/:story_id/pr/comment",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/uow/:story_id/pr/resolve",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/uow/:story_id/begin-investigation",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/uow/:story_id/rerun-investigation",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/uow/:story_id/approve-decisions",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/projects/:id/remediation/plan",
        Part::Off(Feature::GovernedDevelopment),
    ),
    (
        "/api/projects/:id/remediation/create",
        Part::Off(Feature::GovernedDevelopment),
    ),
    ("/api/designs/blank", Part::Off(Feature::DesignCanvas)),
    ("/api/designs/:id/author", Part::Off(Feature::DesignCanvas)),
    ("/api/designs/:id/nodes", Part::Off(Feature::DesignCanvas)),
    (
        "/api/designs/:id/nodes/:node_id",
        Part::Off(Feature::DesignCanvas),
    ),
    ("/api/designs/:id/publish", Part::Off(Feature::DesignCanvas)),
    ("/api/designs/:id/status", Part::Off(Feature::DesignCanvas)),
    ("/api/designs/:id", Part::Off(Feature::DesignCanvas)),
    (
        "/api/projects/:id/designs",
        Part::Off(Feature::DesignCanvas),
    ),
    (
        "/api/projects/:id/hierarchy",
        Part::Off(Feature::DesignCanvas),
    ),
    (
        "/api/projects/:id/vision-enabled",
        Part::Off(Feature::DesignCanvas),
    ),
    (
        "/api/uow/:story_id/mockup",
        Part::Off(Feature::DesignCanvas),
    ),
    (
        "/api/uow/:story_id/publish-repos",
        Part::Off(Feature::DesignCanvas),
    ),
    ("/api/routines", Part::Off(Feature::Routines)),
    ("/api/routines/templates", Part::Off(Feature::Routines)),
    (
        "/api/routines/templates/:id/instantiate",
        Part::Off(Feature::Routines),
    ),
    ("/api/routines/draft-prompt", Part::Off(Feature::Routines)),
    ("/api/routines/:id", Part::Off(Feature::Routines)),
    ("/api/routines/:id/enable", Part::Off(Feature::Routines)),
    ("/api/routines/:id/provision", Part::Off(Feature::Routines)),
    ("/api/routines/:id/run", Part::Off(Feature::Routines)),
    ("/api/routines/:id/runs", Part::Off(Feature::Routines)),
    ("/api/escalations", Part::Off(Feature::Routines)),
    ("/api/escalations/:id/chat", Part::Off(Feature::Routines)),
    ("/api/escalations/:id/answer", Part::Off(Feature::Routines)),
    (
        "/api/schedule/scheduler-entry",
        Part::Off(Feature::ScheduledInspections),
    ),
    (
        "/api/schedule/scheduler-entry/install",
        Part::Off(Feature::ScheduledInspections),
    ),
    (
        "/api/schedule/scheduler-entry/remove",
        Part::Off(Feature::ScheduledInspections),
    ),
    ("/api/apps", Part::Off(Feature::CreateApp)),
    ("/api/onboard/greenfield", Part::Off(Feature::CreateApp)),
    ("/api/projects/:id/ship", Part::Off(Feature::RepoGitWrites)),
    (
        "/api/projects/:id/branch",
        Part::Off(Feature::RepoGitWrites),
    ),
    (
        "/api/projects/:id/git/commit",
        Part::Off(Feature::RepoGitWrites),
    ),
    (
        "/api/projects/:id/git/push",
        Part::Off(Feature::RepoGitWrites),
    ),
    (
        "/api/projects/:id/git/cherry-pick",
        Part::Off(Feature::RepoGitWrites),
    ),
    (
        "/api/projects/:id/process-rule-config",
        Part::Off(Feature::RepoGitWrites),
    ),
    (
        "/api/projects/:id/vcs-gate/bypass",
        Part::Off(Feature::RepoGitWrites),
    ),
    ("/api/onboard/ignore", Part::Off(Feature::RepoGitWrites)),
    (
        "/api/projects/:id/emit",
        Part::Off(Feature::EmitRulesToRepos),
    ),
    (
        "/api/projects/:id/emit-local",
        Part::Off(Feature::EmitRulesToRepos),
    ),
    ("/api/onboard/arm", Part::Off(Feature::EmitRulesToRepos)),
    ("/api/onboard/apply", Part::Off(Feature::EmitRulesToRepos)),
    (
        "/api/onboard/apply/preflight",
        Part::Off(Feature::EmitRulesToRepos),
    ),
    ("/api/onboard/open-pr", Part::Off(Feature::EmitRulesToRepos)),
    ("/api/onboard/ci-rules", Part::Off(Feature::CiGateSetup)),
    (
        "/api/projects/active/generate-ci-workflow",
        Part::Off(Feature::CiGateSetup),
    ),
    (
        "/api/projects/:id/rule-drift",
        Part::Off(Feature::RuleUpdates),
    ),
    (
        "/api/projects/:id/rule-drift/:rule_id/accept",
        Part::Off(Feature::RuleUpdates),
    ),
    (
        "/api/projects/:id/deep-report",
        Part::Off(Feature::DeepSecurityReview),
    ),
];

#[cfg(test)]
#[path = "feature_gate_tests.rs"]
mod tests;
