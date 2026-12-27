//! The parts of Camerata that are switched off unless the operator switches them on.
//!
//! One name per part, shared by the server (which refuses the part's addresses), the app (which
//! hides its controls) and the command line. All are OFF by default and are switched on by the
//! environment only: `CAMERATA_FEATURE_<NAME>=true`, the exact value `true`.

/// The one sentence a switched-off part answers with.
pub const SWITCHED_OFF_SENTENCE: &str = "This part of Camerata is switched off in this version.";

/// A part that is off by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Feature {
    /// Units of work, issues, agent runs that write code, remediation runs.
    GovernedDevelopment,
    /// The design canvas.
    DesignCanvas,
    /// Routines, their escalations and their scheduler.
    Routines,
    /// Scheduled inspections.
    ScheduledInspections,
    /// A new app from a template.
    CreateApp,
    /// Commit, branch, cherry-pick, push and pull requests from the app.
    RepoGitWrites,
    /// Writing rules into a repository.
    EmitRulesToRepos,
    /// The advisory extra security report.
    DeepSecurityReview,
    /// The guided walkthrough.
    Walkthrough,
    /// Rule updates and drift.
    RuleUpdates,
    /// Setting up checks in a repository's CI.
    CiGateSetup,
    /// The comparison of the calls an app makes with the addresses its server answers (#1776).
    CompareAppAndServer,
    /// The comparison of the queries an app makes with its database schema (#1776).
    CompareAppAndDatabase,
    /// The rules of the languages of [`crate::parked_languages`] in inspections.
    ParkedLanguages,
    /// The inspection of changed code: the reviewer reads a chosen list of files (#264).
    InspectChangedCode,
    /// The inspection after the fixes: what was delivered is kept, and every fix gets a status
    /// (#394).
    InspectionAfterFixes,
}

impl Feature {
    /// Every part.
    pub const ALL: [Feature; 16] = [
        Feature::GovernedDevelopment,
        Feature::DesignCanvas,
        Feature::Routines,
        Feature::ScheduledInspections,
        Feature::CreateApp,
        Feature::RepoGitWrites,
        Feature::EmitRulesToRepos,
        Feature::DeepSecurityReview,
        Feature::Walkthrough,
        Feature::RuleUpdates,
        Feature::CiGateSetup,
        Feature::CompareAppAndServer,
        Feature::CompareAppAndDatabase,
        Feature::ParkedLanguages,
        Feature::InspectChangedCode,
        Feature::InspectionAfterFixes,
    ];

    /// The flag's name, as `GET /api/feature-flags` reports it.
    pub fn name(self) -> &'static str {
        match self {
            Feature::GovernedDevelopment => "governed_development",
            Feature::DesignCanvas => "design_canvas",
            Feature::Routines => "routines",
            Feature::ScheduledInspections => "scheduled_inspections",
            Feature::CreateApp => "create_app",
            Feature::RepoGitWrites => "repo_git_writes",
            Feature::EmitRulesToRepos => "emit_rules_to_repos",
            Feature::DeepSecurityReview => "deep_security_review",
            Feature::Walkthrough => "walkthrough",
            Feature::RuleUpdates => "rule_updates",
            Feature::CiGateSetup => "ci_gate_setup",
            Feature::CompareAppAndServer => "compare_app_and_server",
            Feature::CompareAppAndDatabase => "compare_app_and_database",
            Feature::ParkedLanguages => "parked_languages",
            Feature::InspectChangedCode => "inspect_changed_code",
            Feature::InspectionAfterFixes => "inspection_after_fixes",
        }
    }

    /// The environment variable that switches the part on.
    pub fn env_var(self) -> String {
        format!("CAMERATA_FEATURE_{}", self.name().to_uppercase())
    }

    /// Whether the environment switches the part on: the exact value `true`, nothing else.
    pub fn on_in_environment(self) -> bool {
        std::env::var(self.env_var()).is_ok_and(|v| v == "true")
    }
}

/// Whether a proposed rule is the integration contract the engine writes for a set of
/// repositories. It is checked by governed development's gate, so it is proposed only while that
/// part is on. The library has a rule with the same id for one repository; that one stays.
pub fn is_proposed_integration_contract(rule_id: &str, scope: &str) -> bool {
    rule_id == INTEGRATION_CONTRACT_RULE_ID && scope == "cross-repo"
}

/// The id of [`is_proposed_integration_contract`].
pub const INTEGRATION_CONTRACT_RULE_ID: &str = "INTEGRATION-API-CONTRACT-1";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_contract_for_a_set_of_repositories_is_the_engines_proposal() {
        let id = INTEGRATION_CONTRACT_RULE_ID;
        assert!(is_proposed_integration_contract(id, "cross-repo"));
        assert!(!is_proposed_integration_contract(id, "repo-local"));
        assert!(!is_proposed_integration_contract("OTHER-1", "cross-repo"));
    }
}
